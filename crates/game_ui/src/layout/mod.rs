//! GameUiEngine: интеграция .gui DSL + taffy + cosmic-text + UiDrawList + UiInputState.

mod drawer;
mod event_modal;
mod hud;
mod military_overlays;
pub use military_overlays::avoid_army_card_overlaps;
mod modules_tab;
mod province_card;
mod tooltips;
mod widgets;

pub use widgets::compute_attachment_rect;

use crate::draw_list::{UiDrawBatch, UiDrawList, UiRect};
use crate::dsl::GuiDocumentSet;
use crate::input::UiInputState;
use crate::scale::UiScale;
use crate::snapshot::{UiAction, UiDrawerTab, UiSnapshot};
use crate::style::ColorRgba;
use crate::text::UiTextEngine;
use taffy::prelude::*;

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

    last_layout_key: (
        u64,
        u32,
        u32,
        u32,
        Option<UiDrawerTab>,
        bool,
        bool,
        u32,
        bool,
        u32,
    ),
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
        self.scale.user_scale =
            (self.scale.user_scale + delta).clamp(UiScale::MIN_USER_SCALE, UiScale::MAX_USER_SCALE);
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

        let drawer_w = if s.is_compact() {
            s.px(396.0)
        } else {
            s.px(430.0)
        };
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
                s.px(368.0)
                    .min((s.viewport_h - top_h - s.px(64.0)).max(s.px(220.0)))
            };
            Some(UiRect::new(px, s.viewport_h - ch - s.px(14.0), cw, ch))
        });

        let event_geometry = snap
            .pending_event
            .as_ref()
            .map(|ev| self.event_modal_geometry(ev));
        let event_modal = event_geometry.as_ref().map(|g| g.rect);
        let event_modal_options_viewport = event_geometry.as_ref().map(|g| g.options_viewport);
        let event_modal_options_content_h = event_geometry
            .as_ref()
            .map(|g| g.options_content_h)
            .unwrap_or(0.0);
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

    pub(super) fn style_color(&self, name: &str, fallback: ColorRgba) -> ColorRgba {
        self.docs
            .styles
            .colors
            .get(name)
            .copied()
            .unwrap_or(fallback)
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
            let option_scissor = self.draw_event_modal(
                &mut modal_prims,
                &mut option_prims,
                snap,
                ev,
                bounds.event_modal,
            );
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
}

fn parse_internal_cmd(id: &str) -> Option<InternalUiCmd> {
    if let Some(rest) = id.strip_prefix("cmd:toggle_tab:") {
        let tab = match rest {
            "country" => UiDrawerTab::Country,
            "mechanics" => UiDrawerTab::Mechanics,
            "economy" => UiDrawerTab::Economy,
            "population" => UiDrawerTab::Population,
            "journal" => UiDrawerTab::Journal,
            "modules" => UiDrawerTab::Modules,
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
            "modules" => UiDrawerTab::Modules,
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
