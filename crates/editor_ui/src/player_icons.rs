//! Процедурные векторные иконки и гербовые щиты держав на `egui::Painter` (без эмодзи и `□`).

use crate::player_theme::{PlayerThemeTextures, fill_vertical_gradient, palette};
use egui::{Color32, CornerRadius, Pos2, Rect, Stroke, Vec2};

/// Тип векторной иконки для HUD режима игрока.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerIconKind {
    Treasury,
    Population,
    GoodGrain,
    GoodOre,
    GoodGear,
    GoodCrate,
    BalanceScale,
    ScrollSeal,
    HammerTower,
    Crown,
    ProvinceCompass,
    AlertShield,
    Sun,
    Moon,
    Pause,
    Play,
    EditorGear,
}

impl PlayerIconKind {
    pub fn for_good(id: &str, category: &str) -> Self {
        let low_id = id.to_ascii_lowercase();
        let low_cat = category.to_ascii_lowercase();
        if low_id.contains("grain")
            || low_id.contains("food")
            || low_id.contains("wheat")
            || low_cat.contains("food")
            || low_cat.contains("agri")
        {
            Self::GoodGrain
        } else if low_id.contains("iron")
            || low_id.contains("ore")
            || low_id.contains("coal")
            || low_id.contains("gold")
            || low_cat.contains("raw")
            || low_cat.contains("mine")
        {
            Self::GoodOre
        } else if low_id.contains("tool")
            || low_id.contains("steel")
            || low_id.contains("weapon")
            || low_cat.contains("ind")
            || low_cat.contains("manuf")
        {
            Self::GoodGear
        } else {
            Self::GoodCrate
        }
    }
}

/// Рисует гербовый щит державы: форма щита, геральдическое деление по `country_id`,
/// реальный `CountryDef.color`, латунная окантовка и блик сверху.
pub fn draw_coat_of_arms(painter: &egui::Painter, rect: Rect, country_id: u16, rgb: [u8; 3]) {
    let w = rect.width();
    let h = rect.height();
    let l = rect.left();
    let t = rect.top();
    let cx = rect.center().x;

    // Контур классического треугольно-скруглённого щита (heater shield).
    let shield_pts = vec![
        Pos2::new(l + w * 0.08, t + h * 0.05),
        Pos2::new(l + w * 0.92, t + h * 0.05),
        Pos2::new(l + w * 0.92, t + h * 0.48),
        Pos2::new(l + w * 0.78, t + h * 0.76),
        Pos2::new(cx, t + h * 0.96),
        Pos2::new(l + w * 0.22, t + h * 0.76),
        Pos2::new(l + w * 0.08, t + h * 0.48),
    ];

    // Тень под щитом.
    let shadow_pts: Vec<Pos2> = shield_pts
        .iter()
        .map(|p| *p + Vec2::new(1.5, 2.5))
        .collect();
    painter.add(egui::Shape::convex_polygon(
        shadow_pts,
        Color32::from_black_alpha(135),
        Stroke::NONE,
    ));

    let primary = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let luma = (rgb[0] as u32 * 299 + rgb[1] as u32 * 587 + rgb[2] as u32 * 114) / 1000;
    let secondary = if luma > 130 {
        Color32::from_rgb(24, 30, 42)
    } else {
        palette::BRASS_BRIGHT
    };
    let dark_field = Color32::from_rgb(
        (rgb[0] as f32 * 0.45) as u8,
        (rgb[1] as f32 * 0.45) as u8,
        (rgb[2] as f32 * 0.45) as u8,
    );

    // Основное поле щита.
    painter.add(egui::Shape::convex_polygon(
        shield_pts.clone(),
        primary,
        Stroke::NONE,
    ));

    // Геральдическое деление по хэшу country_id.
    match country_id % 5 {
        0 => {
            // Рассечение (левая половина темнее, золотой шеврон/ромб по центру).
            let half = vec![
                Pos2::new(cx, t + h * 0.05),
                Pos2::new(l + w * 0.92, t + h * 0.05),
                Pos2::new(l + w * 0.92, t + h * 0.48),
                Pos2::new(l + w * 0.78, t + h * 0.76),
                Pos2::new(cx, t + h * 0.96),
            ];
            painter.add(egui::Shape::convex_polygon(half, dark_field, Stroke::NONE));
            let r = w.min(h) * 0.16;
            let mid_y = t + h * 0.44;
            let dia = vec![
                Pos2::new(cx, mid_y - r),
                Pos2::new(cx + r, mid_y),
                Pos2::new(cx, mid_y + r),
                Pos2::new(cx - r, mid_y),
            ];
            painter.add(egui::Shape::convex_polygon(dia, secondary, Stroke::NONE));
        }
        1 => {
            // Пояс (горизонтальная лента) + 2 звезды-ромба.
            let band = Rect::from_min_max(
                Pos2::new(l + w * 0.09, t + h * 0.36),
                Pos2::new(l + w * 0.91, t + h * 0.54),
            );
            painter.rect_filled(band, CornerRadius::ZERO, secondary);
        }
        2 => {
            // Прямой крест.
            let v_bar = Rect::from_min_max(
                Pos2::new(cx - w * 0.09, t + h * 0.06),
                Pos2::new(cx + w * 0.09, t + h * 0.92),
            );
            let h_bar = Rect::from_min_max(
                Pos2::new(l + w * 0.09, t + h * 0.34),
                Pos2::new(l + w * 0.91, t + h * 0.50),
            );
            painter.rect_filled(v_bar, CornerRadius::ZERO, secondary);
            painter.rect_filled(h_bar, CornerRadius::ZERO, secondary);
        }
        3 => {
            // Перевязь (диагональная полоса).
            let bend = vec![
                Pos2::new(l + w * 0.10, t + h * 0.16),
                Pos2::new(l + w * 0.24, t + h * 0.06),
                Pos2::new(l + w * 0.88, t + h * 0.56),
                Pos2::new(l + w * 0.76, t + h * 0.72),
            ];
            painter.add(egui::Shape::convex_polygon(bend, secondary, Stroke::NONE));
        }
        _ => {
            // Шеврон.
            let chev = vec![
                Pos2::new(l + w * 0.10, t + h * 0.48),
                Pos2::new(cx, t + h * 0.22),
                Pos2::new(l + w * 0.90, t + h * 0.48),
                Pos2::new(l + w * 0.90, t + h * 0.62),
                Pos2::new(cx, t + h * 0.36),
                Pos2::new(l + w * 0.10, t + h * 0.62),
            ];
            painter.add(egui::Shape::closed_line(
                chev,
                Stroke::new(w * 0.10, secondary),
            ));
        }
    }

    // Верхний глянцевый блик щита.
    let gloss = vec![
        Pos2::new(l + w * 0.11, t + h * 0.07),
        Pos2::new(l + w * 0.89, t + h * 0.07),
        Pos2::new(l + w * 0.89, t + h * 0.24),
        Pos2::new(l + w * 0.11, t + h * 0.34),
    ];
    painter.add(egui::Shape::convex_polygon(
        gloss,
        Color32::from_white_alpha(28),
        Stroke::NONE,
    ));

    // Двойная окантовка щита: внешняя тёмная, внутренняя золотая.
    painter.add(egui::Shape::closed_line(
        shield_pts.clone(),
        Stroke::new(2.2, palette::BORDER_DARK),
    ));
    painter.add(egui::Shape::closed_line(
        shield_pts,
        Stroke::new(1.2, palette::BRASS_BRIGHT),
    ));
}

/// Рисует векторную иконку нужного типа внутри `rect`.
pub fn draw_icon(painter: &egui::Painter, rect: Rect, kind: PlayerIconKind, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.42;
    let stroke = Stroke::new((r * 0.20).clamp(1.2, 2.2), color);

    match kind {
        PlayerIconKind::Treasury => {
            // Монета с ромбом внутри.
            painter.circle_filled(
                c,
                r * 0.92,
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 45),
            );
            painter.circle_stroke(c, r * 0.92, stroke);
            let inner_r = r * 0.42;
            let pts = vec![
                Pos2::new(c.x, c.y - inner_r),
                Pos2::new(c.x + inner_r, c.y),
                Pos2::new(c.x, c.y + inner_r),
                Pos2::new(c.x - inner_r, c.y),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        PlayerIconKind::Population => {
            // Два силуэта людей.
            let c1 = Pos2::new(c.x - r * 0.30, c.y - r * 0.32);
            let c2 = Pos2::new(c.x + r * 0.32, c.y - r * 0.22);
            painter.circle_filled(c1, r * 0.28, color);
            painter.circle_filled(
                c2,
                r * 0.23,
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 190),
            );
            let body1 = Rect::from_min_max(
                Pos2::new(c.x - r * 0.72, c.y + r * 0.05),
                Pos2::new(c.x + r * 0.12, c.y + r * 0.75),
            );
            let body2 = Rect::from_min_max(
                Pos2::new(c.x - r * 0.05, c.y + r * 0.12),
                Pos2::new(c.x + r * 0.72, c.y + r * 0.75),
            );
            painter.rect_filled(
                body2,
                CornerRadius::same(3),
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 180),
            );
            painter.rect_filled(body1, CornerRadius::same(3), color);
        }
        PlayerIconKind::GoodGrain => {
            // Колос пшеницы.
            painter.line_segment(
                [
                    Pos2::new(c.x - r * 0.45, c.y + r * 0.75),
                    Pos2::new(c.x + r * 0.45, c.y - r * 0.75),
                ],
                stroke,
            );
            for i in -1..=2 {
                let t = i as f32 * 0.26;
                let p = Pos2::new(c.x + r * t, c.y - r * t);
                painter.circle_filled(p + Vec2::new(-r * 0.24, -r * 0.08), r * 0.16, color);
                painter.circle_filled(p + Vec2::new(r * 0.24, r * 0.08), r * 0.16, color);
            }
        }
        PlayerIconKind::GoodOre => {
            // Кристалл/слиток руды.
            let pts = vec![
                Pos2::new(c.x, c.y - r * 0.85),
                Pos2::new(c.x + r * 0.75, c.y - r * 0.15),
                Pos2::new(c.x + r * 0.45, c.y + r * 0.75),
                Pos2::new(c.x - r * 0.45, c.y + r * 0.75),
                Pos2::new(c.x - r * 0.75, c.y - r * 0.15),
            ];
            painter.add(egui::Shape::convex_polygon(
                pts.clone(),
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 65),
                stroke,
            ));
            painter.line_segment(
                [
                    Pos2::new(c.x - r * 0.70, c.y - r * 0.15),
                    Pos2::new(c.x + r * 0.70, c.y - r * 0.15),
                ],
                stroke,
            );
        }
        PlayerIconKind::GoodGear | PlayerIconKind::EditorGear => {
            // Шестерня.
            painter.circle_stroke(c, r * 0.56, Stroke::new(r * 0.28, color));
            for i in 0..6 {
                let ang = (i as f32) * std::f32::consts::TAU / 6.0;
                let p0 = c + Vec2::new(ang.cos(), ang.sin()) * (r * 0.62);
                let p1 = c + Vec2::new(ang.cos(), ang.sin()) * (r * 0.94);
                painter.line_segment([p0, p1], Stroke::new(r * 0.30, color));
            }
        }
        PlayerIconKind::GoodCrate => {
            // Ящик с перевязью.
            let box_rect = Rect::from_center_size(c, Vec2::splat(r * 1.45));
            painter.rect_filled(
                box_rect,
                CornerRadius::same(1),
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 45),
            );
            painter.rect_stroke(
                box_rect,
                CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment([box_rect.left_top(), box_rect.right_bottom()], stroke);
        }
        PlayerIconKind::BalanceScale => {
            // Весы.
            painter.line_segment(
                [
                    Pos2::new(c.x, c.y - r * 0.8),
                    Pos2::new(c.x, c.y + r * 0.75),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - r * 0.5, c.y + r * 0.75),
                    Pos2::new(c.x + r * 0.5, c.y + r * 0.75),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - r * 0.85, c.y - r * 0.45),
                    Pos2::new(c.x + r * 0.85, c.y - r * 0.45),
                ],
                stroke,
            );
            painter.circle_stroke(Pos2::new(c.x - r * 0.68, c.y + r * 0.15), r * 0.25, stroke);
            painter.circle_stroke(Pos2::new(c.x + r * 0.68, c.y + r * 0.15), r * 0.25, stroke);
        }
        PlayerIconKind::ScrollSeal => {
            // Свиток с печатью.
            let body = Rect::from_center_size(c, Vec2::new(r * 1.35, r * 1.55));
            painter.rect_filled(
                body,
                CornerRadius::same(2),
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 35),
            );
            painter.rect_stroke(
                body,
                CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - r * 0.40, c.y - r * 0.35),
                    Pos2::new(c.x + r * 0.40, c.y - r * 0.35),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - r * 0.40, c.y),
                    Pos2::new(c.x + r * 0.30, c.y),
                ],
                stroke,
            );
            painter.circle_filled(
                Pos2::new(c.x + r * 0.35, c.y + r * 0.45),
                r * 0.26,
                palette::RUBY,
            );
        }
        PlayerIconKind::HammerTower => {
            // Башня с зубцами.
            let tower = Rect::from_min_max(
                Pos2::new(c.x - r * 0.55, c.y - r * 0.35),
                Pos2::new(c.x + r * 0.55, c.y + r * 0.80),
            );
            painter.rect_filled(
                tower,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 55),
            );
            painter.rect_stroke(tower, CornerRadius::ZERO, stroke, egui::StrokeKind::Inside);
            for dx in [-0.45, 0.0, 0.45] {
                let merlon = Rect::from_center_size(
                    Pos2::new(c.x + r * dx, c.y - r * 0.55),
                    Vec2::new(r * 0.28, r * 0.32),
                );
                painter.rect_filled(merlon, CornerRadius::ZERO, color);
            }
        }
        PlayerIconKind::Crown => {
            // Корона.
            let pts = vec![
                Pos2::new(c.x - r * 0.85, c.y + r * 0.55),
                Pos2::new(c.x - r * 0.90, c.y - r * 0.35),
                Pos2::new(c.x - r * 0.38, c.y + r * 0.05),
                Pos2::new(c.x, c.y - r * 0.65),
                Pos2::new(c.x + r * 0.38, c.y + r * 0.05),
                Pos2::new(c.x + r * 0.90, c.y - r * 0.35),
                Pos2::new(c.x + r * 0.85, c.y + r * 0.55),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
            painter.line_segment(
                [
                    Pos2::new(c.x - r * 0.85, c.y + r * 0.72),
                    Pos2::new(c.x + r * 0.85, c.y + r * 0.72),
                ],
                stroke,
            );
        }
        PlayerIconKind::ProvinceCompass => {
            // Роза ветров.
            painter.circle_stroke(c, r * 0.82, stroke);
            let pts = vec![
                Pos2::new(c.x, c.y - r * 0.72),
                Pos2::new(c.x + r * 0.22, c.y),
                Pos2::new(c.x, c.y + r * 0.72),
                Pos2::new(c.x - r * 0.22, c.y),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        PlayerIconKind::AlertShield => {
            // Восклицательный знак в ромбе.
            painter.line_segment(
                [
                    Pos2::new(c.x, c.y - r * 0.50),
                    Pos2::new(c.x, c.y + r * 0.15),
                ],
                Stroke::new(r * 0.28, color),
            );
            painter.circle_filled(Pos2::new(c.x, c.y + r * 0.48), r * 0.16, color);
        }
        PlayerIconKind::Sun => {
            painter.circle_filled(c, r * 0.44, color);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::TAU / 8.0;
                let p0 = c + Vec2::new(ang.cos(), ang.sin()) * (r * 0.62);
                let p1 = c + Vec2::new(ang.cos(), ang.sin()) * (r * 0.92);
                painter.line_segment([p0, p1], stroke);
            }
        }
        PlayerIconKind::Moon => {
            painter.circle_filled(c, r * 0.68, color);
            painter.circle_filled(
                c + Vec2::new(r * 0.30, -r * 0.20),
                r * 0.58,
                palette::SLATE_DEEP,
            );
        }
        PlayerIconKind::Pause => {
            let b1 = Rect::from_center_size(
                Pos2::new(c.x - r * 0.30, c.y),
                Vec2::new(r * 0.32, r * 1.1),
            );
            let b2 = Rect::from_center_size(
                Pos2::new(c.x + r * 0.30, c.y),
                Vec2::new(r * 0.32, r * 1.1),
            );
            painter.rect_filled(b1, CornerRadius::same(1), color);
            painter.rect_filled(b2, CornerRadius::same(1), color);
        }
        PlayerIconKind::Play => {
            let pts = vec![
                Pos2::new(c.x - r * 0.42, c.y - r * 0.62),
                Pos2::new(c.x + r * 0.68, c.y),
                Pos2::new(c.x - r * 0.42, c.y + r * 0.62),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
    }
}

/// Рисует иконку из 16 отдельных tight-trim спрайтов (`128×128`), если они загружены,
/// иначе — чёткую векторную иконку `draw_icon`.
pub fn draw_icon_with_assets(
    painter: &egui::Painter,
    rect: Rect,
    kind: PlayerIconKind,
    color: Color32,
    textures: &PlayerThemeTextures,
) {
    let main_idx: Option<usize> = match kind {
        PlayerIconKind::Crown => Some(0),
        PlayerIconKind::Treasury => Some(1),
        PlayerIconKind::HammerTower => Some(2),
        PlayerIconKind::Population => Some(3),
        PlayerIconKind::BalanceScale => Some(4),
        PlayerIconKind::ScrollSeal => Some(5),
        PlayerIconKind::ProvinceCompass => Some(6),
        PlayerIconKind::EditorGear => Some(7),
        _ => None,
    };
    let uv_full = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    if let Some(idx) = main_idx
        && let Some(tex) = &textures.main_icons[idx]
    {
        painter.image(tex.id(), rect, uv_full, Color32::WHITE);
        return;
    }

    let res_idx: Option<usize> = match kind {
        PlayerIconKind::GoodGrain => Some(0),
        PlayerIconKind::GoodCrate => Some(1),
        PlayerIconKind::GoodOre => Some(2),
        PlayerIconKind::GoodGear => Some(4),
        _ => None,
    };
    if let Some(idx) = res_idx
        && let Some(tex) = &textures.resource_icons[idx]
    {
        painter.image(tex.id(), rect, uv_full, Color32::WHITE);
        return;
    }

    draw_icon(painter, rect, kind, color);
}

/// Векторный крестик закрытия `×` (без риска `□`).
pub fn draw_close_x(painter: &egui::Painter, rect: Rect, color: Color32) {
    let r = rect.shrink(rect.width() * 0.28);
    let s = Stroke::new(1.6, color);
    painter.line_segment([r.left_top(), r.right_bottom()], s);
    painter.line_segment([r.right_top(), r.left_bottom()], s);
}

/// Векторная стрелка вверх `▲` или вниз `▼`.
pub fn draw_trend_arrow(
    painter: &egui::Painter,
    center: Pos2,
    size: f32,
    up: bool,
    color: Color32,
) {
    let h = size * 0.5;
    let pts = if up {
        vec![
            Pos2::new(center.x, center.y - h),
            Pos2::new(center.x + h, center.y + h * 0.7),
            Pos2::new(center.x - h, center.y + h * 0.7),
        ]
    } else {
        vec![
            Pos2::new(center.x - h, center.y - h * 0.7),
            Pos2::new(center.x + h, center.y - h * 0.7),
            Pos2::new(center.x, center.y + h),
        ]
    };
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Декоративный пейзажный баннер биома для шапки карточки провинции.
pub fn draw_biome_banner(painter: &egui::Painter, rect: Rect, terrain: &str) {
    let (sky, horizon, silhouette) = match terrain {
        "sea" => (
            Color32::from_rgb(24, 48, 78),
            Color32::from_rgb(38, 86, 122),
            Color32::from_rgb(16, 40, 62),
        ),
        "hills" => (
            Color32::from_rgb(44, 58, 72),
            Color32::from_rgb(76, 86, 62),
            Color32::from_rgb(36, 44, 30),
        ),
        "mountains" => (
            Color32::from_rgb(38, 48, 66),
            Color32::from_rgb(86, 92, 106),
            Color32::from_rgb(28, 32, 42),
        ),
        "swamp" => (
            Color32::from_rgb(32, 46, 42),
            Color32::from_rgb(56, 74, 54),
            Color32::from_rgb(22, 34, 24),
        ),
        _ => (
            Color32::from_rgb(48, 64, 82),
            Color32::from_rgb(88, 104, 64),
            Color32::from_rgb(34, 46, 28),
        ),
    };
    fill_vertical_gradient(painter, rect, sky, horizon);

    // Силуэт рельефа по нижней трети баннера.
    let l = rect.left();
    let r = rect.right();
    let b = rect.bottom();
    let h = rect.height();
    let pts = match terrain {
        "mountains" => vec![
            Pos2::new(l, b),
            Pos2::new(l, b - h * 0.25),
            Pos2::new(l + rect.width() * 0.22, b - h * 0.62),
            Pos2::new(l + rect.width() * 0.42, b - h * 0.34),
            Pos2::new(l + rect.width() * 0.65, b - h * 0.72),
            Pos2::new(l + rect.width() * 0.85, b - h * 0.38),
            Pos2::new(r, b - h * 0.48),
            Pos2::new(r, b),
        ],
        "sea" => vec![
            Pos2::new(l, b),
            Pos2::new(l, b - h * 0.32),
            Pos2::new(l + rect.width() * 0.33, b - h * 0.26),
            Pos2::new(l + rect.width() * 0.66, b - h * 0.36),
            Pos2::new(r, b - h * 0.28),
            Pos2::new(r, b),
        ],
        _ => vec![
            Pos2::new(l, b),
            Pos2::new(l, b - h * 0.28),
            Pos2::new(l + rect.width() * 0.30, b - h * 0.44),
            Pos2::new(l + rect.width() * 0.62, b - h * 0.32),
            Pos2::new(l + rect.width() * 0.84, b - h * 0.42),
            Pos2::new(r, b - h * 0.26),
            Pos2::new(r, b),
        ],
    };
    painter.add(egui::Shape::convex_polygon(pts, silhouette, Stroke::NONE));
    painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(65));
}
