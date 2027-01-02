//! Ввод, hit-testing, скролл и перетаскивание слайдеров для `game_ui`.

use crate::draw_list::UiRect;
use crate::snapshot::UiAction;
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct HitRegion {
    pub id: String,
    pub rect: UiRect,
    pub action: Option<UiAction>,
    pub tooltip: Option<TooltipTarget>,
    pub scroll_container_id: Option<String>,
    pub slider_country_id: Option<(u16, i64)>,
}

#[derive(Clone, Debug)]
pub enum TooltipTarget {
    Treasury,
    Population,
    Good(usize),
    Gauge(usize),
    Pool(usize),
    CouncilSeat {
        council: usize,
        seat: usize,
    },
    Situation(usize),
    /// Подсказка по варианту события: индекс варианта в `UiPendingEvent::options`.
    PendingEvent(usize),
    Alert(usize),
    Decree(usize),
    Simple(String, String),
}

#[derive(Clone, Debug, Default)]
pub struct UiInputState {
    pub cursor_x: f32,
    pub cursor_y: f32,
    pub mouse_down: bool,
    pub mouse_just_pressed: bool,
    pub mouse_just_released: bool,
    pub scroll_delta_y: f32,
    pub hovered_id: Option<String>,
    pub active_tooltip: Option<TooltipTarget>,
    pub blocking_rects: Vec<UiRect>,
    pub hit_regions: Vec<HitRegion>,
    pub scroll_regions: Vec<(String, UiRect, f32)>, // (id, rect, max_scroll)
    pub scroll_offsets: BTreeMap<String, f32>,
    pub dragging_tax_slider: bool,
}

impl UiInputState {
    pub fn begin_frame(&mut self) {
        self.blocking_rects.clear();
        self.hit_regions.clear();
        self.scroll_regions.clear();
    }

    pub fn end_frame(&mut self) {
        self.mouse_just_pressed = false;
        self.mouse_just_released = false;
        self.scroll_delta_y = 0.0;
    }

    /// Проверяет, находится ли точка курсора над любой видимой панелью HUD.
    pub fn hit_test(&self, x: f32, y: f32) -> bool {
        self.blocking_rects.iter().any(|r| r.contains(x, y))
    }

    pub fn scroll_of(&self, id: &str) -> f32 {
        self.scroll_offsets.get(id).copied().unwrap_or(0.0)
    }

    pub fn process_pointer(&mut self) -> Vec<UiAction> {
        let mut actions = Vec::new();
        let px = self.cursor_x;
        let py = self.cursor_y;

        if self.mouse_just_released {
            self.dragging_tax_slider = false;
        }

        // Скролл колесом мыши по активному scroll-контейнеру.
        if self.scroll_delta_y.abs() > 0.001 {
            for (sid, srect, max_s) in self.scroll_regions.iter().rev() {
                if srect.contains(px, py) {
                    let cur = self.scroll_offsets.get(sid).copied().unwrap_or(0.0);
                    let next = (cur - self.scroll_delta_y * 36.0).clamp(0.0, *max_s);
                    self.scroll_offsets.insert(sid.clone(), next);
                    break;
                }
            }
        }

        // Поиск верхнего интерактивного региона под курсором.
        self.hovered_id = None;
        self.active_tooltip = None;
        for region in self.hit_regions.iter().rev() {
            if region.rect.contains(px, py) {
                self.hovered_id = Some(region.id.clone());
                if let Some(tt) = &region.tooltip {
                    self.active_tooltip = Some(tt.clone());
                }
                if let Some((cid, max_rate)) = region.slider_country_id {
                    if self.mouse_just_pressed {
                        self.dragging_tax_slider = true;
                    }
                    if self.dragging_tax_slider && self.mouse_down {
                        let frac = ((px - region.rect.x) / region.rect.w.max(1.0)).clamp(0.0, 1.0);
                        let raw = ((frac * max_rate as f32).round() as i64).clamp(0, max_rate);
                        actions.push(UiAction::SetCountryTaxRate {
                            country_id: cid,
                            rate_raw: raw,
                        });
                    }
                } else if self.mouse_just_pressed
                    && let Some(act) = &region.action
                {
                    actions.push(act.clone());
                }
                break;
            }
        }

        actions
    }
}
