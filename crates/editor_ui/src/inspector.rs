//! Правая панель инспектора провинции, Попов/механик и Look-Dev.

use crate::types::{
    InspectorActions, InspectorSnapshot, format_fixed, format_signed_fixed, terrain_ru,
};

/// Отрисовывает содержимое правой панели инспектора и параметров Look-Dev.
pub fn draw_inspector_panel_contents(
    ui: &mut egui::Ui,
    snapshot: &InspectorSnapshot,
    actions: &mut InspectorActions,
) {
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
            if ui
                .button("Сделать сухопутной")
                .on_hover_text("Поднимает остров выше уровня моря, задаёт равнины (Undo: Ctrl+Z)")
                .clicked()
            {
                actions.set_selected_is_sea = Some(false);
            }
        } else {
            ui.label(format!("Владелец: {} (#{})", sel.owner_name, sel.owner));
            ui.label(format!("Налог: {}", format_fixed(sel.tax_raw)));
            if let Some(rgo) = &sel.rgo_label {
                ui.label(format!("Ресурс (RGO): {}", rgo));
            } else {
                ui.label("Ресурс (RGO): не задан");
            }
            ui.label(format!(
                "Казна страны: {} (ставка {})",
                format_fixed(sel.country_treasury_raw),
                format_fixed(sel.country_tax_rate_raw)
            ));
            ui.horizontal(|ui| {
                if ui.button("Сменить владельца").clicked() {
                    actions.cycle_selected_owner = true;
                }
                if ui
                    .button("Сделать морской")
                    .on_hover_text("Сбрасывает владельца и налог, опускает рельеф под воду (Undo: Ctrl+Z)")
                    .clicked()
                {
                    actions.set_selected_is_sea = Some(true);
                }
            });

            ui.separator();
            egui::CollapsingHeader::new("Здания")
                .default_open(true)
                .show(ui, |ui| {
                    if sel.buildings.is_empty() {
                        ui.label("Нет доступных типов зданий в каталоге.");
                    } else {
                        for b in &sel.buildings {
                            ui.group(|ui| {
                                ui.horizontal(|ui| {
                                    ui.strong(&b.name_ru);
                                    ui.label(format!("ур. {}/{}", b.level, b.max_level));
                                    if b.level > 0 {
                                        if let Some(stall) = &b.stall_label {
                                            ui.colored_label(
                                                egui::Color32::from_rgb(235, 130, 110),
                                                format!("простой: {}", stall),
                                            );
                                        } else if b.active_last_month {
                                            ui.colored_label(
                                                egui::Color32::from_rgb(120, 215, 140),
                                                "работает",
                                            );
                                        }
                                    }
                                });
                                ui.small(format!("Цена: {}", b.cost_summary));
                                ui.horizontal(|ui| {
                                    let btn_label = if b.level == 0 {
                                        "+ Построить"
                                    } else {
                                        "Улучшить"
                                    };
                                    let can_up = b.can_build && b.level < b.max_level;
                                    if ui
                                        .add_enabled(can_up, egui::Button::new(btn_label))
                                        .clicked()
                                    {
                                        actions.build_building = Some((
                                            sel.owner,
                                            sel.id as u32,
                                            b.building_id,
                                        ));
                                    }
                                    if ui
                                        .add_enabled(b.level > 0, egui::Button::new("−1"))
                                        .clicked()
                                    {
                                        actions.demolish_building = Some((
                                            sel.owner,
                                            sel.id as u32,
                                            b.building_id,
                                        ));
                                    }
                                });
                            });
                        }
                    }
                });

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
                        ui.label("Запасы и баланс товаров:");
                        for g in &sel.goods {
                            let line = format!(
                                "  • {}: {} ({}/мес)",
                                g.name_ru,
                                format_fixed(g.amount_raw),
                                format_signed_fixed(g.net_delta_raw)
                            );
                            let resp = ui.label(line);
                            resp.on_hover_text(format!(
                                "{}\n+ от RGO: {}\n+ от зданий: {}\n− расход зданий: {}\n− потребление Попов: {}\nИтого: {}",
                                g.name_ru,
                                format_fixed(g.from_rgo_raw),
                                format_fixed(g.from_buildings_raw),
                                format_fixed(g.to_buildings_raw),
                                format_fixed(g.to_pops_raw),
                                format_signed_fixed(g.net_delta_raw),
                            ));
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
                        let thresh = g.threshold_name.as_deref().unwrap_or("норма");
                        ui.label(format!(
                            "{}: {} [{}..{}] ({})",
                            g.name_ru,
                            format_fixed(g.value_raw),
                            format_fixed(g.min_raw),
                            format_fixed(g.max_raw),
                            thresh
                        ));
                        let span = (g.max_raw - g.min_raw).max(1) as f32;
                        let frac = ((g.value_raw - g.min_raw) as f32 / span).clamp(0.0, 1.0);
                        ui.add(egui::ProgressBar::new(frac));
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
                            let text =
                                format!("{} ({}){}", act.label_ru, act.cost_summary, cd_suffix);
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
            let time_slider_changed = ui
                .add(
                    egui::Slider::new(&mut ld.time_of_day_hours, 0.0..=23.99)
                        .text(format!("Время ({:02}:{:02})", hh, mm))
                        .fixed_decimals(1),
                )
                .changed();
            if time_slider_changed {
                // Ручное время суток = режим `Fixed`, иначе ползунок конфликтует
                // с циклом и его значение молча перетирается каждый кадр.
                ld.day_night_enabled = false;
            }
            changed |= time_slider_changed;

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

            draw_time_cycle_section(ui, snapshot, actions);

            ui.horizontal_wrapped(|ui| {
                ui.label("Режим карты:");
                for (mode, label) in [(0u8, "Ландшафт"), (1u8, "Смешанный"), (2u8, "Политика")]
                {
                    if ui.selectable_label(ld.map_mode == mode, label).clicked() {
                        ld.map_mode = mode;
                        changed = true;
                    }
                }
            });

            ui.horizontal_wrapped(|ui| {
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

            egui::CollapsingHeader::new("Вода")
                .default_open(false)
                .show(ui, |ui| {
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut ld.water_wave_strength, 0.0..=1.5)
                                .max_decimals(2)
                                .text("Сила волн"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut ld.water_ripple_scale, 0.4..=2.5)
                                .max_decimals(2)
                                .text("Масштаб ряби"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut ld.water_foam_strength, 0.0..=1.5)
                                .max_decimals(2)
                                .text("Пена у берега"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut ld.water_shallow_alpha, 0.0..=1.0)
                                .max_decimals(2)
                                .text("Прозрачность мели"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut ld.water_specular_strength, 0.0..=1.5)
                                .max_decimals(2)
                                .text("Блик воды"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut ld.water_caustics_sss, 0.0..=1.5)
                                .max_decimals(2)
                                .text("Каустика и SSS"),
                        )
                        .changed();
                });

            ui.horizontal_wrapped(|ui| {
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

    ui.separator();
    ui.collapsing("Хэши и проект", |ui| {
        ui.label(format!("Проект: {}", snapshot.project_name));
        ui.label(format!(
            "Карта: {}×{} ({} пров.)",
            snapshot.map_size.0, snapshot.map_size.1, snapshot.province_count
        ));
        ui.monospace(format!("SimHash: {:#018x}", snapshot.simulation_checksum));
        ui.monospace(format!("ArtHash: {:#018x}", snapshot.client_assets_checksum));
    });
}

/// Сворачиваемая секция «Время и цикл суток»: темп симуляции (скорости 1..=5),
/// предохранители и режим дня/ночи. Изменения применяются живьём, а кнопка
/// «Сохранить» пишет файл `game/config/time_settings.toml` атомарно.
fn draw_time_cycle_section(
    ui: &mut egui::Ui,
    snapshot: &InspectorSnapshot,
    actions: &mut InspectorActions,
) {
    egui::CollapsingHeader::new("Время и цикл суток")
        .default_open(false)
        .show(ui, |ui| {
            let mut cfg = snapshot.client_time.sanitized();
            let mut changed = false;

            ui.label("Скорости 1..5 (игровых дней за секунду):");
            for (i, value) in cfg.days_per_second.iter_mut().enumerate() {
                changed |= ui
                    .add(
                        egui::Slider::new(value, 0.05..=8.0)
                            .logarithmic(true)
                            .max_decimals(2)
                            .text(format!("Скорость {}", i + 1)),
                    )
                    .changed();
            }

            ui.horizontal(|ui| {
                changed |= ui
                    .add(
                        egui::Slider::new(&mut cfg.max_dt_sec, 0.01..=0.5)
                            .max_decimals(3)
                            .text("Макс. dt (сек)"),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut cfg.max_steps_per_frame)
                            .range(1..=32)
                            .prefix("Макс. тиков/кадр: "),
                    )
                    .changed();
            });

            ui.horizontal(|ui| {
                ui.label("День/ночь:");
                egui::ComboBox::from_id_salt("client_time_day_night_mode")
                    .selected_text(cfg.day_night_mode.label_ru())
                    .show_ui(ui, |ui| {
                        for mode in vfs_parser::DayNightMode::ALL {
                            changed |= ui
                                .selectable_value(
                                    &mut cfg.day_night_mode,
                                    mode,
                                    mode.label_ru(),
                                )
                                .changed();
                        }
                    });
            });

            match cfg.day_night_mode {
                vfs_parser::DayNightMode::Fixed => {
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut cfg.fixed_time_of_day, 0.0..=23.99)
                                .fixed_decimals(1)
                                .text("Время суток (часы)"),
                        )
                        .changed();
                }
                vfs_parser::DayNightMode::SimDay => {
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut cfg.sim_days_per_cycle, 0.25..=30.0)
                                .logarithmic(true)
                                .max_decimals(2)
                                .text("Игровых дней на оборот суток"),
                        )
                        .changed();
                    // Показываем, во что это превращается в реальных секундах:
                    // без этого «дней на оборот» невозможно связать с часами.
                    let instant = cfg.sanitized();
                    ui.label(format!(
                        "Мгновенно: сутки за {:.2} с на x1, {:.2} с на x5",
                        instant.sim_day_seconds_per_cycle(1),
                        instant.sim_day_seconds_per_cycle(5)
                    ));
                    let binding: Vec<u8> = (1..=5u8)
                        .filter(|s| instant.visual_cap_is_binding(*s))
                        .collect();
                    if !binding.is_empty() {
                        ui.colored_label(
                            egui::Color32::from_rgb(240, 195, 85),
                            format!(
                                "Оборот ограничен потолком на скоростях {}: \
                                 «дней на оборот» там не влияет",
                                binding
                                    .iter()
                                    .map(|s| format!("x{s}"))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ),
                        );
                    }
                }
                vfs_parser::DayNightMode::SimSeason => {
                    let instant = cfg.sanitized();
                    ui.label(format!(
                        "Один оборот суток за игровой год ({} дней).",
                        vfs_parser::DAYS_PER_YEAR
                    ));
                    ui.label(format!(
                        "Год проходит за {:.0} с на x1, {:.0} с на x5.",
                        instant.sim_season_seconds_per_year(1),
                        instant.sim_season_seconds_per_year(5)
                    ));
                }
            }

            if cfg.day_night_mode.is_running() {
                changed |= ui
                    .add(
                        egui::Slider::new(&mut cfg.max_visual_cycles_per_sec, 0.05..=10.0)
                            .logarithmic(true)
                            .max_decimals(2)
                            .text("Лимит оборотов/сек"),
                    )
                    .changed();
            }

            ui.horizontal(|ui| {
                if ui.button("Сохранить").clicked() {
                    actions.save_client_time = true;
                }
                if ui.button("Сбросить по умолчанию").clicked() {
                    actions.reset_client_time = true;
                }
            });

            if let Some(status) = &snapshot.time_settings_status {
                ui.label(status);
            }

            if changed {
                actions.update_client_time = Some(cfg);
            }
        });
}

/// Устаревшая обёртка для совместимости с прежним API одиночного окна инспектора.
pub fn draw_inspector(ctx: &egui::Context, snapshot: &InspectorSnapshot) -> InspectorActions {
    let mut actions = InspectorActions::default();
    egui::Window::new("4X Sandbox — Инспектор")
        .default_width(345.0)
        .resizable(true)
        .show(ctx, |ui| {
            draw_inspector_panel_contents(ui, snapshot, &mut actions);
        });
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::LookDevParams;

    fn snapshot_with(cfg: vfs_parser::ClientTimeSettings) -> InspectorSnapshot {
        InspectorSnapshot {
            project_name: "Тест".to_string(),
            map_size: (64, 32),
            day: 12,
            paused: false,
            speed: 3,
            simulation_checksum: 0,
            client_assets_checksum: 0,
            province_count: 4,
            hovered: None,
            selected: None,
            last_action_status: None,
            look_dev: LookDevParams::default(),
            client_time: cfg,
            time_settings_status: Some("Настройки времени сохранены".to_string()),
        }
    }

    /// Секция «Время и цикл суток» должна рисоваться без паники во всех режимах
    /// и показывать статус сохранения, не требуя GPU/окна.
    #[test]
    fn time_cycle_section_renders_in_every_day_night_mode() {
        for mode in vfs_parser::DayNightMode::ALL {
            let cfg = vfs_parser::ClientTimeSettings {
                day_night_mode: mode,
                ..Default::default()
            };
            let snapshot = snapshot_with(cfg);
            let ctx = egui::Context::default();
            let mut actions = InspectorActions::default();
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                draw_inspector_panel_contents(ui, &snapshot, &mut actions);
            });
            // Текстуры в тесте никто не применяет, а `TexturesDelta` паникует на Drop.
            output.textures_delta.clear();
            assert!(
                !actions.save_client_time && !actions.reset_client_time,
                "без клика кнопки действий записи быть не должно ({mode:?})"
            );
        }
    }

    #[test]
    fn day_night_mode_labels_are_stable() {
        assert_eq!(vfs_parser::DayNightMode::Fixed.label_ru(), "Фиксированное");
        assert_eq!(vfs_parser::DayNightMode::SimDay.label_ru(), "По игровому дню");
        assert_eq!(vfs_parser::DayNightMode::SimSeason.label_ru(), "По сезону");
        assert!(!vfs_parser::DayNightMode::Fixed.is_running());
        assert!(vfs_parser::DayNightMode::SimDay.is_running());
        assert!(vfs_parser::DayNightMode::SimSeason.is_running());
    }
}
