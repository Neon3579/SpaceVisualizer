use std::f32::consts::TAU;

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Layout, Margin, Pos2, Rect, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, UiBuilder, Vec2,
};

use crate::actions;
use crate::anim;
use crate::i18n;
use crate::model::FileCategory;
use crate::privilege::PrivilegeStatus;
use crate::settings::{
    AppSettings, CornerStyle, Language, PreferredTerminal, SavedColorMode, SavedFilterMode,
    SizeUnit, StartupBehavior, TileDensity,
};
use crate::theme::{self, Palette};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    General,
    Appearance,
    Scanner,
    Behavior,
    About,
}

#[derive(Debug, Default)]
pub struct SettingsUiOutcome {
    pub changed: bool,
    pub theme_changed: bool,
    pub layout_invalidated: bool,
    pub sidebar_default_changed: bool,
    pub close_settings: bool,
    pub reset_requested: bool,
    pub elevate_requested: bool,
}

/// Renders the visual, prose-free Obsidian + Aurora Settings page.
pub fn render_settings_page(
    ctx: &egui::Context,
    settings: &mut AppSettings,
    section: &mut SettingsSection,
    exclude_input: &mut String,
    priv_status: PrivilegeStatus,
    pal: &Palette,
) -> SettingsUiOutcome {
    let mut out = SettingsUiOutcome::default();
    let s = i18n::tr(settings.language);

    egui::CentralPanel::default()
        .frame(Frame::NONE.fill(pal.bg_void))
        .show(ctx, |ui| {
            let panel_rect = ui.max_rect();

            // Subtle breathing ambient aurora glow
            if pal.dark {
                let p = ui.painter();
                let (dx1, dy1, dx2, dy2) = if settings.animations {
                    let t = ctx.input(|i| i.time) as f32;
                    ctx.request_repaint_after(std::time::Duration::from_millis(33));
                    (
                        (t * 0.45).sin() * 24.0,
                        (t * 0.32).cos() * 14.0,
                        (t * 0.38).cos() * 22.0,
                        (t * 0.50).sin() * 16.0,
                    )
                } else {
                    (0.0, 0.0, 0.0, 0.0)
                };
                theme::paint_ambient_glow(
                    p,
                    Pos2::new(panel_rect.center().x - 220.0 + dx1, panel_rect.min.y + 40.0 + dy1),
                    380.0,
                    215.0,
                    theme::with_alpha(pal.accent, 18),
                );
                theme::paint_ambient_glow(
                    p,
                    Pos2::new(panel_rect.center().x + 250.0 + dx2, panel_rect.min.y + 80.0 + dy2),
                    360.0,
                    215.0,
                    theme::with_alpha(pal.accent_2, 16),
                );
            }

            let content_w = (panel_rect.width() - 40.0).min(880.0).max(620.0);
            let left_x = panel_rect.min.x + ((panel_rect.width() - content_w) * 0.5).max(20.0);
            let top_y = panel_rect.min.y + 22.0;

            // 1. Minimal Header (no marketing subtitle)
            let header_rect = Rect::from_min_max(
                Pos2::new(left_x, top_y),
                Pos2::new(left_x + content_w, top_y + 40.0),
            );
            ui.allocate_new_ui(UiBuilder::new().max_rect(header_rect), |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new(s.settings_title)
                            .size(22.0)
                            .strong()
                            .color(pal.text_primary),
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let back_btn = egui::Button::new(
                            RichText::new(format!("←  {}", s.back))
                                .size(12.4)
                                .color(pal.text_primary),
                        )
                        .fill(pal.bg_card)
                        .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                        .corner_radius(CornerRadius::same(10))
                        .min_size(Vec2::new(78.0, 30.0));
                        if ui.add(back_btn).clicked() {
                            out.close_settings = true;
                        }

                        ui.add_space(10.0);
                        paint_autosaved_badge(ui, s.settings_autosaved, pal);
                    });
                });
            });

            // 2. Two-Column Body
            let body_top = header_rect.max.y + 18.0;
            let body_bot = (panel_rect.max.y - 16.0).max(body_top + 200.0);
            let nav_w = 172.0;
            let gap = 22.0;

            let nav_rect = Rect::from_min_max(
                Pos2::new(left_x, body_top),
                Pos2::new(left_x + nav_w, body_bot),
            );
            let body_rect = Rect::from_min_max(
                Pos2::new(left_x + nav_w + gap, body_top),
                Pos2::new(left_x + content_w, body_bot),
            );

            // Left Icon-Led Navigation Rail with sliding pill
            ui.allocate_new_ui(UiBuilder::new().max_rect(nav_rect), |ui| {
                let items = [
                    (SettingsSection::General, s.settings_nav_general, pal.accent),
                    (SettingsSection::Appearance, s.settings_nav_appearance, pal.accent_2),
                    (
                        SettingsSection::Scanner,
                        s.settings_nav_scanner,
                        Color32::from_rgb(28, 188, 156),
                    ),
                    (
                        SettingsSection::Behavior,
                        s.settings_nav_behavior,
                        Color32::from_rgb(244, 154, 62),
                    ),
                    (
                        SettingsSection::About,
                        s.settings_nav_about,
                        Color32::from_rgb(236, 88, 124),
                    ),
                ];

                let item_h = 36.0;
                let item_gap = 4.0;
                let step = item_h + item_gap;
                let active_idx = items
                    .iter()
                    .position(|(sec, _, _)| *sec == *section)
                    .unwrap_or(0);
                let anim_dur = if settings.animations { 0.18 } else { 0.0 };
                let slide_pos = ctx.animate_value_with_time(
                    Id::new("settings_nav_slide"),
                    active_idx as f32,
                    anim_dur,
                );
                let active_color = items[active_idx].2;

                let pill_y = nav_rect.min.y + slide_pos * step;
                let pill_rect =
                    Rect::from_min_size(Pos2::new(nav_rect.min.x, pill_y), Vec2::new(nav_w, item_h));
                let p = ui.painter();
                p.rect(
                    pill_rect,
                    CornerRadius::same(10),
                    pal.bg_card_hover,
                    Stroke::new(1.0_f32, pal.border_subtle),
                    StrokeKind::Inside,
                );
                p.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(pill_rect.min.x + 3.0, pill_rect.min.y + 8.0),
                        Vec2::new(3.0, item_h - 16.0),
                    ),
                    CornerRadius::same(2),
                    active_color,
                );

                ui.spacing_mut().item_spacing.y = item_gap;
                for (sec, label, accent_col) in items {
                    let active = *section == sec;
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(nav_w, item_h), Sense::click());
                    let hov_t = ctx.animate_bool_with_time(
                        Id::new(("settings_nav_hov", sec as u8)),
                        resp.hovered() && !active,
                        if settings.animations { 0.12 } else { 0.0 },
                    );
                    let p = ui.painter();
                    if hov_t > 0.01 {
                        p.rect_filled(
                            rect,
                            CornerRadius::same(10),
                            theme::with_alpha(
                                pal.row_hover,
                                (pal.row_hover.a() as f32 * hov_t) as u8,
                            ),
                        );
                    }
                    let icon_col = if active {
                        accent_col
                    } else {
                        theme::blend(pal.text_muted, accent_col, hov_t * 0.55)
                    };
                    paint_nav_icon(p, Pos2::new(rect.min.x + 21.0, rect.center().y), sec, icon_col);
                    p.text(
                        Pos2::new(rect.min.x + 36.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(13.0),
                        if active {
                            pal.text_primary
                        } else {
                            theme::blend(pal.text_secondary, pal.text_primary, hov_t * 0.6)
                        },
                    );
                    if resp.clicked() {
                        *section = sec;
                    }
                }
            });

            // Right Content Cards
            ui.allocate_new_ui(UiBuilder::new().max_rect(body_rect), |ui| {
                ScrollArea::vertical()
                    .id_salt("settings_content_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let card_area_w = (body_rect.width() - 6.0).max(320.0);
                        ui.set_width(card_area_w);
                        match *section {
                            SettingsSection::General => {
                                render_general_section(ui, settings, pal, &mut out);
                            }
                            SettingsSection::Appearance => {
                                render_appearance_section(ui, settings, pal, &mut out);
                            }
                            SettingsSection::Scanner => {
                                render_scanner_section(
                                    ui,
                                    settings,
                                    exclude_input,
                                    priv_status,
                                    pal,
                                    &mut out,
                                );
                            }
                            SettingsSection::Behavior => {
                                render_behavior_section(ui, settings, pal, &mut out);
                            }
                            SettingsSection::About => {
                                render_about_section(ui, settings, pal);
                            }
                        }
                        ui.add_space(24.0);
                    });
            });
        });

    out
}

fn paint_nav_icon(p: &egui::Painter, c: Pos2, sec: SettingsSection, col: Color32) {
    let st = Stroke::new(1.3_f32, col);
    match sec {
        SettingsSection::General => {
            // Crisp globe
            p.circle_stroke(c, 5.6, st);
            p.line_segment([Pos2::new(c.x - 5.4, c.y), Pos2::new(c.x + 5.4, c.y)], st);
            p.line_segment([Pos2::new(c.x, c.y - 5.4), Pos2::new(c.x, c.y + 5.4)], st);
        }
        SettingsSection::Appearance => {
            // Crisp 3-tile treemap glyph
            p.rect_filled(
                Rect::from_min_max(Pos2::new(c.x - 5.5, c.y - 5.5), Pos2::new(c.x + 0.5, c.y + 0.5)),
                CornerRadius::same(1),
                col,
            );
            p.rect_filled(
                Rect::from_min_max(Pos2::new(c.x + 1.8, c.y - 5.5), Pos2::new(c.x + 5.5, c.y + 5.5)),
                CornerRadius::same(1),
                theme::with_alpha(col, 175),
            );
            p.rect_filled(
                Rect::from_min_max(Pos2::new(c.x - 5.5, c.y + 1.8), Pos2::new(c.x + 0.5, c.y + 5.5)),
                CornerRadius::same(1),
                theme::with_alpha(col, 120),
            );
        }
        SettingsSection::Scanner => {
            // Crisp lightning bolt
            let pts = [
                Pos2::new(c.x + 1.0, c.y - 6.0),
                Pos2::new(c.x - 4.0, c.y + 0.6),
                Pos2::new(c.x + 0.2, c.y + 0.6),
                Pos2::new(c.x - 1.2, c.y + 6.0),
                Pos2::new(c.x + 4.2, c.y - 0.8),
                Pos2::new(c.x - 0.1, c.y - 0.8),
            ];
            p.add(egui::Shape::closed_line(pts.to_vec(), st));
        }
        SettingsSection::Behavior => {
            // Crisp dual slider bars
            p.line_segment([Pos2::new(c.x - 5.5, c.y - 2.8), Pos2::new(c.x + 5.5, c.y - 2.8)], st);
            p.circle_filled(Pos2::new(c.x + 2.0, c.y - 2.8), 2.1, col);
            p.line_segment([Pos2::new(c.x - 5.5, c.y + 2.8), Pos2::new(c.x + 5.5, c.y + 2.8)], st);
            p.circle_filled(Pos2::new(c.x - 2.0, c.y + 2.8), 2.1, col);
        }
        SettingsSection::About => {
            // Crisp keycap icon
            let kr = Rect::from_center_size(c, Vec2::new(11.5, 9.5));
            p.rect_stroke(kr, CornerRadius::same(2), st, StrokeKind::Inside);
            p.line_segment(
                [Pos2::new(c.x - 2.6, c.y + 1.4), Pos2::new(c.x + 2.6, c.y + 1.4)],
                st,
            );
            p.circle_filled(Pos2::new(c.x - 2.8, c.y - 1.6), 1.0, col);
            p.circle_filled(Pos2::new(c.x, c.y - 1.6), 1.0, col);
            p.circle_filled(Pos2::new(c.x + 2.8, c.y - 1.6), 1.0, col);
        }
    }
}

fn paint_autosaved_badge(ui: &mut egui::Ui, text: &str, pal: &Palette) {
    let font = FontId::proportional(11.2);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font, pal.success);
    let total_w = galley.size().x + 28.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, 24.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(
        rect,
        CornerRadius::same(12),
        theme::with_alpha(pal.success, 24),
    );
    p.circle_filled(Pos2::new(rect.min.x + 11.0, rect.center().y), 3.0, pal.success);
    p.galley(
        Pos2::new(rect.min.x + 19.0, rect.center().y - galley.size().y * 0.5),
        galley,
        pal.success,
    );
}

fn render_general_section(
    ui: &mut egui::Ui,
    settings: &mut AppSettings,
    pal: &Palette,
    out: &mut SettingsUiOutcome,
) {
    let s = i18n::tr(settings.language);

    // Language Cards (zero prose)
    settings_card(ui, pal, |ui| {
        ui.label(
            RichText::new(s.set_lang_title)
                .strong()
                .size(13.2)
                .color(pal.text_primary),
        );
        ui.add_space(10.0);

        let total_w = ui.available_width();
        let card_gap = 10.0;
        let lang_w = ((total_w - card_gap * 2.0) / 3.0).max(120.0);

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = card_gap;
            for lang in Language::ALL {
                let active = settings.language == lang;
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(lang_w, 52.0), Sense::click());
                let p = ui.painter();

                let bg = if active {
                    pal.accent_soft
                } else if resp.hovered() {
                    pal.bg_card_hover
                } else {
                    pal.bg_pill_track
                };
                let border = if active {
                    pal.accent
                } else if resp.hovered() {
                    pal.border_subtle
                } else {
                    pal.border_hairline
                };

                p.rect(
                    rect,
                    CornerRadius::same(11),
                    bg,
                    Stroke::new(if active { 1.4_f32 } else { 1.0_f32 }, border),
                    StrokeKind::Inside,
                );

                let badge = Rect::from_center_size(
                    Pos2::new(rect.min.x + 25.0, rect.center().y),
                    Vec2::new(28.0, 20.0),
                );
                p.rect_filled(
                    badge,
                    CornerRadius::same(6),
                    if active {
                        pal.accent
                    } else {
                        pal.bg_card_hover
                    },
                );
                p.text(
                    badge.center(),
                    Align2::CENTER_CENTER,
                    lang.code(),
                    FontId::monospace(10.5),
                    if active {
                        Color32::WHITE
                    } else {
                        pal.text_secondary
                    },
                );

                p.text(
                    Pos2::new(rect.min.x + 48.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    lang.native_name(),
                    FontId::proportional(13.8),
                    if active {
                        pal.text_primary
                    } else {
                        pal.text_secondary
                    },
                );

                if active {
                    paint_check_badge(p, Pos2::new(rect.max.x - 17.0, rect.center().y), pal.accent);
                }

                if resp.clicked() && settings.language != lang {
                    settings.language = lang;
                    out.changed = true;
                }
            }
        });
    });

    ui.add_space(12.0);

    // Compact Units & Startup Card
    settings_card(ui, pal, |ui| {
        let unit_opts = [
            (SizeUnit::BinaryWindows, s.unit_win),
            (SizeUnit::BinaryIec, s.unit_iec),
            (SizeUnit::DecimalSi, s.unit_si),
        ];
        if let Some(u) = setting_row_pills(ui, pal, s.set_unit_title, &unit_opts, settings.size_unit)
        {
            settings.size_unit = u;
            out.changed = true;
        }

        card_divider(ui, pal);

        let startup_opts = [
            (StartupBehavior::HomeDashboard, s.startup_home),
            (StartupBehavior::LastScannedFolder, s.startup_last),
        ];
        if let Some(st) =
            setting_row_pills(ui, pal, s.set_startup_title, &startup_opts, settings.startup)
        {
            settings.startup = st;
            out.changed = true;
        }
    });
}

fn render_appearance_section(
    ui: &mut egui::Ui,
    settings: &mut AppSettings,
    pal: &Palette,
    out: &mut SettingsUiOutcome,
) {
    let s = i18n::tr(settings.language);

    // Visual Theme & Palette Preview Card (show, don't tell!)
    settings_card(ui, pal, |ui| {
        ui.label(
            RichText::new(s.set_theme_title)
                .strong()
                .size(13.2)
                .color(pal.text_primary),
        );
        ui.add_space(10.0);

        let gap = 12.0;
        let card_w = ((ui.available_width() - gap) * 0.5).max(160.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            if theme_preview_card(ui, card_w, true, s.dark_label, settings.dark_mode, pal)
                && !settings.dark_mode
            {
                settings.dark_mode = true;
                out.changed = true;
                out.theme_changed = true;
            }
            if theme_preview_card(ui, card_w, false, s.light_label, !settings.dark_mode, pal)
                && settings.dark_mode
            {
                settings.dark_mode = false;
                out.changed = true;
                out.theme_changed = true;
            }
        });

        card_divider(ui, pal);

        ui.label(
            RichText::new(s.set_palette_title)
                .strong()
                .size(13.2)
                .color(pal.text_primary),
        );
        ui.add_space(10.0);

        let aurora_swatches = [
            pal.branch_color(0),
            pal.branch_color(1),
            pal.branch_color(2),
            pal.branch_color(3),
            pal.branch_color(4),
        ];
        let cat_swatches = [
            pal.category_color(FileCategory::Video),
            pal.category_color(FileCategory::Image),
            pal.category_color(FileCategory::Archive),
            pal.category_color(FileCategory::Code),
            pal.category_color(FileCategory::Document),
        ];

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            if palette_swatch_card(
                ui,
                card_w,
                s.palette_aurora,
                &aurora_swatches,
                settings.color_mode == SavedColorMode::VividFolders,
                pal,
            ) && settings.color_mode != SavedColorMode::VividFolders
            {
                settings.color_mode = SavedColorMode::VividFolders;
                out.changed = true;
            }
            if palette_swatch_card(
                ui,
                card_w,
                s.palette_category,
                &cat_swatches,
                settings.color_mode == SavedColorMode::ByCategory,
                pal,
            ) && settings.color_mode != SavedColorMode::ByCategory
            {
                settings.color_mode = SavedColorMode::ByCategory;
                out.changed = true;
            }
        });
    });

    ui.add_space(12.0);

    // Compact Geometry & Density Visual Controls
    settings_card(ui, pal, |ui| {
        // Depth
        let depth_opts = [(0u8, s.auto_label), (1, "1"), (2, "2"), (3, "3"), (4, "4")];
        if let Some(new_d) =
            setting_row_pills(ui, pal, s.set_depth_title, &depth_opts, settings.max_depth)
        {
            settings.max_depth = new_d;
            out.changed = true;
            out.layout_invalidated = true;
        }

        card_divider(ui, pal);

        // Tile Density with visual miniature grid glyphs
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), 28.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(
                    RichText::new(s.set_density_title)
                        .strong()
                        .size(13.2)
                        .color(pal.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (den, lbl, cols) in [
                        (TileDensity::Detailed, s.density_detailed, 3u8),
                        (TileDensity::Balanced, s.density_balanced, 2u8),
                        (TileDensity::Clean, s.density_clean, 1u8),
                    ] {
                        if density_visual_pill(ui, lbl, cols, settings.tile_density == den, pal)
                            && settings.tile_density != den
                        {
                            settings.tile_density = den;
                            out.changed = true;
                            out.layout_invalidated = true;
                        }
                    }
                });
            },
        );

        card_divider(ui, pal);

        // Corner Style with visual corner-radius glyphs
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), 28.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(
                    RichText::new(s.set_corners_title)
                        .strong()
                        .size(13.2)
                        .color(pal.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (cs, lbl, rounded) in [
                        (CornerStyle::Sharp, s.corner_sharp, false),
                        (CornerStyle::Rounded, s.corner_rounded, true),
                    ] {
                        if corner_visual_pill(ui, lbl, rounded, settings.corner_style == cs, pal)
                            && settings.corner_style != cs
                        {
                            settings.corner_style = cs;
                            out.changed = true;
                        }
                    }
                });
            },
        );
    });

    ui.add_space(12.0);

    // Clean Single-Line Toggles
    let anim_on = settings.animations;
    settings_card(ui, pal, |ui| {
        if setting_row_toggle(
            ui,
            pal,
            "toggle_tile_pct",
            s.set_pct_title,
            &mut settings.show_tile_percentages,
            anim_on,
        ) {
            out.changed = true;
        }
        card_divider(ui, pal);
        if setting_row_toggle(
            ui,
            pal,
            "toggle_sidebar_def",
            s.set_sidebar_title,
            &mut settings.show_sidebar_default,
            anim_on,
        ) {
            out.changed = true;
            out.sidebar_default_changed = true;
        }
        card_divider(ui, pal);
        if setting_row_toggle(
            ui,
            pal,
            "toggle_animations",
            s.set_anim_title,
            &mut settings.animations,
            anim_on,
        ) {
            out.changed = true;
        }
    });
}

fn render_scanner_section(
    ui: &mut egui::Ui,
    settings: &mut AppSettings,
    exclude_input: &mut String,
    priv_status: PrivilegeStatus,
    pal: &Palette,
    out: &mut SettingsUiOutcome,
) {
    let s = i18n::tr(settings.language);
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let auto_cores = format!("{} ({cores})", s.auto_label);

    settings_card(ui, pal, |ui| {
        let thread_opts = [
            (0u8, auto_cores.as_str()),
            (2, "2"),
            (4, "4"),
            (8, "8"),
            (16, "16"),
        ];
        if let Some(new_t) =
            setting_row_pills(ui, pal, s.set_threads_title, &thread_opts, settings.worker_threads)
        {
            settings.worker_threads = new_t;
            out.changed = true;
        }

        card_divider(ui, pal);

        if setting_row_toggle(
            ui,
            pal,
            "toggle_live_preview",
            s.set_live_preview_title,
            &mut settings.live_preview,
            settings.animations,
        ) {
            out.changed = true;
        }

        card_divider(ui, pal);

        if setting_row_toggle(
            ui,
            pal,
            "toggle_include_hidden",
            s.set_hidden_title,
            &mut settings.include_hidden,
            settings.animations,
        ) {
            out.changed = true;
        }

        card_divider(ui, pal);

        // Start as Administrator toggle + 1-click live elevation button / Active badge
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), 28.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(
                    RichText::new(s.set_start_admin_title)
                        .strong()
                        .size(13.2)
                        .color(pal.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if sleek_toggle(
                        ui,
                        "toggle_start_admin",
                        &mut settings.start_as_admin,
                        pal,
                        settings.animations,
                    ) {
                        out.changed = true;
                    }
                    if priv_status.is_admin {
                        Frame::NONE
                            .fill(theme::with_alpha(pal.success, 24))
                            .corner_radius(CornerRadius::same(8))
                            .stroke(Stroke::new(1.0_f32, theme::with_alpha(pal.success, 100)))
                            .inner_margin(Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(if priv_status.backup_privilege {
                                        "Admin · SeBackup"
                                    } else {
                                        s.admin_badge
                                    })
                                    .monospace()
                                    .size(10.8)
                                    .strong()
                                    .color(pal.success),
                                );
                            });
                    } else {
                        let btn = egui::Button::new(
                            RichText::new(s.admin_relaunch_btn)
                                .size(11.6)
                                .color(pal.warning),
                        )
                        .fill(theme::with_alpha(pal.warning, 22))
                        .stroke(Stroke::new(1.0_f32, theme::with_alpha(pal.warning, 100)))
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(0.0, 26.0));
                        if ui.add(btn).clicked() {
                            out.elevate_requested = true;
                        }
                    }
                });
            },
        );
    });

    ui.add_space(12.0);

    // Exclude Folder Chips Card
    settings_card(ui, pal, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(s.set_exclude_title)
                    .strong()
                    .size(13.2)
                    .color(pal.text_primary),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(s.set_rescan_note)
                        .size(10.8)
                        .color(pal.text_muted),
                );
            });
        });
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            let w = (ui.available_width() - 78.0).max(160.0);
            let resp = ui.add(
                egui::TextEdit::singleline(exclude_input)
                    .desired_width(w)
                    .hint_text(s.set_exclude_hint),
            );
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let clicked = ui
                .add(
                    egui::Button::new(
                        RichText::new(s.set_exclude_add)
                            .strong()
                            .size(12.0)
                            .color(Color32::WHITE),
                    )
                    .fill(pal.accent)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(8))
                    .min_size(Vec2::new(64.0, 28.0)),
                )
                .clicked();

            if enter || clicked {
                let pat = exclude_input.trim().to_string();
                if !pat.is_empty()
                    && !settings
                        .exclude_patterns
                        .iter()
                        .any(|e| e.eq_ignore_ascii_case(&pat))
                {
                    settings.exclude_patterns.push(pat);
                    exclude_input.clear();
                    out.changed = true;
                }
            }
        });

        if !settings.exclude_patterns.is_empty() {
            ui.add_space(8.0);
            let mut remove_idx = None;
            ui.horizontal_wrapped(|ui| {
                for (i, pat) in settings.exclude_patterns.iter().enumerate() {
                    let chip = egui::Button::new(
                        RichText::new(format!("{pat}  ×"))
                            .monospace()
                            .size(11.4)
                            .color(pal.text_primary),
                    )
                    .fill(pal.bg_card_hover)
                    .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                    .corner_radius(CornerRadius::same(12));
                    if ui.add(chip).clicked() {
                        remove_idx = Some(i);
                    }
                }
            });
            if let Some(idx) = remove_idx {
                settings.exclude_patterns.remove(idx);
                out.changed = true;
            }
        }

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            for preset in ["node_modules", ".git", "target", "$RECYCLE.BIN", "__pycache__"] {
                let exists = settings
                    .exclude_patterns
                    .iter()
                    .any(|e| e.eq_ignore_ascii_case(preset));
                let btn = egui::Button::new(
                    RichText::new(if exists {
                        preset.to_string()
                    } else {
                        format!("+ {preset}")
                    })
                    .monospace()
                    .size(10.8)
                    .color(if exists {
                        pal.text_muted
                    } else {
                        pal.text_secondary
                    }),
                )
                .fill(pal.bg_pill_track)
                .stroke(Stroke::new(1.0_f32, pal.border_hairline))
                .corner_radius(CornerRadius::same(10));
                if ui.add_enabled(!exists, btn).clicked() {
                    settings.exclude_patterns.push(preset.to_string());
                    out.changed = true;
                }
            }
        });
    });
}

fn render_behavior_section(
    ui: &mut egui::Ui,
    settings: &mut AppSettings,
    pal: &Palette,
    out: &mut SettingsUiOutcome,
) {
    let s = i18n::tr(settings.language);

    settings_card(ui, pal, |ui| {
        if setting_row_toggle(
            ui,
            pal,
            "toggle_confirm_del",
            s.set_confirm_del_title,
            &mut settings.confirm_before_delete,
            settings.animations,
        ) {
            out.changed = true;
        }

        card_divider(ui, pal);

        let term_opts = [
            (PreferredTerminal::Auto, s.term_auto),
            (PreferredTerminal::WindowsTerminal, "WT"),
            (PreferredTerminal::PowerShell, "PowerShell"),
            (PreferredTerminal::Cmd, "CMD"),
        ];
        if let Some(t) =
            setting_row_pills(ui, pal, s.set_terminal_title, &term_opts, settings.preferred_terminal)
        {
            settings.preferred_terminal = t;
            out.changed = true;
        }

        card_divider(ui, pal);

        let fmode_opts = [
            (SavedFilterMode::Highlight, s.filter_highlight),
            (SavedFilterMode::FilterOnly, s.filter_only),
        ];
        if let Some(new_fm) =
            setting_row_pills(ui, pal, s.set_filter_mode_title, &fmode_opts, settings.filter_mode)
        {
            settings.filter_mode = new_fm;
            out.changed = true;
            out.layout_invalidated = true;
        }
    });

    ui.add_space(12.0);

    let cfg_path = AppSettings::config_path();
    settings_card(ui, pal, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(s.set_config_file_title)
                    .strong()
                    .size(13.0)
                    .color(pal.text_primary),
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new(cfg_path.to_string_lossy())
                    .monospace()
                    .size(10.8)
                    .color(pal.text_muted),
            );
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let open_btn = egui::Button::new(
                RichText::new(s.set_open_config_folder)
                    .size(12.0)
                    .color(pal.text_primary),
            )
            .fill(pal.bg_card_hover)
            .stroke(Stroke::new(1.0_f32, pal.border_hairline))
            .corner_radius(CornerRadius::same(8))
            .min_size(Vec2::new(82.0, 28.0));
            if ui.add(open_btn).clicked() {
                if let Some(dir) = cfg_path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                    let _ = actions::open_in_explorer(dir);
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let reset_btn = egui::Button::new(
                    RichText::new(s.set_reset_defaults)
                        .size(12.0)
                        .strong()
                        .color(pal.danger),
                )
                .fill(theme::with_alpha(pal.danger, 24))
                .stroke(Stroke::new(1.0_f32, theme::with_alpha(pal.danger, 90)))
                .corner_radius(CornerRadius::same(8))
                .min_size(Vec2::new(90.0, 28.0));
                if ui.add(reset_btn).clicked() {
                    out.reset_requested = true;
                }
            });
        });
    });
}

fn render_about_section(ui: &mut egui::Ui, settings: &AppSettings, pal: &Palette) {
    let s = i18n::tr(settings.language);

    // Compact visual identity header (zero marketing paragraph)
    settings_card(ui, pal, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let (icon_r, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
            paint_mini_brand_badge(ui.painter(), icon_r, pal);

            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("SpaceVisualizer")
                            .strong()
                            .size(16.5)
                            .color(pal.text_primary),
                    );
                    Frame::NONE
                        .fill(pal.accent_soft)
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(7, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                    .monospace()
                                    .size(11.0)
                                    .strong()
                                    .color(pal.accent),
                            );
                        });
                });
                ui.label(
                    RichText::new("Rust · OpenGL · Win32 Native")
                        .monospace()
                        .size(10.8)
                        .color(pal.text_muted),
                );
            });
        });
    });

    ui.add_space(12.0);

    // Tactile 2-column visual <kbd> keycap grid
    settings_card(ui, pal, |ui| {
        ui.label(
            RichText::new(s.about_shortcuts_title)
                .strong()
                .size(13.2)
                .color(pal.text_primary),
        );
        ui.add_space(10.0);

        let shortcuts: [(&[&str], &str); 14] = [
            (&["Drag", "Ctrl"], s.sc_act_multiselect),
            (&["Shift"], s.sc_act_range),
            (&["Ctrl", "A"], s.sc_act_select_all),
            (&["Ctrl", "C"], s.sc_act_copy),
            (&["Del"], s.sc_act_trash),
            (&["Ctrl", "F"], s.sc_act_search),
            (&["DblClick", "Enter"], s.sc_act_zoom),
            (&["Drop"], s.sc_act_drop),
            (&["↑", "↓", "←", "→"], s.sc_act_arrows),
            (&["Backspace"], s.sc_act_up),
            (&["Alt", "←/→"], s.sc_act_history),
            (&["F5"], s.sc_act_rescan),
            (&["Ctrl", ","], s.sc_act_settings),
            (&["Esc"], s.sc_act_esc),
        ];

        let col_gap = 18.0;
        let col_w = ((ui.available_width() - col_gap) * 0.5).max(180.0);

        for pair in shortcuts.chunks(2) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = col_gap;
                for &(keys, label) in pair {
                    let (row_r, _) =
                        ui.allocate_exact_size(Vec2::new(col_w, 28.0), Sense::hover());
                    let p = ui.painter();
                    p.text(
                        Pos2::new(row_r.min.x, row_r.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(12.0),
                        pal.text_secondary,
                    );
                    // Paint crisp beveled <kbd> keycaps flush-right
                    let mut rx = row_r.max.x;
                    for &k in keys.iter().rev() {
                        let g = p.layout_no_wrap(
                            k.to_string(),
                            FontId::monospace(10.2),
                            pal.text_primary,
                        );
                        let kw = (g.size().x + 12.0).max(22.0);
                        let kr = Rect::from_min_size(
                            Pos2::new(rx - kw, row_r.center().y - 10.5),
                            Vec2::new(kw, 21.0),
                        );
                        p.rect(
                            kr,
                            CornerRadius::same(5),
                            pal.bg_pill_track,
                            Stroke::new(1.0_f32, pal.border_subtle),
                            StrokeKind::Inside,
                        );
                        // Subtle bottom keycap bevel
                        p.line_segment(
                            [
                                Pos2::new(kr.min.x + 3.0, kr.max.y - 1.0),
                                Pos2::new(kr.max.x - 3.0, kr.max.y - 1.0),
                            ],
                            Stroke::new(1.2_f32, pal.border_hairline),
                        );
                        p.galley(
                            Pos2::new(kr.center().x - g.size().x * 0.5, kr.center().y - g.size().y * 0.5),
                            g,
                            pal.text_primary,
                        );
                        rx -= kw + 4.0;
                    }
                }
            });
            ui.add_space(4.0);
        }
    });
}

/// Interactive miniature Dark / Light UI preview card
fn theme_preview_card(
    ui: &mut egui::Ui,
    width: f32,
    is_dark: bool,
    label: &str,
    active: bool,
    pal: &Palette,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 108.0), Sense::click());
    let p = ui.painter();

    let border = if active {
        pal.accent
    } else if resp.hovered() {
        pal.border_subtle
    } else {
        pal.border_hairline
    };
    p.rect(
        rect,
        CornerRadius::same(12),
        if active { pal.accent_soft } else { pal.bg_pill_track },
        Stroke::new(if active { 1.6_f32 } else { 1.0_f32 }, border),
        StrokeKind::Inside,
    );

    // Miniature window mock inside top 72px
    let mock = Rect::from_min_max(
        Pos2::new(rect.min.x + 10.0, rect.min.y + 10.0),
        Pos2::new(rect.max.x - 10.0, rect.max.y - 30.0),
    );
    let m_pal = if is_dark { Palette::dark() } else { Palette::light() };
    p.rect(
        mock,
        CornerRadius::same(7),
        m_pal.bg_void,
        Stroke::new(1.0_f32, m_pal.border_subtle),
        StrokeKind::Inside,
    );
    // Mini header strip
    let hdr = Rect::from_min_max(mock.min, Pos2::new(mock.max.x, mock.min.y + 13.0));
    p.rect_filled(hdr, CornerRadius { nw: 7, ne: 7, sw: 0, se: 0 }, m_pal.bg_surface);
    p.circle_filled(Pos2::new(hdr.min.x + 9.0, hdr.center().y), 2.5, m_pal.accent);
    p.rect_filled(
        Rect::from_min_size(Pos2::new(hdr.min.x + 16.0, hdr.center().y - 2.0), Vec2::new(34.0, 4.0)),
        CornerRadius::same(2),
        m_pal.border_subtle,
    );

    // Mini sidebar + 4 colorful aurora treemap blocks
    let side_w = (mock.width() * 0.28).max(40.0);
    let sb = Rect::from_min_max(
        Pos2::new(mock.min.x + 1.0, hdr.max.y + 1.0),
        Pos2::new(mock.min.x + side_w, mock.max.y - 1.0),
    );
    p.rect_filled(sb, CornerRadius { nw: 0, ne: 0, sw: 6, se: 0 }, m_pal.bg_surface);
    for row in 0..3 {
        let ry = sb.min.y + 7.0 + row as f32 * 13.0;
        let rw = (sb.width() - 14.0) * [0.85, 0.62, 0.44][row];
        p.rect_filled(
            Rect::from_min_size(Pos2::new(sb.min.x + 7.0, ry), Vec2::new(rw, 6.0)),
            CornerRadius::same(3),
            theme::with_alpha(m_pal.branch_color(row), if is_dark { 95 } else { 115 }),
        );
    }

    let tm = Rect::from_min_max(
        Pos2::new(sb.max.x + 4.0, hdr.max.y + 4.0),
        Pos2::new(mock.max.x - 4.0, mock.max.y - 4.0),
    );
    let sx = tm.min.x + tm.width() * 0.54;
    let sy = tm.min.y + tm.height() * 0.56;
    p.rect_filled(
        Rect::from_min_max(tm.min, Pos2::new(sx - 1.5, sy - 1.5)),
        CornerRadius::same(3),
        m_pal.branch_color(0),
    );
    p.rect_filled(
        Rect::from_min_max(Pos2::new(sx + 1.5, tm.min.y), Pos2::new(tm.max.x, tm.max.y)),
        CornerRadius::same(3),
        m_pal.branch_color(1),
    );
    p.rect_filled(
        Rect::from_min_max(Pos2::new(tm.min.x, sy + 1.5), Pos2::new(sx - 1.5, tm.max.y)),
        CornerRadius::same(3),
        m_pal.branch_color(2),
    );

    // Label + check badge at bottom
    let foot_y = rect.max.y - 15.0;
    p.text(
        Pos2::new(rect.min.x + 12.0, foot_y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.2),
        if active { pal.text_primary } else { pal.text_secondary },
    );
    if active {
        paint_check_badge(p, Pos2::new(rect.max.x - 16.0, foot_y), pal.accent);
    }

    resp.clicked()
}

/// Interactive color-palette swatch strip card
fn palette_swatch_card(
    ui: &mut egui::Ui,
    width: f32,
    label: &str,
    swatches: &[Color32; 5],
    active: bool,
    pal: &Palette,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 62.0), Sense::click());
    let p = ui.painter();

    let border = if active {
        pal.accent
    } else if resp.hovered() {
        pal.border_subtle
    } else {
        pal.border_hairline
    };
    p.rect(
        rect,
        CornerRadius::same(11),
        if active { pal.accent_soft } else { pal.bg_pill_track },
        Stroke::new(if active { 1.5_f32 } else { 1.0_f32 }, border),
        StrokeKind::Inside,
    );

    // Live cushion-shaded swatch strip
    let strip = Rect::from_min_max(
        Pos2::new(rect.min.x + 10.0, rect.min.y + 10.0),
        Pos2::new(rect.max.x - 10.0, rect.min.y + 28.0),
    );
    let sw_gap = 4.0;
    let sw_w = (strip.width() - sw_gap * 4.0) / 5.0;
    for (i, &c) in swatches.iter().enumerate() {
        let sr = Rect::from_min_size(
            Pos2::new(strip.min.x + i as f32 * (sw_w + sw_gap), strip.min.y),
            Vec2::new(sw_w, strip.height()),
        );
        theme::paint_rounded_gradient_rect(
            p,
            sr,
            4.0,
            theme::brighten(c, 0.16),
            c,
            theme::darken(c, 0.18),
            theme::darken(c, 0.08),
        );
    }

    let foot_y = rect.max.y - 16.0;
    p.text(
        Pos2::new(rect.min.x + 12.0, foot_y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.2),
        if active { pal.text_primary } else { pal.text_secondary },
    );
    if active {
        paint_check_badge(p, Pos2::new(rect.max.x - 16.0, foot_y), pal.accent);
    }

    resp.clicked()
}

/// Visual tile-density button with mini mosaic glyph
fn density_visual_pill(
    ui: &mut egui::Ui,
    label: &str,
    level: u8,
    active: bool,
    pal: &Palette,
) -> bool {
    let font = FontId::proportional(11.8);
    let fg = if active { pal.accent } else { pal.text_secondary };
    let g = ui.painter().layout_no_wrap(label.to_string(), font, fg);
    let total_w = g.size().x + 36.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, 28.0), Sense::click());
    let p = ui.painter();

    p.rect(
        rect,
        CornerRadius::same(8),
        if active { pal.accent_soft } else { pal.bg_pill_track },
        Stroke::new(
            1.0_f32,
            if active {
                theme::with_alpha(pal.accent, 140)
            } else {
                pal.border_hairline
            },
        ),
        StrokeKind::Inside,
    );

    let gx = rect.min.x + 9.0;
    let gy = rect.center().y - 5.5;
    let gbox = Rect::from_min_size(Pos2::new(gx, gy), Vec2::splat(11.0));
    let n = match level {
        1 => 1usize,
        2 => 2usize,
        _ => 3usize,
    };
    let step = gbox.width() / n as f32;
    for r in 0..n {
        for c in 0..n {
            let cell = Rect::from_min_size(
                Pos2::new(gbox.min.x + c as f32 * step + 0.6, gbox.min.y + r as f32 * step + 0.6),
                Vec2::splat((step - 1.2).max(1.5)),
            );
            p.rect_filled(cell, CornerRadius::same(1), fg);
        }
    }

    p.galley(
        Pos2::new(rect.min.x + 26.0, rect.center().y - g.size().y * 0.5),
        g,
        fg,
    );
    resp.clicked()
}

/// Visual corner-style button with rounded vs sharp vector square glyph
fn corner_visual_pill(
    ui: &mut egui::Ui,
    label: &str,
    rounded: bool,
    active: bool,
    pal: &Palette,
) -> bool {
    let font = FontId::proportional(11.8);
    let fg = if active { pal.accent } else { pal.text_secondary };
    let g = ui.painter().layout_no_wrap(label.to_string(), font, fg);
    let total_w = g.size().x + 36.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, 28.0), Sense::click());
    let p = ui.painter();

    p.rect(
        rect,
        CornerRadius::same(8),
        if active { pal.accent_soft } else { pal.bg_pill_track },
        Stroke::new(
            1.0_f32,
            if active {
                theme::with_alpha(pal.accent, 140)
            } else {
                pal.border_hairline
            },
        ),
        StrokeKind::Inside,
    );

    let sq = Rect::from_center_size(Pos2::new(rect.min.x + 15.0, rect.center().y), Vec2::splat(11.0));
    p.rect_stroke(
        sq,
        CornerRadius::same(if rounded { 4 } else { 0 }),
        Stroke::new(1.5_f32, fg),
        StrokeKind::Inside,
    );
    p.galley(
        Pos2::new(rect.min.x + 26.0, rect.center().y - g.size().y * 0.5),
        g,
        fg,
    );
    resp.clicked()
}

fn paint_check_badge(p: &egui::Painter, c: Pos2, accent: Color32) {
    p.circle_filled(c, 6.8, accent);
    p.line_segment(
        [Pos2::new(c.x - 2.8, c.y), Pos2::new(c.x - 0.6, c.y + 2.2)],
        Stroke::new(1.6_f32, Color32::WHITE),
    );
    p.line_segment(
        [Pos2::new(c.x - 0.6, c.y + 2.2), Pos2::new(c.x + 3.0, c.y - 2.1)],
        Stroke::new(1.6_f32, Color32::WHITE),
    );
}

fn paint_mini_brand_badge(p: &egui::Painter, rect: Rect, pal: &Palette) {
    p.rect(
        rect,
        CornerRadius::same(9),
        if pal.dark { Color32::from_rgb(16, 21, 34) } else { Color32::from_rgb(20, 26, 40) },
        Stroke::new(1.0_f32, pal.border_subtle),
        StrokeKind::Inside,
    );
    let inner = rect.shrink(6.0);
    let sx = inner.min.x + inner.width() * 0.55;
    let sy = inner.min.y + inner.height() * 0.56;
    let g = 1.6;
    p.rect_filled(
        Rect::from_min_max(inner.min, Pos2::new(sx - g * 0.5, sy - g * 0.5)),
        CornerRadius::same(3),
        pal.accent,
    );
    p.rect_filled(
        Rect::from_min_max(Pos2::new(sx + g * 0.5, inner.min.y), Pos2::new(inner.max.x, sy - g * 0.2)),
        CornerRadius::same(3),
        pal.accent_2,
    );
    p.rect_filled(
        Rect::from_min_max(Pos2::new(inner.min.x, sy + g * 0.5), Pos2::new(sx - g * 0.5, inner.max.y)),
        CornerRadius::same(3),
        Color32::from_rgb(236, 88, 124),
    );
    p.rect_filled(
        Rect::from_min_max(Pos2::new(sx + g * 0.5, sy + g * 0.8), inner.max),
        CornerRadius::same(3),
        Color32::from_rgb(244, 154, 62),
    );
}

fn settings_card(ui: &mut egui::Ui, pal: &Palette, body: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width();
    Frame::NONE
        .fill(pal.bg_card)
        .corner_radius(CornerRadius::same(14))
        .stroke(Stroke::new(1.0_f32, pal.border_hairline))
        .inner_margin(Margin::same(15))
        .show(ui, |ui| {
            ui.set_min_width((w - 32.0).max(200.0));
            body(ui);
        });
}

fn card_divider(ui: &mut egui::Ui, pal: &Palette) {
    ui.add_space(9.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [Pos2::new(r.min.x, r.center().y), Pos2::new(r.max.x, r.center().y)],
        Stroke::new(1.0_f32, pal.border_hairline),
    );
    ui.add_space(9.0);
}

fn setting_row_pills<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    pal: &Palette,
    title: &str,
    options: &[(T, &str)],
    current: T,
) -> Option<T> {
    let mut picked = None;
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), 28.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.label(
                RichText::new(title)
                    .strong()
                    .size(13.2)
                    .color(pal.text_primary),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for &(val, lbl) in options.iter().rev() {
                    if pill_option(ui, lbl, current == val, pal).clicked() && current != val {
                        picked = Some(val);
                    }
                }
            });
        },
    );
    picked
}

fn setting_row_toggle(
    ui: &mut egui::Ui,
    pal: &Palette,
    id_salt: &'static str,
    title: &str,
    value: &mut bool,
    animated: bool,
) -> bool {
    let mut toggled = false;
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), 26.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.label(
                RichText::new(title)
                    .strong()
                    .size(13.2)
                    .color(pal.text_primary),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if sleek_toggle(ui, id_salt, value, pal, animated) {
                    toggled = true;
                }
            });
        },
    );
    toggled
}

fn pill_option(ui: &mut egui::Ui, label: &str, active: bool, pal: &Palette) -> egui::Response {
    let btn = egui::Button::new(
        RichText::new(label)
            .size(11.8)
            .color(if active { pal.accent } else { pal.text_secondary }),
    )
    .fill(if active {
        pal.accent_soft
    } else {
        pal.bg_pill_track
    })
    .stroke(Stroke::new(
        1.0_f32,
        if active {
            theme::with_alpha(pal.accent, 140)
        } else {
            pal.border_hairline
        },
    ))
    .corner_radius(CornerRadius::same(8))
    .min_size(Vec2::new(0.0, 27.0));
    ui.add(btn)
}

/// Custom-painted smoothly animated pill toggle switch.
fn sleek_toggle(
    ui: &mut egui::Ui,
    id_salt: &'static str,
    on: &mut bool,
    pal: &Palette,
    animated: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(42.0, 23.0), Sense::click());
    let clicked = resp.clicked();
    if clicked {
        *on = !*on;
    }

    let dur = if animated { 0.16 } else { 0.0 };
    let t = ui.ctx().animate_bool_with_time(Id::new(id_salt), *on, dur);
    let eased = anim::ease_out_cubic(t);

    let p = ui.painter();
    let off_col = if pal.dark {
        Color32::from_rgb(36, 44, 62)
    } else {
        Color32::from_rgb(204, 213, 226)
    };
    let track_col = theme::blend(off_col, pal.accent, eased);
    p.rect_filled(rect, CornerRadius::same(12), track_col);

    if resp.hovered() && t > 0.5 && pal.dark {
        p.rect_stroke(
            rect.expand(1.0),
            CornerRadius::same(13),
            Stroke::new(1.2_f32, theme::with_alpha(pal.accent, 120)),
            StrokeKind::Outside,
        );
    }

    let thumb_x = anim::lerp(rect.min.x + 11.5, rect.max.x - 11.5, eased);
    let thumb_r = if resp.hovered() { 9.0 } else { 8.4 };
    p.circle_filled(Pos2::new(thumb_x, rect.center().y), thumb_r, Color32::WHITE);
    let _ = TAU;
    clicked
}
