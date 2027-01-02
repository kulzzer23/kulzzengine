//! Нижняя сворачиваемая консоль диагностики `DiagnosticReport`.

use vfs_parser::{CompiledCatalog, Diagnostic, DiagnosticReport, EntityKind, Severity};

/// Состояние фильтров консоли диагностики.
#[derive(Clone, Debug)]
pub struct DiagnosticsPanelState {
    pub open: bool,
    pub show_errors: bool,
    pub show_warnings: bool,
    pub show_info: bool,
}

impl Default for DiagnosticsPanelState {
    fn default() -> Self {
        Self {
            open: false,
            show_errors: true,
            show_warnings: true,
            show_info: false,
        }
    }
}

/// Отрисовывает панель диагностики и возвращает `(EntityKind, entity_id)`, если пользователь
/// кликнул по строке диагностики, привязанной к сущности каталога.
pub fn draw_diagnostics_panel(
    ui: &mut egui::Ui,
    state: &mut DiagnosticsPanelState,
    report: &DiagnosticReport,
    catalog: &CompiledCatalog,
) -> Option<(EntityKind, String)> {
    let mut jump_to = None;

    let mut err_count = 0usize;
    let mut warn_count = 0usize;
    let mut info_count = 0usize;
    for d in &report.items {
        match d.severity {
            Severity::Error => err_count += 1,
            Severity::Warning => warn_count += 1,
            Severity::Info => info_count += 1,
        }
    }

    ui.horizontal(|ui| {
        let arrow = if state.open { "▾" } else { "▸" };
        if ui
            .button(format!(
                "{arrow} Диагностика ({err_count} ош. / {warn_count} пред. / {info_count} инф.)"
            ))
            .clicked()
        {
            state.open = !state.open;
        }
        if state.open {
            ui.separator();
            ui.toggle_value(&mut state.show_errors, format!("Error ({err_count})"));
            ui.toggle_value(&mut state.show_warnings, format!("Warning ({warn_count})"));
            ui.toggle_value(&mut state.show_info, format!("Info ({info_count})"));
        }
    });

    if !state.open {
        return None;
    }

    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("diagnostics_console_scroll")
        .max_height(155.0)
        .show(ui, |ui| {
            let mut shown = 0usize;
            for item in &report.items {
                let visible = match item.severity {
                    Severity::Error => state.show_errors,
                    Severity::Warning => state.show_warnings,
                    Severity::Info => state.show_info,
                };
                if !visible {
                    continue;
                }
                shown += 1;
                let color = match item.severity {
                    Severity::Error => egui::Color32::from_rgb(240, 100, 100),
                    Severity::Warning => egui::Color32::from_rgb(235, 195, 90),
                    Severity::Info => egui::Color32::from_rgb(140, 185, 235),
                };
                let loc = format_location(item);
                let target = resolve_entity_for_diagnostic(item, catalog);

                ui.horizontal_wrapped(|ui| {
                    let badge = egui::RichText::new(format!("[{}][{}]", item.severity, item.code))
                        .color(color)
                        .monospace();
                    if target.is_some() {
                        if ui.link(badge).clicked() {
                            jump_to = target.clone();
                        }
                    } else {
                        ui.label(badge);
                    }
                    ui.label(&item.message);
                    if !loc.is_empty() {
                        ui.label(
                            egui::RichText::new(loc)
                                .color(egui::Color32::from_gray(165))
                                .monospace(),
                        );
                    }
                    if let Some(hint) = &item.user_hint {
                        ui.label(
                            egui::RichText::new(format!("— {hint}"))
                                .italics()
                                .color(egui::Color32::from_gray(180)),
                        );
                    }
                });
            }
            if shown == 0 {
                ui.label("Нет сообщений для выбранных фильтров.");
            }
        });

    jump_to
}

fn format_location(item: &Diagnostic) -> String {
    let Some(path) = &item.path else {
        return String::new();
    };
    let mut s = path.display().to_string();
    if let Some(line) = item.line {
        s.push_str(&format!(":{line}"));
        if let Some(col) = item.column {
            s.push_str(&format!(":{col}"));
        }
    }
    s
}

fn resolve_entity_for_diagnostic(
    item: &Diagnostic,
    catalog: &CompiledCatalog,
) -> Option<(EntityKind, String)> {
    let path_str = item.path.as_ref()?.to_string_lossy().replace('\\', "/");
    if path_str.ends_with(&catalog.defines.source_path) && !catalog.defines.source_path.is_empty() {
        return Some((EntityKind::Defines, catalog.defines.id.clone()));
    }
    for c in &catalog.countries {
        if !c.source_path.is_empty() && path_str.ends_with(&c.source_path) {
            return Some((EntityKind::Country, c.id.clone()));
        }
    }
    for g in &catalog.goods {
        if !g.source_path.is_empty() && path_str.ends_with(&g.source_path) {
            return Some((EntityKind::Good, g.id.clone()));
        }
    }
    for p in &catalog.pop_types {
        if !p.source_path.is_empty() && path_str.ends_with(&p.source_path) {
            return Some((EntityKind::PopType, p.id.clone()));
        }
    }
    for m in &catalog.modifiers {
        if !m.source_path.is_empty() && path_str.ends_with(&m.source_path) {
            return Some((EntityKind::Modifier, m.id.clone()));
        }
    }
    for m in &catalog.mechanics {
        if !m.source_path.is_empty() && path_str.ends_with(&m.source_path) {
            return Some((EntityKind::Mechanic, m.id.clone()));
        }
    }
    None
}
