//! Built-in editor UI (compiled only with the `editor` feature).

/// Параметры визуала и освещения для секции Look-Dev в инспекторе
/// (чистая структура без зависимостей от `wgpu`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LookDevParams {
    pub sun_azimuth_deg: f32,
    pub sun_elevation_deg: f32,
    pub sun_intensity: f32,
    pub political_opacity: f32,
    pub relief_contrast: f32,
    pub ao_strength: f32,
    /// Нормализованная дымка (`0.00..=1.00`).
    pub fog_strength: f32,
    /// `-1.0` = авто по зуму, `0.0` = принудительно 3D-рельеф, `1.0` = бумажная карта.
    pub paper_mode_override: f32,
    /// `0` = Ландшафт, `1` = Смешанный (пограничная политика), `2` = Политика.
    pub map_mode: u8,
    pub show_forests: bool,
    pub show_rocks: bool,
    pub show_markers: bool,
    pub day_night_enabled: bool,
    pub time_of_day_hours: f32,
}

impl Default for LookDevParams {
    fn default() -> Self {
        Self {
            sun_azimuth_deg: 54.0,
            sun_elevation_deg: 22.0,
            sun_intensity: 1.65,
            political_opacity: 0.52,
            relief_contrast: 1.35,
            ao_strength: 0.68,
            fog_strength: 0.22,
            paper_mode_override: -1.0,
            map_mode: 1,
            show_forests: true,
            show_rocks: true,
            show_markers: true,
            day_night_enabled: true,
            time_of_day_hours: 10.5,
        }
    }
}

/// Строка разбивки населения провинции по типу Попа.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PopRowSnapshot {
    pub name_ru: String,
    pub size: i64,
}

/// Запас товара на складе державы.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoodStockSnapshot {
    pub name_ru: String,
    pub amount_raw: i64,
}

/// Состояние шкалы `Gauge` державы.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GaugeSnapshot {
    pub name_ru: String,
    pub value_raw: i64,
    pub min_raw: i64,
    pub max_raw: i64,
    pub threshold_name: Option<String>,
}

/// Кнопка действия механики (`ButtonSet` / `Gauge`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MechanicActionSnapshot {
    pub mechanic_id: u16,
    pub action_idx: u16,
    pub label_ru: String,
    pub cost_summary: String,
    pub cooldown_days: i32,
    pub can_trigger: bool,
}

/// Суммарные бонусы `ModifierBundle` державы.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModifierSummarySnapshot {
    pub tax_income_mult_raw: i64,
    pub pop_growth_mult_raw: i64,
    pub stability_drift_raw: i64,
}

/// Снимок данных выбранной или наведённой провинции для инспектора.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvinceSnapshot {
    pub id: u16,
    pub name: String,
    pub terrain: String,
    pub is_sea: bool,
    pub owner: u16,
    pub owner_name: String,
    pub tax_raw: i64,
    pub country_treasury_raw: i64,
    pub country_tax_rate_raw: i64,
    pub total_population: i64,
    pub pops: Vec<PopRowSnapshot>,
    pub goods: Vec<GoodStockSnapshot>,
    pub gauges: Vec<GaugeSnapshot>,
    pub actions: Vec<MechanicActionSnapshot>,
    pub modifiers: ModifierSummarySnapshot,
}

/// Чистые данные состояния движка для отрисовки в `editor_ui` без зависимостей от `wgpu`/`winit`.
#[derive(Clone, Debug)]
pub struct InspectorSnapshot {
    pub project_name: String,
    pub map_size: (u32, u32),
    pub day: u64,
    pub paused: bool,
    pub speed: u8,
    pub simulation_checksum: u64,
    pub client_assets_checksum: u64,
    pub province_count: usize,
    pub hovered: Option<ProvinceSnapshot>,
    pub selected: Option<ProvinceSnapshot>,
    pub last_action_status: Option<String>,
    pub look_dev: LookDevParams,
}

/// Команды пользователя из интерфейса инспектора.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InspectorActions {
    pub toggle_pause: bool,
    pub set_speed: Option<u8>,
    pub step_one_day: bool,
    pub cycle_selected_owner: bool,
    pub trigger_action: Option<(u16, u16, u16)>,
    pub update_look_dev: Option<LookDevParams>,
    pub reset_look_dev: bool,
}

fn format_fixed(raw: i64) -> String {
    let sign = if raw < 0 { "-" } else { "" };
    let abs = (raw as i128).abs();
    format!("{}{}.{:04}", sign, abs / 10_000, abs % 10_000)
}

fn format_signed_fixed(raw: i64) -> String {
    let sign = if raw > 0 {
        "+"
    } else if raw < 0 {
        "-"
    } else {
        ""
    };
    let abs = (raw as i128).abs();
    format!("{}{}.{:04}", sign, abs / 10_000, abs % 10_000)
}

/// Отрисовывает компактное окно инспектора проекта, провинций и слайдеров Look-Dev.
pub fn draw_inspector(ctx: &egui::Context, snapshot: &InspectorSnapshot) -> InspectorActions {
    let mut actions = InspectorActions::default();

    egui::Window::new("4X Sandbox — Инспектор")
        .default_width(345.0)
        .resizable(true)
        .show(ctx, |ui| {
            ui.label(format!("Проект: {}", snapshot.project_name));
            ui.label(format!(
                "Карта: {}×{} ({} пров.)",
                snapshot.map_size.0, snapshot.map_size.1, snapshot.province_count
            ));
            ui.separator();

            ui.horizontal(|ui| {
                let hrs = snapshot.look_dev.time_of_day_hours.rem_euclid(24.0);
                let hh = hrs.floor() as u32;
                let mm = ((hrs - hh as f32) * 60.0).floor() as u32;
                ui.label(format!("День: {} • {:02}:{:02}", snapshot.day, hh, mm));
                let pause_label = if snapshot.paused {
                    "Продолжить"
                } else {
                    "Пауза"
                };
                if ui.button(pause_label).clicked() {
                    actions.toggle_pause = true;
                }
                if ui.button("+1 день").clicked() {
                    actions.step_one_day = true;
                }
            });

            ui.horizontal(|ui| {
                ui.label("Скорость:");
                for s in 1..=5u8 {
                    let selected = snapshot.speed == s;
                    if ui.selectable_label(selected, format!("x{}", s)).clicked() {
                        actions.set_speed = Some(s);
                    }
                }
            });

            ui.separator();
            ui.monospace(format!("SimHash: {:#018x}", snapshot.simulation_checksum));
            ui.monospace(format!("ArtHash: {:#018x}", snapshot.client_assets_checksum));

            ui.separator();
            ui.heading("Под курсором");
            if let Some(h) = &snapshot.hovered {
                if h.is_sea {
                    ui.label(format!("{} (#{} • море)", h.name, h.id));
                } else {
                    ui.label(format!("{} (#{} • {})", h.name, h.id, h.owner_name));
                }
            } else {
                ui.label("—");
            }

            ui.separator();
            ui.heading("Выбранная провинция");
            if let Some(sel) = &snapshot.selected {
                ui.label(format!("{} (ID: {})", sel.name, sel.id));
                ui.label(format!("Ландшафт: {}", terrain_ru(&sel.terrain)));
                if sel.is_sea {
                    ui.label("Тип: морская провинция");
                } else {
                    ui.label(format!("Владелец: {} (#{})", sel.owner_name, sel.owner));
                    ui.label(format!("Налог: {}", format_fixed(sel.tax_raw)));
                    ui.label(format!(
                        "Казна страны: {} (ставка {})",
                        format_fixed(sel.country_treasury_raw),
                        format_fixed(sel.country_tax_rate_raw)
                    ));
                    if ui.button("Сменить владельца (тест перекраски)").clicked() {
                        actions.cycle_selected_owner = true;
                    }

                    ui.separator();
                    egui::CollapsingHeader::new("Население и механики")
                        .default_open(true)
                        .show(ui, |ui| {
                            ui.label(format!("Население провинции: {}", sel.total_population));
                            for row in &sel.pops {
                                ui.label(format!("  • {}: {}", row.name_ru, row.size));
                            }

                            if !sel.goods.is_empty() {
                                ui.separator();
                                ui.label("Запасы товаров:");
                                for g in &sel.goods {
                                    ui.label(format!("  • {}: {}", g.name_ru, format_fixed(g.amount_raw)));
                                }
                            }

                            ui.separator();
                            ui.label("Модификаторы державы:");
                            ui.label(format!(
                                "  налог {} | рост {} | дрейф {}",
                                format_signed_fixed(sel.modifiers.tax_income_mult_raw),
                                format_signed_fixed(sel.modifiers.pop_growth_mult_raw),
                                format_signed_fixed(sel.modifiers.stability_drift_raw)
                            ));

                            for g in &sel.gauges {
                                ui.separator();
                                let thresh = g
                                    .threshold_name
                                    .as_deref()
                                    .unwrap_or("норма");
                                ui.label(format!(
                                    "{}: {} [{}..{}] ({})",
                                    g.name_ru,
                                    format_fixed(g.value_raw),
                                    format_fixed(g.min_raw),
                                    format_fixed(g.max_raw),
                                    thresh
                                ));
                            }

                            if !sel.actions.is_empty() {
                                ui.separator();
                                ui.label("Действия:");
                                for act in &sel.actions {
                                    let cd_suffix = if act.cooldown_days > 0 {
                                        format!(" [кулдаун {} дн.]", act.cooldown_days)
                                    } else {
                                        String::new()
                                    };
                                    let text = format!(
                                        "{} ({}){}",
                                        act.label_ru, act.cost_summary, cd_suffix
                                    );
                                    if ui
                                        .add_enabled(act.can_trigger, egui::Button::new(text))
                                        .clicked()
                                    {
                                        actions.trigger_action =
                                            Some((sel.owner, act.mechanic_id, act.action_idx));
                                    }
                                }
                            }

                            if let Some(status) = &snapshot.last_action_status {
                                ui.separator();
                                ui.label(status);
                            }
                        });
                }
            } else {
                ui.label("Кликните ЛКМ по карте для выбора");
            }

            ui.separator();
            egui::CollapsingHeader::new("Визуал и свет")
                .default_open(false)
                .show(ui, |ui| {
                let mut ld = snapshot.look_dev;
                let mut changed = false;

                ui.horizontal(|ui| {
                    changed |= ui
                        .checkbox(&mut ld.day_night_enabled, "Цикл дня и ночи")
                        .changed();
                });
                let hrs = ld.time_of_day_hours.rem_euclid(24.0);
                let hh = hrs.floor() as u32;
                let mm = ((hrs - hh as f32) * 60.0).floor() as u32;
                changed |= ui
                    .add(
                        egui::Slider::new(&mut ld.time_of_day_hours, 0.0..=23.99)
                            .text(format!("Время ({:02}:{:02})", hh, mm))
                            .fixed_decimals(1),
                    )
                    .changed();

                ui.horizontal(|ui| {
                    ui.label("Пресет:");
                    if ui.button("Утро").clicked() {
                        ld.time_of_day_hours = 7.0;
                        ld.day_night_enabled = false;
                        changed = true;
                    }
                    if ui.button("День").clicked() {
                        ld.time_of_day_hours = 11.5;
                        ld.day_night_enabled = false;
                        changed = true;
                    }
                    if ui.button("Закат").clicked() {
                        ld.time_of_day_hours = 19.0;
                        ld.day_night_enabled = false;
                        changed = true;
                    }
                    if ui.button("Ночь").clicked() {
                        ld.time_of_day_hours = 0.5;
                        ld.day_night_enabled = false;
                        changed = true;
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("Режим карты:");
                    for (mode, label) in [(0u8, "Ландшафт"), (1u8, "Смешанный"), (2u8, "Политика")]
                    {
                        if ui.selectable_label(ld.map_mode == mode, label).clicked() {
                            ld.map_mode = mode;
                            changed = true;
                        }
                    }
                });

                ui.horizontal(|ui| {
                    changed |= ui.checkbox(&mut ld.show_forests, "Леса").changed();
                    changed |= ui.checkbox(&mut ld.show_rocks, "Камни").changed();
                    changed |= ui.checkbox(&mut ld.show_markers, "Маркеры").changed();
                });

                changed |= ui
                    .add(
                        egui::Slider::new(&mut ld.sun_azimuth_deg, 0.0..=360.0)
                            .text("Азимут солнца")
                            .suffix("°"),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut ld.sun_elevation_deg, 8.0..=78.0)
                            .text("Высота солнца")
                            .suffix("°"),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut ld.sun_intensity, 0.4..=3.2)
                            .text("Интенсивность света"),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut ld.political_opacity, 0.0..=1.0)
                            .text("Заливка политики"),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut ld.relief_contrast, 0.2..=2.8)
                            .text("Контраст рельефа"),
                    )
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut ld.ao_strength, 0.0..=1.2).text("Сила AO"))
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut ld.fog_strength, 0.0..=1.0)
                            .max_decimals(2)
                            .text("Дымка"),
                    )
                    .changed();

                ui.horizontal(|ui| {
                    ui.label("Стиль:");
                    if ui
                        .selectable_label(ld.paper_mode_override < 0.0, "Авто")
                        .clicked()
                    {
                        ld.paper_mode_override = -1.0;
                        changed = true;
                    }
                    if ui
                        .selectable_label(
                            ld.paper_mode_override >= 0.0 && ld.paper_mode_override < 0.5,
                            "3D-рельеф",
                        )
                        .clicked()
                    {
                        ld.paper_mode_override = 0.0;
                        changed = true;
                    }
                    if ui
                        .selectable_label(ld.paper_mode_override >= 0.5, "Бумажная карта")
                        .clicked()
                    {
                        ld.paper_mode_override = 1.0;
                        changed = true;
                    }
                });

                if ui.button("Сбросить стиль").clicked() {
                    actions.reset_look_dev = true;
                } else if changed {
                    actions.update_look_dev = Some(ld);
                }
            });
        });

    actions
}

fn terrain_ru(t: &str) -> &str {
    match t {
        "sea" => "море",
        "plains" => "равнины",
        "hills" => "холмы",
        "mountains" => "горы",
        "swamp" => "болота",
        other => other,
    }
}
