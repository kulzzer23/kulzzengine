use super::{ArmyMenuTab, GameUiEngine, is_valid_rally};
use crate::draw_list::{UiDrawBatch, UiPrimitive, UiRect};
use crate::input::TooltipTarget;
use crate::snapshot::{UiAction, UiArmy, UiSnapshot, format_army_manpower, format_clean};
use crate::style::{ColorRgba, FontRole};

const ARMY_LIST_SCROLL: &str = "army_menu_armies";
const UNIT_LIST_SCROLL: &str = "army_menu_units";

impl GameUiEngine {
    pub(super) fn draw_army_menu(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        batches: &mut Vec<UiDrawBatch>,
        rect: UiRect,
        snap: &UiSnapshot,
    ) {
        let s = self.scale;
        self.emit_panel(out, rect, true);
        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let bronze = self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255));
        let sec = self.style_color("text_secondary", ColorRgba::from_rgba8(169, 164, 151, 255));

        let player_armies: Vec<_> = snap
            .all_armies
            .iter()
            .filter(|army| army.owner == snap.country_id)
            .collect();
        let total_soldiers: i64 = player_armies
            .iter()
            .map(|army| army.total_manpower_raw.max(0))
            .fold(0i64, i64::saturating_add);
        let total_upkeep: i64 = player_armies
            .iter()
            .map(|army| army.monthly_upkeep_raw.max(0))
            .fold(0i64, i64::saturating_add);

        let header_x = rect.x + s.px(18.0);
        let header_y = rect.y + s.px(8.0);
        let close = UiRect::new(
            rect.x + rect.w - s.px(38.0),
            rect.y + s.px(9.0),
            s.px(26.0),
            s.px(26.0),
        );
        self.emit_header(
            out,
            UiRect::new(header_x, header_y, rect.w - s.px(70.0), s.px(26.0)),
            "Армия",
            18.0,
        );
        self.emit_button(
            out,
            "cmd:close_army_menu",
            close,
            ("", 11.0),
            (true, false),
            (None, None),
        );
        self.emit_close_x(out, close, ivory);
        self.text.emit_text(
            out,
            &format!(
                "{} стеков • {} солдат • {} /м • {}",
                player_armies.len(),
                format_army_manpower(total_soldiers),
                format_clean(total_upkeep),
                if snap.active_wars.is_empty() {
                    "Мир"
                } else {
                    "Война"
                }
            ),
            UiRect::new(header_x, rect.y + s.px(34.0), rect.w - s.px(38.0), 0.0),
            (FontRole::Ui, s.text_px(11.5)),
            sec,
            false,
        );

        let valid_provinces: Vec<_> = snap
            .provinces
            .iter()
            .filter(|province| is_valid_rally(province, snap.country_id))
            .collect();
        let active_rally = self
            .rally_province_id
            .and_then(|id| {
                valid_provinces
                    .iter()
                    .find(|province| u32::from(province.id) == id)
                    .copied()
            })
            .or_else(|| valid_provinces.first().copied());
        self.rally_province_id = active_rally.map(|province| u32::from(province.id));

        let inner_x = rect.x + s.px(16.0);
        let inner_w = (rect.w - s.px(32.0)).max(s.px(140.0));
        let rally_y = rect.y + s.px(58.0);
        let rally_h = s.px(54.0);
        out.push(
            UiPrimitive::sdf_panel(
                UiRect::new(inner_x, rally_y, inner_w, rally_h),
                ColorRgba::from_rgba8(25, 35, 39, 255),
                ColorRgba::from_rgba8(18, 26, 30, 255),
                bronze,
                s.stroke_px(1.0),
            )
            .with_style(s.px(2.0), false, 0.0),
        );
        self.text.emit_text(
            out,
            "Точка сбора",
            UiRect::new(inner_x + s.px(9.0), rally_y + s.px(7.0), s.px(115.0), 0.0),
            (FontRole::Ui, s.text_px(10.5)),
            sec,
            false,
        );
        let rally_name = active_rally
            .map(|province| province.name.as_str())
            .unwrap_or("Нет доступных провинций");
        self.text.emit_text(
            out,
            rally_name,
            UiRect::new(inner_x + s.px(9.0), rally_y + s.px(25.0), s.px(230.0), 0.0),
            (FontRole::Display, s.text_px(13.0)),
            ivory,
            true,
        );

        let cycle_enabled = valid_provinces.len() > 1;
        let prev = UiRect::new(
            inner_x + s.px(252.0),
            rally_y + s.px(13.0),
            s.px(32.0),
            s.px(28.0),
        );
        let next = UiRect::new(prev.x + s.px(36.0), prev.y, prev.w, prev.h);
        self.emit_button(
            out,
            "cmd:army_rally_previous",
            prev,
            ("‹", 13.0),
            (cycle_enabled, false),
            (
                None,
                Some(TooltipTarget::Simple(
                    "Точка сбора".to_string(),
                    "Предыдущая собственная провинция".to_string(),
                )),
            ),
        );
        self.emit_button(
            out,
            "cmd:army_rally_next",
            next,
            ("›", 13.0),
            (cycle_enabled, false),
            (
                None,
                Some(TooltipTarget::Simple(
                    "Точка сбора".to_string(),
                    "Следующая собственная провинция".to_string(),
                )),
            ),
        );
        let map_button = UiRect::new(
            next.x + s.px(44.0),
            prev.y,
            s.px(182.0).min((inner_w - s.px(342.0)).max(s.px(100.0))),
            prev.h,
        );
        let selected_is_valid = snap
            .selected_province
            .as_ref()
            .is_some_and(|province| is_valid_rally(province, snap.country_id));
        self.emit_button(
            out,
            "cmd:army_rally_map",
            map_button,
            ("Взять выбранную на карте", 9.5),
            (selected_is_valid, false),
            (
                None,
                Some(TooltipTarget::Simple(
                    "Точка сбора".to_string(),
                    if selected_is_valid {
                        "Использовать выбранную собственную провинцию".to_string()
                    } else {
                        "Выберите собственную неоккупированную провинцию".to_string()
                    },
                )),
            ),
        );

        let tabs_y = rally_y + rally_h + s.px(8.0);
        let tab_h = s.px(34.0);
        let tab_gap = s.px(5.0);
        let tab_w = (inner_w - tab_gap * 2.0) / 3.0;
        for (index, (tab, id, label)) in [
            (ArmyMenuTab::Levies, "levies", "Ополчение"),
            (ArmyMenuTab::Regular, "regular", "Регулярные полки"),
            (ArmyMenuTab::Armies, "armies", "Армии державы"),
        ]
        .into_iter()
        .enumerate()
        {
            let tab_rect = UiRect::new(
                inner_x + index as f32 * (tab_w + tab_gap),
                tabs_y,
                tab_w,
                tab_h,
            );
            self.emit_button(
                out,
                &format!("cmd:army_tab:{id}"),
                tab_rect,
                (label, 10.5),
                (true, self.army_menu_tab == tab),
                (None, None),
            );
        }

        let list_rect = UiRect::new(
            inner_x,
            tabs_y + tab_h + s.px(7.0),
            inner_w,
            (rect.y + rect.h - s.px(12.0) - (tabs_y + tab_h + s.px(7.0))).max(s.px(60.0)),
        );
        match self.army_menu_tab {
            ArmyMenuTab::Levies => {
                self.draw_levies_tab(out, list_rect);
            }
            ArmyMenuTab::Regular => {
                self.draw_regular_tab(batches, list_rect, snap, active_rally);
            }
            ArmyMenuTab::Armies => {
                self.draw_armies_tab(batches, list_rect, &player_armies);
            }
        }
    }

    fn draw_levies_tab(&mut self, out: &mut Vec<UiPrimitive>, rect: UiRect) {
        let s = self.scale;
        let sec = self.style_color("text_secondary", ColorRgba::from_rgba8(169, 164, 151, 255));
        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        self.text.emit_text(
            out,
            "Ополчение появится вместе с модулем, который резервирует людей из провинций.",
            UiRect::new(
                rect.x + s.px(10.0),
                rect.y + s.px(12.0),
                rect.w - s.px(20.0),
                0.0,
            ),
            (FontRole::Ui, s.text_px(12.0)),
            sec,
            false,
        );
        let button_y = rect.y + s.px(64.0);
        let button_w = ((rect.w - s.px(30.0)) / 2.0).max(s.px(110.0));
        for (index, label) in ["Созвать ополчение", "Распустить всё ополчение"]
            .into_iter()
            .enumerate()
        {
            let button = UiRect::new(
                rect.x + s.px(10.0) + index as f32 * (button_w + s.px(10.0)),
                button_y,
                button_w,
                s.px(30.0),
            );
            self.emit_button(
                out,
                &format!("army_levies_{index}"),
                button,
                (label, 10.0),
                (false, false),
                (
                    None,
                    Some(TooltipTarget::Simple(
                        "Ополчение недоступно".to_string(),
                        "Подключается модулем ополчения с резервированием людей из провинций"
                            .to_string(),
                    )),
                ),
            );
        }
        self.text.emit_text(
            out,
            "Люди и резерв не отображаются до подключения симуляционного модуля.",
            UiRect::new(
                rect.x + s.px(10.0),
                button_y + s.px(42.0),
                rect.w - s.px(20.0),
                0.0,
            ),
            (FontRole::Ui, s.text_px(10.5)),
            ivory,
            false,
        );
    }

    fn draw_regular_tab(
        &mut self,
        batches: &mut Vec<UiDrawBatch>,
        rect: UiRect,
        snap: &UiSnapshot,
        rally: Option<&crate::snapshot::UiProvince>,
    ) {
        let s = self.scale;
        let scroll_id = UNIT_LIST_SCROLL;
        let content_h = s.px(82.0) * snap.unit_types.len() as f32;
        let max_scroll = (content_h - rect.h).max(0.0);
        let scroll_y = self.input.scroll_of(scroll_id);
        self.input
            .scroll_regions
            .push((scroll_id.to_string(), rect, max_scroll));
        let mut content = Vec::new();
        for (index, unit) in snap.unit_types.iter().enumerate() {
            let row = UiRect::new(
                rect.x,
                rect.y + index as f32 * s.px(82.0) - scroll_y,
                rect.w,
                s.px(76.0),
            );
            if intersect(row, rect).is_none() {
                continue;
            }
            let rally_valid = rally.is_some();
            let affordable = snap.treasury_raw >= unit.cost_raw;
            let can_recruit = unit.valid && rally_valid && affordable;
            let button_w = s.px(132.0);
            let left_w = (row.w - button_w - s.px(26.0)).max(s.px(90.0));
            content.push(
                UiPrimitive::sdf_panel(
                    row,
                    ColorRgba::from_rgba8(25, 35, 39, 255),
                    ColorRgba::from_rgba8(18, 26, 30, 255),
                    self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255)),
                    s.stroke_px(1.0),
                )
                .with_style(s.px(2.0), false, 0.0),
            );
            let detail_w = left_w - s.px(12.0);
            self.text.emit_text(
                &mut content,
                &format!(
                    "{} • {} • {} казны",
                    unit.name_ru,
                    unit.category,
                    format_clean(unit.cost_raw)
                ),
                UiRect::new(row.x + s.px(8.0), row.y + s.px(6.0), detail_w, 0.0),
                (FontRole::Display, s.text_px(11.5)),
                self.style_color("ivory", ColorRgba::IVORY),
                true,
            );
            self.text.emit_text(
                &mut content,
                &format!(
                    "{} солдат • атака {} • защита {} • мораль {}",
                    format_army_manpower(unit.max_manpower),
                    format_clean(unit.attack_raw),
                    format_clean(unit.defense_raw),
                    format_clean(unit.max_morale_raw)
                ),
                UiRect::new(row.x + s.px(8.0), row.y + s.px(29.0), detail_w, 0.0),
                (FontRole::Ui, s.text_px(9.5)),
                self.style_color("text_secondary", ColorRgba::from_rgba8(169, 164, 151, 255)),
                false,
            );
            self.text.emit_text(
                &mut content,
                &format!(
                    "Скорость {} • Осадная сила {} • содержание {}/м",
                    format_clean(unit.speed_raw),
                    format_clean(unit.siege_power_raw),
                    format_clean(unit.monthly_upkeep_raw)
                ),
                UiRect::new(row.x + s.px(8.0), row.y + s.px(49.0), detail_w, 0.0),
                (FontRole::Ui, s.text_px(9.5)),
                self.style_color("text_secondary", ColorRgba::from_rgba8(169, 164, 151, 255)),
                false,
            );

            let reason = if !unit.valid {
                "Для этого типа нет допустимых правил найма"
            } else if !rally_valid {
                "Нет собственной неоккупированной провинции для точки сбора"
            } else if !affordable {
                "Недостаточно средств в казне"
            } else {
                ""
            };
            let tooltip = if can_recruit {
                TooltipTarget::Simple(
                    unit.name_ru.clone(),
                    format!(
                        "Сформировать армию из одного полка в провинции «{}»",
                        rally.map(|province| province.name.as_str()).unwrap_or("")
                    ),
                )
            } else {
                TooltipTarget::Simple("Найм недоступен".to_string(), reason.to_string())
            };
            let button = UiRect::new(
                row.x + row.w - button_w - s.px(8.0),
                row.y + (row.h - s.px(30.0)) * 0.5,
                button_w,
                s.px(30.0),
            );
            self.emit_button(
                &mut content,
                &format!("army_form_{}", unit.id),
                button,
                ("Сформировать", 9.5),
                (can_recruit, false),
                (
                    Some(UiAction::RecruitArmy {
                        province_id: rally.map(|province| u32::from(province.id)).unwrap_or(0),
                        unit_type_id: unit.id,
                        count: 1,
                    }),
                    Some(tooltip),
                ),
            );
            self.clip_last_hit(rect);
        }
        batches.push(UiDrawBatch {
            scissor: Some(scissor_rect(rect)),
            primitives: content,
        });
    }

    fn draw_armies_tab(
        &mut self,
        batches: &mut Vec<UiDrawBatch>,
        rect: UiRect,
        armies: &[&UiArmy],
    ) {
        let s = self.scale;
        let content_h = s.px(82.0) * armies.len() as f32;
        let max_scroll = (content_h - rect.h).max(0.0);
        let scroll_y = self.input.scroll_of(ARMY_LIST_SCROLL);
        self.input
            .scroll_regions
            .push((ARMY_LIST_SCROLL.to_string(), rect, max_scroll));
        let mut content = Vec::new();
        if armies.is_empty() {
            self.text.emit_text(
                &mut content,
                "Действующих армий пока нет.",
                UiRect::new(
                    rect.x + s.px(10.0),
                    rect.y + s.px(12.0),
                    rect.w - s.px(20.0),
                    0.0,
                ),
                (FontRole::Ui, s.text_px(12.0)),
                self.style_color("text_secondary", ColorRgba::from_rgba8(169, 164, 151, 255)),
                false,
            );
        }
        for (index, army) in armies.iter().enumerate() {
            let row = UiRect::new(
                rect.x,
                rect.y + index as f32 * s.px(82.0) - scroll_y,
                rect.w,
                s.px(76.0),
            );
            if intersect(row, rect).is_none() {
                continue;
            }
            content.push(
                UiPrimitive::sdf_panel(
                    row,
                    ColorRgba::from_rgba8(25, 35, 39, 255),
                    ColorRgba::from_rgba8(18, 26, 30, 255),
                    self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255)),
                    s.stroke_px(1.0),
                )
                .with_style(s.px(2.0), false, 0.0),
            );
            let action_w = s.px(222.0);
            let text_w = (row.w - action_w - s.px(24.0)).max(s.px(90.0));
            let status = army_status(army);
            self.text.emit_text(
                &mut content,
                &format!(
                    "Армия #{} • {} солдат • {} полков",
                    army.id,
                    format_army_manpower(army.total_manpower_raw),
                    army.regiment_count
                ),
                UiRect::new(row.x + s.px(8.0), row.y + s.px(6.0), text_w, 0.0),
                (FontRole::Display, s.text_px(11.0)),
                self.style_color("ivory", ColorRgba::IVORY),
                true,
            );
            self.text.emit_text(
                &mut content,
                &format!("{} • {}", army.province_name, status),
                UiRect::new(row.x + s.px(8.0), row.y + s.px(25.0), text_w, 0.0),
                (FontRole::Ui, s.text_px(9.5)),
                self.style_color("text_secondary", ColorRgba::from_rgba8(169, 164, 151, 255)),
                false,
            );

            let bar_y = row.y + s.px(51.0);
            for (bar_x, label, fraction, color) in [
                (
                    row.x + s.px(8.0),
                    format!("Мор. {}%", army.avg_morale_pct),
                    f32::from(army.avg_morale_pct) / 100.0,
                    ColorRgba::from_rgba8(92, 194, 138, 255),
                ),
                (
                    row.x + s.px(126.0),
                    format!("Прип. {}д", format_clean(army.supply_days_raw)),
                    (army.supply_days_raw as f32 / (5 * core_sim::Fixed64::SCALE) as f32)
                        .clamp(0.0, 1.0),
                    ColorRgba::from_rgba8(89, 154, 196, 255),
                ),
            ] {
                self.text.emit_text(
                    &mut content,
                    &label,
                    UiRect::new(bar_x, bar_y - s.px(13.0), s.px(108.0), 0.0),
                    (FontRole::Ui, s.text_px(8.5)),
                    self.style_color("text_secondary", ColorRgba::from_rgba8(169, 164, 151, 255)),
                    false,
                );
                let bar = UiRect::new(bar_x, bar_y, s.px(108.0), s.px(5.0));
                content.push(
                    UiPrimitive::sdf_panel(
                        bar,
                        ColorRgba::from_rgba8(10, 14, 17, 255),
                        ColorRgba::from_rgba8(10, 14, 17, 255),
                        self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255)),
                        s.stroke_px(1.0),
                    )
                    .with_style(s.px(1.0), false, 0.0),
                );
                if fraction > 0.0 {
                    let fill = UiRect::new(
                        bar.x + 1.0,
                        bar.y + 1.0,
                        (bar.w - 2.0) * fraction,
                        (bar.h - 2.0).max(1.0),
                    );
                    content.push(
                        UiPrimitive::sdf_panel(fill, color, color, ColorRgba::TRANSPARENT, 0.0)
                            .with_style(s.px(1.0), false, 0.0),
                    );
                }
            }

            let action_x = row.x + row.w - action_w - s.px(8.0);
            let button_w = s.px(68.0);
            let gap = s.px(4.0);
            for (button_idx, (label, id, action, enabled, tooltip)) in [
                (
                    "К армии",
                    format!("army_camera_{}", army.id),
                    Some(UiAction::FocusArmy {
                        army_id: army.id,
                        x: army.world_pos[0],
                        z: army.world_pos[1],
                    }),
                    true,
                    TooltipTarget::Simple(
                        "К армии".to_string(),
                        "Переместить камеру и выбрать армию".to_string(),
                    ),
                ),
                (
                    "Выбрать",
                    format!("army_select_{}", army.id),
                    Some(UiAction::SelectArmy(Some(army.id))),
                    true,
                    TooltipTarget::Simple(
                        "Выбрать армию".to_string(),
                        "Управлять армией на карте".to_string(),
                    ),
                ),
                (
                    "Распустить",
                    format!("army_disband_{}", army.id),
                    None,
                    false,
                    TooltipTarget::Simple(
                        "Роспуск недоступен".to_string(),
                        "В симуляции пока нет команды роспуска армии".to_string(),
                    ),
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let button = UiRect::new(
                    action_x + button_idx as f32 * (button_w + gap),
                    row.y + s.px(10.0),
                    button_w,
                    s.px(24.0),
                );
                self.emit_button(
                    &mut content,
                    &id,
                    button,
                    (label, 8.5),
                    (enabled, false),
                    (action, Some(tooltip)),
                );
                self.clip_last_hit(rect);
            }
        }
        batches.push(UiDrawBatch {
            scissor: Some(scissor_rect(rect)),
            primitives: content,
        });
    }

    fn clip_last_hit(&mut self, clip: UiRect) {
        let index = match self.input.hit_regions.len().checked_sub(1) {
            Some(index) => index,
            None => return,
        };
        if let Some(clipped) = intersect(self.input.hit_regions[index].rect, clip) {
            self.input.hit_regions[index].rect = clipped;
        } else {
            self.input.hit_regions.pop();
        }
    }
}

fn army_status(army: &UiArmy) -> &'static str {
    if army.in_combat {
        "Бой"
    } else if army.retreating {
        "Отступает"
    } else if army.is_sieging {
        "Осада"
    } else if army.is_moving {
        "Марш"
    } else {
        "Стоит"
    }
}

fn intersect(a: UiRect, b: UiRect) -> Option<UiRect> {
    let left = a.x.max(b.x);
    let top = a.y.max(b.y);
    let right = (a.x + a.w).min(b.x + b.w);
    let bottom = (a.y + a.h).min(b.y + b.h);
    (right > left && bottom > top).then(|| UiRect::new(left, top, right - left, bottom - top))
}

fn scissor_rect(rect: UiRect) -> [u32; 4] {
    [
        rect.x.max(0.0) as u32,
        rect.y.max(0.0) as u32,
        rect.w.max(1.0) as u32,
        rect.h.max(1.0) as u32,
    ]
}
