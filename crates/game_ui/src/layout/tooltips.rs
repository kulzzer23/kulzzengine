use super::GameUiEngine;
use crate::draw_list::{UiPrimitive, UiRect};
use crate::input::TooltipTarget;
use crate::snapshot::{UiSnapshot, format_clean, format_signed_clean, format_signed_percent};
use crate::style::{ColorRgba, FontRole};

impl GameUiEngine {
    pub(super) fn draw_tooltip(&mut self, out: &mut Vec<UiPrimitive>, snap: &UiSnapshot) {
        let Some(target) = self.input.active_tooltip.clone() else {
            return;
        };
        let s = self.scale;
        let mut lines: Vec<(String, String, ColorRgba)> = Vec::new();
        let title: String;
        let ivory = ColorRgba::IVORY;
        let jade = ColorRgba::from_rgba8(92, 194, 138, 255);
        let ruby = ColorRgba::from_rgba8(212, 91, 91, 255);
        let gold = ColorRgba::from_rgba8(223, 194, 134, 255);
        let sec = self.style_color("text_secondary", ColorRgba::from_rgba8(169, 164, 151, 255));

        match target {
            TooltipTarget::Treasury => {
                title = "Казна державы".to_string();
                lines.push((
                    "Текущий запас".to_string(),
                    format_clean(snap.treasury_raw),
                    gold,
                ));
                lines.push((
                    "Налоги/мес".to_string(),
                    format_signed_clean(snap.monthly_tax_income_raw),
                    jade,
                ));
                lines.push((
                    "Содержание/мес".to_string(),
                    format_signed_clean(-snap.monthly_upkeep_raw),
                    if snap.monthly_upkeep_raw > 0 {
                        ruby
                    } else {
                        ivory
                    },
                ));
                lines.push((
                    "Итого/мес".to_string(),
                    format_signed_clean(snap.net_treasury_delta_raw),
                    if snap.net_treasury_delta_raw >= 0 {
                        jade
                    } else {
                        ruby
                    },
                ));
            }
            TooltipTarget::Population => {
                title = "Население державы".to_string();
                lines.push((
                    "Всего жителей".to_string(),
                    format!("{}", snap.total_population),
                    ivory,
                ));
                lines.push((
                    "Модификатор роста".to_string(),
                    format_signed_percent(snap.pop_growth_mult_raw),
                    jade,
                ));
            }
            TooltipTarget::Good(idx) => {
                let Some(g) = snap.goods.get(idx) else { return };
                title = g.name_ru.clone();
                lines.push(("На складе".to_string(), format_clean(g.amount_raw), gold));
                lines.push((
                    "+ Добыча (RGO)".to_string(),
                    format_signed_clean(g.from_rgo_raw),
                    jade,
                ));
                lines.push((
                    "+ Здания".to_string(),
                    format_signed_clean(g.from_buildings_raw),
                    jade,
                ));
                lines.push((
                    "− Здания".to_string(),
                    format_signed_clean(-g.to_buildings_raw),
                    if g.to_buildings_raw > 0 { ruby } else { ivory },
                ));
                lines.push((
                    "− Попы".to_string(),
                    format_signed_clean(-g.to_pops_raw),
                    if g.to_pops_raw > 0 { ruby } else { ivory },
                ));
                lines.push((
                    "Итого баланс/м".to_string(),
                    format_signed_clean(g.net_delta_raw),
                    if g.net_delta_raw >= 0 { jade } else { ruby },
                ));
            }
            TooltipTarget::Gauge(idx) => {
                let Some(g) = snap.gauges.get(idx) else {
                    return;
                };
                title = g.name_ru.clone();
                lines.push((
                    "Значение".to_string(),
                    format!(
                        "{} / {}",
                        format_clean(g.value_raw),
                        format_clean(g.max_raw)
                    ),
                    gold,
                ));
                lines.push((
                    "Итоговый дрейф/м".to_string(),
                    format_signed_clean(g.total_drift_raw),
                    if g.total_drift_raw >= 0 { jade } else { ruby },
                ));
                for t in &g.thresholds {
                    let prefix = if t.is_active { "▶ " } else { "" };
                    lines.push((
                        format!("{prefix}{}", t.name_ru),
                        format!("{}..{}", format_clean(t.min_raw), format_clean(t.max_raw)),
                        if t.is_active { gold } else { ivory },
                    ));
                }
            }
            TooltipTarget::Alert(idx) => {
                let Some(a) = snap.alerts.get(idx) else {
                    return;
                };
                title = a.title.clone();
                lines.push((a.detail.clone(), String::new(), ivory));
            }
            TooltipTarget::Decree(idx) => {
                let Some(d) = snap.decrees.get(idx) else {
                    return;
                };
                title = d.label_ru.clone();
                lines.push((
                    "Статус".to_string(),
                    if d.can_trigger {
                        "Готово".to_string()
                    } else {
                        d.disabled_reason.clone().unwrap_or_default()
                    },
                    gold,
                ));
            }
            TooltipTarget::Pool(idx) => {
                let Some(p) = snap.pools.get(idx) else { return };
                title = p.name_ru.clone();
                lines.push((
                    "Запас".to_string(),
                    format!(
                        "{} / {}",
                        format_clean(p.value_raw),
                        format_clean(p.max_raw)
                    ),
                    gold,
                ));
                lines.push((
                    "Начисление/м".to_string(),
                    format_signed_clean(p.monthly_income_raw),
                    jade,
                ));
                lines.push((
                    "Действий".to_string(),
                    format!("{}", p.actions.len()),
                    ivory,
                ));
            }
            TooltipTarget::CouncilSeat { council, seat } => {
                let Some(c) = snap.councils.get(council) else {
                    return;
                };
                let Some(st) = c.seats.get(seat) else { return };
                title = st.name_ru.clone();
                lines.push(("Совет".to_string(), c.name_ru.clone(), ivory));
                lines.push(("Влияние".to_string(), format_clean(st.influence_raw), gold));
                let loyalty_col = if st.loyalty_raw >= 7_000 {
                    jade
                } else if st.loyalty_raw <= 3_000 {
                    ruby
                } else {
                    ivory
                };
                lines.push((
                    "Лояльность".to_string(),
                    format_clean(st.loyalty_raw),
                    loyalty_col,
                ));
                if let Some(m) = &st.active_modifier_name {
                    lines.push(("Модификатор".to_string(), m.clone(), gold));
                }
            }
            TooltipTarget::Situation(idx) => {
                let Some(sit) = snap.situations.get(idx) else {
                    return;
                };
                title = sit.name_ru.clone();
                lines.push((
                    "Статус".to_string(),
                    if sit.active {
                        "Идёт".to_string()
                    } else {
                        "Завершено".to_string()
                    },
                    if sit.active { ruby } else { jade },
                ));
                lines.push((
                    "Прогресс".to_string(),
                    format!(
                        "{} / {}",
                        format_clean(sit.value_raw),
                        format_clean(sit.max_raw)
                    ),
                    gold,
                ));
                lines.push((
                    "Дрейф/м".to_string(),
                    format_signed_clean(sit.drift_raw),
                    if sit.drift_raw >= 0 { ruby } else { jade },
                ));
                if let Some(p) = &sit.phase_name {
                    lines.push(("Фаза".to_string(), p.clone(), ivory));
                }
                if let Some(m) = &sit.modifier_name {
                    lines.push(("Модификатор".to_string(), m.clone(), gold));
                }
                for phase in &sit.phases {
                    let prefix = if phase.is_active { "▶ " } else { "" };
                    lines.push((
                        format!("{prefix}{}", phase.name_ru),
                        format!(
                            "{}..{}",
                            format_clean(phase.min_raw),
                            format_clean(phase.max_raw)
                        ),
                        if phase.is_active { gold } else { ivory },
                    ));
                }
            }
            TooltipTarget::PendingEvent(oi) => {
                let Some(ev) = &snap.pending_event else {
                    return;
                };
                let Some(opt) = ev.options.get(oi) else {
                    return;
                };
                title = opt.label_ru.clone();
                lines.push(("Событие".to_string(), ev.title_ru.clone(), ivory));
                if opt.effects.is_empty() {
                    lines.push(("Последствия".to_string(), "без изменений".to_string(), sec));
                } else {
                    for eff in &opt.effects {
                        let col = match eff.positive {
                            Some(true) => jade,
                            Some(false) => ruby,
                            None => sec,
                        };
                        lines.push((eff.text_ru.clone(), String::new(), col));
                    }
                }
            }
            TooltipTarget::Simple(t, d) => {
                title = t;
                lines.push((d, String::new(), ivory));
            }
        }

        // Метрики строк берём через `text_px`, чтобы рост шрифта не приводил к наложению строк.
        let line_h = s.text_px(20.0);
        let tw = s.px(300.0);
        let th = s.text_px(44.0 + lines.len() as f32 * 20.0);
        let tx = (self.input.cursor_x + s.px(14.0))
            .min(s.viewport_w - tw - s.px(8.0))
            .max(s.px(8.0));
        let ty = (self.input.cursor_y + s.px(16.0))
            .min(s.viewport_h - th - s.px(8.0))
            .max(s.px(8.0));
        let tr = UiRect::new(tx, ty, tw, th);

        self.emit_panel(out, tr, false);
        self.text.emit_text(
            out,
            &title,
            UiRect::new(tr.x + s.px(10.0), tr.y + s.px(8.0), tw - s.px(20.0), 0.0),
            (FontRole::Display, s.text_px(14.0)),
            gold,
            true,
        );
        out.push(UiPrimitive::slice_3h(
            UiRect::new(
                tr.x + s.px(8.0),
                tr.y + s.text_px(28.0),
                tw - s.px(16.0),
                s.px(10.0),
            ),
            "gfx/ui/frames/divider_ornate.png".to_string(),
            0.14,
            0.09,
            ColorRgba::WHITE,
        ));

        for (i, (k, v, vc)) in lines.iter().enumerate() {
            let ly = tr.y + s.text_px(42.0) + i as f32 * line_h;
            self.text.emit_text(
                out,
                k,
                UiRect::new(tr.x + s.px(10.0), ly, tw - s.px(96.0), 0.0),
                (FontRole::Ui, s.text_px(11.5)),
                ivory,
                false,
            );
            if !v.is_empty() {
                self.text.emit_text(
                    out,
                    v,
                    UiRect::new(tr.x + tw - s.px(84.0), ly, s.px(76.0), 0.0),
                    (FontRole::Mono, s.text_px(11.5)),
                    *vc,
                    false,
                );
            }
        }
    }
}
