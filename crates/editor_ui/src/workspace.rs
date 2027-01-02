//! Полноценная рабочая среда редактора на базе `egui_dock 0.23.0` и панелей `egui 0.38.1`.

use crate::data_grid::{DataGridState, draw_data_grid};
use crate::diagnostics_panel::{DiagnosticsPanelState, draw_diagnostics_panel};
use crate::entity_editor::{EntityFormState, draw_entity_editor};
use crate::inspector::draw_inspector_panel_contents;
use crate::map_painter_panel::draw_map_painter_section;
use crate::player_hud::draw_player_hud;
use crate::player_state::PlayerHudState;
use crate::types::{EditorActions, EditorFrameData, EditorOutput, UiMode};
use core_sim::sdk::{ConfigValue, FieldKind, ModuleHost};
use egui_dock::{DockArea, DockState, TabViewer};
use std::collections::BTreeMap;
use vfs_parser::{EntityKind, Severity, validate_entity_id};

/// Вкладки центральной рабочей области `egui_dock`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EditorTab {
    Map,
    EntityEditor,
    DataGrid,
    Modules,
}

/// Долгоживущее состояние UI рабочей среды редактора (хранится в `App` за фичей `editor`).
pub struct EditorWorkspace {
    dock_state: DockState<EditorTab>,
    selected_entity: Option<(EntityKind, String)>,
    browser_search: String,
    create_dialog_open: bool,
    create_kind: EntityKind,
    create_id_buf: String,
    create_error: Option<String>,
    entity_form: EntityFormState,
    data_grid: DataGridState,
    diagnostics_state: DiagnosticsPanelState,
    pub show_browser: bool,
    pub show_inspector: bool,
    panels_hidden_backup: Option<(bool, bool, bool)>,
    pub ui_mode: UiMode,
    player_hud: PlayerHudState,
    module_values: BTreeMap<(String, String), ConfigValue>,
}

impl Default for EditorWorkspace {
    fn default() -> Self {
        Self::new()
    }
}

impl EditorWorkspace {
    pub fn new() -> Self {
        let dock_state = DockState::new(vec![
            EditorTab::Map,
            EditorTab::EntityEditor,
            EditorTab::DataGrid,
            EditorTab::Modules,
        ]);
        Self {
            dock_state,
            selected_entity: None,
            browser_search: String::new(),
            create_dialog_open: false,
            create_kind: EntityKind::Good,
            create_id_buf: String::new(),
            create_error: None,
            entity_form: EntityFormState::default(),
            data_grid: DataGridState::default(),
            diagnostics_state: DiagnosticsPanelState::default(),
            show_browser: true,
            show_inspector: true,
            panels_hidden_backup: None,
            ui_mode: UiMode::Editor,
            player_hud: PlayerHudState::new(),
            module_values: BTreeMap::new(),
        }
    }

    /// Переключает режим интерфейса: Редактор <-> Режим игрока (`F10`).
    pub fn toggle_ui_mode(&mut self) {
        self.ui_mode = match self.ui_mode {
            UiMode::Editor => UiMode::Player,
            UiMode::Player => UiMode::Editor,
        };
    }

    /// Переключает режим «Только карта» (прячет/возвращает боковые и нижнюю панели).
    pub fn toggle_zen_map(&mut self) {
        if let Some((b, i, d)) = self.panels_hidden_backup.take() {
            self.show_browser = b;
            self.show_inspector = i;
            self.diagnostics_state.open = d;
        } else {
            self.panels_hidden_backup = Some((
                self.show_browser,
                self.show_inspector,
                self.diagnostics_state.open,
            ));
            self.show_browser = false;
            self.show_inspector = false;
            self.diagnostics_state.open = false;
            self.focus_tab(EditorTab::Map);
        }
    }

    pub fn is_zen_map(&self) -> bool {
        self.panels_hidden_backup.is_some()
    }

    pub fn focus_tab(&mut self, target: EditorTab) {
        if let Some(tab_path) = self.dock_state.find_tab(&target) {
            let _ = self.dock_state.set_active_tab(tab_path);
        } else {
            self.dock_state.push_to_focused_leaf(target);
        }
    }

    pub fn select_entity(&mut self, kind: EntityKind, id: String) {
        self.selected_entity = Some((kind, id));
        self.entity_form.reset_loaded();
        self.focus_tab(EditorTab::EntityEditor);
    }

    /// Отрисовывает полный интерфейс редактора вокруг живого 3D-вьюпорта карты.
    pub fn draw(&mut self, ui: &mut egui::Ui, data: &EditorFrameData<'_>) -> EditorOutput {
        if self.ui_mode == UiMode::Player {
            return draw_player_hud(ui.ctx(), &mut self.player_hud, data, &mut self.ui_mode);
        }

        let mut actions = EditorActions::default();
        let mut viewport_rect: Option<egui::Rect> = None;

        let mut err_count = 0usize;
        let mut warn_count = 0usize;
        for d in &data.diagnostics.items {
            match d.severity {
                Severity::Error => err_count += 1,
                Severity::Warning => warn_count += 1,
                Severity::Info => {}
            }
        }

        // 1. Верхняя панель (Toolbar).
        egui::Panel::top("editor_toolbar_panel").show(ui, |ui| {
            self.draw_toolbar(ui, data, err_count, warn_count, &mut actions);
            self.draw_banners(ui, data, &mut actions);
        });

        // 2. Нижняя сворачиваемая консоль диагностики.
        if !self.is_zen_map() {
            egui::Panel::bottom("editor_diagnostics_panel")
                .resizable(false)
                .show(ui, |ui| {
                    if let Some((kind, id)) = draw_diagnostics_panel(
                        ui,
                        &mut self.diagnostics_state,
                        data.diagnostics,
                        data.catalog,
                    ) {
                        self.selected_entity = Some((kind, id));
                        self.entity_form.reset_loaded();
                        self.focus_tab(EditorTab::EntityEditor);
                    }
                });
        }

        // 3. Левая панель — навигатор контента (`Content Browser`).
        if self.show_browser {
            egui::Panel::left("editor_content_browser")
                .default_size(240.0)
                .size_range(180.0..=420.0)
                .resizable(true)
                .show(ui, |ui| {
                    self.draw_content_browser(ui, data);
                });
        }

        // 4. Правая панель — инспектор и Look-Dev.
        if self.show_inspector {
            egui::Panel::right("editor_inspector_panel")
                .default_size(310.0)
                .size_range(240.0..=460.0)
                .resizable(true)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("inspector_panel_scroll")
                        .show(ui, |ui| {
                            draw_map_painter_section(
                                ui,
                                data.map_painter,
                                data.countries,
                                &mut actions,
                            );
                            ui.separator();
                            draw_inspector_panel_contents(
                                ui,
                                data.inspector,
                                &mut actions.inspector,
                            );
                        });
                });
        }

        // 5. Центральная область — вкладки через `egui_dock`.
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let mut viewer = WorkspaceTabViewer {
                    data,
                    selected_entity: &mut self.selected_entity,
                    entity_form: &mut self.entity_form,
                    data_grid: &mut self.data_grid,
                    actions: &mut actions,
                    viewport_rect: &mut viewport_rect,
                    jump_to_map: false,
                    module_values: &mut self.module_values,
                };
                DockArea::new(&mut self.dock_state)
                    .show_close_buttons(false)
                    .show_leaf_close_all_buttons(false)
                    .show_leaf_collapse_buttons(false)
                    .show_inside(ui, &mut viewer);
                if viewer.jump_to_map {
                    self.focus_tab(EditorTab::Map);
                }
            });

        // Модальное окно создания новой сущности (`1 сущность = 1 файл`).
        if self.create_dialog_open {
            self.draw_create_dialog(ui.ctx(), &mut actions);
        }

        EditorOutput {
            actions,
            viewport_rect,
        }
    }

    fn draw_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        data: &EditorFrameData<'_>,
        err_count: usize,
        warn_count: usize,
        actions: &mut EditorActions,
    ) {
        let snap = data.inspector;
        ui.horizontal_wrapped(|ui| {
            ui.strong(&snap.project_name);
            ui.separator();

            let pause_label = if snap.paused {
                "▶ Пуск"
            } else {
                "⏸ Пауза"
            };
            if ui.button(pause_label).clicked() {
                actions.inspector.toggle_pause = true;
            }
            if ui.button("+1 день").clicked() {
                actions.inspector.step_one_day = true;
            }
            for s in 1..=5u8 {
                if ui
                    .selectable_label(snap.speed == s, format!("x{s}"))
                    .clicked()
                {
                    actions.inspector.set_speed = Some(s);
                }
            }
            let hrs = snap.look_dev.time_of_day_hours.rem_euclid(24.0);
            let hh = hrs.floor() as u32;
            let mm = ((hrs - hh as f32) * 60.0).floor() as u32;
            ui.label(format!("День {} • {:02}:{:02}", snap.day, hh, mm));

            ui.separator();
            let dirty_count = data.dirty_entries.len() + usize::from(data.map_painter.map_dirty);
            if dirty_count > 0 {
                ui.colored_label(
                    egui::Color32::from_rgb(240, 195, 85),
                    format!("● {dirty_count} изм."),
                );
            } else {
                ui.label(egui::RichText::new("● 0 изм.").color(egui::Color32::from_gray(145)));
            }

            if ui
                .add_enabled(dirty_count > 0, egui::Button::new("Сохранить всё (Ctrl+S)"))
                .clicked()
            {
                actions.save_all = true;
            }
            if ui
                .add_enabled(dirty_count > 0, egui::Button::new("Отменить правки"))
                .clicked()
            {
                actions.discard_all = true;
                self.entity_form.reset_loaded();
            }
            if ui.button("Перезагрузить").clicked() {
                actions.reload_catalog = true;
            }

            ui.separator();
            let diag_color = if err_count > 0 {
                egui::Color32::from_rgb(240, 100, 100)
            } else if warn_count > 0 {
                egui::Color32::from_rgb(235, 195, 90)
            } else {
                egui::Color32::from_rgb(140, 210, 150)
            };
            if ui
                .button(
                    egui::RichText::new(format!("{err_count} ош. / {warn_count} пред."))
                        .color(diag_color),
                )
                .clicked()
            {
                self.diagnostics_state.open = !self.diagnostics_state.open;
            }

            ui.separator();
            if ui
                .selectable_label(self.show_browser, "Контент")
                .on_hover_text("Показать/скрыть левую панель контента")
                .clicked()
            {
                self.panels_hidden_backup = None;
                self.show_browser = !self.show_browser;
            }
            if ui
                .selectable_label(self.show_inspector, "Инспектор")
                .on_hover_text("Показать/скрыть правую панель инспектора")
                .clicked()
            {
                self.panels_hidden_backup = None;
                self.show_inspector = !self.show_inspector;
            }
            let zen_label = if self.is_zen_map() {
                "Показать панели"
            } else {
                "Скрыть панели"
            };
            if ui
                .button(zen_label)
                .on_hover_text("Скрыть или вернуть все боковые/нижнюю панели (F9)")
                .clicked()
            {
                self.toggle_zen_map();
            }

            if ui
                .button(
                    egui::RichText::new("▶ Режим игрока (F10)")
                        .color(egui::Color32::from_rgb(232, 201, 126)),
                )
                .on_hover_text("Переключиться в игровой HUD в стиле Paradox (F10)")
                .clicked()
            {
                self.ui_mode = UiMode::Player;
            }

            ui.separator();
            ui.monospace(format!(
                "CatRev {:08x}",
                data.catalog_revision & 0xffff_ffff
            ))
            .on_hover_text(format!(
                "CatalogRev: {:#018x}\nSimHash:    {:#018x}\nArtHash:    {:#018x}",
                data.catalog_revision, snap.simulation_checksum, snap.client_assets_checksum
            ));
        });
    }

    fn draw_banners(
        &mut self,
        ui: &mut egui::Ui,
        data: &EditorFrameData<'_>,
        actions: &mut EditorActions,
    ) {
        if !data.pending_autosaves.is_empty() {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    egui::Color32::from_rgb(240, 195, 85),
                    format!(
                        "Найдены несохранённые автосохранения ({} ф.): {}",
                        data.pending_autosaves.len(),
                        data.pending_autosaves.join(", ")
                    ),
                );
                if ui.button("Восстановить").clicked() {
                    actions.restore_autosaves = true;
                }
                if ui.button("Удалить").clicked() {
                    actions.clear_autosaves = true;
                }
            });
        }

        for entry in data.dirty_entries {
            if entry.conflict_on_disk {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        egui::Color32::from_rgb(245, 115, 100),
                        format!("Конфликт на диске: {}", entry.rel_path),
                    );
                    if ui.button("Принять с диска").clicked() {
                        actions.resolve_conflict_accept_disk = Some(entry.rel_path.clone());
                        self.entity_form.reset_loaded();
                    }
                    if ui.button("Оставить мой вариант").clicked() {
                        actions.resolve_conflict_keep_mine = Some(entry.rel_path.clone());
                    }
                });
            }
        }

        if data.map_painter.map_conflict_on_disk {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    egui::Color32::from_rgb(245, 115, 100),
                    "Конфликт: файлы карты изменены снаружи при несохранённых мазках",
                );
                if ui.button("Принять карту с диска").clicked() {
                    actions.resolve_map_conflict_accept_disk = true;
                }
                if ui.button("Оставить мои мазки").clicked() {
                    actions.resolve_map_conflict_keep_mine = true;
                }
            });
        }

        if let Some(msg) = data.status_banner {
            ui.separator();
            ui.label(egui::RichText::new(msg).color(egui::Color32::from_rgb(170, 215, 240)));
        }
    }

    fn draw_content_browser(&mut self, ui: &mut egui::Ui, data: &EditorFrameData<'_>) {
        ui.horizontal(|ui| {
            ui.strong("Контент");
            if ui.button("+ Создать").clicked() {
                self.create_dialog_open = true;
                self.create_error = None;
            }
        });
        ui.add(
            egui::TextEdit::singleline(&mut self.browser_search)
                .desired_width(f32::INFINITY)
                .hint_text("Поиск по ID / имени..."),
        );
        ui.separator();

        let q = self.browser_search.trim().to_lowercase();
        let catalog = data.catalog;

        egui::ScrollArea::vertical()
            .id_salt("content_browser_scroll")
            .show(ui, |ui| {
                // Defines
                self.draw_browser_group(
                    ui,
                    "Defines",
                    EntityKind::Defines,
                    &[(
                        catalog.defines.id.clone(),
                        "Параметры симуляции".to_string(),
                        catalog.defines.source_layer.clone(),
                        catalog.defines.source_path.clone(),
                    )],
                    &q,
                    data,
                );

                // Страны
                let countries: Vec<_> = catalog
                    .countries
                    .iter()
                    .map(|c| {
                        (
                            c.id.clone(),
                            c.name_ru.clone(),
                            c.source_layer.clone(),
                            c.source_path.clone(),
                        )
                    })
                    .collect();
                self.draw_browser_group(ui, "Страны", EntityKind::Country, &countries, &q, data);

                // Товары
                let goods: Vec<_> = catalog
                    .goods
                    .iter()
                    .map(|g| {
                        (
                            g.id.clone(),
                            g.name_ru.clone(),
                            g.source_layer.clone(),
                            g.source_path.clone(),
                        )
                    })
                    .collect();
                self.draw_browser_group(ui, "Товары", EntityKind::Good, &goods, &q, data);

                // Типы Попов
                let pops: Vec<_> = catalog
                    .pop_types
                    .iter()
                    .map(|p| {
                        (
                            p.id.clone(),
                            p.name_ru.clone(),
                            p.source_layer.clone(),
                            p.source_path.clone(),
                        )
                    })
                    .collect();
                self.draw_browser_group(ui, "Типы Попов", EntityKind::PopType, &pops, &q, data);

                // Модификаторы
                let mods: Vec<_> = catalog
                    .modifiers
                    .iter()
                    .map(|m| {
                        (
                            m.id.clone(),
                            m.name_ru.clone(),
                            m.source_layer.clone(),
                            m.source_path.clone(),
                        )
                    })
                    .collect();
                self.draw_browser_group(ui, "Модификаторы", EntityKind::Modifier, &mods, &q, data);

                // Механики
                let mechs: Vec<_> = catalog
                    .mechanics
                    .iter()
                    .map(|m| {
                        (
                            m.id.clone(),
                            m.name_ru.clone(),
                            m.source_layer.clone(),
                            m.source_path.clone(),
                        )
                    })
                    .collect();
                self.draw_browser_group(ui, "Механики", EntityKind::Mechanic, &mechs, &q, data);

                // Здания
                let buildings: Vec<_> = catalog
                    .buildings
                    .iter()
                    .map(|b| {
                        (
                            b.id.clone(),
                            b.name_ru.clone(),
                            b.source_layer.clone(),
                            b.source_path.clone(),
                        )
                    })
                    .collect();
                self.draw_browser_group(ui, "Здания", EntityKind::Building, &buildings, &q, data);

                // Показываем также созданные в DirtyQueue, которых ещё нет в скомпилированном каталоге.
                let new_drafts: Vec<_> = data.dirty_entries.iter().filter(|d| d.is_new).collect();
                if !new_drafts.is_empty() {
                    ui.separator();
                    ui.strong("Новые черновики");
                    for d in new_drafts {
                        ui.colored_label(
                            egui::Color32::from_rgb(240, 195, 85),
                            format!(
                                "● {} ({})",
                                d.entity_id.as_deref().unwrap_or("?"),
                                d.rel_path
                            ),
                        );
                    }
                }
            });
    }

    fn draw_browser_group(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        kind: EntityKind,
        items: &[(String, String, String, String)],
        query: &str,
        data: &EditorFrameData<'_>,
    ) {
        let filtered: Vec<_> = items
            .iter()
            .filter(|(id, name, _, _)| {
                query.is_empty()
                    || id.to_lowercase().contains(query)
                    || name.to_lowercase().contains(query)
            })
            .collect();

        if filtered.is_empty() && !query.is_empty() {
            return;
        }

        egui::CollapsingHeader::new(format!("{title} ({})", filtered.len()))
            .default_open(true)
            .show(ui, |ui| {
                for (id, name, layer, path) in filtered {
                    let is_selected = self
                        .selected_entity
                        .as_ref()
                        .is_some_and(|(sk, sid)| *sk == kind && sid == id);
                    let is_dirty = data.dirty_entries.iter().any(|d| d.rel_path == *path);
                    let is_mod = layer != "base" && layer != "builtin" && !layer.is_empty();
                    let dot = if is_dirty { "● " } else { "" };
                    let label = if kind.is_singleton() {
                        format!("{dot}{name}")
                    } else {
                        format!("{dot}{name} ({id})")
                    };

                    ui.horizontal(|ui| {
                        if ui.selectable_label(is_selected, label).clicked() {
                            self.selected_entity = Some((kind, id.clone()));
                            self.entity_form.reset_loaded();
                            self.focus_tab(EditorTab::EntityEditor);
                        }
                        if is_mod {
                            ui.label(
                                egui::RichText::new(layer)
                                    .small()
                                    .color(egui::Color32::from_rgb(235, 185, 80)),
                            );
                        }
                    });
                }
            });
    }

    fn draw_create_dialog(&mut self, ctx: &egui::Context, actions: &mut EditorActions) {
        let mut open = self.create_dialog_open;
        egui::Window::new("Создать новую сущность")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Категория:");
                    egui::ComboBox::from_id_salt("create_entity_kind")
                        .selected_text(self.create_kind.label_ru())
                        .show_ui(ui, |ui| {
                            for &kind in EntityKind::ALL {
                                if kind.is_singleton() {
                                    continue;
                                }
                                ui.selectable_value(&mut self.create_kind, kind, kind.label_ru());
                            }
                        });
                });
                ui.horizontal(|ui| {
                    ui.label("ID [a-z0-9_]:");
                    ui.text_edit_singleline(&mut self.create_id_buf);
                });
                if let Some(err) = &self.create_error {
                    ui.colored_label(egui::Color32::from_rgb(240, 100, 100), err);
                }
                ui.horizontal(|ui| {
                    if ui.button("Создать черновик").clicked() {
                        let id = self.create_id_buf.trim().to_string();
                        match validate_entity_id(&id) {
                            Ok(()) => {
                                actions.stage_entity_create = Some((self.create_kind, id));
                                self.create_id_buf.clear();
                                self.create_error = None;
                                self.create_dialog_open = false;
                            }
                            Err(err) => {
                                self.create_error = Some(err);
                            }
                        }
                    }
                    if ui.button("Отмена").clicked() {
                        self.create_dialog_open = false;
                        self.create_error = None;
                    }
                });
            });
        if !open {
            self.create_dialog_open = false;
        }
    }
}

struct WorkspaceTabViewer<'a, 'b> {
    data: &'a EditorFrameData<'b>,
    selected_entity: &'a mut Option<(EntityKind, String)>,
    entity_form: &'a mut EntityFormState,
    data_grid: &'a mut DataGridState,
    actions: &'a mut EditorActions,
    viewport_rect: &'a mut Option<egui::Rect>,
    jump_to_map: bool,
    module_values: &'a mut BTreeMap<(String, String), ConfigValue>,
}

impl TabViewer for WorkspaceTabViewer<'_, '_> {
    type Tab = EditorTab;

    fn id(&mut self, tab: &mut Self::Tab) -> egui::Id {
        match tab {
            EditorTab::Map => egui::Id::unique("editor_tab_map"),
            EditorTab::EntityEditor => egui::Id::unique("editor_tab_entity_editor"),
            EditorTab::DataGrid => egui::Id::unique("editor_tab_data_grid"),
            EditorTab::Modules => egui::Id::unique("editor_tab_modules"),
        }
    }

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        match tab {
            EditorTab::Map => "Карта".into(),
            EditorTab::EntityEditor => "Редактор сущностей".into(),
            EditorTab::DataGrid => "Таблица провинций".into(),
            EditorTab::Modules => "Модули".into(),
        }
    }

    fn clear_background(&self, tab: &Self::Tab) -> bool {
        !matches!(tab, EditorTab::Map)
    }

    fn scroll_bars(&self, tab: &Self::Tab) -> [bool; 2] {
        match tab {
            EditorTab::Map | EditorTab::DataGrid => [false, false],
            EditorTab::EntityEditor | EditorTab::Modules => [false, false],
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        match tab {
            EditorTab::Map => {
                let rect = ui.available_rect_before_wrap();
                if rect.width() > 2.0 && rect.height() > 2.0 {
                    *self.viewport_rect = Some(rect);
                }
            }
            EditorTab::EntityEditor => {
                let out = draw_entity_editor(
                    ui,
                    self.entity_form,
                    self.selected_entity.clone(),
                    self.data.catalog,
                    self.data.catalog_revision,
                    self.data.dirty_entries,
                );
                if out.stage_patch.is_some() {
                    self.actions.stage_entity_patch = out.stage_patch;
                }
                if out.stage_delete.is_some() {
                    self.actions.stage_entity_delete = out.stage_delete;
                }
                if out.reset_mod_override.is_some() {
                    self.actions.reset_mod_override = out.reset_mod_override;
                }
            }
            EditorTab::DataGrid => {
                let out =
                    draw_data_grid(ui, self.data_grid, self.data.provinces, self.data.countries);
                if out.set_owner.is_some() {
                    self.actions.set_province_owner = out.set_owner;
                }
                if out.set_tax.is_some() {
                    self.actions.set_province_tax = out.set_tax;
                }
                if let Some(focus) = out.focus_province {
                    self.actions.focus_province = Some(focus);
                    self.jump_to_map = true;
                }
            }
            EditorTab::Modules => {
                let mut host = ModuleHost::default();
                if core_sim::modules::register_all_modules(&mut host).is_ok() {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for manifest in host.manifests() {
                            ui.heading(manifest.name_ru);
                            let slug = manifest.slug;
                            if let Some(schema) = host.config_schema_by_slug(slug) {
                                let catalog_values = self
                                    .data
                                    .catalog
                                    .module_configs
                                    .iter()
                                    .find(|config| config.slug == slug)
                                    .map(|config| config.values.as_slice())
                                    .unwrap_or(&[]);
                                for (idx, spec) in schema.iter().enumerate() {
                                    let key = (slug.to_string(), spec.name.to_string());
                                    let initial =
                                        catalog_values.get(idx).cloned().unwrap_or_else(|| {
                                            match spec.kind {
                                                FieldKind::Bool { default } => {
                                                    ConfigValue::Bool(default)
                                                }
                                                FieldKind::Int { default, .. } => {
                                                    ConfigValue::Int(default)
                                                }
                                                FieldKind::Fixed { default, .. } => {
                                                    ConfigValue::Fixed(default)
                                                }
                                                FieldKind::Text { default } => {
                                                    ConfigValue::Text(default.to_string())
                                                }
                                                FieldKind::Enum { default, .. } => {
                                                    ConfigValue::Enum(default.to_string())
                                                }
                                            }
                                        });
                                    let value = self.module_values.entry(key).or_insert(initial);
                                    ui.horizontal(|ui| {
                                        ui.label(spec.label_ru);
                                        match (&spec.kind, value) {
                                            (FieldKind::Bool { .. }, ConfigValue::Bool(v)) => {
                                                ui.checkbox(v, "");
                                            }
                                            (
                                                FieldKind::Int { min, max, .. },
                                                ConfigValue::Int(v),
                                            ) => {
                                                let mut next = *v;
                                                ui.add(
                                                    egui::DragValue::new(&mut next)
                                                        .range(*min..=*max),
                                                );
                                                *v = next;
                                            }
                                            (
                                                FieldKind::Fixed { min, max, .. },
                                                ConfigValue::Fixed(v),
                                            ) => {
                                                let mut text = v.raw().to_string();
                                                ui.text_edit_singleline(&mut text);
                                                if let Ok(raw) = text.parse::<i64>() {
                                                    let raw = raw.clamp(min.raw(), max.raw());
                                                    *v = core_sim::Fixed64::from_raw(raw);
                                                }
                                            }
                                            (FieldKind::Text { .. }, ConfigValue::Text(v)) => {
                                                ui.text_edit_singleline(v);
                                            }
                                            (
                                                FieldKind::Enum { variants, .. },
                                                ConfigValue::Enum(v),
                                            ) => {
                                                egui::ComboBox::from_id_salt((slug, spec.name))
                                                    .selected_text(v.as_str())
                                                    .show_ui(ui, |ui| {
                                                        for variant in *variants {
                                                            ui.selectable_value(
                                                                v,
                                                                variant.to_string(),
                                                                *variant,
                                                            );
                                                        }
                                                    });
                                            }
                                            _ => {}
                                        }
                                    });
                                }
                            }
                        }
                    });
                }
            }
        }
    }
}
