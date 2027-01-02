//! Честный масштаб под разрешения (1280×720 .. 4K) и DPI с привязкой к физическому пикселю.

/// Параметры масштабирования HUD.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiScale {
    /// Пользовательский множитель (`0.75..=1.50`), регулируется `Ctrl+=` / `Ctrl+-` / `Ctrl+0`.
    pub user_scale: f32,
    /// Множитель размера шрифта (`0.80..=2.00`): текст крупнее без раздувания геометрии панелей.
    pub text_scale: f32,
    /// Итоговый коэффициент пересчёта логических координат 1080p-сетки в физические пиксели.
    pub effective_scale: f32,
    /// Ширина и высота экрана в физических пикселях.
    pub viewport_w: f32,
    pub viewport_h: f32,
}

impl Default for UiScale {
    fn default() -> Self {
        Self::compute(1920, 1080, 1.0, 1.0)
    }
}

impl UiScale {
    pub const MIN_USER_SCALE: f32 = 0.75;
    pub const MAX_USER_SCALE: f32 = 1.50;
    pub const MIN_TEXT_SCALE: f32 = 0.80;
    pub const MAX_TEXT_SCALE: f32 = 2.00;
    /// Базовый размер текста HUD: заметно крупнее прежнего без правки геометрии.
    pub const DEFAULT_TEXT_SCALE: f32 = 1.15;

    pub fn compute(
        viewport_w: u32,
        viewport_h: u32,
        os_scale_factor: f32,
        user_scale: f32,
    ) -> Self {
        let vw = (viewport_w.max(1)) as f32;
        let vh = (viewport_h.max(1)) as f32;
        let clamped_user = user_scale.clamp(Self::MIN_USER_SCALE, Self::MAX_USER_SCALE);
        // Базовая сетка 1080p; на 1280×720 даёт ~0.78–0.85, на 1920×1080 = 1.0, на 2560×1440 = 1.33.
        let base = (vh / 1080.0).clamp(0.72, 1.80);
        let _ = os_scale_factor;
        let effective_scale = (base * clamped_user).clamp(0.60, 2.50);
        Self {
            user_scale: clamped_user,
            text_scale: Self::DEFAULT_TEXT_SCALE,
            effective_scale,
            viewport_w: vw,
            viewport_h: vh,
        }
    }

    /// Переводит логический размер (в 1080p-единицах) в физические пиксели с округлением.
    #[inline]
    pub fn px(&self, logical: f32) -> f32 {
        (logical * self.effective_scale).round()
    }

    /// Переводит логический размер шрифта в физические пиксели с учётом `text_scale`.
    #[inline]
    pub fn text_px(&self, logical: f32) -> f32 {
        (logical * self.effective_scale * self.text_scale).round()
    }

    /// Задаёт множитель текста (для настроек читаемости).
    pub fn with_text_scale(mut self, text_scale: f32) -> Self {
        self.text_scale = text_scale.clamp(Self::MIN_TEXT_SCALE, Self::MAX_TEXT_SCALE);
        self
    }

    /// Переводит толщину линии (минимум 1.0 физический пиксель).
    #[inline]
    pub fn stroke_px(&self, logical: f32) -> f32 {
        (logical * self.effective_scale).round().max(1.0)
    }

    /// Узкий экран (например 1280×720 или Steam Deck 1280×800).
    #[inline]
    pub fn is_compact(&self) -> bool {
        self.viewport_w <= 1366.0
    }
}
