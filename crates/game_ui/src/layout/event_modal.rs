use super::widgets::compute_attachment_rect;
use super::{EventOptionGeometry, GameUiEngine};
use crate::draw_list::{UiPrimitive, UiRect};
use crate::input::{HitRegion, TooltipTarget};
use crate::snapshot::{UiAction, UiSnapshot};
use crate::style::{ColorRgba, FontRole};

pub(super) struct EventModalGeometry {
    pub(super) rect: UiRect,
    title: UiRect,
    desc: UiRect,
    /// Область списка вариантов: одновременно область клика колесом и границы обрезки.
    pub(super) options_viewport: UiRect,
    /// Полная высота содержимого списка вариантов (может превышать высоту области).
    pub(super) options_content_h: f32,
    /// Карточки вариантов в координатах содержимого (без учёта прокрутки).
    pub(super) options: Vec<EventOptionGeometry>,
}

impl GameUiEngine {
    pub(super) fn event_modal_geometry(
        &mut self,
        ev: &crate::snapshot::UiPendingEvent,
    ) -> EventModalGeometry {
        let s = self.scale;
        let modal_w = s.px(560.0).min(s.viewport_w - s.px(24.0)).max(s.px(300.0));
        let inner_w = (modal_w - s.px(20.0)).max(s.px(120.0));

        let title_h = s.text_px(34.0);
        let divider_h = s.px(12.0);
        let desc_font = s.text_px(13.5);
        let label_font = s.text_px(14.5);
        let eff_font = s.text_px(11.5);
        let num_size = s.text_px(22.0);
        let label_gap = s.px(4.0);
        let num_x_off = s.px(10.0);
        let text_x_off = num_x_off + num_size + s.px(10.0);
        let text_w = (inner_w - text_x_off - s.px(12.0)).max(s.px(60.0));

        let desc_h = self
            .text
            .measure(&ev.desc_ru, FontRole::Ui, desc_font, inner_w)
            .1
            .max(s.text_px(18.0));

        // Каждый эффект — отдельная строка: меньше переносов и свой цвет по знаку.
        // Высоты зависят только от шрифтов и ширины, поэтому измеряем их один раз.
        let mut labels: Vec<f32> = Vec::with_capacity(ev.options.len());
        let mut line_sets: Vec<Vec<f32>> = Vec::with_capacity(ev.options.len());
        for opt in &ev.options {
            labels.push(
                self.text
                    .measure(&opt.label_ru, FontRole::Display, label_font, text_w)
                    .1
                    .max(label_font * 1.25),
            );
            let lines: Vec<f32> = if opt.effects.is_empty() {
                vec![eff_font * 1.25]
            } else {
                opt.effects
                    .iter()
                    .map(|e| {
                        self.text
                            .measure(&e.text_ru, FontRole::Ui, eff_font, text_w)
                            .1
                            .max(eff_font * 1.25)
                    })
                    .collect()
            };
            line_sets.push(lines);
        }

        let eff_totals: Vec<f32> = line_sets.iter().map(|ls| ls.iter().sum::<f32>()).collect();

        // Гибкие интервалы: при нехватке высоты сжимаются от `full` к `min`.
        let pad_full = s.px(16.0);
        let pad_min = s.px(10.0);
        let card_pad_full = s.px(9.0);
        let card_pad_min = s.px(3.0);
        let opt_gap_full = s.px(8.0);
        let opt_gap_min = s.px(3.0);
        let g_title_full = s.px(2.0);
        let g_title_min = s.px(1.0);
        let g_div_full = s.px(8.0);
        let g_div_min = s.px(4.0);
        let g_desc_full = s.px(14.0);
        let g_desc_min = s.px(6.0);

        let avail = (s.viewport_h - s.px(16.0)).max(s.px(120.0));
        let count = line_sets.len();
        let lerp = |full: f32, min: f32, t: f32| min + (full - min) * t;
        // Высота шапки (заголовок + описание) при данном сжатии `t`.
        let head_for = |t: f32| {
            let pad = lerp(pad_full, pad_min, t);
            pad * 2.0
                + title_h
                + lerp(g_title_full, g_title_min, t)
                + divider_h
                + lerp(g_div_full, g_div_min, t)
                + desc_h
                + lerp(g_desc_full, g_desc_min, t)
        };
        let cards_for = |cpy: f32| -> f32 {
            (0..count)
                .map(|i| cpy * 2.0 + labels[i] + label_gap + eff_totals[i])
                .sum()
        };
        let total_for = |t: f32| {
            let cpy = lerp(card_pad_full, card_pad_min, t);
            let gap = lerp(opt_gap_full, opt_gap_min, t);
            head_for(t) + cards_for(cpy) + gap * (count.saturating_sub(1)) as f32
        };

        // Минимальное сжатие, при котором окно ещё влезает во вьюпорт.
        // Если не влезает даже при полном сжатии — список вариантов станет прокручиваемым.
        let mut t = 0.0f32;
        for step in 0..=50 {
            let cand = 1.0 - step as f32 / 50.0;
            if total_for(cand) <= avail {
                t = cand;
                break;
            }
        }
        let pad = lerp(pad_full, pad_min, t);
        let card_pad_y = lerp(card_pad_full, card_pad_min, t);
        let option_gap = lerp(opt_gap_full, opt_gap_min, t);
        let g_title = lerp(g_title_full, g_title_min, t);
        let g_div = lerp(g_div_full, g_div_min, t);
        let g_desc = lerp(g_desc_full, g_desc_min, t);

        let head_h = head_for(t);
        let cards_h = cards_for(card_pad_y) + option_gap * (count.saturating_sub(1)) as f32;
        let modal_h = (head_h + cards_h).min(avail).max(s.px(120.0));
        let rect = UiRect::new(
            ((s.viewport_w - modal_w) * 0.5).max(s.px(8.0)),
            ((s.viewport_h - modal_h) * 0.5).max(s.px(8.0)),
            modal_w,
            modal_h,
        );

        // Все блоки внутри окна имеют РАВНЫЕ отступы слева и справа.
        let title = UiRect::new(rect.x + pad, rect.y + pad, inner_w, title_h);
        let desc = UiRect::new(
            title.x,
            title.y + title_h + g_title + divider_h + g_div,
            inner_w,
            desc_h,
        );

        // Область списка вариантов: остаток окна после шапки и нижнего поля.
        // Если содержимое выше — список прокручивается, а не вылезает за фолиант.
        let list_top = desc.y + desc_h + g_desc;
        let options_viewport = UiRect::new(
            rect.x + pad,
            list_top,
            inner_w,
            (rect.y + rect.h - pad - list_top).max(0.0),
        );

        let mut options = Vec::with_capacity(count);
        let mut y = list_top;
        for i in 0..count {
            let card_h = card_pad_y * 2.0 + labels[i] + label_gap + eff_totals[i];
            let card = UiRect::new(rect.x + pad, y, inner_w, card_h);
            let number = UiRect::new(
                card.x + num_x_off,
                card.y + (card.h - num_size) * 0.5,
                num_size,
                num_size,
            );
            let label = UiRect::new(card.x + text_x_off, card.y + card_pad_y, text_w, labels[i]);
            let mut lines = Vec::with_capacity(line_sets[i].len());
            let mut ly = label.y + labels[i] + label_gap;
            for lh in &line_sets[i] {
                lines.push(UiRect::new(card.x + text_x_off, ly, text_w, *lh));
                ly += *lh;
            }
            options.push(EventOptionGeometry {
                card,
                number,
                label,
                effects: lines,
            });
            y += card_h + option_gap;
        }

        // Прокрутка списка вариантов: сдвигаем карточки вверх на текущее смещение.
        // Ограничение применяется здесь же, поэтому перекрутить список нельзя.
        let max_scroll = (cards_h - options_viewport.h).max(0.0);
        let scroll = self
            .input
            .scroll_of(Self::EVENT_OPTIONS_SCROLL)
            .clamp(0.0, max_scroll);
        if scroll > 0.0 {
            for o in &mut options {
                let shift = |r: &mut UiRect| r.y -= scroll;
                shift(&mut o.card);
                shift(&mut o.number);
                shift(&mut o.label);
                for e in &mut o.effects {
                    shift(e);
                }
            }
        }

        EventModalGeometry {
            rect,
            title,
            desc,
            options_viewport,
            options_content_h: cards_h,
            options,
        }
    }

    /// Рисует модальное окно события.
    ///
    /// Хром фолианта идёт в `out` (без обрезки), а карточки вариантов — в
    /// `options_out`, который рисуется отдельным батчем с обрезкой по области
    /// списка. Возвращает прямоугольник обрезки для этого батча.
    pub(super) fn draw_event_modal(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        options_out: &mut Vec<UiPrimitive>,
        snap: &UiSnapshot,
        ev: &crate::snapshot::UiPendingEvent,
        modal_rect: Option<UiRect>,
    ) -> Option<[u32; 4]> {
        let s = self.scale;
        let bronze = self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255));
        let gold = self.style_color("bronze_bright", ColorRgba::from_rgba8(223, 194, 134, 255));
        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let sec = self.style_color("text_secondary", ColorRgba::from_rgba8(169, 164, 151, 255));
        let jade = self.style_color("jade", ColorRgba::from_rgba8(92, 194, 138, 255));
        let ruby = self.style_color("ruby", ColorRgba::from_rgba8(212, 91, 91, 255));

        // Затемнение фона под модальным окном (перехватывает клики по карте).
        let veil = UiRect::new(0.0, 0.0, s.viewport_w, s.viewport_h);
        out.push(
            UiPrimitive::sdf_panel(
                veil,
                ColorRgba::from_rgba8(6, 9, 12, 190),
                ColorRgba::from_rgba8(4, 6, 9, 190),
                ColorRgba::TRANSPARENT,
                0.0,
            )
            .with_style(0.0, false, 0.0),
        );
        self.input.blocking_rects.push(veil);

        // Геометрия считается в `compute_bounds`, чтобы отрисовка и отчёт совпадали.
        let mut g = self.event_modal_geometry(ev);
        if let Some(r) = modal_rect {
            // Сдвигаем все блоки вместе с окном, сохраняя относительную раскладку.
            let dx = r.x - g.rect.x;
            let dy = r.y - g.rect.y;
            let shift = |x: &mut UiRect| {
                x.x += dx;
                x.y += dy;
            };
            g.rect = r;
            shift(&mut g.title);
            shift(&mut g.desc);
            for o in &mut g.options {
                shift(&mut o.card);
                shift(&mut o.number);
                shift(&mut o.label);
                for e in &mut o.effects {
                    shift(e);
                }
            }
        }
        let mr = g.rect;

        // Фолиант: рифлёная карта из `event_modal.gui` + углы и корешок.
        let (stylebox, clip_children, attachments, vignette, grain) =
            self.resolve_panel_props("event_modal.gui", "event_modal");
        if let Some(sb) = stylebox {
            let el = s.px(sb.expand_margin.left);
            let et = s.px(sb.expand_margin.top);
            let er = s.px(sb.expand_margin.right);
            let eb = s.px(sb.expand_margin.bottom);
            let expanded = UiRect::new(mr.x - el, mr.y - et, mr.w + el + er, mr.h + et + eb);
            out.push(
                UiPrimitive::sdf_panel(
                    expanded,
                    ColorRgba::from_rgba8(28, 36, 43, 250),
                    ColorRgba::from_rgba8(16, 21, 26, 250),
                    bronze,
                    s.stroke_px(1.5),
                )
                .with_style(s.px(3.0), true, s.px(6.0))
                .with_surface_fx(vignette, grain),
            );
            if let Some(tex) = sb.texture {
                out.push(UiPrimitive::slice_9(
                    expanded,
                    tex,
                    [
                        s.px(sb.slice[0]),
                        s.px(sb.slice[1]),
                        s.px(sb.slice[2]),
                        s.px(sb.slice[3]),
                    ],
                    sb.tex_slice,
                    sb.axis_stretch_h,
                    sb.axis_stretch_v,
                    sb.axis_stretch_center_h,
                    sb.axis_stretch_center_v,
                    s.effective_scale,
                    ColorRgba::WHITE,
                ));
            }
            // Навершия рисуем прямо в батч модалки: он не обрезается и лежит поверх HUD.
            for (ai, att) in attachments.iter().enumerate() {
                let ar = compute_attachment_rect(mr, sb.expand_margin, s, att);
                out.push(UiPrimitive::sprite(
                    ar,
                    att.source.clone(),
                    ColorRgba::WHITE.with_alpha(att.opacity),
                    false,
                ));
                if att.interactive || att.on_click.is_some() {
                    self.input.hit_regions.push(HitRegion {
                        id: format!("event_modal_att_{ai}"),
                        rect: ar,
                        action: None,
                        tooltip: att
                            .tooltip
                            .as_ref()
                            .map(|t| TooltipTarget::Simple(t.clone(), String::new())),
                        scroll_container_id: None,
                        slider_country_id: None,
                    });
                }
            }
            let _ = clip_children;
        } else {
            self.emit_panel(out, mr, true);
        }
        self.input.blocking_rects.push(mr);

        // Заголовок: баннер ровно по внутренней ширине фолианта, с равными полями.
        self.emit_header_symmetric(out, g.title, &ev.title_ru, 17.0);
        out.push(UiPrimitive::slice_3h(
            UiRect::new(
                g.title.x,
                g.title.y + g.title.h + s.px(2.0),
                g.title.w,
                s.px(12.0),
            ),
            "gfx/ui/frames/divider_ornate.png".to_string(),
            0.14,
            0.09,
            ColorRgba::WHITE,
        ));

        // Описание: крупнее, перенос по внутренней ширине.
        self.text.emit_text(
            out,
            &ev.desc_ru,
            g.desc,
            (FontRole::Ui, s.text_px(13.5)),
            ivory,
            false,
        );

        // Список вариантов прокручивается, если не влезает в окно.
        let max_scroll = (g.options_content_h - g.options_viewport.h).max(0.0);
        self.input.scroll_regions.push((
            Self::EVENT_OPTIONS_SCROLL.to_string(),
            g.options_viewport,
            max_scroll,
        ));

        // Варианты: карточки, высота которых посчитана по числу строк последствий.
        for (oi, (opt, og)) in ev.options.iter().zip(g.options.iter()).enumerate() {
            let br = og.card;
            let hovered = self.input.hovered_id.as_deref() == Some(&format!("event_option_{oi}"));
            let (bg_top, bg_bot, border_c) = if hovered {
                (
                    ColorRgba::from_rgba8(74, 60, 34, 245),
                    ColorRgba::from_rgba8(44, 36, 23, 245),
                    gold,
                )
            } else {
                (
                    ColorRgba::from_rgba8(34, 44, 51, 235),
                    ColorRgba::from_rgba8(21, 28, 34, 235),
                    bronze,
                )
            };
            options_out.push(
                UiPrimitive::sdf_panel(br, bg_top, bg_bot, border_c, s.stroke_px(1.0)).with_style(
                    s.px(3.0),
                    hovered,
                    0.0,
                ),
            );
            // Номер варианта в ромбе слева.
            options_out.push(
                UiPrimitive::sdf_panel(
                    og.number,
                    gold,
                    bronze,
                    ColorRgba::from_rgba8(14, 18, 22, 255),
                    s.stroke_px(1.0),
                )
                .with_style(s.px(11.0), true, 0.0),
            );
            self.text.emit_text(
                options_out,
                &format!("{}", oi + 1),
                UiRect::new(
                    og.number.x + s.px(7.0),
                    og.number.y + s.px(3.0),
                    og.number.w,
                    0.0,
                ),
                (FontRole::Display, s.text_px(12.5)),
                ColorRgba::from_rgba8(18, 22, 26, 255),
                false,
            );
            self.text.emit_text(
                options_out,
                &opt.label_ru,
                og.label,
                (FontRole::Display, s.text_px(14.5)),
                ivory,
                false,
            );

            // Каждый эффект — отдельной строкой и своим цветом по знаку:
            // ухудшение — красный, улучшение — зелёный, нейтральный сдвиг — янтарный.
            if opt.effects.is_empty() {
                if let Some(r) = og.effects.first() {
                    self.text.emit_text(
                        options_out,
                        "без последствий",
                        *r,
                        (FontRole::Ui, s.text_px(11.5)),
                        sec,
                        false,
                    );
                }
            } else {
                for (eff, r) in opt.effects.iter().zip(og.effects.iter()) {
                    let col = match eff.positive {
                        Some(true) => jade,
                        Some(false) => ruby,
                        None => gold,
                    };
                    self.text.emit_text(
                        options_out,
                        &eff.text_ru,
                        *r,
                        (FontRole::Ui, s.text_px(11.5)),
                        col,
                        false,
                    );
                }
            }

            // Кликабельна только видимая часть карточки: прокрученную за край
            // часть списка нажимать нельзя, иначе выбор срабатывал бы «вслепую».
            let top = br.y.max(g.options_viewport.y);
            let bottom = (br.y + br.h).min(g.options_viewport.y + g.options_viewport.h);
            if bottom - top > 1.0 {
                self.input.hit_regions.push(HitRegion {
                    id: format!("event_option_{oi}"),
                    rect: UiRect::new(br.x, top, br.w, bottom - top),
                    action: Some(UiAction::ResolveEvent {
                        country_id: snap.country_id,
                        event_id: ev.event_id,
                        option_idx: oi as u16,
                    }),
                    tooltip: Some(TooltipTarget::PendingEvent(oi)),
                    scroll_container_id: None,
                    slider_country_id: None,
                });
            }
        }

        // Обрезка только по вертикали: по горизонтали карточки и так внутри окна,
        // а скруглённые края фолианта не должны срезать их рамки по бокам.
        let vp = g.options_viewport;
        Some([
            mr.x.max(0.0) as u32,
            vp.y.max(0.0) as u32,
            mr.w.max(1.0) as u32,
            vp.h.max(1.0) as u32,
        ])
    }
}
