//! Таблица провинций (`Data Grid`) на базе `egui_extras::TableBuilder`.

use crate::types::{CountryChoice, ProvinceGridRow, format_fixed, terrain_ru};
use core_sim::Fixed64;
use egui_extras::{Column, TableBuilder};
use std::collections::BTreeMap;
use vfs_parser::{format_fixed64, parse_fixed64};

/// Колонка сортировки в таблице провинций.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridSortCol {
    Id,
    Name,
    Owner,
    Terrain,
    BaseTax,
    Population,
}

/// Состояние фильтров и инлайн-буферов таблицы провинций.
#[derive(Clone, Debug)]
pub struct DataGridState {
    pub search: String,
    /// `0` = Все, `1` = Суша, `2` = Море.
    pub kind_filter: u8,
    pub owner_filter: Option<u16>,
    pub sort_col: GridSortCol,
    pub sort_asc: bool,
    pub stage_to_disk: bool,
    tax_buffers: BTreeMap<u16, String>,
}

impl Default for DataGridState {
    fn default() -> Self {
        Self {
            search: String::new(),
            kind_filter: 0,
            owner_filter: None,
            sort_col: GridSortCol::Id,
            sort_asc: true,
            stage_to_disk: false,
            tax_buffers: BTreeMap::new(),
        }
    }
}

/// Действия пользователя из таблицы провинций.
#[derive(Default)]
pub struct DataGridOutput {
    pub set_owner: Option<(u16, u16, bool)>,
    pub set_tax: Option<(u16, i64, bool)>,
    pub focus_province: Option<(u16, f32, f32)>,
}

/// Отрисовывает таблицу провинций с фильтрами, сортировкой и инлайн-редактированием.
pub fn draw_data_grid(
    ui: &mut egui::Ui,
    state: &mut DataGridState,
    rows: &[ProvinceGridRow],
    countries: &[CountryChoice],
) -> DataGridOutput {
    let mut out = DataGridOutput::default();

    // Фильтры.
    ui.horizontal_wrapped(|ui| {
        ui.label("Поиск:");
        ui.add(
            egui::TextEdit::singleline(&mut state.search)
                .desired_width(160.0)
                .hint_text("ID или название"),
        );
        ui.separator();
        ui.selectable_value(&mut state.kind_filter, 0, "Все");
        ui.selectable_value(&mut state.kind_filter, 1, "Суша");
        ui.selectable_value(&mut state.kind_filter, 2, "Море");
        ui.separator();
        ui.label("Владелец:");
        let cur_owner_label = match state.owner_filter {
            None => "Все".to_string(),
            Some(oid) => countries
                .iter()
                .find(|c| c.owner_id == oid)
                .map(|c| c.name_ru.clone())
                .unwrap_or_else(|| format!("#{oid}")),
        };
        egui::ComboBox::from_id_salt("grid_owner_filter")
            .selected_text(cur_owner_label)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut state.owner_filter, None, "Все");
                for c in countries {
                    ui.selectable_value(&mut state.owner_filter, Some(c.owner_id), &c.name_ru);
                }
            });
        ui.separator();
        ui.checkbox(&mut state.stage_to_disk, "В черновик definitions.toml");
    });

    let q = state.search.trim().to_lowercase();
    let mut indices: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            match state.kind_filter {
                1 if r.is_sea => return false,
                2 if !r.is_sea => return false,
                _ => {}
            }
            if let Some(oid) = state.owner_filter
                && r.owner != oid
            {
                return false;
            }
            if !q.is_empty() {
                let id_match = r.id.to_string().contains(&q);
                let name_match = r.name.to_lowercase().contains(&q);
                if !id_match && !name_match {
                    return false;
                }
            }
            true
        })
        .map(|(i, _)| i)
        .collect();

    indices.sort_by(|&a, &b| {
        let ra = &rows[a];
        let rb = &rows[b];
        let ord = match state.sort_col {
            GridSortCol::Id => ra.id.cmp(&rb.id),
            GridSortCol::Name => ra.name.cmp(&rb.name),
            GridSortCol::Owner => ra.owner.cmp(&rb.owner),
            GridSortCol::Terrain => ra.terrain.cmp(&rb.terrain),
            GridSortCol::BaseTax => ra.base_tax_raw.cmp(&rb.base_tax_raw),
            GridSortCol::Population => ra.population.cmp(&rb.population),
        };
        if state.sort_asc { ord } else { ord.reverse() }
    });

    ui.label(format!("Показано: {} из {}", indices.len(), rows.len()));
    ui.separator();

    let available_h = ui.available_height().max(120.0);
    egui::ScrollArea::horizontal().show(ui, |ui| {
        TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .max_scroll_height(available_h)
            .column(Column::initial(54.0).resizable(true))
            .column(Column::initial(150.0).resizable(true))
            .column(Column::initial(145.0).resizable(true))
            .column(Column::initial(95.0).resizable(true))
            .column(Column::initial(120.0).resizable(true))
            .column(Column::initial(90.0).resizable(true))
            .column(Column::initial(80.0))
            .header(24.0, |mut header| {
                sort_header(&mut header, state, GridSortCol::Id, "ID");
                sort_header(&mut header, state, GridSortCol::Name, "Название");
                sort_header(&mut header, state, GridSortCol::Owner, "Владелец");
                sort_header(&mut header, state, GridSortCol::Terrain, "Ландшафт");
                sort_header(&mut header, state, GridSortCol::BaseTax, "База налога");
                sort_header(&mut header, state, GridSortCol::Population, "Население");
                header.col(|ui| {
                    ui.strong("Карта");
                });
            })
            .body(|body| {
                body.rows(24.0, indices.len(), |mut row| {
                    let item = &rows[indices[row.index()]];
                    row.col(|ui| {
                        ui.monospace(item.id.to_string());
                    });
                    row.col(|ui| {
                        ui.label(&item.name);
                    });
                    row.col(|ui| {
                        if item.is_sea {
                            ui.label("— (море)");
                        } else {
                            let mut selected_owner = item.owner;
                            egui::ComboBox::from_id_salt(("grid_owner", item.id))
                                .selected_text(&item.owner_name)
                                .width(128.0)
                                .show_ui(ui, |ui| {
                                    for c in countries {
                                        if ui
                                            .selectable_label(
                                                selected_owner == c.owner_id,
                                                &c.name_ru,
                                            )
                                            .clicked()
                                        {
                                            selected_owner = c.owner_id;
                                        }
                                    }
                                });
                            if selected_owner != item.owner {
                                out.set_owner =
                                    Some((item.id, selected_owner, state.stage_to_disk));
                            }
                        }
                    });
                    row.col(|ui| {
                        ui.label(terrain_ru(&item.terrain));
                    });
                    row.col(|ui| {
                        if item.is_sea {
                            ui.label(format_fixed(item.base_tax_raw));
                        } else {
                            let buf = state.tax_buffers.entry(item.id).or_insert_with(|| {
                                format_fixed64(Fixed64::from_raw(item.base_tax_raw))
                            });
                            let resp = ui.add(egui::TextEdit::singleline(buf).desired_width(82.0));
                            if resp.lost_focus() {
                                if let Ok(parsed) = parse_fixed64(buf.trim())
                                    && parsed.raw() >= 0
                                    && parsed.raw() != item.base_tax_raw
                                {
                                    out.set_tax =
                                        Some((item.id, parsed.raw(), state.stage_to_disk));
                                } else {
                                    *buf = format_fixed64(Fixed64::from_raw(item.base_tax_raw));
                                }
                            } else if !resp.has_focus() {
                                *buf = format_fixed64(Fixed64::from_raw(item.base_tax_raw));
                            }
                        }
                    });
                    row.col(|ui| {
                        ui.monospace(item.population.to_string());
                    });
                    row.col(|ui| {
                        if ui.button("Перейти").clicked() {
                            out.focus_province = Some((item.id, item.center_x, item.center_z));
                        }
                    });
                });
            });
    });

    out
}

fn sort_header(
    header: &mut egui_extras::TableRow<'_, '_>,
    state: &mut DataGridState,
    col: GridSortCol,
    title: &str,
) {
    header.col(|ui| {
        let arrow = if state.sort_col == col {
            if state.sort_asc { " ▲" } else { " ▼" }
        } else {
            ""
        };
        if ui
            .button(egui::RichText::new(format!("{title}{arrow}")).strong())
            .clicked()
        {
            if state.sort_col == col {
                state.sort_asc = !state.sort_asc;
            } else {
                state.sort_col = col;
                state.sort_asc = true;
            }
        }
    });
}
