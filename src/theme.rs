use egui::{
    Color32, Context, FontData, FontDefinitions, FontFamily, Mesh, Painter, Pos2, Rect, Shape,
    Stroke, Visuals,
};
use std::f32::consts::TAU;
use std::sync::{Arc, OnceLock};

use crate::model::FileCategory;
use crate::settings::Language;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    /// Curated vivid Aurora spectrum per top-level folder branch (DaisyDisk-inspired).
    VividFolders,
    /// Color-coded by semantic file category.
    ByCategory,
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg_void: Color32,
    pub bg_surface: Color32,
    pub bg_elevated: Color32,
    pub bg_card: Color32,
    pub bg_card_hover: Color32,
    pub bg_pill_track: Color32,
    pub border_hairline: Color32,
    pub border_subtle: Color32,
    pub border_glow: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_2: Color32,
    pub accent_soft: Color32,
    pub danger: Color32,
    pub warning: Color32,
    pub success: Color32,
    pub row_hover: Color32,
    pub row_selected: Color32,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            dark: true,
            bg_void: Color32::from_rgb(9, 11, 16),        // Deep OLED obsidian
            bg_surface: Color32::from_rgb(14, 17, 24),    // Calm charcoal rail
            bg_elevated: Color32::from_rgb(20, 25, 36),   // Floating popovers / tooltips
            bg_card: Color32::from_rgb(17, 21, 31),       // Sleek cards
            bg_card_hover: Color32::from_rgb(24, 30, 44), // Subtle lift on hover
            bg_pill_track: Color32::from_rgb(10, 13, 19), // Recessed segmented control track
            border_hairline: Color32::from_rgba_unmultiplied(255, 255, 255, 16),
            border_subtle: Color32::from_rgba_unmultiplied(255, 255, 255, 26),
            border_glow: Color32::from_rgba_unmultiplied(99, 179, 255, 110),
            text_primary: Color32::from_rgb(241, 245, 252),
            text_secondary: Color32::from_rgb(154, 166, 188),
            text_muted: Color32::from_rgb(94, 106, 128),
            accent: Color32::from_rgb(56, 189, 248),      // Electric Sky Cyan
            accent_2: Color32::from_rgb(139, 92, 246),    // Luminous Violet
            accent_soft: Color32::from_rgba_unmultiplied(56, 189, 248, 32),
            danger: Color32::from_rgb(244, 63, 94),       // Rose Red
            warning: Color32::from_rgb(245, 158, 11),     // Warm Amber
            success: Color32::from_rgb(16, 185, 129),     // Emerald
            row_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 11),
            row_selected: Color32::from_rgba_unmultiplied(56, 189, 248, 34),
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            bg_void: Color32::from_rgb(244, 246, 250),
            bg_surface: Color32::from_rgb(252, 253, 255),
            bg_elevated: Color32::from_rgb(255, 255, 255),
            bg_card: Color32::from_rgb(255, 255, 255),
            bg_card_hover: Color32::from_rgb(245, 248, 254),
            bg_pill_track: Color32::from_rgb(236, 240, 247),
            border_hairline: Color32::from_rgba_unmultiplied(15, 23, 42, 18),
            border_subtle: Color32::from_rgba_unmultiplied(15, 23, 42, 30),
            border_glow: Color32::from_rgba_unmultiplied(14, 165, 233, 120),
            text_primary: Color32::from_rgb(15, 23, 42),
            text_secondary: Color32::from_rgb(82, 96, 118),
            text_muted: Color32::from_rgb(136, 150, 170),
            accent: Color32::from_rgb(2, 132, 199),
            accent_2: Color32::from_rgb(124, 58, 237),
            accent_soft: Color32::from_rgba_unmultiplied(2, 132, 199, 24),
            danger: Color32::from_rgb(225, 29, 72),
            warning: Color32::from_rgb(217, 119, 6),
            success: Color32::from_rgb(5, 150, 105),
            row_hover: Color32::from_rgba_unmultiplied(15, 23, 42, 10),
            row_selected: Color32::from_rgba_unmultiplied(2, 132, 199, 28),
        }
    }

    /// Harmonious Aurora-jewel spectrum for top-level folders (ordered for maximum contrast between neighbors).
    pub fn branch_color(&self, branch_idx: usize) -> Color32 {
        const AURORA: [(u8, u8, u8); 10] = [
            (46, 168, 238),  // Electric Sky
            (139, 98, 246),  // Vivid Violet
            (236, 88, 124),  // Neon Rose Coral
            (28, 188, 156),  // Luminous Mint Teal
            (244, 154, 62),  // Warm Sunset Amber
            (92, 124, 246),  // Royal Indigo
            (218, 92, 186),  // Orchid Magenta
            (54, 192, 118),  // Emerald Jade
            (238, 118, 86),  // Terracotta Coral
            (56, 188, 212),  // Glacier Cyan
        ];
        let (r, g, b) = AURORA[branch_idx % AURORA.len()];
        if self.dark {
            Color32::from_rgb(r, g, b)
        } else {
            blend(Color32::from_rgb(r, g, b), Color32::WHITE, 0.14)
        }
    }

    pub fn category_color(&self, cat: FileCategory) -> Color32 {
        let base = match cat {
            FileCategory::Folder => Color32::from_rgb(82, 102, 138),
            FileCategory::Video => Color32::from_rgb(236, 84, 114),
            FileCategory::Image => Color32::from_rgb(154, 104, 244),
            FileCategory::Audio => Color32::from_rgb(242, 166, 56),
            FileCategory::Archive => Color32::from_rgb(238, 116, 64),
            FileCategory::Code => Color32::from_rgb(46, 172, 236),
            FileCategory::Document => Color32::from_rgb(36, 188, 146),
            FileCategory::Executable => Color32::from_rgb(98, 128, 242),
            FileCategory::Data => Color32::from_rgb(214, 92, 178),
            FileCategory::Other => Color32::from_rgb(104, 118, 144),
        };
        if self.dark {
            base
        } else {
            blend(base, Color32::WHITE, 0.12)
        }
    }
}

pub fn apply_theme(ctx: &Context, dark: bool) {
    let p = if dark { Palette::dark() } else { Palette::light() };
    let mut visuals = if dark { Visuals::dark() } else { Visuals::light() };

    visuals.window_fill = p.bg_elevated;
    visuals.panel_fill = p.bg_surface;
    visuals.extreme_bg_color = p.bg_pill_track;
    visuals.faint_bg_color = p.bg_card;
    visuals.selection.bg_fill = p.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);

    // Whisper-clean borderless default widgets (Linear/Raycast style)
    visuals.widgets.noninteractive.bg_fill = Color32::TRANSPARENT;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border_hairline);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);

    visuals.widgets.inactive.bg_fill = p.bg_card;
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border_hairline);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_secondary);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = p.bg_card_hover;
    visuals.widgets.hovered.weak_bg_fill = p.row_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.border_subtle);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(8);

    visuals.widgets.active.bg_fill = p.accent_soft;
    visuals.widgets.active.weak_bg_fill = p.accent_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(8);

    visuals.window_corner_radius = egui::CornerRadius::same(14);
    visuals.window_stroke = Stroke::new(1.0_f32, p.border_subtle);
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 10],
        blur: 24,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(0, 0, 0, if dark { 140 } else { 32 }),
    };

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.window_margin = egui::Margin::same(14);
    style.spacing.scroll = egui::style::ScrollStyle::floating();
    ctx.set_style(style);
}

struct CachedCjkFonts {
    ko: Option<Arc<FontData>>,
    ja: Option<Arc<FontData>>,
}

static CJK_FONTS: OnceLock<CachedCjkFonts> = OnceLock::new();

fn font_search_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());
    dirs.push(std::path::PathBuf::from(windir).join("Fonts"));
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        dirs.push(
            std::path::PathBuf::from(local_app)
                .join("Microsoft")
                .join("Windows")
                .join("Fonts"),
        );
    }
    dirs
}

fn find_system_font(filenames: &[&str]) -> Option<Arc<FontData>> {
    let dirs = font_search_dirs();
    for name in filenames {
        for dir in &dirs {
            let p = dir.join(name);
            if let Ok(bytes) = std::fs::read(&p) {
                return Some(Arc::new(FontData::from_owned(bytes)));
            }
        }
    }
    None
}

fn load_cjk_fonts() -> &'static CachedCjkFonts {
    CJK_FONTS.get_or_init(|| {
        let ko = find_system_font(&["malgun.ttf", "NotoSansKR-VF.ttf", "gulim.ttc", "batang.ttc"]);
        let ja = find_system_font(&["YuGothM.ttc", "YuGothR.ttc", "meiryo.ttc", "msgothic.ttc"]);
        CachedCjkFonts { ko, ja }
    })
}

/// Loads native Windows Korean & Japanese CJK fonts and prioritizes the active language's native typeface
/// so KO / EN / JA all have uniform baselines and zero missing glyphs.
pub fn configure_cjk_fonts(ctx: &Context, lang: Language) {
    let cached = load_cjk_fonts();
    let mut fonts = FontDefinitions::default();

    let order: [(&str, Option<&Arc<FontData>>); 2] = if lang == Language::Ja {
        [("cjk_ja", cached.ja.as_ref()), ("cjk_ko", cached.ko.as_ref())]
    } else {
        [("cjk_ko", cached.ko.as_ref()), ("cjk_ja", cached.ja.as_ref())]
    };

    let mut insert_idx = 0usize;
    for (name, data_opt) in order {
        if let Some(data) = data_opt {
            fonts.font_data.insert(name.to_owned(), Arc::clone(data));
            if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
                prop.insert(insert_idx, name.to_owned());
                insert_idx += 1;
            }
            if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
                mono.push(name.to_owned());
            }
        }
    }

    ctx.set_fonts(fonts);
}

#[inline]
pub fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 * inv + b.r() as f32 * t) as u8,
        (a.g() as f32 * inv + b.g() as f32 * t) as u8,
        (a.b() as f32 * inv + b.b() as f32 * t) as u8,
        (a.a() as f32 * inv + b.a() as f32 * t) as u8,
    )
}

#[inline]
pub fn brighten(c: Color32, amount: f32) -> Color32 {
    blend(c, Color32::WHITE, amount)
}

#[inline]
pub fn darken(c: Color32, amount: f32) -> Color32 {
    blend(c, Color32::BLACK, amount)
}

#[inline]
pub fn with_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

pub fn text_color_on(bg: Color32) -> Color32 {
    let lum = 0.299 * (bg.r() as f32) + 0.587 * (bg.g() as f32) + 0.114 * (bg.b() as f32);
    if lum > 168.0 {
        Color32::from_rgb(12, 17, 28)
    } else {
        Color32::from_rgb(248, 250, 254)
    }
}

/// Paints a smooth GPU-interpolated diagonal luminous gradient with true rounded corners!
pub fn paint_rounded_gradient_rect(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    top_left: Color32,
    top_right: Color32,
    bottom_right: Color32,
    bottom_left: Color32,
) {
    let w = rect.width();
    let h = rect.height();
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    let r = radius.min(w * 0.45).min(h * 0.45);
    if r < 1.0 {
        paint_gradient_rect(painter, rect, top_left, top_right, bottom_right, bottom_left);
        return;
    }

    let sample = |p: Pos2| -> Color32 {
        let u = ((p.x - rect.min.x) / w).clamp(0.0, 1.0);
        let v = ((p.y - rect.min.y) / h).clamp(0.0, 1.0);
        let top = blend(top_left, top_right, u);
        let bot = blend(bottom_left, bottom_right, u);
        blend(top, bot, v)
    };

    let arc_steps = 4usize;
    let corners = [
        (Pos2::new(rect.max.x - r, rect.min.y + r), -TAU * 0.25, 0.0_f32),        // top-right
        (Pos2::new(rect.max.x - r, rect.max.y - r), 0.0_f32, TAU * 0.25),         // bottom-right
        (Pos2::new(rect.min.x + r, rect.max.y - r), TAU * 0.25, TAU * 0.5),       // bottom-left
        (Pos2::new(rect.min.x + r, rect.min.y + r), TAU * 0.5, TAU * 0.75),       // top-left
    ];

    let center = rect.center();
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, sample(center));

    let mut ring_count = 0u32;
    for (cc, a0, a1) in corners {
        for s in 0..=arc_steps {
            let t = s as f32 / arc_steps as f32;
            let a = a0 + (a1 - a0) * t;
            let p = Pos2::new(cc.x + a.cos() * r, cc.y + a.sin() * r);
            mesh.colored_vertex(p, sample(p));
            ring_count += 1;
        }
    }

    for i in 0..ring_count {
        let curr = 1 + i;
        let next = 1 + ((i + 1) % ring_count);
        mesh.add_triangle(0, curr, next);
    }

    painter.add(Shape::mesh(mesh));
}

/// Paints a smooth GPU-interpolated diagonal luminous gradient quad (cushion shading!).
pub fn paint_gradient_rect(
    painter: &Painter,
    rect: Rect,
    top_left: Color32,
    top_right: Color32,
    bottom_right: Color32,
    bottom_left: Color32,
) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top_left);
    mesh.colored_vertex(rect.right_top(), top_right);
    mesh.colored_vertex(rect.right_bottom(), bottom_right);
    mesh.colored_vertex(rect.left_bottom(), bottom_left);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// Paints a subtle radial ambient aurora glow (center color fading smoothly to transparent at radius).
pub fn paint_ambient_glow(painter: &Painter, center: Pos2, rx: f32, ry: f32, color: Color32) {
    let segs = 40usize;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color);
    let edge = with_alpha(color, 0);
    for i in 0..=segs {
        let a = (i as f32 / segs as f32) * TAU;
        let p = Pos2::new(center.x + a.cos() * rx, center.y + a.sin() * ry);
        mesh.colored_vertex(p, edge);
    }
    for i in 1..=segs {
        mesh.add_triangle(0, i as u32, (i + 1) as u32);
    }
    painter.add(Shape::mesh(mesh));
}

/// Paints a sleek, smooth circular arc ring (used for Drive storage gauges & Category donut charts).
pub fn paint_ring_arc(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    thickness: f32,
    start_frac: f32,
    end_frac: f32,
    color: Color32,
) {
    let span = (end_frac - start_frac).clamp(0.0, 1.0);
    if span <= 0.0005 {
        return;
    }
    let steps = ((span * 72.0).ceil() as usize).clamp(4, 96);
    let r_outer = radius + thickness * 0.5;
    let r_inner = (radius - thickness * 0.5).max(1.0);
    let start_angle = -TAU * 0.25 + start_frac * TAU;
    let sweep = span * TAU;

    let mut mesh = Mesh::default();
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = start_angle + t * sweep;
        let (sin_a, cos_a) = a.sin_cos();
        let p_out = Pos2::new(center.x + cos_a * r_outer, center.y + sin_a * r_outer);
        let p_in = Pos2::new(center.x + cos_a * r_inner, center.y + sin_a * r_inner);
        // Subtle luminous sheen along the arc
        let shade = brighten(color, (1.0 - t) * 0.14);
        mesh.colored_vertex(p_out, shade);
        mesh.colored_vertex(p_in, darken(color, 0.12));
    }

    for i in 0..steps {
        let base = (i * 2) as u32;
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base + 1, base + 3, base + 2);
    }
    painter.add(Shape::mesh(mesh));
}
