//! Компактная секция **Кисть карты (Map Painter)** внутри правой панели инспектора.

use crate::types::{
    CountryChoice, EditorActions, MapBrushShapeKind, MapHeightModeKind, MapPaintToolKind,
    MapPainterSnapshot, terrain_ru,
};

const BIOMES: [&str; 5] = ["plains", "hills", "mountains", "swamp", "sea"];

/// Отрисовывает сворачиваемую панель инструментов кисти карты.
pub fn draw_map_painter_section(
    ui: &mut egui::Ui,
    snap: &MapPainterSnapshot,
    countries: &[CountryChoice],
    actions: &mut EditorActions,
) {
    let mut params = snap.params.clone();
    let mut changed = false;

    egui::CollapsingHeader::new("Кисть карты")
        .default_open(true)
        .show(ui, |ui| {
            // Переключатель инструмента.
            ui.horizontal_wrapped(|ui| {
                for tool in MapPaintToolKind::ALL {
                    if ui
                        .selectable_label(params.tool == tool, tool.label_ru())
                        .clicked()
                    {
                        params.tool = tool;
                        changed = true;
                    }
                }
            });

            ui.label(
                egui::RichText::new("Alt+ЛКМ — пипетка • СКМ/ПКМ/WASD — камера")
                    .small()
                    .color(egui::Color32::from_gray(155)),
            );

            // Undo / Redo.
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        snap.undo_len > 0,
                        egui::Button::new(format!("↩ Отменить ({})", snap.undo_len)),
                    )
                    .on_hover_text("Отменить последний мазок (Ctrl+Z)")
                    .clicked()
                {
                    actions.undo_map_stroke = true;
                }
                if ui
                    .add_enabled(
                        snap.redo_len > 0,
                        egui::Button::new(format!("↪ Повторить ({})", snap.redo_len)),
                    )
                    .on_hover_text("Повторить мазок (Ctrl+Y)")
                    .clicked()
                {
                    actions.redo_map_stroke = true;
                }
            });

            if snap.map_dirty {
                ui.colored_label(
                    egui::Color32::from_rgb(240, 195, 85),
                    "● Есть несохранённые мазки карты (Ctrl+S)",
                );
            }

            // Контекстные параметры под выбранный инструмент.
            match params.tool {
                MapPaintToolKind::Select => {
                    ui.label(
                        egui::RichText::new("Режим выбора: ЛКМ выбирает провинцию.")
                            .small()
                            .color(egui::Color32::from_gray(170)),
                    );
                }
                MapPaintToolKind::Owner => {
                    ui.separator();
                    let cur_label = if params.active_owner_id == 0 {
                        "Нейтрально (0)".to_string()
                    } else {
                        countries
                            .iter()
                            .find(|c| c.owner_id == params.active_owner_id)
                            .map(|c| format!("{} (#{})", c.name_ru, c.owner_id))
                            .unwrap_or_else(|| format!("Держава #{}", params.active_owner_id))
                    };
                    let cur_color = countries
                        .iter()
                        .find(|c| c.owner_id == params.active_owner_id)
                        .map(|c| egui::Color32::from_rgb(c.color[0], c.color[1], c.color[2]))
                        .unwrap_or(egui::Color32::from_gray(115));

                    ui.horizontal(|ui| {
                        ui.label("Держава:");
                        draw_color_swatch(ui, cur_color);
                        egui::ComboBox::from_id_salt("map_painter_owner")
                            .selected_text(cur_label)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        params.active_owner_id == 0,
                                        "Нейтрально (0)",
                                    )
                                    .clicked()
                                {
                                    params.active_owner_id = 0;
                                    changed = true;
                                }
                                for c in countries {
                                    ui.horizontal(|ui| {
                                        draw_color_swatch(
                                            ui,
                                            egui::Color32::from_rgb(
                                                c.color[0], c.color[1], c.color[2],
                                            ),
                                        );
                                        if ui
                                            .selectable_label(
                                                params.active_owner_id == c.owner_id,
                                                format!("{} (#{})", c.name_ru, c.owner_id),
                                            )
                                            .clicked()
                                        {
                                            params.active_owner_id = c.owner_id;
                                            changed = true;
                                        }
                                    });
                                }
                            });
                    });
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut params.radius_px, 1.0..=64.0)
                                .text("Радиус (px)"),
                        )
                        .changed();
                    changed |= ui
                        .checkbox(&mut params.lock_sea_land, "Не красить море")
                        .changed();
                    ui.label(
                        egui::RichText::new(
                            "Морские провинции не имеют владельца. Чтобы создать остров или пролив, используйте «Биом» (сняв защиту суша↔море) или «Рельеф».",
                        )
                        .small()
                        .color(egui::Color32::from_gray(155)),
                    );
                }
                MapPaintToolKind::Terrain => {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Форма:");
                        for shape in MapBrushShapeKind::ALL {
                            if ui
                                .selectable_label(params.shape == shape, shape.label_ru())
                                .clicked()
                            {
                                params.shape = shape;
                                changed = true;
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Биом:");
                        for biome in BIOMES {
                            if ui
                                .selectable_label(
                                    params.active_terrain == biome,
                                    terrain_ru(biome),
                                )
                                .clicked()
                            {
                                params.active_terrain = biome.to_string();
                                changed = true;
                            }
                        }
                    });
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut params.radius_px, 1.0..=64.0)
                                .text("Радиус (px)"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut params.hardness, 0.05..=1.0)
                                .max_decimals(2)
                                .text("Жёсткость края"),
                        )
                        .changed();
                    if params.shape == MapBrushShapeKind::Scatter {
                        changed |= ui
                            .add(
                                egui::Slider::new(&mut params.strength, 0.05..=1.0)
                                    .max_decimals(2)
                                    .text("Плотность брызг"),
                            )
                            .changed();
                    }
                    changed |= ui
                        .checkbox(&mut params.lock_sea_land, "Защита суша↔море")
                        .changed();
                    if params.lock_sea_land {
                        ui.label(
                            egui::RichText::new(
                                "Снимите «Защита суша↔море», чтобы рисовать острова на воде и проливы на суше.",
                            )
                            .small()
                            .color(egui::Color32::from_gray(155)),
                        );
                    }
                    changed |= ui
                        .checkbox(
                            &mut params.auto_update_province_terrain,
                            "Авто-обновлять игровой биом провинции",
                        )
                        .changed();
                }
                MapPaintToolKind::Height => {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Форма:");
                        for shape in MapBrushShapeKind::ALL {
                            if ui
                                .selectable_label(params.shape == shape, shape.label_ru())
                                .clicked()
                            {
                                params.shape = shape;
                                changed = true;
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        for mode in MapHeightModeKind::ALL {
                            if ui
                                .selectable_label(params.height_mode == mode, mode.label_ru())
                                .clicked()
                            {
                                params.height_mode = mode;
                                changed = true;
                            }
                        }
                    });
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut params.radius_px, 1.0..=64.0)
                                .text("Радиус (px)"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut params.hardness, 0.05..=1.0)
                                .max_decimals(2)
                                .text("Жёсткость края"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut params.strength, 0.01..=1.0)
                                .max_decimals(2)
                                .text("Сила"),
                        )
                        .changed();
                }
                MapPaintToolKind::ProvincePixels => {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Форма:");
                        for shape in MapBrushShapeKind::ALL {
                            if ui
                                .selectable_label(params.shape == shape, shape.label_ru())
                                .clicked()
                            {
                                params.shape = shape;
                                changed = true;
                            }
                        }
                    });
                    let cur_prov = snap
                        .province_choices
                        .iter()
                        .find(|(id, _, _)| *id == params.active_province_id)
                        .map(|(id, name, is_sea)| {
                            let tag = if *is_sea { "море" } else { "суша" };
                            format!("#{id} {name} ({tag})")
                        })
                        .unwrap_or_else(|| format!("#{}", params.active_province_id));

                    ui.horizontal(|ui| {
                        ui.label("Пров.:");
                        egui::ComboBox::from_id_salt("map_painter_province")
                            .selected_text(cur_prov)
                            .show_ui(ui, |ui| {
                                for (id, name, is_sea) in &snap.province_choices {
                                    let tag = if *is_sea { "море" } else { "суша" };
                                    if ui
                                        .selectable_label(
                                            params.active_province_id == *id,
                                            format!("#{id} {name} ({tag})"),
                                        )
                                        .clicked()
                                    {
                                        params.active_province_id = *id;
                                        changed = true;
                                    }
                                }
                            });
                    });

                    if snap.active_province_pixels == 0 {
                        ui.colored_label(
                            egui::Color32::from_rgb(245, 165, 85),
                            "⚠ У выбранной провинции 0 пикселей — закрасьте область на карте!",
                        );
                    }

                    changed |= ui
                        .add(
                            egui::Slider::new(&mut params.radius_px, 1.0..=64.0)
                                .text("Радиус (px)"),
                        )
                        .changed();
                    changed |= ui
                        .checkbox(&mut params.lock_sea_land, "Защита суша↔море")
                        .changed();

                    ui.horizontal(|ui| {
                        if ui.button("+ Новая суша").clicked() {
                            actions.create_province = Some(false);
                        }
                        if ui.button("+ Новое море").clicked() {
                            actions.create_province = Some(true);
                        }
                    });
                    if let Some((_, _, is_sea)) = snap
                        .province_choices
                        .iter()
                        .find(|(id, _, _)| *id == params.active_province_id)
                    {
                        let toggle_label = if *is_sea {
                            "Перевести в сушу"
                        } else {
                            "Перевести в море"
                        };
                        if ui
                            .button(toggle_label)
                            .on_hover_text("Меняет статус выбранной провинции и плавно опускает/поднимает рельеф (Ctrl+Z — отменить)")
                            .clicked()
                        {
                            actions.set_province_is_sea =
                                Some((params.active_province_id, !*is_sea));
                        }
                    }
                }
            }
        });

    if changed {
        actions.update_map_painter = Some(params);
    }
}

fn draw_color_swatch(ui: &mut egui::Ui, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 2.0, color);
    ui.painter().rect_stroke(
        rect,
        2.0,
        egui::Stroke::new(1.0, egui::Color32::from_gray(45)),
        egui::StrokeKind::Inside,
    );
}
