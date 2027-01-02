//! Тема, текстуры ассетов, 3-slice рамки и кастомные примитивы отрисовки в духе Paradox (CK3 / EU5 / Vic3).

use egui::{
    Color32, ColorImage, CornerRadius, FontFamily, FontId, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, epaint::Mesh,
};

/// Палитра материалов: глубокий сланец, античная латунь, бирюзовая эмаль, слоновая кость.
pub mod palette {
    use egui::Color32;

    pub const SLATE_DEEP: Color32 = Color32::from_rgb(18, 22, 30);
    pub const SLATE_MID: Color32 = Color32::from_rgb(24, 30, 41);
    pub const SLATE_LIGHT: Color32 = Color32::from_rgb(33, 41, 56);
    pub const SLATE_CARD: Color32 = Color32::from_rgb(21, 27, 36);
    pub const SLATE_TROUGH: Color32 = Color32::from_rgb(12, 15, 21);

    pub const BRASS_BRIGHT: Color32 = Color32::from_rgb(232, 201, 126);
    pub const BRASS_MID: Color32 = Color32::from_rgb(200, 162, 82);
    pub const BRASS_DIM: Color32 = Color32::from_rgb(142, 110, 48);
    pub const BRASS_SHADOW: Color32 = Color32::from_rgb(63, 49, 24);
    pub const BORDER_DARK: Color32 = Color32::from_rgb(10, 13, 18);

    pub const TURQUOISE: Color32 = Color32::from_rgb(46, 148, 142);
    pub const EMERALD: Color32 = Color32::from_rgb(92, 194, 138);
    pub const RUBY: Color32 = Color32::from_rgb(217, 91, 91);
    pub const AMBER: Color32 = Color32::from_rgb(224, 162, 74);
    pub const AZURE: Color32 = Color32::from_rgb(94, 158, 214);
    pub const CRIMSON_RIBBON: Color32 = Color32::from_rgb(112, 26, 32);

    pub const IVORY: Color32 = Color32::from_rgb(236, 228, 210);
    pub const BRONZE_TEXT: Color32 = Color32::from_rgb(168, 158, 138);
    pub const MUTED_TEXT: Color32 = Color32::from_rgb(116, 112, 102);
}

/// Опциональные текстуры ассетов, загруженные `render_client` с диска (`game/gfx/ui/`).
#[derive(Clone, Default)]
pub struct PlayerDiskTextures {
    pub slate: Option<TextureHandle>,
    pub main_icons: [Option<TextureHandle>; 8],
    pub resource_icons: [Option<TextureHandle>; 8],
    pub header_banner: Option<TextureHandle>,
    pub divider_ornate: Option<TextureHandle>,
    pub corner_tl: Option<TextureHandle>,
    pub corner_tr: Option<TextureHandle>,
    pub corner_bl: Option<TextureHandle>,
    pub corner_br: Option<TextureHandle>,
    pub border_vert_a: Option<TextureHandle>,
    pub border_vert_b: Option<TextureHandle>,
    pub medallion_frame: Option<TextureHandle>,
    pub ribbon_crest: Option<TextureHandle>,
}

/// Кэшированные текстуры темы (ассеты с диска + процедурный fallback).
pub struct PlayerThemeTextures {
    pub slate_grain: TextureHandle,
    pub slate_bg: Option<TextureHandle>,
    pub main_icons: [Option<TextureHandle>; 8],
    pub resource_icons: [Option<TextureHandle>; 8],
    pub header_banner: Option<TextureHandle>,
    pub divider_ornate: Option<TextureHandle>,
    pub corner_tl: Option<TextureHandle>,
    pub corner_tr: Option<TextureHandle>,
    pub corner_bl: Option<TextureHandle>,
    pub corner_br: Option<TextureHandle>,
    pub border_vert_a: Option<TextureHandle>,
    pub border_vert_b: Option<TextureHandle>,
    pub medallion_frame: Option<TextureHandle>,
    pub ribbon_crest: Option<TextureHandle>,
    pub metallic_sheen: TextureHandle,
    pub vignette: TextureHandle,
}

impl PlayerThemeTextures {
    pub fn get_or_init(ctx: &egui::Context) -> Self {
        let disk = ctx
            .data(|d| {
                d.get_temp::<PlayerDiskTextures>(egui::Id::unique("player_ui_disk_assets_v1"))
            })
            .unwrap_or_default();

        let id = egui::Id::unique("player_theme_textures_v1");
        if let Some(cached) = ctx.data(|d| d.get_temp::<CachedHandles>(id)) {
            return Self {
                slate_grain: cached.slate_grain,
                slate_bg: disk.slate,
                main_icons: disk.main_icons,
                resource_icons: disk.resource_icons,
                header_banner: disk.header_banner,
                divider_ornate: disk.divider_ornate,
                corner_tl: disk.corner_tl,
                corner_tr: disk.corner_tr,
                corner_bl: disk.corner_bl,
                corner_br: disk.corner_br,
                border_vert_a: disk.border_vert_a,
                border_vert_b: disk.border_vert_b,
                medallion_frame: disk.medallion_frame,
                ribbon_crest: disk.ribbon_crest,
                metallic_sheen: cached.metallic_sheen,
                vignette: cached.vignette,
            };
        }

        let slate_grain = ctx.load_texture(
            "paradox_slate_grain",
            generate_slate_grain(128),
            TextureOptions::LINEAR_REPEAT,
        );
        let metallic_sheen = ctx.load_texture(
            "paradox_metallic_sheen",
            generate_metallic_sheen(64),
            TextureOptions::LINEAR,
        );
        let vignette = ctx.load_texture(
            "paradox_vignette",
            generate_vignette(64),
            TextureOptions::LINEAR,
        );

        let cached = CachedHandles {
            slate_grain: slate_grain.clone(),
            metallic_sheen: metallic_sheen.clone(),
            vignette: vignette.clone(),
        };
        ctx.data_mut(|d| d.insert_temp(id, cached));

        Self {
            slate_grain,
            slate_bg: disk.slate,
            main_icons: disk.main_icons,
            resource_icons: disk.resource_icons,
            header_banner: disk.header_banner,
            divider_ornate: disk.divider_ornate,
            corner_tl: disk.corner_tl,
            corner_tr: disk.corner_tr,
            corner_bl: disk.corner_bl,
            corner_br: disk.corner_br,
            border_vert_a: disk.border_vert_a,
            border_vert_b: disk.border_vert_b,
            medallion_frame: disk.medallion_frame,
            ribbon_crest: disk.ribbon_crest,
            metallic_sheen,
            vignette,
        }
    }
}

#[derive(Clone)]
struct CachedHandles {
    slate_grain: TextureHandle,
    metallic_sheen: TextureHandle,
    vignette: TextureHandle,
}

fn hash2d(x: u32, y: u32) -> u32 {
    let mut h = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

fn generate_slate_grain(size: usize) -> ColorImage {
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let n = (hash2d(x as u32, y as u32) & 0xff) as i32;
            let diag = if (x + y) % 4 == 0 { 8 } else { 0 };
            let delta = ((n - 128) / 14) + diag;
            let base = (28 + delta).clamp(8, 56) as u8;
            let alpha = (18 + (n % 16)).clamp(10, 38) as u8;
            pixels.push(Color32::from_rgba_unmultiplied(
                base,
                base + 3,
                base + 8,
                alpha,
            ));
        }
    }
    ColorImage::new([size, size], pixels)
}

fn generate_metallic_sheen(size: usize) -> ColorImage {
    let mut pixels = Vec::with_capacity(size * size);
    let denom = (size.saturating_sub(1)).max(1) as f32;
    for y in 0..size {
        let ny = y as f32 / denom;
        let band = (1.0 - (ny * 2.0 - 0.35).abs()).clamp(0.0, 1.0);
        let alpha = (band * band * 24.0) as u8;
        for _x in 0..size {
            pixels.push(Color32::from_rgba_unmultiplied(245, 222, 165, alpha));
        }
    }
    ColorImage::new([size, size], pixels)
}

fn generate_vignette(size: usize) -> ColorImage {
    let mut pixels = Vec::with_capacity(size * size);
    let denom = (size.saturating_sub(1)).max(1) as f32;
    for y in 0..size {
        let dy = (y as f32 / denom) * 2.0 - 1.0;
        for x in 0..size {
            let dx = (x as f32 / denom) * 2.0 - 1.0;
            let r = (dx * dx * 0.65 + dy * dy * 0.65).clamp(0.0, 1.0);
            let alpha = (r * r * 55.0) as u8;
            pixels.push(Color32::from_rgba_unmultiplied(6, 8, 12, alpha));
        }
    }
    ColorImage::new([size, size], pixels)
}

pub fn display_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

pub fn ui_font(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn mono_font(size: f32) -> FontId {
    FontId::monospace(size)
}

pub fn fill_vertical_gradient(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    let idx = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(idx, idx + 1, idx + 2);
    mesh.add_triangle(idx, idx + 2, idx + 3);
    painter.add(egui::Shape::mesh(mesh));
}

pub fn overlay_slate_grain(painter: &egui::Painter, rect: Rect, tex: &TextureHandle) {
    let uv = Rect::from_min_max(
        Pos2::ZERO,
        Pos2::new(rect.width() / 128.0, rect.height() / 128.0),
    );
    painter.image(tex.id(), rect, uv, Color32::from_white_alpha(200));
}

/// Рисует текст с тёмной тенью `(+1, +1)` для читаемости поверх орнаментов.
pub fn draw_text_shadowed(
    painter: &egui::Painter,
    pos: Pos2,
    align: egui::Align2,
    text: &str,
    font: FontId,
    color: Color32,
) {
    painter.text(
        pos + Vec2::new(1.2, 1.2),
        align,
        text,
        font.clone(),
        Color32::from_black_alpha(190),
    );
    painter.text(pos, align, text, font, color);
}

/// Рисует 3-slice горизонтальный баннер/разделитель без сплющивания центрального элемента.
pub fn draw_3slice_horizontal(
    painter: &egui::Painter,
    rect: Rect,
    tex: &TextureHandle,
    cap_u: f32,
    center_u_half: f32,
    tint: Color32,
) {
    let h = rect.height().max(1.0);
    let cap_w = (h * 1.1).min(rect.width() * 0.28);
    let center_w = (h * 1.2).min((rect.width() - cap_w * 2.0).max(0.0));
    let stretch_w = ((rect.width() - cap_w * 2.0 - center_w) * 0.5).max(0.0);

    let x0 = rect.left();
    let x1 = x0 + cap_w;
    let x2 = x1 + stretch_w;
    let x3 = x2 + center_w;
    let x4 = x3 + stretch_w;
    let x5 = rect.right();

    let u_c0 = (0.5 - center_u_half).max(cap_u + 0.02);
    let u_c1 = (0.5 + center_u_half).min(1.0 - cap_u - 0.02);

    // Левый край.
    painter.image(
        tex.id(),
        Rect::from_min_max(Pos2::new(x0, rect.top()), Pos2::new(x1, rect.bottom())),
        Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(cap_u, 1.0)),
        tint,
    );
    // Левый тянущийся сегмент.
    if stretch_w > 0.5 {
        painter.image(
            tex.id(),
            Rect::from_min_max(Pos2::new(x1, rect.top()), Pos2::new(x2, rect.bottom())),
            Rect::from_min_max(Pos2::new(cap_u, 0.0), Pos2::new(u_c0, 1.0)),
            tint,
        );
    }
    // Центральный ромб/орнамент (сохраняет пропорции).
    if center_w > 0.5 {
        painter.image(
            tex.id(),
            Rect::from_min_max(Pos2::new(x2, rect.top()), Pos2::new(x3, rect.bottom())),
            Rect::from_min_max(Pos2::new(u_c0, 0.0), Pos2::new(u_c1, 1.0)),
            tint,
        );
    }
    // Правый тянущийся сегмент.
    if stretch_w > 0.5 {
        painter.image(
            tex.id(),
            Rect::from_min_max(Pos2::new(x3, rect.top()), Pos2::new(x4, rect.bottom())),
            Rect::from_min_max(Pos2::new(u_c1, 0.0), Pos2::new(1.0 - cap_u, 1.0)),
            tint,
        );
    }
    // Правый край.
    painter.image(
        tex.id(),
        Rect::from_min_max(Pos2::new(x4, rect.top()), Pos2::new(x5, rect.bottom())),
        Rect::from_min_max(Pos2::new(1.0 - cap_u, 0.0), Pos2::new(1.0, 1.0)),
        tint,
    );
}

/// Рисует фирменную панель Paradox с чётко видимой фактурой сланца/дамаска,
/// вертикальными бордюрами, многослойной фаской и угловыми накладками.
pub fn draw_paradox_panel(
    painter: &egui::Painter,
    rect: Rect,
    textures: &PlayerThemeTextures,
    use_damask: bool,
) {
    draw_paradox_panel_styled(painter, rect, textures, use_damask, false);
}

/// Вариант панели с опциональными декоративными уголками и вертикальными бордюрами (для фолиантов).
pub fn draw_paradox_panel_styled(
    painter: &egui::Painter,
    rect: Rect,
    textures: &PlayerThemeTextures,
    use_damask: bool,
    ornate_folio: bool,
) {
    if !rect.is_positive() {
        return;
    }

    // 1. Внешняя тень (2–4px, alpha ~0.45).
    for (expand, alpha) in [(5.0, 34), (2.5, 72), (1.0, 115)] {
        painter.rect_filled(
            rect.expand(expand),
            CornerRadius::same(2),
            Color32::from_black_alpha(alpha),
        );
    }

    // 2. Базовый градиент + ВИДИМАЯ гравировка `bg_slate` (без глухой черноты).
    fill_vertical_gradient(
        painter,
        rect,
        Color32::from_rgb(36, 44, 58),
        Color32::from_rgb(24, 30, 40),
    );

    if let Some(tex) = &textures.slate_bg {
        let tile = 380.0;
        let uv = Rect::from_min_max(
            Pos2::ZERO,
            Pos2::new(rect.width() / tile, rect.height() / tile),
        );
        painter.image(tex.id(), rect, uv, Color32::from_white_alpha(240));
        painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(38));
    } else {
        overlay_slate_grain(painter, rect, &textures.slate_grain);
    }
    let _ = use_damask;

    // Лёгкая виньетка по краям.
    painter.image(
        textures.vignette.id(),
        rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::from_white_alpha(120),
    );

    // 3. Вертикальные бордюры для фолиантов.
    if ornate_folio {
        let bw = 10.0;
        if let Some(bl) = &textures.border_vert_a {
            let lr = Rect::from_min_max(
                Pos2::new(rect.left() + 2.0, rect.top() + 28.0),
                Pos2::new(rect.left() + 2.0 + bw, rect.bottom() - 28.0),
            );
            if lr.height() > 16.0 {
                let uv =
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, (lr.height() / 48.0).max(1.0)));
                painter.image(bl.id(), lr, uv, Color32::from_white_alpha(210));
            }
        }
        if let Some(br) = textures
            .border_vert_b
            .as_ref()
            .or(textures.border_vert_a.as_ref())
        {
            let rr = Rect::from_min_max(
                Pos2::new(rect.right() - 2.0 - bw, rect.top() + 28.0),
                Pos2::new(rect.right() - 2.0, rect.bottom() - 28.0),
            );
            if rr.height() > 16.0 {
                let uv =
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, (rr.height() / 48.0).max(1.0)));
                painter.image(br.id(), rr, uv, Color32::from_white_alpha(210));
            }
        }
    }

    // 4. Многослойный борт (Bevel): внешняя тёмная грань -> латунный хайлайт -> бронзовая фаска.
    painter.rect_stroke(
        rect,
        CornerRadius::same(2),
        Stroke::new(1.5, palette::BORDER_DARK),
        StrokeKind::Outside,
    );
    let inner = rect.shrink(1.0);
    painter.rect_stroke(
        inner,
        CornerRadius::same(1),
        Stroke::new(1.2, palette::BRASS_MID),
        StrokeKind::Inside,
    );
    painter.line_segment(
        [
            Pos2::new(inner.left() + 2.0, inner.top() + 0.5),
            Pos2::new(inner.right() - 2.0, inner.top() + 0.5),
        ],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(240, 212, 140, 140)),
    );
    painter.line_segment(
        [
            Pos2::new(inner.left() + 2.0, inner.bottom() - 0.5),
            Pos2::new(inner.right() - 2.0, inner.bottom() - 0.5),
        ],
        Stroke::new(1.0, palette::BRASS_SHADOW),
    );

    // 5. Уголки-накладки (40x40px для фолиантов или заклёпки для компактных плашек).
    if ornate_folio
        && let (Some(tl), Some(tr), Some(bl), Some(br)) = (
            &textures.corner_tl,
            &textures.corner_tr,
            &textures.corner_bl,
            &textures.corner_br,
        )
    {
        let cs = 38.0;
        let uv_full = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        painter.image(
            tl.id(),
            Rect::from_min_size(rect.left_top() + Vec2::new(1.0, 1.0), Vec2::splat(cs)),
            uv_full,
            Color32::WHITE,
        );
        painter.image(
            tr.id(),
            Rect::from_min_size(
                Pos2::new(rect.right() - cs - 1.0, rect.top() + 1.0),
                Vec2::splat(cs),
            ),
            uv_full,
            Color32::WHITE,
        );
        painter.image(
            bl.id(),
            Rect::from_min_size(
                Pos2::new(rect.left() + 1.0, rect.bottom() - cs - 1.0),
                Vec2::splat(cs),
            ),
            uv_full,
            Color32::WHITE,
        );
        painter.image(
            br.id(),
            Rect::from_min_size(
                Pos2::new(rect.right() - cs - 1.0, rect.bottom() - cs - 1.0),
                Vec2::splat(cs),
            ),
            uv_full,
            Color32::WHITE,
        );
    } else {
        draw_corner_rivets(painter, rect, palette::BRASS_MID);
    }
}

pub fn draw_corner_rivets(painter: &egui::Painter, rect: Rect, color: Color32) {
    let len = 6.0;
    let corners = [
        (rect.left_top(), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)),
        (rect.right_top(), Vec2::new(-1.0, 0.0), Vec2::new(0.0, 1.0)),
        (
            rect.left_bottom(),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, -1.0),
        ),
        (
            rect.right_bottom(),
            Vec2::new(-1.0, 0.0),
            Vec2::new(0.0, -1.0),
        ),
    ];
    let stroke = Stroke::new(1.5, color);
    for (p, dx, dy) in corners {
        painter.line_segment([p, p + dx * len], stroke);
        painter.line_segment([p, p + dy * len], stroke);
        draw_diamond(painter, p + (dx + dy) * 2.5, 2.0, palette::BRASS_BRIGHT);
    }
}

pub fn draw_diamond(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let pts = vec![
        Pos2::new(center.x, center.y - radius),
        Pos2::new(center.x + radius, center.y),
        Pos2::new(center.x, center.y + radius),
        Pos2::new(center.x - radius, center.y),
    ];
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

pub fn draw_divider_diamond(painter: &egui::Painter, x0: f32, x1: f32, y: f32) {
    let mid = (x0 + x1) * 0.5;
    let stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(142, 110, 48, 175));
    if mid - 8.0 > x0 {
        painter.line_segment([Pos2::new(x0, y), Pos2::new(mid - 8.0, y)], stroke);
    }
    if x1 > mid + 8.0 {
        painter.line_segment([Pos2::new(mid + 8.0, y), Pos2::new(x1, y)], stroke);
    }
    draw_diamond(painter, Pos2::new(mid, y), 3.5, palette::BRASS_MID);
}

/// Орнаментный разделитель на базе 3-slice `divider_ornate.png` (без сплющивания ромба!).
pub fn draw_divider_ornate(
    painter: &egui::Painter,
    x0: f32,
    x1: f32,
    y: f32,
    textures: &PlayerThemeTextures,
) {
    if let Some(tex) = &textures.divider_ornate {
        let r = Rect::from_min_max(Pos2::new(x0, y - 9.0), Pos2::new(x1, y + 9.0));
        draw_3slice_horizontal(painter, r, tex, 0.14, 0.09, Color32::WHITE);
    } else {
        draw_divider_diamond(painter, x0, x1, y);
    }
}

/// Орнаментный заголовок на базе 3-slice `header_banner.png` с контрастной подложкой под текст.
pub fn draw_ornate_header(
    painter: &egui::Painter,
    rect: Rect,
    title: &str,
    font_size: f32,
    textures: &PlayerThemeTextures,
) {
    if let Some(banner) = &textures.header_banner {
        fill_vertical_gradient(
            painter,
            rect,
            Color32::from_rgb(30, 36, 48),
            Color32::from_rgb(16, 20, 28),
        );
        draw_3slice_horizontal(
            painter,
            rect,
            banner,
            0.18,
            0.09,
            Color32::from_rgb(185, 175, 155),
        );
        // Полупрозрачная тёмно-сланцевая лента под текстом, чтобы светлая антиква не сливалась с ромбом.
        let band = Rect::from_min_max(
            Pos2::new(rect.left() + 10.0, rect.top() + 5.0),
            Pos2::new(rect.right() - 34.0, rect.bottom() - 5.0),
        );
        painter.rect_filled(band, CornerRadius::same(2), Color32::from_black_alpha(125));
    } else {
        fill_vertical_gradient(
            painter,
            rect,
            Color32::from_rgb(38, 46, 62),
            Color32::from_rgb(20, 26, 36),
        );
        painter.image(
            textures.metallic_sheen.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::from_white_alpha(120),
        );
    }
    draw_text_shadowed(
        painter,
        Pos2::new(rect.left() + 18.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        display_font(font_size),
        palette::IVORY,
    );
}

pub fn draw_beveled_badge(painter: &egui::Painter, rect: Rect, fill: Color32, border: Color32) {
    painter.rect_filled(rect, CornerRadius::same(2), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(2),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    painter.line_segment(
        [
            Pos2::new(rect.left() + 2.0, rect.top() + 0.5),
            Pos2::new(rect.right() - 2.0, rect.top() + 0.5),
        ],
        Stroke::new(1.0, Color32::from_white_alpha(38)),
    );
}

/// Кастомный бронзово-бирюзовый слайдер налога с ромбовидным бегунком.
pub fn draw_brass_tax_slider(ui: &mut Ui, cur_pct: f32, max_pct: f32) -> Option<f32> {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::click_and_drag());
    let mut new_pct = None;
    let max_p = max_pct.max(1.0);
    let mut frac = (cur_pct / max_p).clamp(0.0, 1.0);

    if (resp.dragged() || resp.clicked())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let pad = 8.0;
        let track_w = (rect.width() - pad * 2.0).max(1.0);
        frac = ((pos.x - (rect.left() + pad)) / track_w).clamp(0.0, 1.0);
        new_pct = Some((frac * max_p).round());
    }

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let pad = 8.0;
        let track_r = Rect::from_min_max(
            Pos2::new(rect.left() + pad, rect.center().y - 4.0),
            Pos2::new(rect.right() - pad, rect.center().y + 4.0),
        );
        painter.rect_filled(track_r, CornerRadius::same(2), palette::SLATE_TROUGH);
        let fill_w = track_r.width() * frac;
        if fill_w > 1.0 {
            let fill_r = Rect::from_min_size(track_r.min, Vec2::new(fill_w, track_r.height()));
            painter.rect_filled(fill_r, CornerRadius::same(2), palette::TURQUOISE);
        }
        painter.rect_stroke(
            track_r,
            CornerRadius::same(2),
            Stroke::new(1.0, palette::BRASS_DIM),
            StrokeKind::Inside,
        );

        let thumb_x = track_r.left() + fill_w;
        let thumb_c = Pos2::new(thumb_x, rect.center().y);
        let r = if resp.hovered() || resp.dragged() {
            8.0
        } else {
            7.0
        };
        let pts = vec![
            Pos2::new(thumb_c.x, thumb_c.y - r),
            Pos2::new(thumb_c.x + r, thumb_c.y),
            Pos2::new(thumb_c.x, thumb_c.y + r),
            Pos2::new(thumb_c.x - r, thumb_c.y),
        ];
        painter.add(egui::Shape::convex_polygon(
            pts,
            if resp.hovered() || resp.dragged() {
                palette::BRASS_BRIGHT
            } else {
                palette::BRASS_MID
            },
            Stroke::new(1.5, palette::BORDER_DARK),
        ));
    }
    new_pct
}

pub fn draw_brass_button(
    ui: &mut Ui,
    size: Vec2,
    label: &str,
    font_size: f32,
    enabled: bool,
    selected: bool,
    accent: Option<Color32>,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(
        size,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let hovered = enabled && response.hovered();
        let pressed = enabled && response.is_pointer_button_down_on();

        let (top_c, bot_c, border_c, text_c) = if !enabled {
            (
                Color32::from_rgb(24, 28, 36),
                Color32::from_rgb(17, 20, 27),
                Color32::from_rgb(65, 62, 54),
                palette::MUTED_TEXT,
            )
        } else if pressed {
            (
                Color32::from_rgb(76, 58, 25),
                Color32::from_rgb(112, 86, 38),
                palette::BRASS_BRIGHT,
                palette::IVORY,
            )
        } else if selected {
            (
                Color32::from_rgb(38, 102, 98),
                Color32::from_rgb(24, 68, 66),
                palette::BRASS_BRIGHT,
                palette::IVORY,
            )
        } else if hovered {
            (
                Color32::from_rgb(82, 65, 34),
                Color32::from_rgb(48, 39, 24),
                palette::BRASS_BRIGHT,
                Color32::from_rgb(252, 244, 225),
            )
        } else {
            (
                Color32::from_rgb(44, 52, 66),
                Color32::from_rgb(25, 31, 42),
                accent.unwrap_or(palette::BRASS_DIM),
                palette::IVORY,
            )
        };

        if hovered || selected {
            painter.rect_filled(
                rect.expand(2.0),
                CornerRadius::same(2),
                Color32::from_rgba_unmultiplied(232, 201, 126, 28),
            );
        }

        fill_vertical_gradient(painter, rect, top_c, bot_c);

        if !enabled {
            let step = 8.0;
            let mut x = rect.left() - rect.height();
            let hatch_stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 10));
            while x < rect.right() {
                let p0 = Pos2::new(
                    x.max(rect.left()),
                    (rect.bottom() - (x - rect.left()).max(0.0)).max(rect.top()),
                );
                let p1 = Pos2::new((x + rect.height()).min(rect.right()), rect.top());
                if p0.x < rect.right() && p1.x > rect.left() {
                    painter.line_segment([p0, p1], hatch_stroke);
                }
                x += step;
            }
        }

        painter.rect_stroke(
            rect,
            CornerRadius::same(2),
            Stroke::new(1.0, border_c),
            StrokeKind::Inside,
        );
        if enabled {
            painter.line_segment(
                [
                    Pos2::new(rect.left() + 2.0, rect.top() + 1.0),
                    Pos2::new(rect.right() - 2.0, rect.top() + 1.0),
                ],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(232, 201, 126, 95)),
            );
        }

        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            label,
            ui_font(font_size),
            text_c,
        );
    }
    response
}

pub fn draw_gauge_bar(
    painter: &egui::Painter,
    rect: Rect,
    value_frac: f32,
    zones: &[(f32, f32, Color32, bool)],
    fill_color: Color32,
) {
    let frac = value_frac.clamp(0.0, 1.0);
    painter.rect_filled(rect, CornerRadius::same(2), palette::SLATE_TROUGH);

    if zones.is_empty() {
        let fill_w = rect.width() * frac;
        if fill_w > 1.0 {
            let fill_rect = Rect::from_min_size(rect.min, Vec2::new(fill_w, rect.height()));
            fill_vertical_gradient(
                painter,
                fill_rect,
                fill_color,
                Color32::from_rgba_unmultiplied(
                    fill_color.r(),
                    fill_color.g(),
                    fill_color.b(),
                    150,
                ),
            );
        }
    } else {
        for &(a, b, col, active) in zones {
            let x0 = rect.left() + rect.width() * a.clamp(0.0, 1.0);
            let x1 = rect.left() + rect.width() * b.clamp(0.0, 1.0);
            if x1 > x0 {
                let z_rect = Rect::from_min_max(
                    Pos2::new(x0, rect.top() + 1.0),
                    Pos2::new(x1, rect.bottom() - 1.0),
                );
                let alpha = if active { 115 } else { 42 };
                painter.rect_filled(
                    z_rect,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), alpha),
                );
            }
        }
        let fill_w = rect.width() * frac;
        if fill_w > 1.0 {
            let fill_rect = Rect::from_min_max(
                Pos2::new(rect.left(), rect.top() + 2.0),
                Pos2::new(rect.left() + fill_w, rect.bottom() - 2.0),
            );
            painter.rect_filled(
                fill_rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(
                    fill_color.r(),
                    fill_color.g(),
                    fill_color.b(),
                    170,
                ),
            );
        }
        for &(a, b, _, _) in zones {
            for t in [a, b] {
                if t > 0.01 && t < 0.99 {
                    let x = rect.left() + rect.width() * t;
                    painter.line_segment(
                        [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
                        Stroke::new(1.5, palette::BRASS_MID),
                    );
                }
            }
        }
    }

    painter.rect_stroke(
        rect,
        CornerRadius::same(2),
        Stroke::new(1.0, palette::BRASS_DIM),
        StrokeKind::Inside,
    );

    let marker_x = (rect.left() + rect.width() * frac).clamp(rect.left() + 2.0, rect.right() - 2.0);
    painter.line_segment(
        [
            Pos2::new(marker_x, rect.top() - 2.0),
            Pos2::new(marker_x, rect.bottom() + 2.0),
        ],
        Stroke::new(2.5, palette::BRASS_BRIGHT),
    );
    draw_diamond(
        painter,
        Pos2::new(marker_x, rect.top() - 2.0),
        3.5,
        palette::IVORY,
    );
}
