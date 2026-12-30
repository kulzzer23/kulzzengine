//! Built-in editor UI (compiled only with the `editor` feature).

/// Снимок данных выбранной или наведённой провинции для инспектора.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvinceSnapshot {
    pub id: u32,
    pub owner: u16,
    pub tax_raw: i64,
    pub country_treasury_raw: i64,
}

/// Чистые данные состояния движка для отрисовки в `editor_ui` без зависимостей от `wgpu`/`winit`.
#[derive(Clone, Debug)]
pub struct InspectorSnapshot {
    pub project_name: String,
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

/// Отрисовывает компактную боковую панель инспектора проекта и провинций.
pub fn draw_inspector(ctx: &egui::Context, snapshot: &InspectorSnapshot) -> InspectorActions {
    let mut actions = InspectorActions::default();

    egui::Window::new("Железные руины — Инспектор")
        .default_width(300.0)
        .resizable(true)
        .show(ctx, |ui| {
            ui.heading("Железные руины — Инспектор");
            ui.label(format!("Проект: {}", snapshot.project_name));
            ui.separator();

            ui.horizontal(|ui| {
                ui.label(format!("День: {}", snapshot.day));
                let pause_label = if snapshot.paused { "Продолжить" } else { "Пауза" };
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
            ui.label(format!("Провинций: {}", snapshot.province_count));
            ui.monospace(format!("SimHash: {:#018x}", snapshot.simulation_checksum));
            ui.monospace(format!("ArtHash: {:#018x}", snapshot.client_assets_checksum));

            ui.separator();
            ui.heading("Под курсором");
            if let Some(h) = &snapshot.hovered {
                ui.label(format!("Провинция #{} (владелец: {})", h.id, h.owner));
            } else {
                ui.label("—");
            }

            ui.separator();
            ui.heading("Выбранная провинция");
            if let Some(sel) = &snapshot.selected {
                ui.label(format!("ID: {}", sel.id));
                ui.label(format!("Владелец: Страна #{}", sel.owner));
                ui.label(format!("Налог: {}.{:04}", sel.tax_raw / 10_000, (sel.tax_raw % 10_000).abs()));
                ui.label(format!(
                    "Казна страны: {}.{:04}",
                    sel.country_treasury_raw / 10_000,
                    (sel.country_treasury_raw % 10_000).abs()
                ));
                if ui.button("Сменить владельца (тест перекраски)").clicked() {
                    actions.cycle_selected_owner = true;
                }
            } else {
                ui.label("Кликните ЛКМ по карте для выбора");
            }
        });

    actions
}