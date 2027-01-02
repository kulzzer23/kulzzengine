//! `GameUiEngine`: интеграция `.gui` DSL + `taffy` + `cosmic-text` + `UiDrawList` + `UiInputState`.

use crate::draw_list::{UiDrawBatch, UiDrawList, UiPrimitive, UiRect};
use crate::dsl::{GuiDocumentSet, GuiNode};
use crate::input::{HitRegion, TooltipTarget, UiInputState};
use crate::scale::UiScale;
use crate::snapshot::{
    UiAction, UiAlertSeverity, UiDrawerTab, UiSnapshot, format_clean, format_compact_pop,
    format_game_date, format_signed_clean, format_signed_percent,
};
use crate::style::{AttachmentAnchor, AttachmentSpec, ColorRgba, Edges, FontRole, StyleBox};
use crate::text::UiTextEngine;
use taffy::prelude::*;

/// Вычисляет физический прямоугольник навесного элемента (`attach`) относительно панели
/// с учётом `expand_margin` и текущего `UiScale`.
pub fn compute_attachment_rect(
    panel_rect: UiRect,
    expand_margin: Edges,
    scale: UiScale,
    spec: &AttachmentSpec,
) -> UiRect {
    let el = scale.px(expand_margin.left);
    let et = scale.px(expand_margin.top);
    let er = scale.px(expand_margin.right);
    let eb = scale.px(expand_margin.bottom);
    let expanded = UiRect::new(
        panel_rect.x - el,
        panel_rect.y - et,
        panel_rect.w + el + er,
        panel_rect.h + et + eb,
    );
    let (ax, ay) = match spec.anchor {
        AttachmentAnchor::TopLeft => (expanded.x, expanded.y),
        AttachmentAnchor::TopCenter => (expanded.x + expanded.w * 0.5, expanded.y),
        AttachmentAnchor::TopRight => (expanded.x + expanded.w, expanded.y),
        AttachmentAnchor::MidLeft => (expanded.x, expanded.y + expanded.h * 0.5),
        AttachmentAnchor::MidRight => (expanded.x + expanded.w, expanded.y + expanded.h * 0.5),
        AttachmentAnchor::BottomLeft => (expanded.x, expanded.y + expanded.h),
        AttachmentAnchor::BottomCenter => (expanded.x + expanded.w * 0.5, expanded.y + expanded.h),
        AttachmentAnchor::BottomRight => (expanded.x + expanded.w, expanded.y + expanded.h),
    };
    let w = scale.px(spec.size[0]).max(1.0);
    let h = scale.px(spec.size[1]).max(1.0);
    let ox = scale.px(spec.offset[0]);
    let oy = scale.px(spec.offset[1]);
    UiRect::new(ax - w * 0.5 + ox, ay - h * 0.5 + oy, w, h)
}

fn find_node_by_id<'a>(nodes: &'a [GuiNode], id: &str) -> Option<&'a GuiNode> {
    for n in nodes {
        if n.id.as_deref() == Some(id) {
            return Some(n);
        }
        if let Some(found) = find_node_by_id(&n.children, id) {
            return Some(found);
        }
    }
    None
}

/// Геометрия одной карточки варианта ответа: рамка, ромб с номером, подпись и строки последствий.
#[derive(Clone, Debug, PartialEq)]
pub struct EventOptionGeometry {
    pub card: UiRect,
    pub number: UiRect,
    pub label: UiRect,
    /// По одной строке на каждый эффект (при отсутствии эффектов — одна строка-заглушка).
    pub effects: Vec<UiRect>,
}

/// Геометрия модального окна события: рамка фолианта и блоки содержимого.
#[derive(Clone, Debug)]
struct EventModalGeometry {
    rect: UiRect,
    title: UiRect,
    desc: UiRect,
    /// Область списка вариантов: одновременно область клика колесом и границы обрезки.
    options_viewport: UiRect,
    /// Полная высота содержимого списка вариантов (может превышать высоту области).
    options_content_h: f32,
    /// Карточки вариантов в координатах содержимого (без учёта прокрутки).
    options: Vec<EventOptionGeometry>,
}

/// Результат проверки геометрии панелей на экране (для тестов на 4 разрешениях).
#[derive(Clone, Debug)]
pub struct LayoutBoundsReport {
    pub top_bar: UiRect,
    pub alerts: Option<UiRect>,
    pub left_rail: UiRect,
    pub drawer: Option<UiRect>,
    pub outliner: UiRect,
    pub map_controls: UiRect,
    pub province_card: Option<UiRect>,
    /// Прямоугольник модального окна ожидающего события (если событие есть в очереди).
    pub event_modal: Option<UiRect>,
    /// Видимая область списка вариантов (по ней обрезается и по ней же идёт прокрутка).
    pub event_modal_options_viewport: Option<UiRect>,
    /// Полная высота содержимого списка вариантов (может превышать видимую область).
    pub event_modal_options_content_h: f32,
    /// Карточки вариантов ответа ожидающего события (в порядке показа, с учётом прокрутки).
    pub event_modal_options: Vec<EventOptionGeometry>,
}

/// Внутренние UI-команды, обрабатываемые самим `GameUiEngine` (вкладки, поповеры).
#[derive(Clone, Debug)]
enum InternalUiCmd {
    ToggleTab(UiDrawerTab),
    OpenTab(UiDrawerTab),
    CloseDrawer,
    ToggleCountryPicker,
    CloseCountryPicker,
    ToggleOutliner,
}

pub struct GameUiEngine {
    pub docs: GuiDocumentSet,
    pub text: UiTextEngine,
    pub scale: UiScale,
    pub input: UiInputState,

    pub active_tab: Option<UiDrawerTab>,
    pub country_picker_open: bool,
    pub outliner_collapsed: bool,
    pub drawer_anim_t: f32,

    last_layout_key: (u64, u32, u32, u32, Option<UiDrawerTab>, bool, bool, u32, bool, u32),
    cached_bounds: Option<LayoutBoundsReport>,
    taffy: TaffyTree<()>,
}

impl GameUiEngine {
    /// Идентификатор области прокрутки списка вариантов в модальном окне события.
    const EVENT_OPTIONS_SCROLL: &'static str = "event_modal_options";

    pub fn new(docs: GuiDocumentSet, extra_fonts: &[(&str, Vec<u8>)]) -> Self {
        Self {
            docs,
            text: UiTextEngine::new(extra_fonts),
            scale: UiScale::default(),
            input: UiInputState::default(),
            active_tab: None,
            country_picker_open: false,
            outliner_collapsed: false,
            drawer_anim_t: 0.0,
            last_layout_key: (u64::MAX, 0, 0, 0, None, false, false, 0, false, 0),
            cached_bounds: None,
            taffy: TaffyTree::new(),
        }
    }

    pub fn set_documents(&mut self, docs: GuiDocumentSet) {
        self.docs = docs;
        self.last_layout_key.0 = u64::MAX;
    }

    pub fn adjust_user_scale(&mut self, delta: f32) {
        self.scale.user_scale = (self.scale.user_scale + delta)
            .clamp(UiScale::MIN_USER_SCALE, UiScale::MAX_USER_SCALE);
        self.last_layout_key.0 = u64::MAX;
    }

    pub fn reset_user_scale(&mut self) {
        self.scale.user_scale = 1.0;
        self.last_layout_key.0 = u64::MAX;
    }

    /// Вычисляет ключевые прямоугольники HUD через `taffy` (пересчитывается только по dirty-ключу).
    pub fn compute_bounds(
        &mut self,
        viewport_w: u32,
        viewport_h: u32,
        os_scale: f32,
        snap: &UiSnapshot,
    ) -> LayoutBoundsReport {
        self.scale = UiScale::compute(viewport_w, viewport_h, os_scale, self.scale.user_scale);
        let anim_q = (self.drawer_anim_t * 100.0).round() as u32;
        let scale_q = (self.scale.effective_scale * 100.0).round() as u32;
        let key = (
            snap.revision,
            viewport_w,
            viewport_h,
            scale_q,
            self.active_tab,
            self.outliner_collapsed,
            snap.selected_province.is_some(),
            anim_q,
            snap.pending_event.is_some(),
            // Смещение прокрутки списка вариантов влияет на раскладку модалки.
            (self.input.scroll_of(Self::EVENT_OPTIONS_SCROLL) * 100.0).round() as u32,
        );
        if self.last_layout_key == key
            && let Some(b) = &self.cached_bounds
        {
            return b.clone();
        }
        self.last_layout_key = key;

        self.taffy.clear();
        let s = self.scale;
        let top_h = s.px(58.0);
        let rail_w = s.px(56.0);
        let rail_top = top_h + s.px(54.0);
        let rail_h = s.px(5.0 * 54.0 + 10.0);

        let root_node = self
            .taffy
            .new_leaf(Style {
                size: Size {
                    width: length(s.viewport_w),
                    height: length(s.viewport_h),
                },
                ..Default::default()
            })
            .ok();

        let top_node = self
            .taffy
            .new_leaf(Style {
                position: Position::Absolute,
                inset: Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: auto(),
                },
                size: Size {
                    width: length(s.viewport_w),
                    height: length(top_h),
                },
                ..Default::default()
            })
            .ok();

        if let (Some(rn), Some(tn)) = (root_node, top_node) {
            let _ = self.taffy.add_child(rn, tn);
            let _ = self.taffy.compute_layout(
                rn,
                Size {
                    width: AvailableSpace::Definite(s.viewport_w),
                    height: AvailableSpace::Definite(s.viewport_h),
                },
            );
        }

        let top_bar = top_node
            .and_then(|n| self.taffy.layout(n).ok())
            .map(|l| UiRect::new(l.location.x, l.location.y, l.size.width, l.size.height))
            .unwrap_or_else(|| UiRect::new(0.0, 0.0, s.viewport_w, top_h));

        let alerts = if snap.alerts.is_empty() {
            None
        } else {
            let aw = (snap.alerts.len() as f32) * s.px(40.0);
            Some(UiRect::new(s.px(116.0), top_h + s.px(8.0), aw, s.px(38.0)))
        };

        let left_rail = UiRect::new(s.px(8.0), rail_top, rail_w, rail_h);

        let drawer_w = if s.is_compact() { s.px(396.0) } else { s.px(430.0) };
        let drawer = if self.drawer_anim_t > 0.02
            && let Some(tab) = self.active_tab
        {
            let max_h = (s.viewport_h - rail_top - s.px(12.0)).max(s.px(240.0));
            let target_h = match tab {
                UiDrawerTab::Country => s.px(452.0).min(max_h),
                UiDrawerTab::Population => s.px(430.0).min(max_h),
                _ => max_h.min(s.px(560.0)),
            };
            let slide_x = (1.0 - self.drawer_anim_t) * (-s.px(42.0));
            Some(UiRect::new(
                s.px(8.0) + rail_w + s.px(8.0) + slide_x,
                rail_top,
                drawer_w,
                target_h,
            ))
        } else {
            None
        };

        let out_w = s.px(270.0);
        let out_h = if self.outliner_collapsed {
            s.px(38.0)
        } else {
            (s.viewport_h - top_h - s.px(140.0)).clamp(s.px(160.0), s.px(360.0))
        };
        let outliner = UiRect::new(
            s.viewport_w - out_w - s.px(8.0),
            top_h + s.px(10.0),
            out_w,
            out_h,
        );

        let map_w = s.px(304.0);
        let map_h = s.px(96.0);
        let map_controls = UiRect::new(
            s.viewport_w - map_w - s.px(8.0),
            s.viewport_h - map_h - s.px(8.0),
            map_w,
            map_h,
        );

        let province_card = snap.selected_province.as_ref().and_then(|sel| {
            let px = if drawer.is_some() {
                s.px(8.0) + rail_w + s.px(8.0) + drawer_w + s.px(10.0)
            } else {
                s.px(8.0) + rail_w + s.px(8.0)
            };
            let avail_w = (s.viewport_w - px - map_w - s.px(20.0)).max(s.px(280.0));
            let cw = s.px(360.0).min(avail_w);
            if px + cw >= s.viewport_w - s.px(12.0) {
                return None;
            }
            let ch = if sel.is_sea {
                s.px(126.0)
            } else {
                s.px(368.0).min((s.viewport_h - top_h - s.px(64.0)).max(s.px(220.0)))
            };
            Some(UiRect::new(px, s.viewport_h - ch - s.px(14.0), cw, ch))
        });

        let event_geometry = snap
            .pending_event
            .as_ref()
            .map(|ev| self.event_modal_geometry(ev));
        let event_modal = event_geometry.as_ref().map(|g| g.rect);
        let event_modal_options_viewport =
            event_geometry.as_ref().map(|g| g.options_viewport);
        let event_modal_options_content_h =
            event_geometry.as_ref().map(|g| g.options_content_h).unwrap_or(0.0);
        let event_modal_options = event_geometry.map(|g| g.options).unwrap_or_default();

        let report = LayoutBoundsReport {
            top_bar,
            alerts,
            left_rail,
            drawer,
            outliner,
            map_controls,
            province_card,
            event_modal,
            event_modal_options_viewport,
            event_modal_options_content_h,
            event_modal_options,
        };
        self.cached_bounds = Some(report.clone());
        report
    }

    fn style_color(&self, name: &str, fallback: ColorRgba) -> ColorRgba {
        self.docs.styles.colors.get(name).copied().unwrap_or(fallback)
    }

    /// Основной шаг кадра: обновляет анимацию, обрабатывает ввод, строит `UiDrawList`.
    pub fn update_and_draw(
        &mut self,
        viewport_w: u32,
        viewport_h: u32,
        os_scale: f32,
        snap: &UiSnapshot,
        dt: f32,
    ) -> (UiDrawList, Vec<UiAction>) {
        // Плавная анимация выезжающего фолианта.
        let target_anim = if self.active_tab.is_some() { 1.0 } else { 0.0 };
        let speed = 8.5 * dt.clamp(0.0, 0.05);
        if (self.drawer_anim_t - target_anim).abs() <= speed {
            self.drawer_anim_t = target_anim;
        } else if self.drawer_anim_t < target_anim {
            self.drawer_anim_t += speed;
        } else {
            self.drawer_anim_t -= speed;
        }

        // Обработка кликов и скролла прошлого кадра.
        let mut out_actions = Vec::new();
        let mut internal_cmds = Vec::new();
        let raw_actions = self.input.process_pointer();

        // Сопоставляем клики внутренним регионам (если есть).
        let px = self.input.cursor_x;
        let py = self.input.cursor_y;
        if self.input.mouse_just_pressed {
            for r in self.input.hit_regions.iter().rev() {
                if r.rect.contains(px, py) {
                    if let Some(cmd) = parse_internal_cmd(&r.id) {
                        internal_cmds.push(cmd);
                    }
                    break;
                }
            }
        }
        out_actions.extend(raw_actions);

        for cmd in internal_cmds {
            match cmd {
                InternalUiCmd::ToggleTab(t) => {
                    if self.active_tab == Some(t) {
                        self.active_tab = None;
                    } else {
                        self.active_tab = Some(t);
                    }
                }
                InternalUiCmd::OpenTab(t) => self.active_tab = Some(t),
                InternalUiCmd::CloseDrawer => self.active_tab = None,
                InternalUiCmd::ToggleCountryPicker => {
                    self.country_picker_open = !self.country_picker_open;
                }
                InternalUiCmd::CloseCountryPicker => self.country_picker_open = false,
                InternalUiCmd::ToggleOutliner => {
                    self.outliner_collapsed = !self.outliner_collapsed;
                }
            }
        }

        let bounds = self.compute_bounds(viewport_w, viewport_h, os_scale, snap);
        self.input.begin_frame();

        let mut batches = Vec::new();
        let mut main_prims = Vec::new();

        self.draw_map_military_overlays(&mut main_prims, snap);

        self.draw_top_bar(&mut main_prims, &bounds, snap);
        self.draw_alerts(&mut main_prims, &bounds, snap);
        self.draw_left_rail(&mut main_prims, &bounds);
        self.draw_outliner(&mut main_prims, &mut batches, &bounds, snap);
        self.draw_map_controls(&mut main_prims, &bounds, snap);

        if let Some(dr) = bounds.drawer
            && let Some(tab) = self.active_tab
        {
            self.draw_drawer(&mut main_prims, &mut batches, dr, tab, snap);
        }

        if let (Some(pr), Some(sel)) = (bounds.province_card, &snap.selected_province) {
            self.draw_province_card(&mut main_prims, &mut batches, pr, sel, snap);
        }

        if self.country_picker_open {
            self.draw_country_picker(&mut main_prims, &bounds, snap);
        }

        // Медальон державы поверх топ-бара и рельса.
        self.draw_medallion(&mut main_prims, snap);

        if !main_prims.is_empty() {
            batches.insert(
                0,
                UiDrawBatch {
                    scissor: None,
                    primitives: main_prims,
                },
            );
        }

        // Модальное окно ожидающего события — отдельным батчем поверх карты и всего HUD.
        if let Some(ev) = &snap.pending_event {
            let mut modal_prims = Vec::new();
            let mut option_prims = Vec::new();
            let option_scissor =
                self.draw_event_modal(&mut modal_prims, &mut option_prims, snap, ev, bounds.event_modal);
            if !modal_prims.is_empty() {
                batches.push(UiDrawBatch {
                    scissor: None,
                    primitives: modal_prims,
                });
            }
            // Список вариантов обрезается по своей области: если вариантов больше,
            // чем влезает в окно, он прокручивается, а не вылезает за фолиант.
            if !option_prims.is_empty() {
                batches.push(UiDrawBatch {
                    scissor: option_scissor,
                    primitives: option_prims,
                });
            }
        }

        // Всплывающий тултип — строго последним батчем, чтобы его не перекрывала
        // ни модалка события, ни её затемнение.
        let mut tooltip_prims = Vec::new();
        self.draw_tooltip(&mut tooltip_prims, snap);
        if !tooltip_prims.is_empty() {
            batches.push(UiDrawBatch {
                scissor: None,
                primitives: tooltip_prims,
            });
        }

        self.input.end_frame();
        (
            UiDrawList {
                batches,
                atlas_version: self.text.atlas_version,
                inline_svgs: self.docs.styles.inline_svgs.clone(),
            },
            out_actions,
        )
    }

    fn resolve_panel_props(
        &self,
        screen_file: &str,
        node_id: &str,
    ) -> (Option<StyleBox>, bool, Vec<AttachmentSpec>, f32, f32) {
        let node = self
            .docs
            .screens
            .get(screen_file)
            .and_then(|roots| find_node_by_id(roots, node_id));
        let named = node
            .and_then(|n| n.style_name.as_deref())
            .and_then(|sn| self.docs.styles.styles.get(sn));

        let stylebox = node
            .and_then(|n| n.visual.stylebox.clone())
            .or_else(|| named.and_then(|s| s.visual.stylebox.clone()));
        let clip_children = node
            .and_then(|n| n.visual.clip_children)
            .or_else(|| named.and_then(|s| s.visual.clip_children))
            .unwrap_or(true);

        let inner_vignette = node
            .and_then(|n| n.visual.inner_vignette)
            .or_else(|| stylebox.as_ref().and_then(|sb| sb.inner_vignette))
            .or_else(|| named.and_then(|s| s.visual.inner_vignette))
            .unwrap_or(0.0);
        let grain = node
            .and_then(|n| n.visual.grain)
            .or_else(|| stylebox.as_ref().and_then(|sb| sb.grain))
            .or_else(|| named.and_then(|s| s.visual.grain))
            .unwrap_or(0.0);

        let mut attachments = Vec::new();
        if let Some(sb) = &stylebox {
            attachments.extend(sb.attachments.iter().cloned());
        }
        if let Some(st) = named {
            attachments.extend(st.visual.attachments.iter().cloned());
        }
        if let Some(n) = node {
            attachments.extend(n.visual.attachments.iter().cloned());
        }
        attachments.sort_by_key(|a| a.z_bias);

        (stylebox, clip_children, attachments, inner_vignette, grain)
    }

    fn emit_styled_panel(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        screen_file: &str,
        node_id: &str,
        rect: UiRect,
        ornate: bool,
    ) -> (Edges, Vec<AttachmentSpec>, bool) {
        let (stylebox_opt, clip_children, attachments, inner_vignette, grain) =
            self.resolve_panel_props(screen_file, node_id);

        if let Some(sb) = stylebox_opt {
            self.input.blocking_rects.push(rect);
            let s = self.scale;
            let el = s.px(sb.expand_margin.left);
            let et = s.px(sb.expand_margin.top);
            let er = s.px(sb.expand_margin.right);
            let eb = s.px(sb.expand_margin.bottom);
            let expanded = UiRect::new(rect.x - el, rect.y - et, rect.w + el + er, rect.h + et + eb);

            let bg_top = sb
                .bg_grad_top
                .or(sb.bg_color)
                .unwrap_or_else(|| self.style_color("slate_mid", ColorRgba::from_rgba8(23, 32, 37, 255)));
            let bg_bot = sb
                .bg_grad_bottom
                .or(sb.bg_color)
                .unwrap_or_else(|| self.style_color("slate_deep", ColorRgba::from_rgba8(18, 25, 28, 255)));
            let border = sb
                .border_color
                .unwrap_or_else(|| self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255)));
            let border_w = sb.border_width.unwrap_or(0.0);
            let radius = sb.radius.unwrap_or(2.0);
            let bevel = sb.bevel.unwrap_or(false);
            let shadow = sb.shadow.unwrap_or(4.0);

            out.push(
                UiPrimitive::sdf_panel(expanded, bg_top, bg_bot, border, if border_w > 0.0 { s.stroke_px(border_w) } else { 0.0 })
                    .with_style(s.px(radius), bevel, s.px(shadow))
                    .with_surface_fx(inner_vignette, grain),
            );

            if let Some(tex) = sb.texture {
                let slice_px = [
                    s.px(sb.slice[0]),
                    s.px(sb.slice[1]),
                    s.px(sb.slice[2]),
                    s.px(sb.slice[3]),
                ];
                out.push(UiPrimitive::slice_9(
                    expanded,
                    tex,
                    slice_px,
                    sb.tex_slice,
                    sb.axis_stretch_h,
                    sb.axis_stretch_v,
                    sb.axis_stretch_center_h,
                    sb.axis_stretch_center_v,
                    s.effective_scale,
                    ColorRgba::WHITE,
                ));
            }

            (sb.expand_margin, attachments, clip_children)
        } else {
            self.emit_panel(out, rect, ornate);
            (Edges::default(), attachments, clip_children)
        }
    }

    fn emit_attachments(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        batches: &mut Vec<UiDrawBatch>,
        panel_bounds: (UiRect, Edges, bool),
        attachments: &[AttachmentSpec],
        id_prefix: &str,
    ) {
        if attachments.is_empty() {
            return;
        }
        let (panel_rect, expand_margin, clip_children) = panel_bounds;
        let mut unclipped = Vec::new();
        for (idx, att) in attachments.iter().enumerate() {
            let ar = compute_attachment_rect(panel_rect, expand_margin, self.scale, att);
            let prim = UiPrimitive::sprite(
                ar,
                att.source.clone(),
                ColorRgba::WHITE.with_alpha(att.opacity),
                false,
            );
            if !clip_children {
                unclipped.push(prim);
            } else {
                out.push(prim);
            }
            if att.interactive || att.on_click.is_some() {
                let region_id = if let Some(cmd) = &att.on_click {
                    format!("cmd:{cmd}")
                } else {
                    format!("{id_prefix}_att_{idx}")
                };
                self.input.hit_regions.push(HitRegion {
                    id: region_id,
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
        if !unclipped.is_empty() {
            batches.push(UiDrawBatch {
                scissor: None,
                primitives: unclipped,
            });
        }
    }

    fn resolve_good_icon(&self, good_id: &str, default_path: &str) -> String {
        if let Some(roots) = self.docs.screens.get("hud_topbar.gui") {
            let candidates = [format!("good_{good_id}"), good_id.to_string()];
            for cid in &candidates {
                if let Some(n) = find_node_by_id(roots, cid)
                    && let Some(ic) = n.icon_small.as_deref().or(n.icon.as_deref())
                {
                    return ic.to_string();
                }
            }
        }
        default_path.to_string()
    }

    fn emit_panel(&mut self, out: &mut Vec<UiPrimitive>, rect: UiRect, ornate: bool) {
        self.input.blocking_rects.push(rect);
        let s = self.scale;
        let bg_top = self.style_color("slate_mid", ColorRgba::from_rgba8(23, 32, 37, 255));
        let bg_bot = self.style_color("slate_deep", ColorRgba::from_rgba8(18, 25, 28, 255));
        let border = self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255));

        out.push(UiPrimitive::sdf_panel(rect, bg_top, bg_bot, border, s.stroke_px(1.5)).with_style(s.px(2.0), true, s.px(4.0)));
        out.push(UiPrimitive::tiled_tex(
            rect.shrink(s.stroke_px(2.0)),
            "gfx/ui/bg_slate.png".to_string(),
            s.px(380.0),
            ColorRgba::from_rgba8(245, 245, 245, 235),
            0.22,
        ));

        if ornate {
            let bw = s.px(10.0);
            let pad_y = s.px(28.0);
            if rect.h > pad_y * 2.0 + s.px(16.0) {
                out.push(UiPrimitive::sprite(
                    UiRect::new(rect.x + s.px(2.0), rect.y + pad_y, bw, rect.h - pad_y * 2.0),
                    "gfx/ui/frames/border_vert_a.png".to_string(),
                    ColorRgba::WHITE,
                    false,
                ));
                out.push(UiPrimitive::sprite(
                    UiRect::new(
                        rect.x + rect.w - s.px(2.0) - bw,
                        rect.y + pad_y,
                        bw,
                        rect.h - pad_y * 2.0,
                    ),
                    "gfx/ui/frames/border_vert_b.png".to_string(),
                    ColorRgba::WHITE,
                    false,
                ));
            }
            let cs = s.px(36.0);
            out.push(UiPrimitive::sprite(
                UiRect::new(rect.x + 1.0, rect.y + 1.0, cs, cs),
                "gfx/ui/frames/corner_tl.png".to_string(),
                ColorRgba::WHITE,
                false,
            ));
            out.push(UiPrimitive::sprite(
                UiRect::new(rect.x + rect.w - cs - 1.0, rect.y + 1.0, cs, cs),
                "gfx/ui/frames/corner_tr.png".to_string(),
                ColorRgba::WHITE,
                false,
            ));
            out.push(UiPrimitive::sprite(
                UiRect::new(rect.x + 1.0, rect.y + rect.h - cs - 1.0, cs, cs),
                "gfx/ui/frames/corner_bl.png".to_string(),
                ColorRgba::WHITE,
                false,
            ));
            out.push(UiPrimitive::sprite(
                UiRect::new(rect.x + rect.w - cs - 1.0, rect.y + rect.h - cs - 1.0, cs, cs),
                "gfx/ui/frames/corner_br.png".to_string(),
                ColorRgba::WHITE,
                false,
            ));
        }
    }

    fn emit_header(&mut self, out: &mut Vec<UiPrimitive>, rect: UiRect, title: &str, font_size: f32) {
        let s = self.scale;
        out.push(UiPrimitive::slice_3h(
            rect,
            "gfx/ui/frames/header_banner.png".to_string(),
            0.18,
            0.09,
            ColorRgba::from_rgba8(185, 175, 155, 255),
        ));
        // Справа оставлено место под кнопку закрытия/сворачивания у панелей,
        // которые её рисуют поверх шапки.
        out.push(UiPrimitive::sdf_panel(UiRect::new(rect.x + s.px(10.0), rect.y + s.px(5.0), rect.w - s.px(38.0), rect.h - s.px(10.0)), ColorRgba::from_rgba8(12, 16, 20, 140), ColorRgba::from_rgba8(12, 16, 20, 140), ColorRgba::TRANSPARENT, 0.0).with_style(s.px(2.0), false, 0.0));
        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let fsz = s.text_px(font_size);
        self.text.emit_text(out, title, UiRect::new(rect.x + s.px(18.0), rect.y + (rect.h - fsz * 1.15) * 0.5, rect.w - s.px(44.0), 0.0), (FontRole::Display, fsz), ivory, true);
    }

    /// Шапка с РАВНЫМИ полями слева и справа — для панелей без кнопок поверх шапки.
    ///
    /// Нужна там, где асимметричный отступ `emit_header` выглядел бы как
    /// оборванная справа полоса (например, заголовок окна события).
    fn emit_header_symmetric(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        rect: UiRect,
        title: &str,
        font_size: f32,
    ) {
        let s = self.scale;
        out.push(UiPrimitive::slice_3h(
            rect,
            "gfx/ui/frames/header_banner.png".to_string(),
            0.18,
            0.09,
            ColorRgba::from_rgba8(185, 175, 155, 255),
        ));
        let inset_x = s.px(12.0);
        out.push(
            UiPrimitive::sdf_panel(
                UiRect::new(
                    rect.x + inset_x,
                    rect.y + s.px(5.0),
                    (rect.w - inset_x * 2.0).max(s.px(8.0)),
                    rect.h - s.px(10.0),
                ),
                ColorRgba::from_rgba8(12, 16, 20, 140),
                ColorRgba::from_rgba8(12, 16, 20, 140),
                ColorRgba::TRANSPARENT,
                0.0,
            )
            .with_style(s.px(2.0), false, 0.0),
        );
        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let fsz = s.text_px(font_size);
        self.text.emit_text(
            out,
            title,
            UiRect::new(
                rect.x + s.px(18.0),
                rect.y + (rect.h - fsz * 1.15) * 0.5,
                (rect.w - s.px(36.0)).max(s.px(8.0)),
                0.0,
            ),
            (FontRole::Display, fsz),
            ivory,
            true,
        );
    }

    fn emit_button(&mut self, out: &mut Vec<UiPrimitive>, id: &str, rect: UiRect, (label, font_size): (&str, f32), (enabled, selected): (bool, bool), (action, tooltip): (Option<UiAction>, Option<TooltipTarget>)) {
        let s = self.scale;
        let hovered = enabled && self.input.hovered_id.as_deref() == Some(id);
        let (top_c, bot_c, border_c, text_c) = if !enabled {
            (
                ColorRgba::from_rgba8(24, 28, 34, 255),
                ColorRgba::from_rgba8(16, 20, 24, 255),
                ColorRgba::from_rgba8(68, 64, 56, 255),
                ColorRgba::from_rgba8(116, 112, 102, 255),
            )
        } else if selected {
            (
                ColorRgba::from_rgba8(60, 139, 132, 255),
                ColorRgba::from_rgba8(34, 86, 82, 255),
                ColorRgba::from_rgba8(223, 194, 134, 255),
                ColorRgba::IVORY,
            )
        } else if hovered {
            (
                ColorRgba::from_rgba8(82, 65, 34, 255),
                ColorRgba::from_rgba8(48, 39, 24, 255),
                ColorRgba::from_rgba8(223, 194, 134, 255),
                ColorRgba::WHITE,
            )
        } else {
            (
                ColorRgba::from_rgba8(38, 48, 54, 255),
                ColorRgba::from_rgba8(24, 32, 37, 255),
                ColorRgba::from_rgba8(117, 90, 49, 255),
                ColorRgba::IVORY,
            )
        };

        out.push(UiPrimitive::sdf_panel(rect, top_c, bot_c, border_c, s.stroke_px(1.0)).with_style(s.px(2.0), enabled, 0.0));

        if !label.is_empty() {
            let fsz = s.text_px(font_size);
            let (tw, _) = self.text.measure(label, FontRole::Ui, fsz, rect.w);
            let tx = rect.x + (rect.w - tw).max(4.0) * 0.5;
            let ty = rect.y + (rect.h - fsz * 1.15) * 0.5;
            self.text.emit_text(out, label, UiRect::new(tx, ty, rect.w, 0.0), (FontRole::Ui, fsz), text_c, false);
        }

        self.input.hit_regions.push(HitRegion {
            id: id.to_string(),
            rect,
            action: if enabled { action } else { None },
            tooltip,
            scroll_container_id: None,
            slider_country_id: None,
        });
    }

    fn emit_close_x(&self, out: &mut Vec<UiPrimitive>, rect: UiRect, color: ColorRgba) {
        let s = self.scale;
        let cx = rect.x + rect.w * 0.5;
        let cy = rect.y + rect.h * 0.5;
        let d = rect.w.min(rect.h) * 0.24;
        // Два перекрещенных штриха через мелкие SDF-квадраты по диагонали (0 зависимости от шрифта).
        let steps = 5;
        let thick = s.stroke_px(1.8);
        for i in -steps..=steps {
            let t = i as f32 / steps as f32;
            out.push(UiPrimitive::sdf_panel(UiRect::new(cx + t * d - thick * 0.5, cy + t * d - thick * 0.5, thick, thick), color, color, ColorRgba::TRANSPARENT, 0.0).with_style(0.0, false, 0.0));
            out.push(UiPrimitive::sdf_panel(UiRect::new(cx + t * d - thick * 0.5, cy - t * d - thick * 0.5, thick, thick), color, color, ColorRgba::TRANSPARENT, 0.0).with_style(0.0, false, 0.0));
        }
    }

    fn draw_medallion(&mut self, out: &mut Vec<UiPrimitive>, snap: &UiSnapshot) {
        let s = self.scale;
        let med_rect = UiRect::new(s.px(8.0), s.px(3.0), s.px(82.0), s.px(86.0));
        self.input.blocking_rects.push(med_rect);
        out.push(UiPrimitive::coat_of_arms(
            med_rect.shrink(s.px(12.0)),
            snap.country_id,
            snap.country_color,
            true,
        ));
        out.push(UiPrimitive::sprite(
            med_rect,
            "gfx/ui/frames/medallion_frame.png".to_string(),
            ColorRgba::WHITE,
            false,
        ));
        self.input.hit_regions.push(HitRegion {
            id: "cmd:toggle_country_picker".to_string(),
            rect: med_rect,
            action: None,
            tooltip: Some(TooltipTarget::Simple(
                snap.country_name.clone(),
                "Кликните для выбора активной державы".to_string(),
            )),
            scroll_container_id: None,
            slider_country_id: None,
        });
    }

    fn draw_top_bar(&mut self, out: &mut Vec<UiPrimitive>, b: &LayoutBoundsReport, snap: &UiSnapshot) {
        let s = self.scale;
        let bar = b.top_bar;
        self.emit_panel(out, bar, false);

        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let bronze = self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255));
        let sec = self.style_color("text_secondary", ColorRgba::from_rgba8(169, 164, 151, 255));
        let jade = self.style_color("jade", ColorRgba::from_rgba8(92, 194, 138, 255));
        let ruby = self.style_color("ruby", ColorRgba::from_rgba8(212, 91, 91, 255));

        let name_x = bar.x + s.px(98.0);
        self.text.emit_text(out, &snap.country_name, UiRect::new(name_x, bar.y + s.px(8.0), s.px(160.0), 0.0), (FontRole::Display, s.text_px(17.5)), ivory, true);
        self.text.emit_text(out, &format!("Пров.: {} • Налог {}%", snap.province_count, (snap.tax_rate_raw * 100) / 10_000), UiRect::new(name_x, bar.y + s.px(32.0), s.px(160.0), 0.0), (FontRole::Ui, s.text_px(11.0)), sec, false);

        let right_med_w = s.px(346.0);
        let mut cur_x = name_x + s.px(148.0);
        let limit_x = bar.x + bar.w - right_med_w - s.px(10.0);

        // Казна.
        let tr_w = s.px(128.0);
        if cur_x + tr_w <= limit_x {
            let r = UiRect::new(cur_x, bar.y + s.px(8.0), tr_w, s.px(42.0));
            out.push(UiPrimitive::sdf_panel(r, ColorRgba::from_rgba8(24, 34, 39, 255), ColorRgba::from_rgba8(16, 22, 26, 255), bronze, s.stroke_px(1.0)).with_style(s.px(2.0), true, 0.0));
            out.push(UiPrimitive::sprite(
                UiRect::new(r.x + s.px(5.0), r.y + s.px(5.0), s.px(32.0), s.px(32.0)),
                "gfx/ui/icons/treasury.png".to_string(),
                ColorRgba::WHITE,
                false,
            ));
            self.text.emit_text(out, &format_clean(snap.treasury_raw), UiRect::new(r.x + s.px(41.0), r.y + s.px(6.0), s.px(80.0), 0.0), (FontRole::Mono, s.text_px(13.0)), ivory, false);
            let nc = if snap.net_treasury_delta_raw > 0 {
                jade
            } else if snap.net_treasury_delta_raw < 0 {
                ruby
            } else {
                sec
            };
            self.text.emit_text(out, &format!("{}/м", format_signed_clean(snap.net_treasury_delta_raw)), UiRect::new(r.x + s.px(41.0), r.y + s.px(23.0), s.px(80.0), 0.0), (FontRole::Ui, s.text_px(11.0)), nc, false);
            self.input.hit_regions.push(HitRegion {
                id: "cmd:toggle_tab:country".to_string(),
                rect: r,
                action: None,
                tooltip: Some(TooltipTarget::Treasury),
                scroll_container_id: None,
                slider_country_id: None,
            });
            cur_x += tr_w + s.px(5.0);
        }

        // Население.
        let pop_w = s.px(112.0);
        if cur_x + pop_w <= limit_x {
            let r = UiRect::new(cur_x, bar.y + s.px(8.0), pop_w, s.px(42.0));
            out.push(UiPrimitive::sdf_panel(r, ColorRgba::from_rgba8(24, 34, 39, 255), ColorRgba::from_rgba8(16, 22, 26, 255), bronze, s.stroke_px(1.0)).with_style(s.px(2.0), true, 0.0));
            out.push(UiPrimitive::sprite(
                UiRect::new(r.x + s.px(5.0), r.y + s.px(5.0), s.px(32.0), s.px(32.0)),
                "gfx/ui/icons/population.png".to_string(),
                ColorRgba::WHITE,
                false,
            ));
            self.text.emit_text(out, &format_compact_pop(snap.total_population), UiRect::new(r.x + s.px(41.0), r.y + s.px(6.0), s.px(70.0), 0.0), (FontRole::Ui, s.text_px(12.0)), ivory, false);
            self.text.emit_text(out, "Население", UiRect::new(r.x + s.px(41.0), r.y + s.px(23.0), s.px(70.0), 0.0), (FontRole::Ui, s.text_px(10.0)), sec, false);
            self.input.hit_regions.push(HitRegion {
                id: "cmd:toggle_tab:population".to_string(),
                rect: r,
                action: None,
                tooltip: Some(TooltipTarget::Population),
                scroll_container_id: None,
                slider_country_id: None,
            });
            cur_x += pop_w + s.px(5.0);
        }

        // Товары (с лимитом и +N переливом).
        let gw = s.px(88.0);
        let max_show = if s.is_compact() { 2 } else { snap.max_pinned_goods };
        let mut shown = 0usize;
        for (idx, g) in snap.pinned_goods().iter().take(max_show).enumerate() {
            let reserve_more = if snap.goods.len() > shown + 1 { s.px(38.0) } else { 0.0 };
            if cur_x + gw + reserve_more + s.px(214.0) > limit_x {
                break;
            }
            let r = UiRect::new(cur_x, bar.y + s.px(8.0), gw, s.px(42.0));
            out.push(UiPrimitive::sdf_panel(r, ColorRgba::from_rgba8(24, 34, 39, 255), ColorRgba::from_rgba8(16, 22, 26, 255), bronze, s.stroke_px(1.0)).with_style(s.px(2.0), true, 0.0));
            let icon_src = self.resolve_good_icon(&g.id, &g.icon_path);
            out.push(UiPrimitive::sprite(
                UiRect::new(r.x + s.px(4.0), r.y + s.px(5.0), s.px(24.0), s.px(24.0)),
                icon_src,
                ColorRgba::WHITE,
                false,
            ));
            self.text.emit_text(out, &format_clean(g.amount_raw), UiRect::new(r.x + s.px(38.0), r.y + s.px(6.0), s.px(48.0), 0.0), (FontRole::Mono, s.text_px(12.0)), ivory, false);
            let dc = if g.net_delta_raw > 0 {
                jade
            } else if g.net_delta_raw < 0 {
                ruby
            } else {
                sec
            };
            self.text.emit_text(out, &format_signed_clean(g.net_delta_raw), UiRect::new(r.x + s.px(38.0), r.y + s.px(23.0), s.px(48.0), 0.0), (FontRole::Ui, s.text_px(10.5)), dc, false);
            self.input.hit_regions.push(HitRegion {
                id: format!("cmd:open_tab:economy:{idx}"),
                rect: r,
                action: None,
                tooltip: Some(TooltipTarget::Good(idx)),
                scroll_container_id: None,
                slider_country_id: None,
            });
            cur_x += gw + s.px(5.0);
            shown += 1;
        }

        let rem = snap.goods.len().saturating_sub(shown);
        if rem > 0 && cur_x + s.px(36.0) <= limit_x {
            let r = UiRect::new(cur_x, bar.y + s.px(14.0), s.px(34.0), s.px(28.0));
            self.emit_button(out, "cmd:open_tab:economy_more", r, (&format!("+{rem}"), 12.0), (true, false), (None, Some(TooltipTarget::Simple(
                    "Все товары".to_string(),
                    "Открыть вкладку «Экономика»".to_string(),
                ))));
            cur_x += s.px(39.0);
        }

        // Стабильность державы.
        let gauge_w = s.px(214.0);
        if let Some(g) = snap.gauges.first()
            && cur_x + gauge_w <= limit_x
        {
            let r = UiRect::new(cur_x, bar.y + s.px(8.0), gauge_w, s.px(42.0));
            out.push(UiPrimitive::sdf_panel(r, ColorRgba::from_rgba8(24, 34, 39, 255), ColorRgba::from_rgba8(16, 22, 26, 255), bronze, s.stroke_px(1.0)).with_style(s.px(2.0), true, 0.0));
            self.text.emit_text(out, &format!("{} {}", g.name_ru, format_clean(g.value_raw)), UiRect::new(r.x + s.px(8.0), r.y + s.px(5.0), gauge_w - s.px(48.0), 0.0), (FontRole::Ui, s.text_px(11.5)), ivory, false);
            let dc = if g.total_drift_raw > 0 {
                jade
            } else if g.total_drift_raw < 0 {
                ruby
            } else {
                sec
            };
            self.text.emit_text(out, &format_signed_clean(g.total_drift_raw), UiRect::new(r.x + r.w - s.px(44.0), r.y + s.px(5.0), s.px(40.0), 0.0), (FontRole::Ui, s.text_px(11.0)), dc, false);
            let span = (g.max_raw - g.min_raw).max(1) as f32;
            let frac = ((g.value_raw - g.min_raw) as f32 / span).clamp(0.0, 1.0);
            let bar_r = UiRect::new(r.x + s.px(8.0), r.y + s.px(26.0), r.w - s.px(16.0), s.px(8.0));
            out.push(UiPrimitive::sdf_panel(bar_r, ColorRgba::from_rgba8(12, 16, 20, 255), ColorRgba::from_rgba8(12, 16, 20, 255), bronze, s.stroke_px(1.0)).with_style(s.px(1.0), false, 0.0));
            if frac > 0.01 {
                out.push(UiPrimitive::sdf_panel(UiRect::new(bar_r.x + 1.0, bar_r.y + 1.0, (bar_r.w - 2.0) * frac, bar_r.h - 2.0), ColorRgba::from_rgba8(223, 194, 134, 255), ColorRgba::from_rgba8(176, 139, 79, 255), ColorRgba::TRANSPARENT, 0.0).with_style(0.0, false, 0.0));
            }
            self.input.hit_regions.push(HitRegion {
                id: "cmd:open_tab:mechanics".to_string(),
                rect: r,
                action: None,
                tooltip: Some(TooltipTarget::Gauge(0)),
                scroll_container_id: None,
                slider_country_id: None,
            });
        }

        // Правый медальон Даты и Скорости.
        let med = UiRect::new(
            bar.x + bar.w - right_med_w - s.px(6.0),
            bar.y + s.px(7.0),
            right_med_w,
            s.px(44.0),
        );
        out.push(UiPrimitive::sdf_panel(med, ColorRgba::from_rgba8(24, 34, 39, 255), ColorRgba::from_rgba8(16, 22, 26, 255), bronze, s.stroke_px(1.0)).with_style(s.px(2.0), true, 0.0));
        let clock = format!("{:02}:{:02}", snap.sim_minute / 60, snap.sim_minute % 60);
        self.text.emit_text(out, &clock, UiRect::new(med.x + s.px(10.0), med.y + s.px(2.0), s.px(126.0), 0.0), (FontRole::Ui, s.text_px(18.0)), ColorRgba::from_rgba8(238, 204, 139, 255), false);
        self.text.emit_text(out, &format_game_date(snap.day), UiRect::new(med.x + s.px(10.0), med.y + s.px(25.0), s.px(130.0), 0.0), (FontRole::Ui, s.text_px(11.0)), ivory, false);

        let pause_r = UiRect::new(med.x + s.px(142.0), med.y + s.px(9.0), s.px(24.0), s.px(26.0));
        self.emit_button(out, "btn_pause", pause_r, ("||", 11.0), (true, snap.paused), (Some(UiAction::SetPaused(true)), Some(TooltipTarget::Simple("Пауза".to_string(), "Пробел (Space)".to_string()))));
        let play_r = UiRect::new(med.x + s.px(169.0), med.y + s.px(9.0), s.px(24.0), s.px(26.0));
        self.emit_button(out, "btn_play", play_r, ("", 11.0), (true, !snap.paused), (Some(UiAction::SetPaused(false)), Some(TooltipTarget::Simple("Пуск".to_string(), "Пробел (Space)".to_string()))));
        // Векторный треугольник Play.
        let pcx = play_r.x + play_r.w * 0.5;
        let pcy = play_r.y + play_r.h * 0.5;
        for step in 0..4 {
            let x = pcx - s.px(3.0) + step as f32 * s.px(2.0);
            let h = (4 - step) as f32 * s.px(2.4);
            out.push(UiPrimitive::sdf_panel(UiRect::new(x, pcy - h * 0.5, s.px(2.0), h), ivory, ivory, ColorRgba::TRANSPARENT, 0.0).with_style(0.0, false, 0.0));
        }

        // 5 ступеней скорости.
        for sp in 1..=5u8 {
            let sx = med.x + s.px(198.0) + (sp as f32 - 1.0) * s.px(11.0);
            let hit_r = UiRect::new(sx, med.y + s.px(8.0), s.px(9.0), s.px(28.0));
            let bh = s.px(6.0 + sp as f32 * 3.0);
            let bar_r = UiRect::new(sx + 1.0, med.y + med.h - s.px(9.0) - bh, s.px(7.0), bh);
            let active = sp <= snap.speed;
            let fill = if active {
                if snap.paused {
                    ColorRgba::from_rgba8(142, 110, 48, 255)
                } else {
                    ColorRgba::from_rgba8(223, 194, 134, 255)
                }
            } else {
                ColorRgba::from_rgba8(14, 18, 22, 255)
            };
            out.push(UiPrimitive::sdf_panel(bar_r, fill, fill, bronze, s.stroke_px(1.0)).with_style(0.0, false, 0.0));
            self.input.hit_regions.push(HitRegion {
                id: format!("btn_speed_{sp}"),
                rect: hit_r,
                action: Some(UiAction::SetSpeed(sp)),
                tooltip: Some(TooltipTarget::Simple(
                    format!("Скорость x{sp}"),
                    format!("Клавиша {sp}"),
                )),
                scroll_container_id: None,
                slider_country_id: None,
            });
        }

        // Кнопка Редактор.
        let ed_r = UiRect::new(med.x + med.w - s.px(88.0), med.y + s.px(8.0), s.px(82.0), s.px(28.0));
        self.emit_button(out, "btn_to_editor", ed_r, ("", 11.0), (true, false), (Some(UiAction::SwitchToEditor), Some(TooltipTarget::Simple("Режим редактора".to_string(), "Клавиша F10".to_string()))));
        out.push(UiPrimitive::sprite(
            UiRect::new(ed_r.x + s.px(4.0), ed_r.y + s.px(4.0), s.px(20.0), s.px(20.0)),
            "gfx/ui/icons/caliper.png".to_string(),
            ColorRgba::WHITE,
            false,
        ));
        self.text.emit_text(out, "Редактор", UiRect::new(ed_r.x + s.px(26.0), ed_r.y + s.px(7.0), s.px(54.0), 0.0), (FontRole::Ui, s.text_px(11.0)), ivory, false);

        // Лента ПАУЗА по центру под топ-баром.
        if snap.paused {
            let rw = s.px(216.0);
            let rh = s.px(38.0);
            let rr = UiRect::new((s.viewport_w - rw) * 0.5, bar.h + s.px(2.0), rw, rh);
            self.input.blocking_rects.push(rr);
            out.push(UiPrimitive::sdf_panel(rr.shrink(s.px(6.0)), ColorRgba::from_rgba8(112, 26, 32, 240), ColorRgba::from_rgba8(82, 18, 22, 240), ColorRgba::TRANSPARENT, 0.0).with_style(s.px(2.0), false, 0.0));
            out.push(UiPrimitive::sprite(
                rr,
                "gfx/ui/frames/ribbon_crest.png".to_string(),
                ColorRgba::from_rgba8(220, 165, 165, 255),
                false,
            ));
            let (tw, _) = self.text.measure("ПАУЗА", FontRole::Display, s.text_px(15.0), rw);
            self.text.emit_text(out, "ПАУЗА", UiRect::new(rr.x + (rr.w - tw) * 0.5, rr.y + s.px(9.0), rw, 0.0), (FontRole::Display, s.text_px(15.0)), ColorRgba::from_rgba8(232, 201, 126, 255), true);
        }
    }

    fn draw_alerts(&mut self, out: &mut Vec<UiPrimitive>, b: &LayoutBoundsReport, snap: &UiSnapshot) {
        let Some(ar) = b.alerts else { return };
        let s = self.scale;
        self.input.blocking_rects.push(ar);

        for (i, alert) in snap.alerts.iter().enumerate() {
            let r = UiRect::new(ar.x + i as f32 * s.px(40.0), ar.y, s.px(34.0), s.px(36.0));
            let (bg, border) = match alert.severity {
                UiAlertSeverity::Critical => (
                    ColorRgba::from_rgba8(92, 26, 30, 255),
                    ColorRgba::from_rgba8(212, 91, 91, 255),
                ),
                UiAlertSeverity::Warning => (
                    ColorRgba::from_rgba8(84, 58, 22, 255),
                    ColorRgba::from_rgba8(221, 161, 72, 255),
                ),
                UiAlertSeverity::Info => (
                    ColorRgba::from_rgba8(24, 56, 82, 255),
                    ColorRgba::from_rgba8(89, 171, 162, 255),
                ),
            };
            out.push(UiPrimitive::sdf_panel(r, bg, bg, border, s.stroke_px(1.5)).with_style(s.px(3.0), true, 0.0));
            out.push(UiPrimitive::sprite(
                UiRect::new(r.x + s.px(6.0), r.y + s.px(7.0), s.px(22.0), s.px(22.0)),
                alert.icon_path.clone(),
                ColorRgba::WHITE,
                false,
            ));
            if alert.count > 1 {
                let badge = UiRect::new(r.x + r.w - s.px(13.0), r.y - s.px(2.0), s.px(15.0), s.px(15.0));
                out.push(UiPrimitive::sdf_panel(badge, ColorRgba::from_rgba8(18, 25, 28, 255), ColorRgba::from_rgba8(18, 25, 28, 255), border, s.stroke_px(1.0)).with_style(s.px(7.0), false, 0.0));
                self.text.emit_text(out, &format!("{}", alert.count), UiRect::new(badge.x + s.px(4.0), badge.y + s.px(1.0), s.px(14.0), 0.0), (FontRole::Ui, s.text_px(9.5)), ColorRgba::IVORY, false);
            }
            let id = match alert.target_tab {
                Some(UiDrawerTab::Country) => format!("cmd:open_tab:country:al{i}"),
                Some(UiDrawerTab::Mechanics) => format!("cmd:open_tab:mechanics:al{i}"),
                Some(UiDrawerTab::Economy) => format!("cmd:open_tab:economy:al{i}"),
                Some(UiDrawerTab::Population) => format!("cmd:open_tab:population:al{i}"),
                Some(UiDrawerTab::Journal) => format!("cmd:open_tab:journal:al{i}"),
                None => format!("alert_{i}"),
            };
            let act = alert
                .focus_province
                .map(|(pid, x, z)| UiAction::FocusProvince { id: pid, x, z });
            self.input.hit_regions.push(HitRegion {
                id,
                rect: r,
                action: act,
                tooltip: Some(TooltipTarget::Alert(i)),
                scroll_container_id: None,
                slider_country_id: None,
            });
        }
    }

    fn draw_left_rail(&mut self, out: &mut Vec<UiPrimitive>, b: &LayoutBoundsReport) {
        let s = self.scale;
        let rail = b.left_rail;
        self.emit_panel(out, rail, false);

        let tabs = [
            (UiDrawerTab::Country, "country", "gfx/ui/icons/crown.png", "Держава"),
            (UiDrawerTab::Mechanics, "mechanics", "gfx/ui/icons/seal.png", "Механики и Указы"),
            (UiDrawerTab::Economy, "economy", "gfx/ui/icons/treasury.png", "Экономика"),
            (UiDrawerTab::Population, "population", "gfx/ui/icons/population.png", "Население"),
            (UiDrawerTab::Journal, "journal", "gfx/ui/icons/book.png", "Журнал и земли"),
        ];
        let btn_sz = s.px(48.0);
        for (i, (tab, key, icon, label)) in tabs.iter().enumerate() {
            let br = UiRect::new(
                rail.x + s.px(4.0),
                rail.y + s.px(6.0) + i as f32 * (btn_sz + s.px(6.0)),
                btn_sz,
                btn_sz,
            );
            let active = self.active_tab == Some(*tab);
            self.emit_button(out, &format!("cmd:toggle_tab:{key}"), br, ("", 12.0), (true, active), (None, Some(TooltipTarget::Simple((*label).to_string(), "Открыть/закрыть вкладку".to_string()))));
            out.push(UiPrimitive::sprite(
                br.shrink(s.px(5.0)),
                (*icon).to_string(),
                ColorRgba::WHITE,
                false,
            ));
        }
    }

    fn draw_drawer(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        batches: &mut Vec<UiDrawBatch>,
        dr: UiRect,
        tab: UiDrawerTab,
        snap: &UiSnapshot,
    ) {
        let s = self.scale;
        self.emit_panel(out, dr, true);

        let title = match tab {
            UiDrawerTab::Country => "Держава",
            UiDrawerTab::Mechanics => "Механики и Указы",
            UiDrawerTab::Economy => "Экономика и ресурсы",
            UiDrawerTab::Population => "Население державы",
            UiDrawerTab::Journal => "Журнал и провинции",
        };
        let hdr = UiRect::new(dr.x + s.px(14.0), dr.y + s.px(8.0), dr.w - s.px(28.0), s.px(38.0));
        self.emit_header(out, hdr, title, 16.5);

        let close_r = UiRect::new(hdr.x + hdr.w - s.px(26.0), hdr.y + s.px(8.0), s.px(22.0), s.px(22.0));
        self.emit_button(out, "cmd:close_drawer", close_r, ("", 11.0), (true, false), (None, None));
        self.emit_close_x(out, close_r, ColorRgba::IVORY);

        let body = UiRect::new(
            dr.x + s.px(16.0),
            hdr.y + hdr.h + s.px(8.0),
            dr.w - s.px(32.0),
            dr.h - s.px(62.0),
        );
        let scroll_id = format!("scroll_drawer_{tab:?}");
        let scroll_y = self.input.scroll_of(&scroll_id);
        let mut inner_prims = Vec::new();
        let mut y = body.y - scroll_y;
        let x = body.x;
        let w = body.w - s.px(10.0);

        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let bronze = self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255));
        let sec = self.style_color("text_secondary", ColorRgba::from_rgba8(169, 164, 151, 255));
        let jade = self.style_color("jade", ColorRgba::from_rgba8(92, 194, 138, 255));
        let ruby = self.style_color("ruby", ColorRgba::from_rgba8(212, 91, 91, 255));
        let turq = self.style_color("turquoise", ColorRgba::from_rgba8(60, 139, 132, 255));

        match tab {
            UiDrawerTab::Country => {
                inner_prims.push(UiPrimitive::coat_of_arms(
                    UiRect::new(x, y, s.px(44.0), s.px(50.0)),
                    snap.country_id,
                    snap.country_color,
                    false,
                ));
                self.text.emit_text(&mut inner_prims, &snap.country_name, UiRect::new(x + s.px(54.0), y + s.px(2.0), w - s.px(54.0), 0.0), (FontRole::Display, s.text_px(16.5)), ivory, true);
                self.text.emit_text(&mut inner_prims, &format!("Провинций: {} • Население: {}", snap.province_count, format_compact_pop(snap.total_population)), UiRect::new(x + s.px(54.0), y + s.px(24.0), w - s.px(54.0), 0.0), (FontRole::Ui, s.text_px(11.5)), sec, false);
                self.text.emit_text(&mut inner_prims, &format!("Казна: {} ({}/м)", format_clean(snap.treasury_raw), format_signed_clean(snap.net_treasury_delta_raw)), UiRect::new(x + s.px(54.0), y + s.px(40.0), w - s.px(54.0), 0.0), (FontRole::Ui, s.text_px(12.0)), ColorRgba::from_rgba8(223, 194, 134, 255), false);
                y += s.px(60.0);

                inner_prims.push(UiPrimitive::slice_3h(UiRect::new(x, y, w, s.px(14.0)), "gfx/ui/frames/divider_ornate.png".to_string(), 0.14, 0.09, ColorRgba::WHITE));
                y += s.px(18.0);

                // Блок налога + кастомный слайдер.
                let tax_box = UiRect::new(x, y, w, s.px(74.0));
                inner_prims.push(UiPrimitive::sdf_panel(tax_box, ColorRgba::from_rgba8(18, 24, 30, 220), ColorRgba::from_rgba8(14, 19, 24, 220), bronze, s.stroke_px(1.0)).with_style(s.px(2.0), false, 0.0));
                self.text.emit_text(&mut inner_prims, "Налоговая ставка державы", UiRect::new(tax_box.x + s.px(10.0), tax_box.y + s.px(8.0), w - s.px(60.0), 0.0), (FontRole::Display, s.text_px(13.5)), ivory, false);
                self.text.emit_text(&mut inner_prims, &format!("{}%", (snap.tax_rate_raw * 100) / 10_000), UiRect::new(tax_box.x + tax_box.w - s.px(42.0), tax_box.y + s.px(8.0), s.px(36.0), 0.0), (FontRole::Mono, s.text_px(13.0)), ColorRgba::from_rgba8(223, 194, 134, 255), false);

                let track = UiRect::new(tax_box.x + s.px(10.0), tax_box.y + s.px(34.0), tax_box.w - s.px(20.0), s.px(8.0));
                let max_r = snap.max_tax_rate_raw.max(10_000);
                let frac = (snap.tax_rate_raw as f32 / max_r as f32).clamp(0.0, 1.0);
                inner_prims.push(UiPrimitive::sdf_panel(track, ColorRgba::from_rgba8(10, 14, 18, 255), ColorRgba::from_rgba8(10, 14, 18, 255), bronze, s.stroke_px(1.0)).with_style(s.px(2.0), false, 0.0));
                if frac > 0.01 {
                    inner_prims.push(UiPrimitive::sdf_panel(UiRect::new(track.x + 1.0, track.y + 1.0, (track.w - 2.0) * frac, track.h - 2.0), turq, turq, ColorRgba::TRANSPARENT, 0.0).with_style(0.0, false, 0.0));
                }
                let thumb_x = track.x + track.w * frac;
                inner_prims.push(UiPrimitive::sdf_panel(UiRect::new(thumb_x - s.px(6.0), track.y - s.px(3.0), s.px(12.0), s.px(14.0)), ColorRgba::from_rgba8(223, 194, 134, 255), bronze, ColorRgba::from_rgba8(10, 13, 18, 255), s.stroke_px(1.0)).with_style(s.px(2.0), false, 0.0));
                self.input.hit_regions.push(HitRegion {
                    id: "slider_tax".to_string(),
                    rect: UiRect::new(track.x, track.y - s.px(8.0), track.w, s.px(24.0)),
                    action: None,
                    tooltip: None,
                    scroll_container_id: None,
                    slider_country_id: Some((snap.country_id, max_r)),
                });

                self.text.emit_text(&mut inner_prims, &format!("Налоги: {}/м", format_signed_clean(snap.monthly_tax_income_raw)), UiRect::new(tax_box.x + s.px(10.0), tax_box.y + s.px(50.0), w * 0.5, 0.0), (FontRole::Ui, s.text_px(11.5)), jade, false);
                let up_col = if snap.monthly_upkeep_raw > 0 { ruby } else { sec };
                self.text.emit_text(&mut inner_prims, &format!("Содержание: {}/м", format_signed_clean(-snap.monthly_upkeep_raw)), UiRect::new(tax_box.x + s.px(130.0), tax_box.y + s.px(50.0), w * 0.5, 0.0), (FontRole::Ui, s.text_px(11.5)), up_col, false);
                y += s.px(82.0);

                inner_prims.push(UiPrimitive::slice_3h(UiRect::new(x, y, w, s.px(14.0)), "gfx/ui/frames/divider_ornate.png".to_string(), 0.14, 0.09, ColorRgba::WHITE));
                y += s.px(18.0);

                self.text.emit_text(&mut inner_prims, "Сводка модификаторов", UiRect::new(x, y, w, 0.0), (FontRole::Display, s.text_px(13.5)), ivory, false);
                y += s.px(22.0);
                let pills = [
                    format!("Налог: {}", format_signed_percent(snap.tax_income_mult_raw)),
                    format!("Рост Попов: {}", format_signed_percent(snap.pop_growth_mult_raw)),
                    format!("Дрейф: {}", format_signed_clean(snap.stability_drift_raw)),
                ];
                let pw = (w - s.px(8.0)) / 3.0;
                for (pi, ptxt) in pills.iter().enumerate() {
                    let pr = UiRect::new(x + pi as f32 * (pw + s.px(4.0)), y, pw, s.px(24.0));
                    inner_prims.push(UiPrimitive::sdf_panel(pr, ColorRgba::from_rgba8(18, 24, 30, 220), ColorRgba::from_rgba8(14, 19, 24, 220), bronze, s.stroke_px(1.0)).with_style(s.px(2.0), false, 0.0));
                    self.text.emit_text(&mut inner_prims, ptxt, UiRect::new(pr.x + s.px(6.0), pr.y + s.px(5.0), pr.w - s.px(8.0), 0.0), (FontRole::Ui, s.text_px(11.0)), jade, false);
                }
                y += s.px(32.0);

                self.text.emit_text(&mut inner_prims, "Активные модификаторы", UiRect::new(x, y, w, 0.0), (FontRole::Display, s.text_px(13.5)), ivory, false);
                y += s.px(22.0);
                for m in &snap.active_modifiers {
                    let eff_row = s.text_px(18.0);
                    let mh = s.text_px(30.0) + m.effects.len() as f32 * eff_row;
                    let mr = UiRect::new(x, y, w, mh);
                    inner_prims.push(UiPrimitive::sdf_panel(mr, ColorRgba::from_rgba8(18, 24, 30, 220), ColorRgba::from_rgba8(14, 19, 24, 220), bronze, s.stroke_px(1.0)).with_style(s.px(2.0), false, 0.0));
                    let dur = m.days_remaining.map(|d| format!("({d} дн.)")).unwrap_or_else(|| format!("— {}", m.source_ru));
                    self.text.emit_text(&mut inner_prims, &format!("{} {}", m.name_ru, dur), UiRect::new(mr.x + s.px(8.0), mr.y + s.px(6.0), w - s.px(16.0), 0.0), (FontRole::Ui, s.text_px(12.0)), ColorRgba::from_rgba8(223, 194, 134, 255), false);
                    for (ei, (en, ev)) in m.effects.iter().enumerate() {
                        let vs = if en.contains("Дрейф") { format_signed_clean(*ev) } else { format_signed_percent(*ev) };
                        let ec = if *ev >= 0 { jade } else { ruby };
                        self.text.emit_text(&mut inner_prims, &format!("• {en}: {vs}"), UiRect::new(mr.x + s.px(12.0), mr.y + s.text_px(26.0) + ei as f32 * eff_row, w - s.px(20.0), 0.0), (FontRole::Ui, s.text_px(11.5)), ec, false);
                    }
                    y += mh + s.px(6.0);
                }
            }
            UiDrawerTab::Mechanics => {
                for g in &snap.gauges {
                    let gh = s.text_px(56.0);
                    let gr = UiRect::new(x, y, w, gh);
                    inner_prims.push(UiPrimitive::sdf_panel(gr, ColorRgba::from_rgba8(18, 24, 30, 220), ColorRgba::from_rgba8(14, 19, 24, 220), bronze, s.stroke_px(1.0)).with_style(s.px(2.0), false, 0.0));
                    self.text.emit_text(&mut inner_prims, &g.name_ru, UiRect::new(gr.x + s.px(10.0), gr.y + s.px(8.0), w * 0.6, 0.0), (FontRole::Display, s.text_px(14.0)), ivory, false);
                    self.text.emit_text(&mut inner_prims, &format!("{} ({}/м)", format_clean(g.value_raw), format_signed_clean(g.total_drift_raw)), UiRect::new(gr.x + gr.w - s.px(120.0), gr.y + s.px(8.0), s.px(112.0), 0.0), (FontRole::Mono, s.text_px(12.0)), ColorRgba::from_rgba8(223, 194, 134, 255), false);

                    let span = (g.max_raw - g.min_raw).max(1) as f32;
                    let frac = ((g.value_raw - g.min_raw) as f32 / span).clamp(0.0, 1.0);
                    let bar = UiRect::new(gr.x + s.px(10.0), gr.y + s.text_px(32.0), gr.w - s.px(20.0), s.px(12.0));
                    inner_prims.push(UiPrimitive::sdf_panel(bar, ColorRgba::from_rgba8(10, 14, 18, 255), ColorRgba::from_rgba8(10, 14, 18, 255), bronze, s.stroke_px(1.0)).with_style(s.px(1.0), false, 0.0));
                    if frac > 0.01 {
                        inner_prims.push(UiPrimitive::sdf_panel(UiRect::new(bar.x + 1.0, bar.y + 1.0, (bar.w - 2.0) * frac, bar.h - 2.0), ColorRgba::from_rgba8(223, 194, 134, 255), bronze, ColorRgba::TRANSPARENT, 0.0).with_style(0.0, false, 0.0));
                    }
                    y += gh + s.px(8.0);
                    for d in &g.actions {
                        y = self.emit_decree_card(&mut inner_prims, x, y, w, snap.country_id, d);
                    }
                }

                // Накопленные спецресурсы Pool.
                for (pi, p) in snap.pools.iter().enumerate() {
                    let ph = s.text_px(56.0);
                    let pr = UiRect::new(x, y, w, ph);
                    inner_prims.push(UiPrimitive::sdf_panel(pr, ColorRgba::from_rgba8(18, 24, 30, 220), ColorRgba::from_rgba8(14, 19, 24, 220), bronze, s.stroke_px(1.0)).with_style(s.px(2.0), false, 0.0));
                    self.text.emit_text(&mut inner_prims, &p.name_ru, UiRect::new(pr.x + s.px(10.0), pr.y + s.px(8.0), w * 0.6, 0.0), (FontRole::Display, s.text_px(14.0)), ivory, false);
                    self.text.emit_text(&mut inner_prims, &format!("{} / {} (+{}/м)", format_clean(p.value_raw), format_clean(p.max_raw), format_clean(p.monthly_income_raw)), UiRect::new(pr.x + pr.w - s.px(160.0), pr.y + s.px(8.0), s.px(152.0), 0.0), (FontRole::Mono, s.text_px(12.0)), ColorRgba::from_rgba8(223, 194, 134, 255), false);

                    let span = (p.max_raw - p.min_raw).max(1) as f32;
                    let frac = ((p.value_raw - p.min_raw) as f32 / span).clamp(0.0, 1.0);
                    let bar = UiRect::new(pr.x + s.px(10.0), pr.y + s.text_px(32.0), pr.w - s.px(20.0), s.px(12.0));
                    inner_prims.push(UiPrimitive::sdf_panel(bar, ColorRgba::from_rgba8(10, 14, 18, 255), ColorRgba::from_rgba8(10, 14, 18, 255), bronze, s.stroke_px(1.0)).with_style(s.px(1.0), false, 0.0));
                    if frac > 0.01 {
                        inner_prims.push(UiPrimitive::sdf_panel(UiRect::new(bar.x + 1.0, bar.y + 1.0, (bar.w - 2.0) * frac, bar.h - 2.0), turq, turq, ColorRgba::TRANSPARENT, 0.0).with_style(0.0, false, 0.0));
                    }
                    self.input.hit_regions.push(HitRegion {
                        id: format!("pool_{pi}"),
                        rect: pr,
                        action: None,
                        tooltip: Some(TooltipTarget::Pool(pi)),
                        scroll_container_id: None,
                        slider_country_id: None,
                    });
                    y += ph + s.px(8.0);
                    for d in &p.actions {
                        y = self.emit_decree_card(&mut inner_prims, x, y, w, snap.country_id, d);
                    }
                }

                // Советы фракций Council.
                for (ci, c) in snap.councils.iter().enumerate() {
                    let seat_row = s.text_px(30.0);
                    let ch = s.text_px(38.0) + c.seats.len() as f32 * seat_row;
                    let cr = UiRect::new(x, y, w, ch);
                    inner_prims.push(UiPrimitive::sdf_panel(cr, ColorRgba::from_rgba8(18, 24, 30, 220), ColorRgba::from_rgba8(14, 19, 24, 220), bronze, s.stroke_px(1.0)).with_style(s.px(2.0), false, 0.0));
                    self.text.emit_text(&mut inner_prims, &c.name_ru, UiRect::new(cr.x + s.px(10.0), cr.y + s.px(7.0), w - s.px(20.0), 0.0), (FontRole::Display, s.text_px(14.0)), ivory, false);
                    for (si, seat) in c.seats.iter().enumerate() {
                        let sy = cr.y + s.text_px(30.0) + si as f32 * seat_row;
                        let seat_rect = UiRect::new(cr.x + s.px(6.0), sy, w - s.px(12.0), s.text_px(28.0));
                        let loy_frac = ((seat.loyalty_raw as f32) / 10_000.0).clamp(0.0, 1.0);
                        let loy_col = if loy_frac >= 0.7 { jade } else if loy_frac <= 0.3 { ruby } else { sec };
                        self.text.emit_text(&mut inner_prims, &seat.name_ru, UiRect::new(seat_rect.x + s.px(6.0), seat_rect.y + s.px(5.0), w * 0.45, 0.0), (FontRole::Ui, s.text_px(12.0)), ivory, false);
                        self.text.emit_text(&mut inner_prims, &format!("Влияние {}  •  Лояльность {}", format_clean(seat.influence_raw), format_clean(seat.loyalty_raw)), UiRect::new(seat_rect.x + s.px(6.0) + w * 0.32, seat_rect.y + s.px(6.0), w * 0.5, 0.0), (FontRole::Mono, s.text_px(11.0)), loy_col, false);
                        self.input.hit_regions.push(HitRegion {
                            id: format!("council_{ci}_seat_{si}"),
                            rect: seat_rect,
                            action: None,
                            tooltip: Some(TooltipTarget::CouncilSeat { council: ci, seat: si }),
                            scroll_container_id: None,
                            slider_country_id: None,
                        });
                    }
                    y += ch + s.px(8.0);
                    for d in &c.actions {
                        y = self.emit_decree_card(&mut inner_prims, x, y, w, snap.country_id, d);
                    }
                }

                // Многофазные кризисы Situation.
                for (si, sit) in snap.situations.iter().enumerate() {
                    let sh = s.text_px(64.0);
                    let sr = UiRect::new(x, y, w, sh);
                    inner_prims.push(UiPrimitive::sdf_panel(sr, ColorRgba::from_rgba8(18, 24, 30, 220), ColorRgba::from_rgba8(14, 19, 24, 220), bronze, s.stroke_px(1.0)).with_style(s.px(2.0), false, 0.0));
                    let phase_txt = sit.phase_name.as_deref().unwrap_or("—");
                    let title_col = if sit.active { ivory } else { sec };
                    self.text.emit_text(&mut inner_prims, &format!("{} — {phase_txt}", sit.name_ru), UiRect::new(sr.x + s.px(10.0), sr.y + s.px(7.0), w * 0.7, 0.0), (FontRole::Display, s.text_px(13.5)), title_col, false);
                    let status = if sit.active { format!("{} ({}/м)", format_clean(sit.value_raw), format_signed_clean(sit.drift_raw)) } else { "Завершено".to_string() };
                    self.text.emit_text(&mut inner_prims, &status, UiRect::new(sr.x + sr.w - s.px(150.0), sr.y + s.px(7.0), s.px(142.0), 0.0), (FontRole::Mono, s.text_px(11.5)), ColorRgba::from_rgba8(223, 194, 134, 255), false);

                    let span = (sit.max_raw - sit.min_raw).max(1) as f32;
                    let frac = ((sit.value_raw - sit.min_raw) as f32 / span).clamp(0.0, 1.0);
                    let bar = UiRect::new(sr.x + s.px(10.0), sr.y + s.text_px(30.0), sr.w - s.px(20.0), s.px(12.0));
                    inner_prims.push(UiPrimitive::sdf_panel(bar, ColorRgba::from_rgba8(10, 14, 18, 255), ColorRgba::from_rgba8(10, 14, 18, 255), bronze, s.stroke_px(1.0)).with_style(s.px(1.0), false, 0.0));
                    if frac > 0.01 {
                        inner_prims.push(UiPrimitive::sdf_panel(UiRect::new(bar.x + 1.0, bar.y + 1.0, (bar.w - 2.0) * frac, bar.h - 2.0), ruby, ruby, ColorRgba::TRANSPARENT, 0.0).with_style(0.0, false, 0.0));
                    }
                    // Деления фаз на полосе прогресса.
                    for phase in &sit.phases {
                        if phase.is_active {
                            continue;
                        }
                        let px_frac = ((phase.min_raw - sit.min_raw) as f32 / span).clamp(0.0, 1.0);
                        let tick = UiRect::new(bar.x + bar.w * px_frac, bar.y - s.px(2.0), s.stroke_px(1.0), bar.h + s.px(4.0));
                        inner_prims.push(UiPrimitive::sdf_panel(tick, sec, sec, ColorRgba::TRANSPARENT, 0.0).with_style(0.0, false, 0.0));
                    }
                    self.input.hit_regions.push(HitRegion {
                        id: format!("situation_{si}"),
                        rect: sr,
                        action: None,
                        tooltip: Some(TooltipTarget::Situation(si)),
                        scroll_container_id: None,
                        slider_country_id: None,
                    });
                    y += sh + s.px(8.0);
                    for d in &sit.actions {
                        y = self.emit_decree_card(&mut inner_prims, x, y, w, snap.country_id, d);
                    }
                }
                if !snap.decrees.is_empty() {
                    inner_prims.push(UiPrimitive::slice_3h(UiRect::new(x, y, w, s.px(14.0)), "gfx/ui/frames/divider_ornate.png".to_string(), 0.14, 0.09, ColorRgba::WHITE));
                    y += s.px(18.0);
                    self.text.emit_text(&mut inner_prims, "Указы управления", UiRect::new(x, y, w, 0.0), (FontRole::Display, s.text_px(14.5)), ivory, false);
                    y += s.px(22.0);
                    for d in &snap.decrees {
                        y = self.emit_decree_card(&mut inner_prims, x, y, w, snap.country_id, d);
                    }
                }
            }
            UiDrawerTab::Economy => {
                for g in &snap.goods {
                    let gh = s.px(66.0);
                    let gr = UiRect::new(x, y, w, gh);
                    inner_prims.push(UiPrimitive::sdf_panel(gr, ColorRgba::from_rgba8(18, 24, 30, 220), ColorRgba::from_rgba8(14, 19, 24, 220), bronze, s.stroke_px(1.0)).with_style(s.px(2.0), false, 0.0));
                    inner_prims.push(UiPrimitive::sprite(UiRect::new(gr.x + s.px(8.0), gr.y + s.px(8.0), s.px(30.0), s.px(30.0)), g.icon_path.clone(), ColorRgba::WHITE, false));
                    self.text.emit_text(&mut inner_prims, &g.name_ru, UiRect::new(gr.x + s.px(44.0), gr.y + s.px(8.0), w - s.px(130.0), 0.0), (FontRole::Display, s.text_px(14.0)), ivory, false);
                    let nc = if g.net_delta_raw > 0 { jade } else if g.net_delta_raw < 0 { ruby } else { sec };
                    self.text.emit_text(&mut inner_prims, &format!("{} ({}/м)", format_clean(g.amount_raw), format_signed_clean(g.net_delta_raw)), UiRect::new(gr.x + gr.w - s.px(110.0), gr.y + s.px(10.0), s.px(102.0), 0.0), (FontRole::Mono, s.text_px(12.0)), nc, false);
                    self.text.emit_text(&mut inner_prims, &format!("+RGO {}  +Зд. {}  −Зд. {}  −Поп {}", format_clean(g.from_rgo_raw), format_clean(g.from_buildings_raw), format_clean(g.to_buildings_raw), format_clean(g.to_pops_raw)), UiRect::new(gr.x + s.px(10.0), gr.y + s.px(44.0), w - s.px(20.0), 0.0), (FontRole::Ui, s.text_px(10.5)), sec, false);
                    y += gh + s.px(6.0);
                }
            }
            UiDrawerTab::Population => {
                self.text.emit_text(&mut inner_prims, &format!("Всего жителей: {}", format_compact_pop(snap.total_population)), UiRect::new(x, y, w, 0.0), (FontRole::Display, s.text_px(14.5)), ivory, false);
                y += s.px(24.0);
                let seg = UiRect::new(x, y, w, s.px(16.0));
                inner_prims.push(UiPrimitive::sdf_panel(seg, ColorRgba::from_rgba8(10, 14, 18, 255), ColorRgba::from_rgba8(10, 14, 18, 255), bronze, s.stroke_px(1.0)).with_style(s.px(2.0), false, 0.0));
                let tot = snap.total_population.max(1) as f32;
                let mut sx = seg.x + 1.0;
                for p in &snap.pop_strata {
                    let pw = (seg.w - 2.0) * (p.total_size as f32 / tot);
                    if pw > 1.0 {
                        let c = ColorRgba::from_rgba8(p.color[0], p.color[1], p.color[2], 255);
                        inner_prims.push(UiPrimitive::sdf_panel(UiRect::new(sx, seg.y + 1.0, pw, seg.h - 2.0), c, c, ColorRgba::TRANSPARENT, 0.0).with_style(0.0, false, 0.0));
                        sx += pw;
                    }
                }
                y += s.px(24.0);
                for p in &snap.pop_strata {
                    let ph = s.px(52.0);
                    let pr = UiRect::new(x, y, w, ph);
                    inner_prims.push(UiPrimitive::sdf_panel(pr, ColorRgba::from_rgba8(18, 24, 30, 220), ColorRgba::from_rgba8(14, 19, 24, 220), bronze, s.stroke_px(1.0)).with_style(s.px(2.0), false, 0.0));
                    let pct = (p.total_size as f32 / tot) * 100.0;
                    self.text.emit_text(&mut inner_prims, &format!("{} — {} ({pct:.1}%)", p.name_ru, format_compact_pop(p.total_size)), UiRect::new(pr.x + s.px(10.0), pr.y + s.px(6.0), w - s.px(20.0), 0.0), (FontRole::Display, s.text_px(13.0)), ivory, false);
                    let hp = (p.avg_happiness_raw * 100) / 10_000;
                    let lt = (p.avg_literacy_raw * 100) / 10_000;
                    self.text.emit_text(&mut inner_prims, &format!("Счастье: {hp}%  •  Грамотность: {lt}%  •  Вес: {}", format_clean(p.political_weight_raw)), UiRect::new(pr.x + s.px(10.0), pr.y + s.px(28.0), w - s.px(20.0), 0.0), (FontRole::Ui, s.text_px(11.0)), sec, false);
                    y += ph + s.px(6.0);
                }
            }
            UiDrawerTab::Journal => {
                self.text.emit_text(&mut inner_prims, "Хроника событий", UiRect::new(x, y, w, 0.0), (FontRole::Display, s.text_px(14.0)), ivory, false);
                y += s.px(22.0);
                for j in snap.journal.iter().take(10) {
                    self.text.emit_text(&mut inner_prims, &format!("Д.{}: {}", j.day, j.message), UiRect::new(x, y, w, 0.0), (FontRole::Ui, s.text_px(11.5)), ivory, false);
                    y += s.px(18.0);
                }
                inner_prims.push(UiPrimitive::slice_3h(UiRect::new(x, y, w, s.px(14.0)), "gfx/ui/frames/divider_ornate.png".to_string(), 0.14, 0.09, ColorRgba::WHITE));
                y += s.px(18.0);
                self.text.emit_text(&mut inner_prims, &format!("Провинции державы ({})", snap.provinces.len()), UiRect::new(x, y, w, 0.0), (FontRole::Display, s.text_px(14.0)), ivory, false);
                y += s.px(22.0);
                for p in &snap.provinces {
                    let br = UiRect::new(x, y, w, s.px(28.0));
                    self.emit_button(out, &format!("j_prov_{}", p.id), br, (&format!("{} • Налог {} • {}", p.name, format_clean(p.tax_raw), format_compact_pop(p.population)), 11.5), (true, snap.selected_province.as_ref().is_some_and(|sp| sp.id == p.id)), (Some(UiAction::FocusProvince { id: p.id, x: p.center_x, z: p.center_z }), None));
                    y += s.px(32.0);
                }
            }
        }

        let content_h = (y + scroll_y - body.y).max(0.0);
        let max_scroll = (content_h - body.h).max(0.0);
        self.input.scroll_regions.push((scroll_id, body, max_scroll));

        if max_scroll > 1.0 {
            let sb_track = UiRect::new(body.x + body.w - s.px(6.0), body.y, s.px(5.0), body.h);
            out.push(UiPrimitive::sdf_panel(sb_track, ColorRgba::from_rgba8(12, 16, 20, 255), ColorRgba::from_rgba8(12, 16, 20, 255), ColorRgba::TRANSPARENT, 0.0).with_style(s.px(2.0), false, 0.0));
            let thumb_h = (body.h * (body.h / content_h)).max(s.px(24.0));
            let thumb_y = body.y + (scroll_y / max_scroll) * (body.h - thumb_h);
            out.push(UiPrimitive::sdf_panel(UiRect::new(sb_track.x, thumb_y, sb_track.w, thumb_h), bronze, bronze, ColorRgba::TRANSPARENT, 0.0).with_style(s.px(2.0), false, 0.0));
        }

        batches.push(UiDrawBatch {
            scissor: Some([
                body.x.max(0.0) as u32,
                body.y.max(0.0) as u32,
                body.w.max(1.0) as u32,
                body.h.max(1.0) as u32,
            ]),
            primitives: inner_prims,
        });
    }

    fn emit_decree_card(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        x: f32,
        y: f32,
        w: f32,
        country_id: u16,
        d: &crate::snapshot::UiDecree,
    ) -> f32 {
        let s = self.scale;
        let line_h = s.text_px(18.0);
        let h = s.text_px(74.0) + d.effects.len() as f32 * line_h;
        let r = UiRect::new(x, y, w, h);
        let bronze = self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255));
        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let jade = self.style_color("jade", ColorRgba::from_rgba8(92, 194, 138, 255));
        let ruby = self.style_color("ruby", ColorRgba::from_rgba8(212, 91, 91, 255));
        let sec = self.style_color("text_secondary", ColorRgba::from_rgba8(169, 164, 151, 255));

        out.push(UiPrimitive::sdf_panel(r, ColorRgba::from_rgba8(22, 29, 36, 225), ColorRgba::from_rgba8(16, 21, 26, 225), bronze, s.stroke_px(1.0)).with_style(s.px(2.0), true, 0.0));
        out.push(UiPrimitive::sprite(UiRect::new(r.x + s.px(8.0), r.y + s.px(8.0), s.px(32.0), s.px(32.0)), "gfx/ui/icons/seal.png".to_string(), ColorRgba::WHITE, false));
        self.text.emit_text(out, &d.label_ru, UiRect::new(r.x + s.px(46.0), r.y + s.px(10.0), w - s.px(54.0), 0.0), (FontRole::Display, s.text_px(14.0)), ivory, false);

        let cost_txt = if d.cost_parts.is_empty() {
            "бесплатно".to_string()
        } else {
            d.cost_parts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("  ")
        };
        let cost_ok = d.cost_parts.iter().all(|(_, ok)| *ok);
        self.text.emit_text(out, &format!("Цена: {cost_txt}"), UiRect::new(r.x + s.px(10.0), r.y + s.px(42.0), w - s.px(20.0), 0.0), (FontRole::Ui, s.text_px(11.0)), if cost_ok { jade } else { ruby }, false);

        let mut ey = r.y + s.text_px(58.0);
        for eff in &d.effects {
            let ec = match eff.positive {
                Some(true) => jade,
                Some(false) => ruby,
                None => sec,
            };
            self.text.emit_text(out, &format!("• {}", eff.text_ru), UiRect::new(r.x + s.px(10.0), ey, w - s.px(140.0), 0.0), (FontRole::Ui, s.text_px(11.5)), ec, false);
            ey += line_h;
        }

        let btn_lbl = if d.cooldown_days > 0 {
            format!("КД {} дн.", d.cooldown_days)
        } else {
            "Применить".to_string()
        };
        let btn_r = UiRect::new(r.x + r.w - s.px(116.0), r.y + r.h - s.text_px(34.0), s.px(106.0), s.text_px(26.0));
        self.emit_button(out, &format!("decree_{}_{}", d.mechanic_id, d.action_idx), btn_r, (&btn_lbl, 11.5), (d.can_trigger, false), (Some(UiAction::TriggerDecree {
                country_id,
                mechanic_id: d.mechanic_id,
                action_idx: d.action_idx,
            }), None));
        y + h + s.px(6.0)
    }

    fn draw_outliner(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        batches: &mut Vec<UiDrawBatch>,
        b: &LayoutBoundsReport,
        snap: &UiSnapshot,
    ) {
        let s = self.scale;
        let or = b.outliner;
        self.emit_panel(out, or, false);

        let hdr = UiRect::new(or.x + s.px(4.0), or.y + s.px(4.0), or.w - s.px(8.0), s.px(30.0));
        self.emit_header(out, hdr, "Планировщик", 13.5);
        let tog = UiRect::new(hdr.x + hdr.w - s.px(24.0), hdr.y + s.px(4.0), s.px(20.0), s.px(20.0));
        self.emit_button(out, "cmd:toggle_outliner", tog, (if self.outliner_collapsed { "+" } else { "−" }, 13.0), (true, false), (None, None));

        if self.outliner_collapsed {
            return;
        }

        let body = UiRect::new(or.x + s.px(10.0), hdr.y + hdr.h + s.px(10.0), or.w - s.px(20.0), or.h - s.px(52.0));
        let scroll_id = "scroll_outliner".to_string();
        let scroll_y = self.input.scroll_of(&scroll_id);
        let mut inner = Vec::new();
        let mut y = body.y - scroll_y;
        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let bronze = self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255));

        if !snap.gauges.is_empty() {
            self.text.emit_text(&mut inner, "Шкалы", UiRect::new(body.x, y, body.w, 0.0), (FontRole::Ui, s.text_px(11.5)), bronze, false);
            y += s.px(18.0);
            for g in &snap.gauges {
                self.text.emit_text(&mut inner, &g.name_ru, UiRect::new(body.x, y, body.w - s.px(48.0), 0.0), (FontRole::Ui, s.text_px(11.5)), ivory, false);
                self.text.emit_text(&mut inner, &format_clean(g.value_raw), UiRect::new(body.x + body.w - s.px(40.0), y, s.px(36.0), 0.0), (FontRole::Mono, s.text_px(11.5)), ColorRgba::from_rgba8(223, 194, 134, 255), false);
                y += s.px(18.0);
            }
            y += s.px(4.0);
        }

        self.text.emit_text(&mut inner, &format!("Провинции ({})", snap.provinces.len()), UiRect::new(body.x, y, body.w, 0.0), (FontRole::Ui, s.text_px(11.5)), bronze, false);
        y += s.px(18.0);
        for p in &snap.provinces {
            let br = UiRect::new(body.x, y, body.w - s.px(8.0), s.px(24.0));
            let sel = snap.selected_province.as_ref().is_some_and(|sp| sp.id == p.id);
            self.emit_button(&mut inner, &format!("out_prov_{}", p.id), br, (&format!("{} • {}", p.name, format_compact_pop(p.population)), 11.0), (true, sel), (Some(UiAction::FocusProvince { id: p.id, x: p.center_x, z: p.center_z }), None));
            y += s.px(26.0);
        }

        let content_h = (y + scroll_y - body.y).max(0.0);
        let max_scroll = (content_h - body.h).max(0.0);
        self.input.scroll_regions.push((scroll_id, body, max_scroll));
        if max_scroll > 1.0 {
            let sb = UiRect::new(body.x + body.w - s.px(5.0), body.y, s.px(4.0), body.h);
            out.push(UiPrimitive::sdf_panel(sb, ColorRgba::from_rgba8(12, 16, 20, 255), ColorRgba::from_rgba8(12, 16, 20, 255), ColorRgba::TRANSPARENT, 0.0).with_style(s.px(2.0), false, 0.0));
            let th = (body.h * (body.h / content_h)).max(s.px(20.0));
            let ty = body.y + (scroll_y / max_scroll) * (body.h - th);
            out.push(UiPrimitive::sdf_panel(UiRect::new(sb.x, ty, sb.w, th), bronze, bronze, ColorRgba::TRANSPARENT, 0.0).with_style(s.px(2.0), false, 0.0));
        }

        batches.push(UiDrawBatch {
            scissor: Some([body.x.max(0.0) as u32, body.y.max(0.0) as u32, body.w.max(1.0) as u32, body.h.max(1.0) as u32]),
            primitives: inner,
        });
    }

    fn draw_map_controls(&mut self, out: &mut Vec<UiPrimitive>, b: &LayoutBoundsReport, snap: &UiSnapshot) {
        let s = self.scale;
        let mr = b.map_controls;
        self.emit_panel(out, mr, false);

        self.text.emit_text(out, "Режимы карты и время", UiRect::new(mr.x + s.px(10.0), mr.y + s.px(7.0), mr.w - s.px(20.0), 0.0), (FontRole::Display, s.text_px(12.5)), ColorRgba::from_rgba8(223, 194, 134, 255), false);

        let row1_y = mr.y + s.px(28.0);
        let modes = [(0u8, "Ландшафт", 70.0f32), (1, "Смешанный", 78.0), (2, "Политика", 68.0)];
        let mut x = mr.x + s.px(8.0);
        for (m, lbl, bw) in modes {
            let bw_s = s.px(bw);
            self.emit_button(out, &format!("map_mode_{m}"), UiRect::new(x, row1_y, bw_s, s.px(24.0)), (lbl, 10.5), (true, snap.map_mode == m), (Some(UiAction::SetMapMode(m)), None));
            x += bw_s + s.px(4.0);
        }
        self.emit_button(out, "map_paper", UiRect::new(x, row1_y, s.px(56.0), s.px(24.0)), (if snap.paper_mode { "Бумага" } else { "3D" }, 10.5), (true, snap.paper_mode), (Some(UiAction::TogglePaperMode), None));

        let row2_y = mr.y + s.px(58.0);
        let presets = [(0u8, "Утро"), (1, "День"), (2, "Закат"), (3, "Ночь")];
        let mut tx = mr.x + s.px(8.0);
        for (idx, lbl) in presets {
            let bw_s = s.px(54.0);
            self.emit_button(out, &format!("time_preset_{idx}"), UiRect::new(tx, row2_y, bw_s, s.px(22.0)), (lbl, 10.5), (true, snap.lighting_preset == idx), (Some(UiAction::SetTimePreset(idx)), None));
            tx += bw_s + s.px(4.0);
        }
        if let Some((cid, cx, cz)) = snap.capital_pos {
            self.emit_button(out, "focus_capital", UiRect::new(tx, row2_y, s.px(56.0), s.px(22.0)), ("Столица", 10.0), (true, false), (Some(UiAction::FocusProvince { id: cid, x: cx, z: cz }), None));
        }
    }

    fn draw_map_military_overlays(&mut self, out: &mut Vec<UiPrimitive>, snap: &UiSnapshot) {
        let s = self.scale;
        let gold = ColorRgba::from_rgba8(236, 198, 112, 255);
        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let crimson = ColorRgba::from_rgba8(214, 72, 72, 255);

        // Маршрут выбранной армии.
        for pair in snap.selected_army_path_screen.windows(2) {
            let [x0, y0] = pair[0];
            let [x1, y1] = pair[1];
            let steps = 5usize;
            for step in 1..=steps {
                let t = step as f32 / steps as f32;
                let px = x0 + (x1 - x0) * t;
                let py = y0 + (y1 - y0) * t;
                let dot = UiRect::new(px - s.px(3.0), py - s.px(3.0), s.px(6.0), s.px(6.0));
                out.push(
                    UiPrimitive::sdf_panel(dot, gold, gold, ColorRgba::TRANSPARENT, 0.0)
                        .with_style(s.px(3.0), false, 0.0),
                );
            }
        }

        // Маркеры армий на карте.
        for army in &snap.armies {
            let Some([sx, sy]) = army.screen_pos else {
                continue;
            };
            let is_selected = snap.selected_army_id == Some(army.id);
            let w = s.px(68.0);
            let h = s.px(22.0);
            let r = UiRect::new(sx - w * 0.5, sy - h * 0.5, w, h);
            let bg = ColorRgba::from_rgba8(
                army.owner_color[0] / 2 + 12,
                army.owner_color[1] / 2 + 12,
                army.owner_color[2] / 2 + 12,
                235,
            );
            let border = if is_selected { gold } else { ivory };
            out.push(
                UiPrimitive::sdf_panel(r, bg, bg, border, s.stroke_px(if is_selected { 2.0 } else { 1.0 }))
                    .with_style(s.px(4.0), false, 0.0),
            );
            let tag = if army.in_combat {
                "!"
            } else if army.retreating {
                "<"
            } else if army.is_moving {
                ">"
            } else {
                ""
            };
            let label = format!("{}{}", format_clean(army.total_manpower_raw), tag);
            self.text.emit_text(
                out,
                &label,
                UiRect::new(r.x + s.px(4.0), r.y + s.px(3.0), r.w - s.px(8.0), 0.0),
                (FontRole::Ui, s.text_px(10.5)),
                ivory,
                false,
            );
            if army.owner == snap.country_id {
                self.input.hit_regions.push(HitRegion {
                    id: format!("map_army_{}", army.id),
                    rect: r,
                    action: Some(UiAction::SelectArmy(Some(army.id))),
                    tooltip: Some(TooltipTarget::Simple(
                        format!("Армия #{}", army.id),
                        "ЛКМ — выбрать, ПКМ по провинции — марш".to_string(),
                    )),
                    scroll_container_id: None,
                    slider_country_id: None,
                });
            }
        }

        // Маркеры активных боёв на карте.
        for combat in &snap.combats {
            let Some([sx, sy]) = combat.screen_pos else {
                continue;
            };
            let w = s.px(86.0);
            let h = s.px(20.0);
            let r = UiRect::new(sx - w * 0.5, sy - s.px(30.0), w, h);
            let bg = ColorRgba::from_rgba8(64, 18, 20, 240);
            out.push(
                UiPrimitive::sdf_panel(r, bg, bg, crimson, s.stroke_px(1.5))
                    .with_style(s.px(4.0), false, 0.0),
            );
            self.text.emit_text(
                out,
                &format!("Бой: {}", combat.phase_ru),
                UiRect::new(r.x + s.px(5.0), r.y + s.px(2.5), r.w - s.px(10.0), 0.0),
                (FontRole::Ui, s.text_px(10.0)),
                ivory,
                false,
            );
        }
    }

    fn draw_province_card(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        batches: &mut Vec<UiDrawBatch>,
        pr: UiRect,
        sel: &crate::snapshot::UiProvince,
        snap: &UiSnapshot,
    ) {
        let player_country_id = snap.country_id;
        let s = self.scale;
        let (expand_margin, attachments, clip_children) =
            self.emit_styled_panel(out, "province_card.gui", "province_card", pr, false);
        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let bronze = self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255));
        let sec = self.style_color("text_secondary", ColorRgba::from_rgba8(169, 164, 151, 255));
        let jade = self.style_color("jade", ColorRgba::from_rgba8(92, 194, 138, 255));

        let hdr = UiRect::new(pr.x + s.px(4.0), pr.y + s.px(4.0), pr.w - s.px(8.0), s.px(44.0));
        if sel.is_sea {
            self.emit_header(out, hdr, &sel.name, 15.0);
        } else {
            self.emit_header(out, hdr, "", 15.0);
            out.push(UiPrimitive::coat_of_arms(UiRect::new(hdr.x + s.px(10.0), hdr.y + s.px(7.0), s.px(26.0), s.px(30.0)), sel.owner, sel.owner_color, false));
            self.text.emit_text(
                out,
                &sel.name,
                UiRect::new(hdr.x + s.px(44.0), hdr.y + s.px(13.0), hdr.w - s.px(76.0), 0.0),
                (FontRole::Display, s.text_px(15.0)),
                ivory,
                true,
            );
        }
        let close_r = UiRect::new(hdr.x + hdr.w - s.px(26.0), hdr.y + s.px(10.0), s.px(20.0), s.px(20.0));
        self.emit_button(out, "prov_close", close_r, ("", 11.0), (true, false), (Some(UiAction::ClearSelectedProvince), None));
        self.emit_close_x(out, close_r, ivory);

        if sel.is_sea {
            self.text.emit_text(out, "Морская акватория. Судоходство и флот.", UiRect::new(pr.x + s.px(12.0), hdr.y + hdr.h + s.px(12.0), pr.w - s.px(24.0), 0.0), (FontRole::Ui, s.text_px(12.0)), ColorRgba::from_rgba8(94, 158, 214, 255), false);
            self.emit_attachments(out, batches, (pr, expand_margin, clip_children), &attachments, "province_card");
            return;
        }

        let body = UiRect::new(pr.x + s.px(10.0), hdr.y + hdr.h + s.px(6.0), pr.w - s.px(20.0), pr.h - hdr.h - s.px(14.0));
        let mut y = body.y;
        self.text.emit_text(out, &format!("{} • {} • Налог: {} • Нас.: {}", sel.owner_name, sel.terrain_ru, format_clean(sel.tax_raw), format_compact_pop(sel.population)), UiRect::new(body.x, y, body.w, 0.0), (FontRole::Ui, s.text_px(11.5)), ivory, false);
        y += s.px(19.0);

        // Дипломатия (Война / Мир) с владельцем чужой провинции.
        if sel.owner != player_country_id && sel.owner != 0 {
            let at_war = snap.active_wars.contains(&sel.owner);
            let btn_r = UiRect::new(body.x, y, s.px(138.0), s.px(22.0));
            let (label, act) = if at_war {
                ("Заключить мир", UiAction::MakePeace(sel.owner))
            } else {
                ("Объявить войну", UiAction::DeclareWar(sel.owner))
            };
            self.emit_button(out, "prov_war_peace", btn_r, (label, 10.5), (true, false), (Some(act), None));
            if at_war {
                self.text.emit_text(out, "В состоянии войны", UiRect::new(body.x + s.px(146.0), y + s.px(4.0), body.w - s.px(146.0), 0.0), (FontRole::Ui, s.text_px(10.5)), ColorRgba::from_rgba8(224, 96, 96, 255), false);
            }
            y += s.px(26.0);
        }

        // Форт и оккупация.
        if let Some(fort) = &sel.fort {
            let occ_txt = fort
                .occupier_name
                .as_deref()
                .map(|n| format!(" • Оккуп.: {n}"))
                .unwrap_or_default();
            self.text.emit_text(
                out,
                &format!(
                    "Форт ур.{} • Стены {} • Прип. {}{}",
                    fort.fort_level,
                    format_clean(fort.wall_integrity_raw),
                    format_clean(fort.fort_supply_raw),
                    occ_txt
                ),
                UiRect::new(body.x, y, body.w, 0.0),
                (FontRole::Ui, s.text_px(10.5)),
                bronze,
                false,
            );
            y += s.px(17.0);
        }

        // Активный бой в провинции.
        if let Some(combat) = snap.combats.iter().find(|c| c.province_id == sel.id as u32) {
            let cr = UiRect::new(body.x, y, body.w, s.px(36.0));
            out.push(UiPrimitive::sdf_panel(cr, ColorRgba::from_rgba8(48, 16, 18, 220), ColorRgba::from_rgba8(32, 12, 14, 220), ColorRgba::from_rgba8(214, 72, 72, 255), s.stroke_px(1.0)).with_style(s.px(3.0), false, 0.0));
            let t_a = combat.attacker_tactic.as_deref().unwrap_or("—");
            let t_d = combat.defender_tactic.as_deref().unwrap_or("—");
            self.text.emit_text(
                out,
                &format!("Бой ({}): {} ({}) vs {} ({})", combat.phase_ru, combat.attacker_name, format_clean(combat.attacker_men_raw), combat.defender_name, format_clean(combat.defender_men_raw)),
                UiRect::new(cr.x + s.px(6.0), cr.y + s.px(3.0), cr.w - s.px(12.0), 0.0),
                (FontRole::Ui, s.text_px(10.0)),
                ivory,
                false,
            );
            self.text.emit_text(
                out,
                &format!("Тактики: {} / {}", t_a, t_d),
                UiRect::new(cr.x + s.px(6.0), cr.y + s.px(18.0), cr.w - s.px(12.0), 0.0),
                (FontRole::Ui, s.text_px(9.5)),
                sec,
                false,
            );
            y += s.px(40.0);
        }

        // Армии в провинции.
        let prov_armies: Vec<_> = snap.armies.iter().filter(|a| a.province_id == sel.id as u32).collect();
        for a in prov_armies.iter().take(2) {
            let is_sel = snap.selected_army_id == Some(a.id);
            let txt = format!(
                "Армия #{} ({}): {} • Мор. {}% • Прип. {}д",
                a.id,
                a.owner_name,
                format_clean(a.total_manpower_raw),
                a.avg_morale_pct,
                format_clean(a.supply_days_raw),
            );
            self.text.emit_text(out, &txt, UiRect::new(body.x, y + s.px(3.0), body.w - s.px(104.0), 0.0), (FontRole::Ui, s.text_px(10.0)), ivory, false);
            if a.owner == player_country_id {
                let sel_lbl = if is_sel { "Выбр." } else { "Выбрать" };
                let sel_act = if is_sel { UiAction::SelectArmy(None) } else { UiAction::SelectArmy(Some(a.id)) };
                self.emit_button(out, &format!("prov_army_sel_{}", a.id), UiRect::new(body.x + body.w - s.px(100.0), y, s.px(54.0), s.px(19.0)), (sel_lbl, 9.5), (true, is_sel), (Some(sel_act), None));
                self.emit_button(out, &format!("prov_army_stop_{}", a.id), UiRect::new(body.x + body.w - s.px(42.0), y, s.px(42.0), s.px(19.0)), ("Стоп", 9.5), (a.is_moving && !a.in_combat, false), (Some(UiAction::StopArmy(a.id)), None));
            }
            y += s.px(22.0);
        }

        // Найм полков в своей неоккупированной провинции.
        let occupied = sel.fort.as_ref().is_some_and(|f| f.occupier_id.is_some());
        if sel.owner == player_country_id && !occupied && !snap.unit_types.is_empty() {
            let count = snap.unit_types.len().min(3);
            let btn_w = ((body.w - s.px(8.0)) / count as f32).max(s.px(60.0));
            for (idx, ut) in snap.unit_types.iter().take(3).enumerate() {
                let bx = body.x + idx as f32 * (btn_w + s.px(4.0));
                let can_afford = snap.treasury_raw >= ut.cost_raw;
                let lbl = format!("+{} ({})", ut.name_ru.chars().take(7).collect::<String>(), format_clean(ut.cost_raw));
                self.emit_button(
                    out,
                    &format!("prov_recruit_{}", ut.id),
                    UiRect::new(bx, y, btn_w, s.px(20.0)),
                    (&lbl, 9.5),
                    (can_afford, false),
                    (
                        Some(UiAction::RecruitArmy {
                            province_id: sel.id as u32,
                            unit_type_id: ut.id,
                            count: 1,
                        }),
                        Some(TooltipTarget::Simple(
                            ut.name_ru.clone(),
                            format!("Нанять 1 полк ({}) за {} казны", ut.category, format_clean(ut.cost_raw)),
                        )),
                    ),
                );
            }
            y += s.px(24.0);
        }

        if let (Some(rgo), Some(rgo_icon)) = (&sel.rgo_label, &sel.rgo_icon) {
            out.push(UiPrimitive::sprite(UiRect::new(body.x, y, s.px(22.0), s.px(22.0)), rgo_icon.clone(), ColorRgba::WHITE, false));
            self.text.emit_text(out, &format!("RGO: {rgo}"), UiRect::new(body.x + s.px(26.0), y + s.px(3.0), body.w - s.px(30.0), 0.0), (FontRole::Ui, s.text_px(11.5)), jade, false);
            y += s.px(25.0);
        }

        if !sel.pops.is_empty() && sel.population > 0 {
            let bar_r = UiRect::new(body.x, y, body.w, s.px(8.0));
            out.push(UiPrimitive::sdf_panel(bar_r, ColorRgba::from_rgba8(12, 16, 20, 255), ColorRgba::from_rgba8(12, 16, 20, 255), bronze, s.stroke_px(1.0)).with_style(s.px(1.0), false, 0.0));
            let mut sx = bar_r.x + 1.0;
            let usable_w = (bar_r.w - 2.0).max(1.0);
            for (_, cnt, rgb) in &sel.pops {
                let sw = (*cnt as f32 / sel.population as f32) * usable_w;
                if sw >= 1.0 {
                    let c = ColorRgba::from_rgba8(rgb[0], rgb[1], rgb[2], 255);
                    out.push(UiPrimitive::sdf_panel(UiRect::new(sx, bar_r.y + 1.0, sw, bar_r.h - 2.0), c, c, ColorRgba::TRANSPARENT, 0.0).with_style(0.0, false, 0.0));
                }
                sx += sw;
            }
            y += s.px(11.0);
            let summary: String = sel
                .pops
                .iter()
                .map(|(n, cnt, _)| format!("{n}: {}", format_compact_pop(*cnt)))
                .collect::<Vec<_>>()
                .join(" • ");
            self.text.emit_text(out, &summary, UiRect::new(body.x, y, body.w, 0.0), (FontRole::Ui, s.text_px(10.0)), sec, false);
            y += s.px(16.0);
        }

        self.text.emit_text(out, "Слоты зданий", UiRect::new(body.x, y, body.w, 0.0), (FontRole::Display, s.text_px(13.0)), ivory, false);
        y += s.px(19.0);

        let bld_area = UiRect::new(body.x, y, body.w, (body.y + body.h - y).max(s.px(44.0)));
        let scroll_id = format!("scroll_prov_{}", sel.id);
        let scroll_y = self.input.scroll_of(&scroll_id);
        let mut inner = Vec::new();
        let mut by = bld_area.y - scroll_y;
        let is_own = sel.owner == player_country_id;
        let bw = bld_area.w - s.px(8.0);
        for b in &sel.buildings {
            let bh = s.px(48.0);
            let br = UiRect::new(bld_area.x, by, bw, bh);
            inner.push(UiPrimitive::sdf_panel(br, ColorRgba::from_rgba8(18, 24, 30, 220), ColorRgba::from_rgba8(14, 19, 24, 220), bronze, s.stroke_px(1.0)).with_style(s.px(2.0), false, 0.0));
            inner.push(UiPrimitive::sprite(UiRect::new(br.x + s.px(6.0), br.y + s.px(7.0), s.px(34.0), s.px(34.0)), b.icon_path.clone(), ColorRgba::WHITE, false));
            self.text.emit_text(&mut inner, &b.name_ru, UiRect::new(br.x + s.px(46.0), br.y + s.px(6.0), br.w - s.px(130.0), 0.0), (FontRole::Ui, s.text_px(12.0)), ivory, false);
            self.text.emit_text(&mut inner, &b.cost_summary, UiRect::new(br.x + s.px(46.0), br.y + s.px(25.0), br.w - s.px(130.0), 0.0), (FontRole::Ui, s.text_px(10.5)), sec, false);

            // Пипсы уровня ●/○.
            let max_pips = b.max_level.min(5) as usize;
            for pi in 0..max_pips {
                let px_c = br.x + br.w - s.px(72.0) + pi as f32 * s.px(11.0);
                let fill = if pi < b.level as usize { ColorRgba::from_rgba8(223, 194, 134, 255) } else { ColorRgba::from_rgba8(32, 40, 46, 255) };
                inner.push(UiPrimitive::sdf_panel(UiRect::new(px_c, br.y + s.px(8.0), s.px(8.0), s.px(8.0)), fill, fill, bronze, s.stroke_px(1.0)).with_style(s.px(4.0), false, 0.0));
            }

            let plus_r = UiRect::new(br.x + br.w - s.px(56.0), br.y + s.px(22.0), s.px(24.0), s.px(20.0));
            let minus_r = UiRect::new(br.x + br.w - s.px(28.0), br.y + s.px(22.0), s.px(24.0), s.px(20.0));
            let foreign_tip = (!is_own).then(|| TooltipTarget::Simple(
                "Чужая провинция".to_string(),
                "Строительство и снос доступны только в своих землях.".to_string(),
            ));
            let plus_enabled = is_own && b.can_build && b.level < b.max_level;
            let minus_enabled = is_own && b.level > 0;
            self.emit_button(&mut inner, &format!("bld_plus_{}", b.building_id), plus_r, ("+", 12.0), (plus_enabled, false), (Some(UiAction::BuildBuilding { country_id: sel.owner, province_id: sel.id as u32, building_id: b.building_id }), foreign_tip.clone()));
            self.emit_button(&mut inner, &format!("bld_minus_{}", b.building_id), minus_r, ("−", 12.0), (minus_enabled, false), (Some(UiAction::DemolishBuilding { country_id: sel.owner, province_id: sel.id as u32, building_id: b.building_id }), foreign_tip));
            by += bh + s.px(4.0);
        }

        let content_h = (by + scroll_y - bld_area.y).max(0.0);
        let max_scroll = (content_h - bld_area.h).max(0.0);
        self.input.scroll_regions.push((scroll_id, bld_area, max_scroll));
        if max_scroll > 1.0 {
            let sb_track = UiRect::new(bld_area.x + bld_area.w - s.px(5.0), bld_area.y, s.px(4.0), bld_area.h);
            out.push(UiPrimitive::sdf_panel(sb_track, ColorRgba::from_rgba8(12, 16, 20, 255), ColorRgba::from_rgba8(12, 16, 20, 255), ColorRgba::TRANSPARENT, 0.0).with_style(s.px(2.0), false, 0.0));
            let thumb_h = (bld_area.h * (bld_area.h / content_h)).max(s.px(18.0));
            let thumb_y = bld_area.y + (scroll_y / max_scroll) * (bld_area.h - thumb_h);
            out.push(UiPrimitive::sdf_panel(UiRect::new(sb_track.x, thumb_y, sb_track.w, thumb_h), bronze, bronze, ColorRgba::TRANSPARENT, 0.0).with_style(s.px(2.0), false, 0.0));
        }

        batches.push(UiDrawBatch {
            scissor: Some([bld_area.x.max(0.0) as u32, bld_area.y.max(0.0) as u32, bld_area.w.max(1.0) as u32, bld_area.h.max(1.0) as u32]),
            primitives: inner,
        });
        self.emit_attachments(out, batches, (pr, expand_margin, clip_children), &attachments, "province_card");
    }

    fn draw_country_picker(&mut self, out: &mut Vec<UiPrimitive>, _b: &LayoutBoundsReport, snap: &UiSnapshot) {
        let s = self.scale;
        let pr = UiRect::new(s.px(10.0), s.px(94.0), s.px(260.0), s.px(46.0 + snap.countries.len() as f32 * 32.0));
        self.emit_panel(out, pr, false);
        let hdr = UiRect::new(pr.x + s.px(4.0), pr.y + s.px(4.0), pr.w - s.px(8.0), s.px(32.0));
        self.emit_header(out, hdr, "Выбор державы", 14.0);
        let cr = UiRect::new(hdr.x + hdr.w - s.px(24.0), hdr.y + s.px(5.0), s.px(20.0), s.px(20.0));
        self.emit_button(out, "cmd:close_country_picker", cr, ("", 11.0), (true, false), (None, None));
        self.emit_close_x(out, cr, ColorRgba::IVORY);

        let mut y = hdr.y + hdr.h + s.px(6.0);
        for c in &snap.countries {
            let br = UiRect::new(pr.x + s.px(38.0), y, pr.w - s.px(48.0), s.px(26.0));
            out.push(UiPrimitive::coat_of_arms(UiRect::new(pr.x + s.px(10.0), y, s.px(22.0), s.px(26.0)), c.owner_id, c.color, false));
            self.emit_button(out, &format!("pick_c_{}", c.owner_id), br, (&c.name_ru, 12.0), (true, c.owner_id == snap.country_id), (Some(UiAction::SelectPlayerCountry(c.owner_id)), None));
            y += s.px(30.0);
        }
    }

    /// Геометрия модального окна события.
    ///
    /// Единственный источник правды: используется и отрисовкой, и отчётом
    /// `LayoutBoundsReport`, поэтому они не могут разойтись.
    ///
    /// Высота КАЖДОЙ карточки варианта считается по фактическому числу
    /// перенесённых строк последствий (плюс верхний и нижний padding), а высота
    /// окна — как сумма этих высот и зазоров. Поэтому внизу нет пустоты,
    /// а карточки не наезжают друг на друга. Если контента слишком много для
    /// вьюпорта, гибкие зазоры и padding сжимаются до минимума, чтобы карточки
    /// остались внутри окна.
    fn event_modal_geometry(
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
        let scroll = self.input.scroll_of(Self::EVENT_OPTIONS_SCROLL).clamp(0.0, max_scroll);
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
    fn draw_event_modal(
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
                    [s.px(sb.slice[0]), s.px(sb.slice[1]), s.px(sb.slice[2]), s.px(sb.slice[3])],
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
            UiRect::new(g.title.x, g.title.y + g.title.h + s.px(2.0), g.title.w, s.px(12.0)),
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
                UiPrimitive::sdf_panel(br, bg_top, bg_bot, border_c, s.stroke_px(1.0))
                    .with_style(s.px(3.0), hovered, 0.0),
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

    fn draw_tooltip(&mut self, out: &mut Vec<UiPrimitive>, snap: &UiSnapshot) {
        let Some(target) = self.input.active_tooltip.clone() else { return };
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
                lines.push(("Текущий запас".to_string(), format_clean(snap.treasury_raw), gold));
                lines.push(("Налоги/мес".to_string(), format_signed_clean(snap.monthly_tax_income_raw), jade));
                lines.push(("Содержание/мес".to_string(), format_signed_clean(-snap.monthly_upkeep_raw), if snap.monthly_upkeep_raw > 0 { ruby } else { ivory }));
                lines.push(("Итого/мес".to_string(), format_signed_clean(snap.net_treasury_delta_raw), if snap.net_treasury_delta_raw >= 0 { jade } else { ruby }));
            }
            TooltipTarget::Population => {
                title = "Население державы".to_string();
                lines.push(("Всего жителей".to_string(), format!("{}", snap.total_population), ivory));
                lines.push(("Модификатор роста".to_string(), format_signed_percent(snap.pop_growth_mult_raw), jade));
            }
            TooltipTarget::Good(idx) => {
                let Some(g) = snap.goods.get(idx) else { return };
                title = g.name_ru.clone();
                lines.push(("На складе".to_string(), format_clean(g.amount_raw), gold));
                lines.push(("+ Добыча (RGO)".to_string(), format_signed_clean(g.from_rgo_raw), jade));
                lines.push(("+ Здания".to_string(), format_signed_clean(g.from_buildings_raw), jade));
                lines.push(("− Здания".to_string(), format_signed_clean(-g.to_buildings_raw), if g.to_buildings_raw > 0 { ruby } else { ivory }));
                lines.push(("− Попы".to_string(), format_signed_clean(-g.to_pops_raw), if g.to_pops_raw > 0 { ruby } else { ivory }));
                lines.push(("Итого баланс/м".to_string(), format_signed_clean(g.net_delta_raw), if g.net_delta_raw >= 0 { jade } else { ruby }));
            }
            TooltipTarget::Gauge(idx) => {
                let Some(g) = snap.gauges.get(idx) else { return };
                title = g.name_ru.clone();
                lines.push(("Значение".to_string(), format!("{} / {}", format_clean(g.value_raw), format_clean(g.max_raw)), gold));
                lines.push(("Итоговый дрейф/м".to_string(), format_signed_clean(g.total_drift_raw), if g.total_drift_raw >= 0 { jade } else { ruby }));
                for t in &g.thresholds {
                    let prefix = if t.is_active { "▶ " } else { "" };
                    lines.push((format!("{prefix}{}", t.name_ru), format!("{}..{}", format_clean(t.min_raw), format_clean(t.max_raw)), if t.is_active { gold } else { ivory }));
                }
            }
            TooltipTarget::Alert(idx) => {
                let Some(a) = snap.alerts.get(idx) else { return };
                title = a.title.clone();
                lines.push((a.detail.clone(), String::new(), ivory));
            }
            TooltipTarget::Decree(idx) => {
                let Some(d) = snap.decrees.get(idx) else { return };
                title = d.label_ru.clone();
                lines.push(("Статус".to_string(), if d.can_trigger { "Готово".to_string() } else { d.disabled_reason.clone().unwrap_or_default() }, gold));
            }
            TooltipTarget::Pool(idx) => {
                let Some(p) = snap.pools.get(idx) else { return };
                title = p.name_ru.clone();
                lines.push(("Запас".to_string(), format!("{} / {}", format_clean(p.value_raw), format_clean(p.max_raw)), gold));
                lines.push(("Начисление/м".to_string(), format_signed_clean(p.monthly_income_raw), jade));
                lines.push(("Действий".to_string(), format!("{}", p.actions.len()), ivory));
            }
            TooltipTarget::CouncilSeat { council, seat } => {
                let Some(c) = snap.councils.get(council) else { return };
                let Some(st) = c.seats.get(seat) else { return };
                title = st.name_ru.clone();
                lines.push(("Совет".to_string(), c.name_ru.clone(), ivory));
                lines.push(("Влияние".to_string(), format_clean(st.influence_raw), gold));
                let loyalty_col = if st.loyalty_raw >= 7_000 { jade } else if st.loyalty_raw <= 3_000 { ruby } else { ivory };
                lines.push(("Лояльность".to_string(), format_clean(st.loyalty_raw), loyalty_col));
                if let Some(m) = &st.active_modifier_name {
                    lines.push(("Модификатор".to_string(), m.clone(), gold));
                }
            }
            TooltipTarget::Situation(idx) => {
                let Some(sit) = snap.situations.get(idx) else { return };
                title = sit.name_ru.clone();
                lines.push(("Статус".to_string(), if sit.active { "Идёт".to_string() } else { "Завершено".to_string() }, if sit.active { ruby } else { jade }));
                lines.push(("Прогресс".to_string(), format!("{} / {}", format_clean(sit.value_raw), format_clean(sit.max_raw)), gold));
                lines.push(("Дрейф/м".to_string(), format_signed_clean(sit.drift_raw), if sit.drift_raw >= 0 { ruby } else { jade }));
                if let Some(p) = &sit.phase_name {
                    lines.push(("Фаза".to_string(), p.clone(), ivory));
                }
                if let Some(m) = &sit.modifier_name {
                    lines.push(("Модификатор".to_string(), m.clone(), gold));
                }
                for phase in &sit.phases {
                    let prefix = if phase.is_active { "▶ " } else { "" };
                    lines.push((format!("{prefix}{}", phase.name_ru), format!("{}..{}", format_clean(phase.min_raw), format_clean(phase.max_raw)), if phase.is_active { gold } else { ivory }));
                }
            }
            TooltipTarget::PendingEvent(oi) => {
                let Some(ev) = &snap.pending_event else { return };
                let Some(opt) = ev.options.get(oi) else { return };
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
        let tx = (self.input.cursor_x + s.px(14.0)).min(s.viewport_w - tw - s.px(8.0)).max(s.px(8.0));
        let ty = (self.input.cursor_y + s.px(16.0)).min(s.viewport_h - th - s.px(8.0)).max(s.px(8.0));
        let tr = UiRect::new(tx, ty, tw, th);

        self.emit_panel(out, tr, false);
        self.text.emit_text(out, &title, UiRect::new(tr.x + s.px(10.0), tr.y + s.px(8.0), tw - s.px(20.0), 0.0), (FontRole::Display, s.text_px(14.0)), gold, true);
        out.push(UiPrimitive::slice_3h(UiRect::new(tr.x + s.px(8.0), tr.y + s.text_px(28.0), tw - s.px(16.0), s.px(10.0)), "gfx/ui/frames/divider_ornate.png".to_string(), 0.14, 0.09, ColorRgba::WHITE));

        for (i, (k, v, vc)) in lines.iter().enumerate() {
            let ly = tr.y + s.text_px(42.0) + i as f32 * line_h;
            self.text.emit_text(out, k, UiRect::new(tr.x + s.px(10.0), ly, tw - s.px(96.0), 0.0), (FontRole::Ui, s.text_px(11.5)), ivory, false);
            if !v.is_empty() {
                self.text.emit_text(out, v, UiRect::new(tr.x + tw - s.px(84.0), ly, s.px(76.0), 0.0), (FontRole::Mono, s.text_px(11.5)), *vc, false);
            }
        }
    }
}

fn parse_internal_cmd(id: &str) -> Option<InternalUiCmd> {
    if let Some(rest) = id.strip_prefix("cmd:toggle_tab:") {
        let tab = match rest {
            "country" => UiDrawerTab::Country,
            "mechanics" => UiDrawerTab::Mechanics,
            "economy" => UiDrawerTab::Economy,
            "population" => UiDrawerTab::Population,
            "journal" => UiDrawerTab::Journal,
            _ => return None,
        };
        return Some(InternalUiCmd::ToggleTab(tab));
    }
    if let Some(rest) = id.strip_prefix("cmd:open_tab:") {
        let key = rest.split(':').next()?;
        let tab = match key {
            "country" => UiDrawerTab::Country,
            "mechanics" => UiDrawerTab::Mechanics,
            "economy" | "economy_more" => UiDrawerTab::Economy,
            "population" => UiDrawerTab::Population,
            "journal" => UiDrawerTab::Journal,
            _ => return None,
        };
        return Some(InternalUiCmd::OpenTab(tab));
    }
    match id {
        "cmd:close_drawer" => Some(InternalUiCmd::CloseDrawer),
        "cmd:toggle_country_picker" => Some(InternalUiCmd::ToggleCountryPicker),
        "cmd:close_country_picker" => Some(InternalUiCmd::CloseCountryPicker),
        "cmd:toggle_outliner" => Some(InternalUiCmd::ToggleOutliner),
        _ => None,
    }
}
