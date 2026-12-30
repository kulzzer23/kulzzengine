//! Built-in editor UI (compiled only with the `editor` feature).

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
}

/// Команды пользователя из интерфейса инспектора.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InspectorActions {
    pub toggle_pause: bool,
    pub set_speed: Option<u8>,
    pub step_one_day: bool,
    pub cycle_selected_owner: bool,
}

/// Отрисовывает компактное окно инспектора проекта и провинций.
pub fn draw_inspector(ctx: &egui::Context, snapshot: &InspectorSnapshot) -> InspectorActions {
    let mut actions = InspectorActions::default();

    egui::Window::new("Железные руины — Инспектор")
        .default_width(320.0)
        .resizable(true)
        .show(ctx, |ui| {
            ui.label(format!("Проект: {}", snapshot.project_name));
            ui.label(format!(
                "Карта: {}×{} ({} пров.)",
                snapshot.map_size.0, snapshot.map_size.1, snapshot.province_count
            ));
            ui.separator();

            ui.horizontal(|ui| {
                ui.label(format!("День: {}", snapshot.day));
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
                    ui.label(format!(
                        "Налог: {}.{:04}",
                        sel.tax_raw / 10_000,
                        (sel.tax_raw % 10_000).abs()
                    ));
                    ui.label(format!(
                        "Казна страны: {}.{:04}",
                        sel.country_treasury_raw / 10_000,
                        (sel.country_treasury_raw % 10_000).abs()
                    ));
                    if ui.button("Сменить владельца (тест перекраски)").clicked() {
                        actions.cycle_selected_owner = true;
                    }
                }
            } else {
                ui.label("Кликните ЛКМ по карте для выбора");
            }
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
