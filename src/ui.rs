use crate::model::{
    long_date, month_key, month_title, Document, ScanSource, SideTab, Work, PALETTE,
};
use crate::{model, pages, t, AdvancedSearch, Papier};
use chrono::Datelike;
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Frame, Margin, Rect, Sense, Stroke, StrokeKind, Vec2,
};

/// Style de l'interface, inspiré du thème « ArtCraft » des applications Craft :
/// gris neutres, accent bleu, police Inter, boutons en gélule. Un style clair et un
/// style sombre sont préparés ; egui choisit selon le thème du bureau (ou les Préférences).
pub fn setup(ctx: &egui::Context) {
    install_fonts(ctx);
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        ctx.set_style_of(theme, style_for(theme));
    }
}

/// Polices : Inter (licence OFL) en tête, les polices d'egui en secours
/// (symboles, émojis, écritures non latines).
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "inter".into(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/Inter-Regular.ttf"))),
    );
    fonts.font_data.insert(
        "inter-semibold".into(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/Inter-SemiBold.ttf"))),
    );
    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        family.insert(0, "inter".into());
        // Symboles absents d'Inter et des polices d'egui (≡…) : Hack les a.
        family.push("Hack".into());
    }
    let mut strong = vec!["inter-semibold".to_string()];
    strong.extend(fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default());
    fonts.families.insert(egui::FontFamily::Name("strong".into()), strong);
    ctx.set_fonts(fonts);
}

/// Police demi-grasse (titres).
pub fn strong_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("strong".into()))
}

/// Applique le choix des Préférences : `None` = suivre le thème du bureau.
pub fn set_appearance(ctx: &egui::Context, choice: Option<egui::Theme>) {
    ctx.set_theme(match choice {
        None => egui::ThemePreference::System,
        Some(egui::Theme::Light) => egui::ThemePreference::Light,
        Some(egui::Theme::Dark) => egui::ThemePreference::Dark,
    });
}

fn style_for(theme: egui::Theme) -> egui::Style {
    let dark = theme == egui::Theme::Dark;
    let p = colors::palette(dark);
    let mut style = egui::Style::default();
    style.visuals = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    let v = &mut style.visuals;
    v.window_fill = p.surface;
    v.panel_fill = p.surface;
    v.faint_bg_color = p.raised;
    v.extreme_bg_color = p.sunken;
    v.code_bg_color = p.sunken;
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_corner_radius = egui::CornerRadius::same(6);
    v.menu_corner_radius = egui::CornerRadius::same(6);
    v.hyperlink_color = p.accent_text;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.error;
    v.selection.bg_fill = p.accent;
    v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.text_cursor.stroke = Stroke::new(2.0_f32, p.accent);
    let control = egui::CornerRadius::same(4);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.weak_bg_fill = p.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.noninteractive.corner_radius = control;
    w.inactive.bg_fill = p.control;
    w.inactive.weak_bg_fill = p.control;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, p.control_edge);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.inactive.corner_radius = control;
    w.hovered.bg_fill = p.hover;
    w.hovered.weak_bg_fill = p.hover;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, p.control_edge);
    w.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.hovered.corner_radius = control;
    w.hovered.expansion = 0.0;
    w.active.bg_fill = p.pressed;
    w.active.weak_bg_fill = p.pressed;
    w.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    w.active.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.active.corner_radius = control;
    w.active.expansion = 0.0;
    w.open = w.active;
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(14.0, 7.0);
    style.spacing.interact_size.y = 24.0;
    style
}

/// Couleurs de l'interface. Elles dépendent du thème affiché (clair ou sombre) :
/// `colors::set_dark` est appelé au début de chaque image.
pub mod colors {
    use eframe::egui::Color32;
    use std::sync::atomic::{AtomicBool, Ordering};

    static DARK: AtomicBool = AtomicBool::new(false);

    pub fn set_dark(dark: bool) {
        DARK.store(dark, Ordering::Relaxed);
    }
    pub fn is_dark() -> bool {
        DARK.load(Ordering::Relaxed)
    }

    const fn rgb(v: u32) -> Color32 {
        Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }

    /// Une palette complète (valeurs proches du thème « ArtCraft » des applications Craft).
    pub struct Palette {
        /// Zone centrale, derrière les fiches.
        pub background: Color32,
        /// Panneaux et fenêtres.
        pub surface: Color32,
        /// Panneau de gauche.
        pub sidebar: Color32,
        /// Éléments posés sur un panneau (fiches, vignettes vides).
        pub raised: Color32,
        /// Champs de saisie.
        pub sunken: Color32,
        pub control: Color32,
        pub control_edge: Color32,
        pub hover: Color32,
        pub pressed: Color32,
        pub text: Color32,
        pub muted: Color32,
        pub border: Color32,
        pub accent: Color32,
        pub accent_text: Color32,
        pub selected: Color32,
        pub good: Color32,
        pub warning: Color32,
        pub error: Color32,
        pub banner: Color32,
        pub toast: Color32,
    }

    pub const LIGHT: Palette = Palette {
        background: rgb(0xe4e4e4),
        surface: rgb(0xf0f0f0),
        sidebar: rgb(0xebebeb),
        raised: rgb(0xfafafa),
        sunken: rgb(0xffffff),
        control: rgb(0xfafafa),
        control_edge: rgb(0xbababa),
        hover: rgb(0xe2e2e2),
        pressed: rgb(0xcecece),
        text: rgb(0x141414),
        muted: rgb(0x585858),
        border: rgb(0xd6d6d6),
        accent: rgb(0x2a7de1),
        accent_text: rgb(0x1062c4),
        selected: rgb(0xd9e7fb),
        good: rgb(0x2f7d32),
        warning: rgb(0x8f5a1c),
        error: rgb(0xb03030),
        banner: rgb(0xfbefd9),
        toast: rgb(0x2b2b2b),
    };

    pub const DARK_PALETTE: Palette = Palette {
        background: rgb(0x323232),
        surface: rgb(0x424242),
        sidebar: rgb(0x3b3b3b),
        raised: rgb(0x4d4d4d),
        sunken: rgb(0x2e2e2e),
        control: rgb(0x535353),
        control_edge: rgb(0x686868),
        hover: rgb(0x5e5e5e),
        pressed: rgb(0x6b6b6b),
        text: rgb(0xeeeeee),
        muted: rgb(0xbdbdbd),
        border: rgb(0x555555),
        accent: rgb(0x378ef0),
        accent_text: rgb(0x8cb6fa),
        selected: rgb(0x34496a),
        good: rgb(0x85dc6a),
        warning: rgb(0xe8b046),
        error: rgb(0xff8080),
        banner: rgb(0x5a4a2c),
        toast: rgb(0x1e1e1e),
    };

    pub fn palette(dark: bool) -> &'static Palette {
        if dark { &DARK_PALETTE } else { &LIGHT }
    }
    fn p() -> &'static Palette {
        palette(is_dark())
    }

    pub fn background() -> Color32 { p().background }
    pub fn surface() -> Color32 { p().surface }
    pub fn sidebar() -> Color32 { p().sidebar }
    pub fn raised() -> Color32 { p().raised }
    pub fn text() -> Color32 { p().text }
    pub fn muted() -> Color32 { p().muted }
    /// Fond et bord des commandes (puces, boutons).
    pub fn control() -> Color32 { p().control }
    pub fn control_edge() -> Color32 { p().control_edge }
    pub fn hover() -> Color32 { p().hover }
    /// Fond des champs de saisie.
    pub fn sunken() -> Color32 { p().sunken }
    pub fn border() -> Color32 { p().border }
    /// Accent (boutons principaux, sélection) : texte blanc dessus.
    pub fn primary() -> Color32 { p().accent }
    /// Accent pour du texte (onglet choisi, liens, boutons discrets).
    pub fn primary_dark() -> Color32 { p().accent_text }
    /// Fond d'un élément choisi.
    pub fn primary_pale() -> Color32 { p().selected }
    pub fn green() -> Color32 { p().good }
    pub fn warning() -> Color32 { p().warning }
    pub fn error() -> Color32 { p().error }
    pub fn banner() -> Color32 { p().banner }
    /// Fond des messages passagers (texte blanc dessus).
    pub fn toast() -> Color32 { p().toast }
    /// Cadre des mots recherchés.
    pub fn search_hit() -> Color32 { rgb(0xd63031) }
}

pub fn hex(hex: &str) -> Color32 {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0x777777);
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
pub fn label(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    size: f32,
    color: Color32,
) -> egui::Response {
    ui.label(egui::RichText::new(text).size(size).color(color))
}
pub fn muted(ui: &mut egui::Ui, text: impl Into<String>) {
    label(ui, text, 12.0, colors::muted());
}
pub fn heading(ui: &mut egui::Ui, text: &str, size: f32) -> egui::Response {
    // Police demi-grasse si `setup` l'a installée (pas dans les tests).
    let strong = egui::FontFamily::Name("strong".into());
    let font = if ui.ctx().fonts(|f| f.families().contains(&strong)) {
        strong_font(size)
    } else {
        FontId::proportional(size)
    };
    ui.label(egui::RichText::new(text).font(font).color(colors::text())).on_hover_text(text)
}
pub fn space(ui: &mut egui::Ui, y: f32) {
    ui.add_space(y)
}
/// Onglet du panneau de gauche, de largeur fixe (texte tronqué si besoin).
fn side_tab(ui: &mut egui::Ui, text: &str, selected: bool, width: f32) -> egui::Response {
    let color = if selected { colors::primary_dark() } else { colors::muted() };
    let button = egui::Button::new(egui::RichText::new(text).size(12.5).color(color))
        .wrap_mode(egui::TextWrapMode::Truncate)
        .fill(if selected { colors::primary_pale() } else { Color32::TRANSPARENT })
        .corner_radius(7);
    ui.add_sized(Vec2::new(width, 30.0), button)
}
pub fn primary(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(egui::RichText::new(text).color(Color32::WHITE).size(13.0))
            .fill(colors::primary())
            .corner_radius(7)
            .min_size(Vec2::new(112.0, 38.0)),
    )
}
pub fn outline(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(egui::RichText::new(text).size(12.5).color(colors::text()))
            .fill(colors::surface())
            .stroke(Stroke::new(1.0_f32, colors::border()))
            .corner_radius(7)
            .min_size(Vec2::new(0.0, 36.0)),
    )
}
pub fn subtle(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(
            egui::RichText::new(text)
                .size(12.0)
                .color(colors::primary_dark()),
        )
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .corner_radius(5),
    )
}
pub fn tag_color(tag: &crate::model::Tag) -> Color32 {
    hex(&tag.color)
}
pub fn collection_color(collection: &crate::model::Collection) -> Color32 {
    hex(&collection.color)
}
/// Luminance relative (WCAG) d'une couleur.
fn luminance(color: Color32) -> f32 {
    let channel = |c: u8| {
        let c = c as f32 / 255.0;
        if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
}

/// Rapport de contraste (WCAG) entre deux couleurs : de 1 à 21.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Mélange `color` avec le fond des panneaux (`amount` = part de la couleur) :
/// du blanc en thème clair, le gris du panneau en thème sombre.
fn tint(color: Color32, amount: f32) -> Color32 {
    let base = if colors::is_dark() { colors::raised() } else { Color32::WHITE };
    let mix = |c: u8, b: u8| (b as f32 + (c as f32 - b as f32) * amount).round() as u8;
    Color32::from_rgb(mix(color.r(), base.r()), mix(color.g(), base.g()), mix(color.b(), base.b()))
}

/// La couleur assombrie juste assez pour être lisible sur `background`
/// (contraste d'au moins 4,5, le seuil WCAG pour du petit texte).
pub fn readable_on(color: Color32, background: Color32) -> Color32 {
    let mut shade = color;
    for step in 0..=20 {
        if contrast(shade, background) >= 4.5 {
            return shade;
        }
        let keep = 1.0 - step as f32 * 0.05;
        shade = if luminance(background) < 0.18 {
            // Fond sombre : on éclaircit au lieu d'assombrir.
            let lift = |c: u8| (255.0 - (255.0 - c as f32) * keep) as u8;
            Color32::from_rgb(lift(color.r()), lift(color.g()), lift(color.b()))
        } else {
            Color32::from_rgb(
                (color.r() as f32 * keep) as u8,
                (color.g() as f32 * keep) as u8,
                (color.b() as f32 * keep) as u8,
            )
        };
    }
    colors::text()
}

/// Fond et texte d'une gélule d'étiquette.
pub fn tag_colors(color: Color32) -> (Color32, Color32) {
    let background = tint(color, 0.18);
    (background, readable_on(color, background))
}

pub fn pill(ui: &mut egui::Ui, text: &str, color: Color32, small: bool) -> egui::Response {
    let (background, foreground) = tag_colors(color);
    let font = FontId::proportional(if small { 11.0 } else { 12.0 });
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, foreground);
    let width = galley.size().x + 20.0;
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(width, if small { 23.0 } else { 27.0 }),
        Sense::hover(),
    );
    ui.painter().rect(
        rect,
        rect.height() / 2.0,
        background,
        Stroke::new(1.0_f32, tint(color, 0.45)),
        StrokeKind::Inside,
    );
    // Texte centré verticalement (le galley se place par son coin haut-gauche).
    let position = egui::Pos2::new(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(position, galley, foreground);
    response
}
pub fn line(ui: &mut egui::Ui) {
    let rect = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [rect.left_top(), rect.right_top()],
        Stroke::new(1.0_f32, colors::border()),
    );
    ui.add_space(1.0);
}
/// Historique des versions publiées (historique.txt, la plus récente en premier),
/// complété par l'outil de publication à chaque version. Une ligne :
/// « version<TAB>en: …<TAB>fr: …<TAB>de: …<TAB>es: …<TAB>it: … » ; un libellé
/// sans préfixe de langue (tel que saisi à la publication) sert de repli.
const HISTORIQUE: &str = include_str!("../historique.txt");

/// Libellé d'une ligne de l'historique dans la langue `lang` (sinon anglais,
/// sinon le libellé sans préfixe).
pub fn history_label(fields: &str, lang: crate::i18n::Lang) -> &str {
    let mut plain = None;
    let mut english = None;
    for field in fields.split('\t').map(str::trim).filter(|f| !f.is_empty()) {
        match field.split_once(": ").filter(|(code, _)| crate::i18n::Lang::from_tag(code).is_some_and(|l| l.code() == *code)) {
            Some((code, text)) if code == lang.code() => return text.trim(),
            Some(("en", text)) => english = Some(text.trim()),
            Some(_) => {}
            None => plain = plain.or(Some(field)),
        }
    }
    english.or(plain).unwrap_or("")
}

fn version_history(ui: &mut egui::Ui) {
    let current = env!("CARGO_PKG_VERSION");
    heading(ui, t!("Versions"), 14.0);
    space(ui, 8.0);
    for entry in HISTORIQUE.lines().filter(|l| !l.trim().is_empty()) {
        let (version, fields) = entry.split_once('\t').unwrap_or((entry, ""));
        let text = history_label(fields, crate::i18n::current());
        let version = version.trim();
        let this_one = version == current;
        ui.horizontal_top(|ui| {
            let number = egui::RichText::new(version)
                .size(12.0)
                .strong()
                .color(if this_one { colors::primary_dark() } else { colors::text() });
            ui.add_sized(Vec2::new(46.0, 16.0), egui::Label::new(number));
            ui.vertical(|ui| {
                ui.add(egui::Label::new(
                    egui::RichText::new(text.trim()).size(12.0).color(colors::muted()),
                ).wrap());
                if this_one {
                    label(ui, t!("current version"), 10.5, colors::green());
                }
            });
        });
        space(ui, 6.0);
    }
}

pub fn dialog(
    ctx: &egui::Context,
    title: &str,
    open: &mut bool,
    add: impl FnOnce(&mut egui::Ui),
) {
    dialog_with_footer(ctx, title, open, add, |_| {});
}

pub fn dialog_with_footer(
    ctx: &egui::Context,
    title: &str,
    open: &mut bool,
    add: impl FnOnce(&mut egui::Ui),
    footer: impl FnOnce(&mut egui::Ui),
) {
    dialog_sized(ctx, title, open, 560.0, add, footer);
}

/// Fenêtre modale de largeur `width` (réduite si l'écran est plus étroit).
pub fn dialog_sized(
    ctx: &egui::Context,
    title: &str,
    open: &mut bool,
    width: f32,
    add: impl FnOnce(&mut egui::Ui),
    footer: impl FnOnce(&mut egui::Ui),
) {
    let screen = ctx.input(|input| {
        input.viewport().inner_rect.unwrap_or(input.screen_rect())
    });
    let dialog_id = egui::Id::new(("dialogue-modal", title));

    egui::Area::new(dialog_id.with("voile"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (rect, response) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
            ui.painter().rect_filled(
                rect,
                0.0,
                Color32::from_rgba_unmultiplied(24, 31, 43, 150),
            );
            response
        });

    let width = width.min((screen.width() - 32.0).max(240.0));
    let height = screen.height() * 0.85;
    let inner_height = (height - 2.0).max(80.0);
    let header_height = 82.0_f32;
    let footer_height = 78.0_f32;
    let content_height = (inner_height - header_height - footer_height).max(80.0);
    let mut visible = *open;
    let mut close_clicked = false;

    egui::Window::new(title)
        .id(dialog_id)
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .movable(false)
        .open(&mut visible)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .order(egui::Order::Foreground)
        .frame(
            Frame::window(&ctx.style())
                .fill(colors::surface())
                .stroke(Stroke::new(1.0_f32, colors::border()))
                .shadow(egui::Shadow {
                    offset: [0, 10],
                    blur: 32,
                    spread: 4,
                    color: Color32::from_black_alpha(75),
                })
                .corner_radius(14)
                .inner_margin(0),
        )
        .show(ctx, |ui| {
            ui.set_min_size(Vec2::new(width - 2.0, inner_height));
            ui.set_max_size(Vec2::new(width - 2.0, inner_height));
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
            ui.allocate_ui_with_layout(
                Vec2::new(width - 2.0, header_height),
                egui::Layout::top_down(Align::LEFT),
                |ui| {
                    ui.add_space(22.0);
                    ui.horizontal(|ui| {
                        ui.add_space(24.0);
                        heading(ui, title, 22.0);
                    });
                },
            );
            egui::ScrollArea::vertical()
                .id_salt(dialog_id.with("contenu"))
                .max_height(content_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(width - 2.0);
                    egui::Frame::NONE
                        .inner_margin(Margin::symmetric(24, 0))
                        .show(ui, |ui| {
                            ui.set_width(width - 50.0);
                            add(ui);
                            space(ui, 8.0);
                        });
                });
            ui.allocate_ui_with_layout(
                Vec2::new(width - 2.0, footer_height),
                egui::Layout::top_down(Align::LEFT),
                |ui| {
                    egui::Frame::NONE
                        .fill(colors::surface())
                        .inner_margin(Margin::symmetric(24, 14))
                        .show(ui, |ui| {
                            ui.set_width(width - 50.0);
                            line(ui);
                            space(ui, 10.0);
                            ui.horizontal(|ui| {
                                footer(ui);
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    if primary(ui, t!("Close"), true).clicked() {
                                        close_clicked = true;
                                    }
                                });
                            });
                        });
                },
            );
        });
    *open = visible && !close_clicked;
}

pub fn draw(app: &mut Papier, ctx: &egui::Context) {
    app.arrows_used_by_list = false;
    background_progress(app, ctx);
    update_banner(app, ctx);
    elsewhere_banner(app, ctx);
    deadline_banner(app, ctx);
    originals_banner(app, ctx);
    // Mode lecture (plein écran) : le document occupe toute la fenêtre.
    let focus = app.fullscreen && !app.editor && !app.ocr_view;
    if !focus {
    egui::TopBottomPanel::top("top")
        .exact_height(50.0)
        .frame(
            Frame::NONE
                .fill(colors::surface())
                .inner_margin(Margin::symmetric(26, 0)),
        )
        .show(ctx, |ui| {
            topbar(app, ui);
            line(ui);
        });
    }
    if app.sidebar_open && !focus {
        egui::SidePanel::left("sidebar")
            .exact_width(294.0)
            .frame(
                Frame::NONE
                    .fill(colors::sidebar())
                    .inner_margin(Margin::symmetric(18, 18)),
            )
            .show(ctx, |ui| sidebar(app, ui));
    }
    egui::CentralPanel::default()
        .frame(
            Frame::NONE
                .fill(colors::background())
                .inner_margin(if focus { Margin::symmetric(10, 8) } else { Margin::symmetric(22, 10) }),
        )
        .show(ctx, |ui| {
            if app.editor {
                editor(app, ui)
            } else if app.ocr_view {
                ocr_view(app, ui)
            } else {
                document(app, ui)
            }
        });
    modals(app, ctx);
    more_menu(app, ctx);
    search_draft_window(app, ctx);
    bundle_window(app, ctx);
    tag_rules_window(app, ctx);
    ocr_reread_window(app, ctx);
    orientation_window(app, ctx);
    duplicates_window(app, ctx);
    discard_window(app, ctx);
    trash_window(app, ctx);
    #[cfg(not(windows))]
    print_window(app, ctx);
    tesseract_ready_window(app, ctx);
    if !focus {
        advanced_search_window(app, ctx);
    }
    drop_choice(app, ctx);
    changed_choice(app, ctx);
    duplicate_choice(app, ctx);
    original_update_window(app, ctx);
    deadline_editor_window(app, ctx);
    totals_window(app, ctx);
    amount_review_window(app, ctx);
    amount_editor_window(app, ctx);
    storage_progress_window(app, ctx);
    report_window(app, ctx);
    closing_window(app, ctx);
    drop_overlay(app, ctx);
    toast(app, ctx);
}

/// Voile affiché pendant qu'on fait glisser des fichiers au-dessus de la fenêtre.
fn drop_overlay(app: &Papier, ctx: &egui::Context) {
    if app.drop_hover == 0 {
        return;
    }
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new("glisser-deposer"))
        .order(egui::Order::Tooltip)
        .fixed_pos(screen.min)
        .interactable(false)
        .show(ctx, |ui| {
            let painter = ui.painter();
            painter.rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(20, 70, 140, 215));
            let inner = screen.shrink(24.0);
            painter.rect_stroke(
                inner,
                16.0,
                Stroke::new(3.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 190)),
                StrokeKind::Inside,
            );
            let count = app.drop_hover;
            painter.text(
                screen.center() - Vec2::new(0.0, 18.0),
                Align2::CENTER_CENTER,
                if count > 1 {
                    t!("Drop to import {count} items", count = count)
                } else {
                    t!("Drop to import").to_string()
                },
                FontId::proportional(28.0),
                Color32::WHITE,
            );
            painter.text(
                screen.center() + Vec2::new(0.0, 22.0),
                Align2::CENTER_CENTER,
                if app.selected_doc().is_some() {
                    t!("PDF, images, Word, OpenDocument, text or folders · you will then choose: new document or added pages")
                } else {
                    t!("PDF, images, Word, OpenDocument, text or folders · each file becomes a document")
                },
                FontId::proportional(15.0),
                Color32::from_rgb(225, 231, 240),
            );
        });
}

/// Choix après un dépôt quand un document est ouvert.
fn drop_choice(app: &mut Papier, ctx: &egui::Context) {
    let Some(files) = app.drop_choice.clone() else {
        return;
    };
    let title = app
        .selected_doc()
        .map(|doc| doc.title.clone())
        .unwrap_or_default();
    let count = files.len();
    let mut open = true;
    let mut action: Option<bool> = None; // Some(true) = ajouter des pages
    dialog(
        ctx,
        &if count > 1 { t!("Import {count} files", count = count) } else { t!("Import 1 file").to_string() },
        &mut open,
        |ui| {
            for path in files.iter().take(8) {
                label(
                    ui,
                    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    13.0,
                    colors::text(),
                );
                space(ui, 4.0);
            }
            if count > 8 {
                muted(ui, t!("… and {count} more", count = count - 8));
            }
            space(ui, 18.0);
            if primary(
                ui,
                &if count > 1 {
                    t!("Create {count} new documents", count = count)
                } else {
                    t!("Create a new document").to_string()
                },
                true,
            )
            .clicked()
            {
                action = Some(false);
            }
            space(ui, 10.0);
            if outline(ui, &t!("Add as pages to “{title}”", title = truncate(&title, 40)))
                .clicked()
            {
                action = Some(true);
            }
            space(ui, 18.0);
            muted(
                ui,
                t!("The pages, the recognized text and the original file (PDF, Word…) are copied into the Papier database. The dropped files are neither moved nor modified."),
            );
        },
    );
    match action {
        Some(true) => {
            app.drop_choice = None;
            app.append_import(files);
        }
        Some(false) => {
            app.drop_choice = None;
            app.spawn_import(files);
        }
        None if !open => app.drop_choice = None,
        None => {}
    }
}

/// Fichiers déjà importés depuis le même emplacement mais modifiés depuis :
/// mettre à jour le document existant, ou importer à part.
fn changed_choice(app: &mut Papier, ctx: &egui::Context) {
    let Some(changed) = app.duplicate_choice.as_ref().map(|choice| choice.changed.clone()).filter(|c| !c.is_empty()) else {
        return;
    };
    let mut open = true;
    let mut action = None;
    let title = if changed.len() > 1 {
        t!("{count} files changed since their import", count = changed.len())
    } else {
        t!("File changed since its import").to_string()
    };
    dialog(ctx, &title, &mut open, |ui| {
        egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
            for item in &changed {
                label(ui, truncate(&item.file_name(), 60), 13.0, colors::text());
                muted(ui, original_details(item));
                space(ui, 8.0);
            }
        });
        space(ui, 12.0);
        let update = if changed.len() > 1 { t!("Update the existing documents") } else { t!("Update the existing document") };
        if primary(ui, update, true).clicked() {
            action = Some(crate::ChangedAction::Update);
        }
        space(ui, 10.0);
        ui.horizontal(|ui| {
            if outline(ui, t!("Import separately"))
                .on_hover_text(t!("Keep the previous version as it is and import the new one next to it"))
                .clicked()
            {
                action = Some(crate::ChangedAction::ImportSeparately);
            }
            if outline(ui, t!("Cancel")).clicked() {
                action = Some(crate::ChangedAction::Cancel);
            }
        });
        space(ui, 14.0);
        original_update_notice(ui);
    });
    if action.is_none() && !open {
        action = Some(crate::ChangedAction::Cancel);
    }
    if let Some(action) = action {
        app.resolve_changed(action);
    }
}

/// « Contrat » · modifié le 21 décembre 2026
fn original_details(changed: &crate::origins::Changed) -> String {
    t!(
        "“{title}” · modified on {date}",
        title = truncate(&changed.title, 40),
        date = crate::model::long_date(changed.modified_at)
    )
}

fn original_update_notice(ui: &mut egui::Ui) {
    muted(ui, t!("Updating replaces the pages that came from this file, and the copy kept by Papier. The title, tags, collections, deadline and the pages added from elsewhere stay. Corrections made to the replaced pages (rotation, crop, text) are lost."));
}

/// Bandeau : fichiers d'origine modifiés depuis leur import. Fermé (×), il ne
/// revient qu'au prochain lancement.
fn originals_banner(app: &mut Papier, ctx: &egui::Context) {
    if app.originals.banner_closed || app.fullscreen || !app.watch_originals || app.originals.changed.is_empty() {
        return;
    }
    let total = app.originals.changed.len();
    let rows: Vec<_> = app.originals.changed.iter().take(3).cloned().collect();
    let idle = matches!(app.work, Work::Idle);
    let mut close = false;
    let mut open = None;
    let mut ignore = None;
    let mut update = None;
    egui::TopBottomPanel::top("originals_banner")
        .frame(Frame::NONE.fill(colors::banner()).inner_margin(Margin::symmetric(26, 8)))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                label(ui, t!("Original files changed since the import ({count})", count = total), 13.0, colors::text());
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if subtle(ui, "×").on_hover_text(t!("Hide until next launch")).clicked() {
                        close = true;
                    }
                });
            });
            for item in &rows {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    label(ui, truncate(&item.file_name(), 36), 12.5, colors::text())
                        .on_hover_text(item.origin.path.display().to_string());
                    label(ui, original_details(item), 12.5, colors::muted());
                    ui.add_enabled_ui(idle, |ui| {
                        if subtle(ui, t!("Update…")).clicked() {
                            update = Some(item.clone());
                        }
                    });
                    if subtle(ui, t!("Open")).on_hover_text(t!("Show the document in Papier")).clicked() {
                        open = Some(item.origin.document_id.clone());
                    }
                    if subtle(ui, t!("Ignore this version"))
                        .on_hover_text(t!("Proposed again only if the file changes once more"))
                        .clicked()
                    {
                        ignore = Some(item.clone());
                    }
                });
            }
            if total > rows.len() {
                muted(ui, t!("and {count} more", count = total - rows.len()));
            }
        });
    if let Some(item) = ignore {
        app.ignore_original(&item);
    }
    if let Some(id) = open {
        app.show_document(&id);
    }
    if update.is_some() {
        app.originals.confirm = update;
    }
    if close {
        app.originals.banner_closed = true;
    }
}

/// Confirmation d'une mise à jour depuis le fichier d'origine.
fn original_update_window(app: &mut Papier, ctx: &egui::Context) {
    let Some(item) = app.originals.confirm.clone() else {
        return;
    };
    let mut open = true;
    // Some(true) : mettre à jour ; Some(false) : importer à part.
    let mut action = None;
    let mut view = false;
    dialog(ctx, t!("Update from the original file"), &mut open, |ui| {
        label(ui, truncate(&item.file_name(), 60), 14.0, colors::text());
        space(ui, 4.0);
        muted(ui, original_details(&item));
        space(ui, 4.0);
        muted(ui, item.origin.path.display().to_string());
        space(ui, 10.0);
        if outline(ui, t!("View the new version"))
            .on_hover_text(t!("Opens the file in its usual application"))
            .clicked()
        {
            view = true;
        }
        space(ui, 18.0);
        ui.horizontal(|ui| {
            if primary(ui, t!("Update the document"), true).clicked() {
                action = Some(true);
            }
            if outline(ui, t!("Import separately"))
                .on_hover_text(t!("Keep the previous version as it is and import the new one next to it"))
                .clicked()
            {
                action = Some(false);
            }
        });
        space(ui, 16.0);
        original_update_notice(ui);
    });
    if view {
        if let Err(error) = open::that(&item.origin.path) {
            app.notify(error.to_string(), true);
        }
    }
    match action {
        Some(true) => {
            app.originals.confirm = None;
            app.update_originals(vec![item]);
        }
        Some(false) => {
            app.originals.confirm = None;
            app.import_version(&item);
        }
        None if !open => app.originals.confirm = None,
        None => {}
    }
}

/// Fichiers déjà importés : importer quand même, seulement les nouveaux,
/// ouvrir le document existant ou annuler.
fn duplicate_choice(app: &mut Papier, ctx: &egui::Context) {
    let Some(choice) = app.duplicate_choice.as_ref().filter(|choice| choice.changed.is_empty()) else {
        return;
    };
    let total = choice.files.len();
    let duplicates = choice.duplicates.clone();
    let new_files = total - duplicates.len();
    let mut open = true;
    let mut action: Option<crate::DuplicateAction> = None;
    let title = if duplicates.len() > 1 {
        t!("{count} files already imported", count = duplicates.len())
    } else {
        t!("File already imported").to_string()
    };
    dialog(ctx, &title, &mut open, |ui| {
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            for duplicate in &duplicates {
                let name = duplicate.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                label(ui, truncate(&name, 60), 13.0, colors::text());
                ui.horizontal(|ui| {
                    muted(
                        ui,
                        t!(
                            "Already imported on {date}: “{title}”",
                            date = crate::model::long_date(duplicate.imported_at),
                            title = truncate(&duplicate.title, 40)
                        ),
                    );
                    if subtle(ui, t!("Open"))
                        .on_hover_text(t!("Show the existing document and import nothing"))
                        .clicked()
                    {
                        action = Some(crate::DuplicateAction::Open(duplicate.document_id.clone()));
                    }
                });
                space(ui, 6.0);
            }
        });
        if new_files > 0 {
            space(ui, 4.0);
            muted(ui, t!("{count} other file(s) are new.", count = new_files));
        }
        space(ui, 16.0);
        let skip = if new_files > 0 {
            t!("Import only the new files ({count})", count = new_files)
        } else if duplicates.len() > 1 {
            t!("Open the first existing document").to_string()
        } else {
            t!("Open the existing document").to_string()
        };
        if primary(ui, &skip, true).clicked() {
            action = Some(crate::DuplicateAction::SkipDuplicates);
        }
        space(ui, 10.0);
        ui.horizontal(|ui| {
            if outline(ui, t!("Import anyway"))
                .on_hover_text(t!("Create a copy: the same file will be in the database twice"))
                .clicked()
            {
                action = Some(crate::DuplicateAction::ImportAll);
            }
            if outline(ui, t!("Cancel")).clicked() {
                action = Some(crate::DuplicateAction::Cancel);
            }
        });
        space(ui, 14.0);
        muted(ui, t!("Recognized by content: the same file renamed or moved is spotted too."));
    });
    if action.is_none() && !open {
        action = Some(crate::DuplicateAction::Cancel);
    }
    if let Some(action) = action {
        app.resolve_duplicates(action);
    }
}

/// Bandeau : lecture seule, ou Papier ouvert en même temps sur un autre PC.
fn elsewhere_banner(app: &mut Papier, ctx: &egui::Context) {
    let (text, read_only) = match (&app.read_only, &app.reference_elsewhere) {
        (Some(other), _) => (
            t!(
                "Read-only: Papier is open on {computer} since {since}. Your changes are not saved.",
                computer = other.poste,
                since = other.since_text()
            ),
            true,
        ),
        (None, Some(other)) => (
            t!(
                "Papier is also open on {computer} since {since}. Close it on one of the two PCs: otherwise the changes made on one will replace those made on the other.",
                computer = other.poste,
                since = other.since_text()
            ),
            false,
        ),
        (None, None) => return,
    };
    let mut reopen = false;
    egui::TopBottomPanel::top("elsewhere_banner")
        .frame(
            Frame::NONE
                .fill(colors::banner())
                .inner_margin(Margin::symmetric(26, 8)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                label(ui, text, 13.0, colors::text());
                if read_only {
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if outline(ui, t!("Reopen normally"))
                            .on_hover_text(t!("Restarts Papier: if it was closed on the other PC, the database opens normally."))
                            .clicked()
                        {
                            reopen = true;
                        }
                    });
                }
            });
        });
    if reopen {
        app.reopen();
    }
}

/// Bandeau des rappels : échéances proches ou dépassées dont le rappel n'a
/// pas été repoussé. Fermé (×), il ne revient qu'au prochain lancement.
fn deadline_banner(app: &mut Papier, ctx: &egui::Context) {
    if app.deadline_banner_closed || app.fullscreen {
        return;
    }
    let today = chrono::Local::now().date_naive();
    let mut due: Vec<&Document> = app.documents.iter().filter(|doc| doc.deadline.should_remind(today)).collect();
    if due.is_empty() {
        return;
    }
    due.sort_by_key(|doc| doc.deadline.date);
    let rows: Vec<(String, String, String, Color32)> = due
        .iter()
        .take(3)
        .map(|doc| {
            let date = doc.deadline.date.unwrap_or(today);
            let label = doc.deadline.label.trim();
            let what = if label.is_empty() { truncate(&doc.title, 40) } else { format!("{} · {}", truncate(&doc.title, 32), truncate(label, 28)) };
            (doc.id.clone(), what, deadline_text(date, today), deadline_color(doc.deadline.state(today)))
        })
        .collect();
    let more = due.len().saturating_sub(rows.len());
    let total = due.len();
    let mut open: Option<String> = None;
    let mut snooze: Option<String> = None;
    let mut show_all = false;
    let mut close = false;
    egui::TopBottomPanel::top("deadline_banner")
        .frame(
            Frame::NONE
                .fill(colors::banner())
                .inner_margin(Margin::symmetric(26, 8)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                label(ui, &t!("Deadlines coming up ({count})", count = total), 13.0, colors::text());
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if subtle(ui, "×").on_hover_text(t!("Hide until next launch")).clicked() {
                        close = true;
                    }
                    if subtle(ui, t!("Show all deadlines")).clicked() {
                        show_all = true;
                    }
                });
            });
            for (id, what, when, color) in &rows {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    label(ui, what, 12.5, colors::text());
                    label(ui, when, 12.5, *color);
                    if subtle(ui, t!("Open")).clicked() {
                        open = Some(id.clone());
                    }
                    if subtle(ui, t!("Remind me in a week"))
                        .on_hover_text(t!("No reminder at launch for this document for 7 days"))
                        .clicked()
                    {
                        snooze = Some(id.clone());
                    }
                });
            }
            if more > 0 {
                muted(ui, t!("and {count} more", count = more));
            }
        });
    if let Some(id) = snooze {
        let until = today + chrono::Duration::days(papier::reminders::SNOOZE_DAYS);
        app.update_deadline(&id, |deadline| deadline.snoozed_until = Some(until));
    }
    if let Some(id) = open {
        app.show_document(&id);
    }
    if show_all {
        app.show_deadlines();
    }
    if close {
        app.deadline_banner_closed = true;
    }
}

/// Fenêtre « Échéance » : date, libellé et délai de rappel d'un document.
fn deadline_editor_window(app: &mut Papier, ctx: &egui::Context) {
    let Some(mut draft) = app.deadline_editor.clone() else {
        return;
    };
    let Some(doc) = app.documents.iter().find(|d| d.id == draft.document).cloned() else {
        app.deadline_editor = None;
        return;
    };
    let mut open = true;
    // Some(Some(date)) : enregistrer ; Some(None) : retirer l'échéance.
    let mut action: Option<Option<chrono::NaiveDate>> = None;
    dialog(ctx, t!("Deadline"), &mut open, |ui| {
        muted(ui, t!("A date that matters for this document: end of warranty, contract renewal, expiry of an ID card… Papier reminds you of it when it gets close."));
        space(ui, 12.0);
        if let Some(found) = crate::dates::detect_deadline(
            doc.pages.iter().map(|p| p.ocr.as_str()),
            chrono::Local::now().date_naive(),
        ) {
            muted(ui, t!("Found in the text: {date}", date = naive_long_date(found)));
            space(ui, 10.0);
        }
        ui.horizontal(|ui| {
            label(ui, t!("Day"), 12.0, colors::muted());
            ui.add(egui::DragValue::new(&mut draft.day).range(1..=31));
            space(ui, 8.0);
            label(ui, t!("Month"), 12.0, colors::muted());
            egui::ComboBox::from_id_salt("echeance_mois")
                .selected_text(model::month_name(draft.month))
                .show_ui(ui, |ui| {
                    for m in 1..=12 {
                        ui.selectable_value(&mut draft.month, m, model::month_name(m));
                    }
                });
            space(ui, 8.0);
            label(ui, t!("Year"), 12.0, colors::muted());
            ui.add(egui::DragValue::new(&mut draft.year).range(1900..=2200));
        });
        let valid = chrono::NaiveDate::from_ymd_opt(draft.year, draft.month, draft.day);
        if valid.is_none() {
            space(ui, 6.0);
            label(ui, t!("This day does not exist in this month."), 11.0, colors::error());
        }
        space(ui, 12.0);
        ui.horizontal(|ui| {
            label(ui, t!("Label"), 12.0, colors::muted());
            ui.add(
                egui::TextEdit::singleline(&mut draft.label)
                    .desired_width(260.0)
                    .hint_text(t!("optional: end of warranty, to renew…")),
            );
        });
        space(ui, 10.0);
        ui.horizontal(|ui| {
            label(ui, t!("Reminder"), 12.0, colors::muted());
            egui::ComboBox::from_id_salt("echeance_rappel")
                .selected_text(notice_text(draft.notice_days))
                .show_ui(ui, |ui| {
                    for days in model::NOTICE_CHOICES {
                        ui.selectable_value(&mut draft.notice_days, days, notice_text(days));
                    }
                });
        });
        space(ui, 8.0);
        startup_reminders_checkbox(app, ui);
        space(ui, 20.0);
        ui.horizontal(|ui| {
            if primary(ui, t!("Save the deadline"), valid.is_some()).clicked() {
                action = Some(valid);
            }
            if doc.deadline.date.is_some() {
                if outline(ui, t!("Remove the deadline"))
                    .on_hover_text(t!("For example once the document has been renewed"))
                    .clicked()
                {
                    action = Some(None);
                }
            } else if doc.deadline_proposal().is_some()
                && outline(ui, t!("Not a deadline"))
                    .on_hover_text(t!("Stop suggesting the date found in the text"))
                    .clicked()
            {
                action = Some(None);
            }
        });
    });
    if let Some(choice) = action {
        let label = draft.label.trim().to_string();
        let notice = draft.notice_days;
        app.update_deadline(&draft.document, |deadline| match choice {
            Some(date) => {
                deadline.date = Some(date);
                deadline.label = label;
                deadline.notice_days = notice;
                deadline.snoozed_until = None;
            }
            None => {
                *deadline = model::Deadline { proposal_dismissed: true, ..Default::default() };
            }
        });
        open = false;
    }
    app.deadline_editor = if open { Some(draft) } else { None };
}

/// Délai de rappel écrit en clair.
fn notice_text(days: u32) -> String {
    match days {
        7 => t!("1 week before").to_string(),
        14 => t!("2 weeks before").to_string(),
        30 => t!("1 month before").to_string(),
        60 => t!("2 months before").to_string(),
        90 => t!("3 months before").to_string(),
        180 => t!("6 months before").to_string(),
        365 => t!("1 year before").to_string(),
        n => t!("{count} days before", count = n),
    }
}

/// Fenêtre bloquante pendant le dernier envoi vers la référence, à la fermeture.
fn closing_window(app: &mut Papier, ctx: &egui::Context) {
    use crate::reference::Status;
    if !matches!(app.closing, crate::Closing::Finishing(_)) {
        return;
    }
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new("fermeture-voile"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(24, 31, 43, 170));
        });
    let mut close = false;
    egui::Area::new(egui::Id::new("fermeture-fenetre"))
        .order(egui::Order::Tooltip)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(colors::surface())
                .corner_radius(14)
                .inner_margin(Margin::same(26))
                .show(ui, |ui| {
                    ui.set_width(520.0);
                    heading(ui, t!("Closing Papier"), 20.0);
                    space(ui, 14.0);
                    let mut first = true;
                    for (active, status, nas) in [
                        (app.reference_folder.is_some(), &app.reference_status, false),
                        (app.nas.folder.is_some(), &app.nas.status, true),
                    ] {
                        if !active {
                            continue;
                        }
                        if !first {
                            space(ui, 12.0);
                        }
                        first = false;
                        let sending = if nas {
                            t!("Sending the latest changes to the NAS…")
                        } else {
                            t!("Sending the latest changes to the reference location…")
                        };
                        match status {
                            Status::Sending(state) if state.total() > 0 => {
                                muted(ui, sending);
                                space(ui, 8.0);
                                progress_bar(ui, state.done, state.total(), t!("files"));
                                muted(ui, state.detail());
                            }
                            Status::Sending(_) => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    muted(ui, sending);
                                });
                            }
                            _ => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    muted(ui, if nas { t!("Checking the NAS…") } else { t!("Checking the reference location…") });
                                });
                            }
                        }
                    }
                    space(ui, 12.0);
                    muted(ui, t!("Papier will close once the upload is finished: the other PC will then find the database up to date."));
                    space(ui, 12.0);
                    ui.horizontal(|ui| {
                        if outline(ui, t!("Close without waiting"))
                            .on_hover_text(t!("The changes will be sent the next time Papier opens on this PC."))
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
        });
    if close {
        app.close_now();
    }
}

/// Fenêtre bloquante pendant la copie de la base vers un nouvel emplacement.
fn storage_progress_window(app: &Papier, ctx: &egui::Context) {
    let Some((done, total)) = app.storage_progress else {
        return;
    };
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new("deplacement-voile"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(24, 31, 43, 170));
        });
    egui::Area::new(egui::Id::new("deplacement-fenetre"))
        .order(egui::Order::Tooltip)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(colors::surface())
                .corner_radius(14)
                .inner_margin(Margin::same(26))
                .show(ui, |ui| {
                    ui.set_width(520.0);
                    heading(ui, t!("Moving the database"), 20.0);
                    space(ui, 14.0);
                    if total == 0 {
                        muted(ui, t!("Copying the database…"));
                    } else {
                        progress_bar(ui, done, total, t!("files"));
                    }
                    space(ui, 12.0);
                    muted(ui, t!("Papier will restart from the new location once the copy is verified. Do not close the window."));
                });
        });
}

/// Logo de Papier (l'icône de l'application), chargé une fois.
fn logo_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::new("logo-papier");
    if let Some(texture) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return texture;
    }
    let image = image::load_from_memory(include_bytes!("../assets/papier.png"))
        .map(|i| i.to_rgba8())
        .unwrap_or_else(|_| image::RgbaImage::new(1, 1));
    let size = [image.width() as usize, image.height() as usize];
    let texture = ctx.load_texture(
        "logo-papier",
        egui::ColorImage::from_rgba_unmultiplied(size, &image.into_raw()),
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    texture
}

fn topbar(app: &mut Papier, ui: &mut egui::Ui) {
    ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
        if outline(ui, "≡")
            .on_hover_text(t!("Show or hide the list"))
            .clicked()
        {
            app.sidebar_open = !app.sidebar_open;
        }
        ui.add_space(12.0);
        let logo = logo_texture(ui.ctx());
        ui.add(egui::Image::new((logo.id(), Vec2::splat(30.0))).corner_radius(7));
        ui.add_space(6.0);
        heading(ui, "Papier", 20.0);
        ui.add_space(5.0);
        label(ui, t!("Your documents, simply."), 11.5, colors::muted());
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if outline(ui, "?")
                .on_hover_text(t!("Help and privacy"))
                .clicked()
            {
                app.help_modal = true;
            }
            ui.add_space(8.0);
            if matches!(app.reference_status, crate::reference::Status::Off) {
                label(ui, t!("Stored on this device"), 11.5, colors::muted());
                ui.add_space(4.0);
                label(ui, "•", 10.0, colors::green());
            } else {
                // État du lieu de référence ; un clic ouvre les Préférences.
                let color = reference_color(&app.reference_status);
                let response = ui
                    .add(
                        egui::Label::new(
                            egui::RichText::new(app.reference_status.text()).size(11.5).color(colors::muted()),
                        )
                        .sense(Sense::click()),
                    )
                    .on_hover_text(match &app.reference_folder {
                        Some(folder) => t!("Reference location: {folder}", folder = folder.display()),
                        None => String::new(),
                    });
                if response.clicked() {
                    app.settings_modal = true;
                }
                ui.add_space(4.0);
                label(ui, "•", 10.0, color);
            }
            // Sauvegarde sur NAS : discrète quand tout va bien.
            if !matches!(app.nas.status, crate::reference::Status::Off) {
                ui.add_space(12.0);
                let state = app.nas.status.nas_text();
                let text = match app.nas.status {
                    crate::reference::Status::UpToDate { .. } => "NAS".to_string(),
                    _ => state.clone(),
                };
                let response = ui
                    .add(
                        egui::Label::new(egui::RichText::new(text).size(11.5).color(colors::muted()))
                            .sense(Sense::click()),
                    )
                    .on_hover_text(match &app.nas.folder {
                        Some(folder) => format!("{state}\n{}", folder.display()),
                        None => state,
                    });
                if response.clicked() {
                    app.settings_modal = true;
                }
                ui.add_space(4.0);
                label(ui, "•", 10.0, reference_color(&app.nas.status));
            }
        });
    });
}

/// Couleur de l'état du lieu de référence.
fn reference_color(status: &crate::reference::Status) -> Color32 {
    use crate::reference::Status;
    match status {
        Status::Off | Status::UpToDate { .. } | Status::Finished => colors::green(),
        Status::Checking | Status::Pending | Status::Sending(_) | Status::BackingUp | Status::PhoneSends(_) => colors::primary(),
        Status::BackupDone(report) if report.healthy() => colors::green(),
        Status::BackupDone(_) => colors::error(),
        Status::Offline { pending: false } => colors::muted(),
        Status::Offline { pending: true } => colors::warning(),
        Status::NewerOnReference
        | Status::NeedsConfirmation { .. }
        | Status::Foreign
        | Status::Unrecognized
        | Status::Refused(_)
        | Status::Error(_) => colors::error(),
    }
}

/// Petite croix au bout du champ de recherche, qui le vide d'un clic.
/// Dessinée par-dessus le champ (créée après lui, elle reçoit le clic en priorité).
fn clear_search_button(ui: &mut egui::Ui, field: Rect) -> egui::Response {
    let center = egui::pos2(field.right() - 15.0, field.center().y);
    let rect = Rect::from_center_size(center, Vec2::splat(20.0));
    let response = ui
        .interact(rect, ui.id().with("clear_search"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(t!("Clear the search"));
    let painter = ui.painter();
    if response.hovered() {
        painter.circle_filled(center, 9.0, colors::border());
    }
    let color = if response.hovered() { colors::text() } else { colors::muted() };
    let d = 3.5;
    let stroke = Stroke::new(1.5_f32, color);
    painter.line_segment([center + Vec2::new(-d, -d), center + Vec2::new(d, d)], stroke);
    painter.line_segment([center + Vec2::new(-d, d), center + Vec2::new(d, -d)], stroke);
    response
}

fn sidebar(app: &mut Papier, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        if primary(ui, t!("+  New document"), true).clicked() {
            app.new_document_name =
                t!("Document of {date}", date = crate::model::short_date(chrono::Local::now()));
            app.new_document_modal = true;
        }
        if outline(ui, "+")
            .on_hover_text(t!("Import a PDF, an image, a Word/OpenDocument document or a text"))
            .clicked()
        {
            if let Some(paths) = rfd::FileDialog::new()
                .add_filter(t!("Documents, PDF and images"), crate::office::ALL_IMPORT_EXTENSIONS)
                .add_filter(t!("PDF and images"), &["pdf", "png", "jpg", "jpeg", "bmp", "webp", "tif", "tiff", "svg", "svgz"])
                .add_filter(t!("Word, OpenDocument and text"), crate::office::EXTENSIONS)
                .pick_files()
            {
                app.spawn_import(paths);
            }
        }
    });
    space(ui, 10.0);
    let search = egui::TextEdit::singleline(&mut app.search)
        .hint_text(t!("Search for a document…"))
        .desired_width(f32::INFINITY)
        // Marge droite plus large : place pour la croix qui vide la recherche.
        .margin(Margin { left: 11, right: 30, top: 7, bottom: 7 });
    let response = ui.add(search);
    if app.search_focus {
        response.request_focus();
        app.search_focus = false;
    }
    if response.changed() {
        app.page_index = 0;
        // L'onglet « Recherches » ne montre pas les documents : on y revient
        // pour voir ce que la recherche trouve.
        if app.side_tab == SideTab::Searches {
            app.side_tab = SideTab::Documents;
        }
    }
    if !app.search.is_empty() && clear_search_button(ui, response.rect).clicked() {
        app.search.clear();
        app.page_index = 0;
        response.request_focus();
    }
    // `search_focus` est une demande ponctuelle (raccourci clavier) : la recopier
    // à chaque image faisait reprendre le clavier par la recherche, même quand on
    // tapait dans une fenêtre (nom d'étiquette, titre…).
    recognized_names(app, ui);
    space(ui, 6.0);
    date_filter(app, ui, "sidebar");
    space(ui, 2.0);
    ui.horizontal(|ui| {
        advanced_search(app, ui);
        // « Enregistrer… » : critères actifs qui ne sont pas déjà une recherche enregistrée.
        if app.has_criteria() && app.active_saved_search().is_none() {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let response = ui
                    .add(
                        egui::Button::new(egui::RichText::new(t!("Save…")).size(12.0).color(colors::primary_dark()))
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .corner_radius(5),
                    )
                    .on_hover_text(t!("Save this search under a name, to find it again in one click"));
                // Étoile dessinée (pas de glyphe : absente d'Inter).
                draw_star(ui.painter(), response.rect.left_center() - Vec2::new(4.0, 0.0), 5.5, None, colors::primary_dark());
                if response.clicked() {
                    app.search_draft = Some(crate::SearchDraft { id: None, name: app.suggested_search_name() });
                }
            });
        }
    });
    // Le bouton « Scanner » de l'en-tête du document suffit quand un document
    // est ouvert ; ce bouton ne reste que s'il n'y a aucun document affiché.
    if app.selected_doc().is_none() {
        space(ui, 6.0);
        if outline(ui, t!("Scan from…"))
            .on_hover_text(t!("Choose a Windows scanner and the source"))
            .clicked()
        {
            app.open_scan_modal();
        }
    }
    space(ui, 10.0);
    // Quatre onglets en deux rangées de deux : les noms restent lisibles dans
    // toutes les langues, et tiennent dans le panneau (sinon le panneau
    // s'élargit et laisse une bande noire à côté de lui).
    let tabs = [
        [(SideTab::Documents, t!("Documents")), (SideTab::Tags, t!("Tags"))],
        [(SideTab::Collections, t!("Collections")), (SideTab::Searches, t!("Searches"))],
    ];
    for (row, pair) in tabs.into_iter().enumerate() {
        if row > 0 {
            space(ui, 4.0);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().button_padding.x = 2.0;
            let width = ((ui.available_width() - 4.0) / 2.0).floor().max(40.0);
            for (tab, name) in pair {
                if side_tab(ui, name, app.side_tab == tab, width).clicked() {
                    app.side_tab = tab;
                    if tab == SideTab::Documents {
                        app.tag_filter = None;
                    }
                }
            }
        });
    }
    space(ui, 12.0);
    line(ui);
    space(ui, 12.0);
    let footer_height = sidebar_footer_height(ui.available_height());
    let list_height = (ui.available_height() - footer_height).max(0.0);
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), list_height),
        egui::Layout::top_down(Align::LEFT),
        |ui| {
            ui.set_min_height(list_height);
            ui.set_max_height(list_height);
            match app.side_tab {
                SideTab::Documents => document_list(app, ui),
                SideTab::Tags => tag_list(app, ui),
                SideTab::Collections => collection_list(app, ui),
                SideTab::Searches => saved_search_list(app, ui),
            }
        },
    );
    egui::Frame::NONE
        .fill(colors::sidebar())
        .show(ui, |ui| {
            line(ui);
            space(ui, 8.0);
            let mut preferences = subtle(ui, t!("Preferences"));
            if app.tesseract_newer.is_some() {
                // Pastille dessinée (pas de glyphe) : une mise à jour de Tesseract attend.
                let rect = preferences.rect;
                ui.painter().circle_filled(
                    egui::pos2(rect.right() + 2.0, rect.top() + 7.0),
                    4.0,
                    Color32::from_rgb(214, 120, 40),
                );
                preferences = preferences.on_hover_text(t!("New version of Tesseract available"));
            }
            if preferences.clicked() {
                app.settings_modal = true;
            }
            muted(ui, t!("Your documents never leave this device."));
            ui.horizontal(|ui| {
                label(ui, "•", 9.0, colors::green());
                muted(
                    ui,
                    t!("{count} document(s) · local storage", count = app.documents.len()),
                );
            });
        });
}

/// Étiquettes et collections reconnues parmi les mots de la recherche, sous la
/// barre. La recherche trouve déjà leurs documents ; un clic la limite à elles
/// (le mot devient `#étiquette` ou `@collection`).
fn recognized_names(app: &mut Papier, ui: &mut egui::Ui) {
    let found = crate::query::recognized(&app.search, &app.tags, &app.collections);
    if found.is_empty() {
        return;
    }
    space(ui, 6.0);
    let mut chosen = None;
    // Peu de place dans le panneau : au plus quatre noms.
    for item in found.iter().take(4) {
        let color = if item.collection {
            app.collections.iter().find(|c| c.name == item.name).map(|c| hex(&c.color))
        } else {
            app.tags.iter().find(|t| t.name == item.name).map(tag_color)
        };
        let name = truncate(&item.name, 26);
        let (text, hint) = if item.collection {
            (t!("Collection: {name}", name = name), t!("Show only the documents of this collection"))
        } else {
            (t!("Tag: {name}", name = name), t!("Show only the documents that have this tag"))
        };
        let response = pill(ui, &text, color.unwrap_or(colors::primary()), true)
            .interact(Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(hint);
        if response.clicked() {
            chosen = Some(item.apply(&app.search));
        }
    }
    if let Some(search) = chosen {
        app.search = search;
        app.page_index = 0;
        if app.side_tab == SideTab::Searches {
            app.side_tab = SideTab::Documents;
        }
    }
}

fn sidebar_footer_height(available_height: f32) -> f32 {
    112.0_f32.min(available_height * 0.45)
}

fn document_list(app: &mut Papier, ui: &mut egui::Ui) {
    // Positions dans `app.documents` (voir `FilterCache` : pas de recalcul ni
    // de copie des documents à chaque image).
    let search = app.full_search();
    let filtered: Vec<usize> = app
        .filter_cache
        .filter(&app.documents, &search, app.tag_filter.as_deref(), app.collection_filter.as_deref(), app.list_view)
        .to_vec();
    // Mois de chaque document de la liste : mois d'import, ou mois de la date
    // du document quand on cherche par période (la liste est alors triée par
    // cette date, voir `FilterCache::filter`).
    let by_deadline = crate::query::sorted_by_deadline(&search, app.list_view);
    let by_document_date = crate::query::parse(&search).has_period();
    let months: Vec<String> = filtered
        .iter()
        .map(|&i| {
            let doc = &app.documents[i];
            if let (true, Some(date)) = (by_deadline, doc.deadline.date) {
                format!("{} {:02}", date.year(), date.month())
            } else if by_document_date {
                let date = app.filter_cache.reference_date(doc);
                format!("{} {:02}", date.year(), date.month())
            } else {
                month_key(doc.created_at)
            }
        })
        .collect();
    // Recherche, étiquette ou collection changée : si le document affiché ne
    // fait plus partie des résultats, on affiche le premier trouvé (ou rien).
    // Un document modifié ou importé ne déclenche rien : il reste affiché.
    let criteria = (search.clone(), app.tag_filter.clone(), app.collection_filter.clone(), app.list_view);
    if criteria != app.filter_seen {
        app.filter_seen = criteria;
        let shown = app
            .selected
            .as_ref()
            .is_some_and(|id| filtered.iter().any(|&i| &app.documents[i].id == id));
        if !shown {
            app.selected = filtered.first().map(|&i| app.documents[i].id.clone());
            app.multi.clear();
            app.page_index = 0;
            app.editor = false;
            app.ocr_view = false;
            app.editing_title = false;
            app.scroll_to_selected_doc = true;
        }
    }
    // Flèches haut/bas : document précédent / suivant, quand le dernier clic
    // a eu lieu dans cette colonne (sauf pendant une saisie de texte).
    // Un document d'une seule page n'a rien à parcourir côté pages : le clavier
    // reste sur la liste (y compris au démarrage, sur le document ouvert par défaut).
    if !app.arrows_on_documents {
        let single_page = app
            .selected
            .as_ref()
            .and_then(|id| app.documents.iter().find(|doc| &doc.id == id))
            .is_some_and(|doc| doc.pages.len() <= 1);
        if single_page {
            app.arrows_on_documents = true;
        }
    }
    if app.arrows_on_documents && !ui.ctx().wants_keyboard_input() {
        app.arrows_used_by_list = true;
        let (up, down) = ui.input(|input| (
            input.key_pressed(egui::Key::ArrowUp),
            input.key_pressed(egui::Key::ArrowDown),
        ));
        if up != down {
            let visible: Vec<String> = filtered
                .iter()
                .zip(&months)
                .filter(|(_, month)| !app.collapsed.contains(*month))
                .map(|(&i, _)| app.documents[i].id.clone())
                .collect();
            if !visible.is_empty() {
                let position = app
                    .selected
                    .as_ref()
                    .and_then(|id| visible.iter().position(|v| v == id));
                let target = match position {
                    Some(p) if up => p.saturating_sub(1),
                    Some(p) => (p + 1).min(visible.len() - 1),
                    None => 0,
                };
                if position != Some(target) {
                    app.multi.clear();
                    app.selection_anchor = Some(visible[target].clone());
                    app.selected = Some(visible[target].clone());
                    app.page_index = 0;
                    app.editor = false;
                    app.ocr_view = false;
                    app.scroll_to_selected_doc = true;
                }
            }
        }
    }
    // Recherche enregistrée appliquée : son nom, « Modifier… » et × pour
    // revenir à tout. Changée depuis : « Mettre à jour » la garde à jour.
    let shown = app
        .active_saved_search()
        .and_then(|id| app.saved_searches.iter().find(|s| s.id == id))
        .cloned()
        .map(|s| (s, false))
        .or_else(|| app.modified_saved_search().map(|s| (s, true)));
    if let Some((saved, changed)) = shown {
        saved_search_banner(app, ui, &saved, changed);
        space(ui, 8.0);
    } else if let Some(active) = app
        .collection_filter
        .as_ref()
        .and_then(|id| app.collections.iter().find(|c| &c.id == id))
        .cloned()
    {
        let response = ui.add(
            egui::Button::new(
                egui::RichText::new(t!("Limited to: {name}   ×", name = truncate(&active.name, 24)))
                    .size(12.5)
                    .color(readable_on(collection_color(&active), tint(collection_color(&active), 0.18))),
            )
            .fill(tint(collection_color(&active), 0.18))
            .corner_radius(7)
            .min_size(Vec2::new(ui.available_width(), 32.0)),
        );
        if response.on_hover_text(t!("Back to all documents")).clicked() {
            app.collection_filter = None;
        }
        space(ui, 8.0);
    }
    let unfiled = app.documents.iter().filter(|doc| crate::query::is_unfiled(doc)).count();
    if app.list_view == crate::query::ListView::Unfiled {
        let fill = tint(colors::primary(), 0.16);
        let response = ui.add(
            egui::Button::new(
                egui::RichText::new(t!("To file only ({count})   ×", count = unfiled))
                    .size(12.5)
                    .color(colors::primary_dark()),
            )
            .fill(fill)
            .corner_radius(7)
            .min_size(Vec2::new(ui.available_width(), 32.0)),
        );
        if response.on_hover_text(t!("Back to all documents")).clicked() {
            app.list_view = crate::query::ListView::All;
        }
        space(ui, 8.0);
    }
    let today = chrono::Local::now().date_naive();
    let with_deadline = app.documents.iter().filter(|doc| doc.deadline.date.is_some()).count();
    let due = app.documents.iter().filter(|doc| doc.deadline.is_due(today)).count();
    if app.list_view == crate::query::ListView::Deadlines {
        let fill = tint(colors::primary(), 0.16);
        let response = ui.add(
            egui::Button::new(
                egui::RichText::new(t!("Deadlines only ({count})   ×", count = with_deadline))
                    .size(12.5)
                    .color(colors::primary_dark()),
            )
            .fill(fill)
            .corner_radius(7)
            .min_size(Vec2::new(ui.available_width(), 32.0)),
        );
        if response.on_hover_text(t!("Back to all documents")).clicked() {
            app.list_view = crate::query::ListView::All;
        }
        space(ui, 8.0);
    }
    if !app.multi.is_empty() && !ui.ctx().wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.multi.clear();
    }
    ui.horizontal(|ui| {
        label(ui, t!("MY DOCUMENTS"), 10.0, if app.arrows_on_documents { colors::primary() } else { colors::muted() });
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            label(ui, filtered.len().to_string(), 10.0, colors::muted());
            if app.multi.len() > 1 {
                let text = t!("{count} selected ×", count = app.multi.len());
                if ui
                    .add(egui::Button::new(egui::RichText::new(text).size(10.0).color(colors::primary_dark())).frame(false))
                    .on_hover_text(t!("Cancel the multiple selection (Esc)"))
                    .clicked()
                {
                    app.multi.clear();
                }
            }
        });
    });
    // Vues « à classer » et « échéances » : sur leur propre ligne (elles
    // chevauchaient le total à droite). Passe à la ligne si elle est trop longue.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        if unfiled > 0 && app.list_view != crate::query::ListView::Unfiled {
            let text = t!("· to file: {count}", count = unfiled);
            if ui
                .add(egui::Button::new(egui::RichText::new(text).size(10.0).color(colors::primary_dark())).frame(false))
                .on_hover_text(t!("Show only the documents with no tag and no collection"))
                .clicked()
            {
                app.list_view = crate::query::ListView::Unfiled;
                app.tag_filter = None;
                app.collection_filter = None;
            }
        }
        // Échéances : N = celles qui arrivent (délai de rappel atteint) ou sont dépassées.
        if app.list_view != crate::query::ListView::Deadlines {
            let text = t!("· deadlines: {count}", count = due);
            let color = if due > 0 { colors::warning() } else { colors::primary_dark() };
            if ui
                .add(egui::Button::new(egui::RichText::new(text).size(10.0).color(color)).frame(false))
                .on_hover_text(t!(
                    "{due} deadline(s) coming up or passed, out of {total}. Click to list the documents with a deadline, the nearest first.",
                    due = due,
                    total = with_deadline
                ))
                .clicked()
            {
                app.list_view = crate::query::ListView::Deadlines;
                app.tag_filter = None;
                app.collection_filter = None;
            }
        }
        // Peut être jeté : seulement s'il y en a.
        let discard = app.discard_count();
        if discard > 0 {
            let text = t!("· to discard: {count}", count = discard);
            if ui
                .add(egui::Button::new(egui::RichText::new(text).size(10.0).color(colors::warning())).frame(false))
                .on_hover_text(t!("Documents kept longer than the retention period of their tags. Click to review them one by one."))
                .clicked()
            {
                app.open_discard_review();
            }
        }
        // Totaux : toujours visible (comme les échéances).
        if ui
            .add(egui::Button::new(egui::RichText::new(t!("· totals")).size(10.0).color(colors::primary_dark())).frame(false))
            .on_hover_text(t!("Amounts of the documents, totalled by tag (or by issuer) and by year"))
            .clicked()
        {
            app.totals.open = true;
            app.totals.cell = None;
        }
        // Corbeille : seulement s'il y a quelque chose.
        if !app.trash.is_empty()
            && ui
                .add(
                    egui::Button::new(
                        egui::RichText::new(t!("· trash: {count}", count = app.trash.len())).size(10.0).color(colors::primary_dark()),
                    )
                    .frame(false),
                )
                .on_hover_text(t!("Deleted documents, kept for 30 days. Click to restore them."))
                .clicked()
        {
            app.trash_review = crate::TrashReview { modal: true, ..Default::default() };
        }
    });
    space(ui, 8.0);
    egui::ScrollArea::vertical()
        .id_salt("documents")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if filtered.is_empty() {
                space(ui, 36.0);
                ui.vertical_centered(|ui| {
                    label(ui, t!("Search"), 32.0, colors::muted());
                    space(ui, 8.0);
                    if app.list_view == crate::query::ListView::Deadlines && search.trim().is_empty() {
                        heading(ui, t!("No deadline"), 14.0);
                        space(ui, 5.0);
                        muted(ui, t!("Add one with Actions › Deadline and reminder…"));
                    } else if app.list_view == crate::query::ListView::Unfiled && search.trim().is_empty() {
                        heading(ui, t!("Everything is filed"), 14.0);
                        space(ui, 5.0);
                        muted(ui, t!("Every document has a tag or a collection."));
                    } else {
                        heading(ui, t!("No document found"), 14.0);
                        space(ui, 5.0);
                        muted(ui, t!("Try another keyword or another tag."));
                    }
                });
                return;
            }
            // Ordre affiché (mois repliés exclus) : sert aux plages Maj+clic.
            let ids: Vec<String> = filtered.iter().map(|&i| app.documents[i].id.clone()).collect();
            let order: Vec<String> = filtered
                .iter()
                .zip(&months)
                .filter(|(_, month)| !app.collapsed.contains(*month))
                .map(|(&i, _)| app.documents[i].id.clone())
                .collect();
            let mut current = String::new();
            for ((&i, id), month) in filtered.iter().zip(&ids).zip(&months) {
                // Une action sur une carte (suppression…) peut changer la liste
                // pendant ce tour : on retrouve le document par son identifiant.
                let index = match app.documents.get(i) {
                    Some(doc) if &doc.id == id => i,
                    _ => match app.documents.iter().position(|doc| &doc.id == id) {
                        Some(found) => found,
                        None => continue,
                    },
                };
                let key = month.clone();
                if key != current {
                    current = key.clone();
                    space(ui, 9.0);
                    let open = !app.collapsed.contains(&key);
                    let title = month_title(&key);
                    if subtle(ui, &format!("{}  {}", if open { "v" } else { ">" }, title)).clicked()
                    {
                        if open {
                            app.collapsed.insert(key.clone());
                        } else {
                            app.collapsed.remove(&key);
                        }
                    }
                    space(ui, 6.0);
                }
                if app.collapsed.contains(&key) {
                    continue;
                }
                // Carte hors de la zone visible : on réserve sa place sans la
                // dessiner (ni copier le document, ni charger sa vignette).
                let size = Vec2::new(ui.available_width(), DOCUMENT_CARD_HEIGHT);
                let must_scroll = app.scroll_to_selected_doc && app.selected.as_ref() == Some(id);
                if !must_scroll && !ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, size)) {
                    ui.allocate_space(size);
                    space(ui, 5.0);
                    continue;
                }
                let doc = app.documents[index].clone();
                document_card(app, ui, &doc, &order);
                space(ui, 5.0);
            }
        });
}

/// Date affichée sur une carte : celle du document quand elle est connue
/// (lue dans le texte ou choisie), sinon celle de l'import.
fn card_date(doc: &Document) -> String {
    match doc.document_date() {
        Some(date) => naive_long_date(date),
        None => long_date(doc.created_at),
    }
}

/// Échéance écrite avec le temps qui reste (« 12 mai 2027 · dans 20 jours »).
pub fn deadline_text(date: chrono::NaiveDate, today: chrono::NaiveDate) -> String {
    let days = (date - today).num_days();
    let when = match days {
        0 => t!("today").to_string(),
        1 => t!("tomorrow").to_string(),
        d if d > 1 => t!("in {count} days", count = d),
        -1 => t!("yesterday").to_string(),
        d => t!("{count} days ago", count = -d),
    };
    format!("{} · {}", naive_long_date(date), when)
}

/// Couleur d'une échéance : rouge si dépassée, orange si proche.
pub fn deadline_color(state: Option<model::DeadlineState>) -> Color32 {
    match state {
        Some(model::DeadlineState::Passed) => colors::error(),
        Some(model::DeadlineState::Soon) => colors::warning(),
        _ => colors::muted(),
    }
}

/// Fenêtre « Échéance » préremplie pour un document.
fn deadline_draft(doc: &Document, date: chrono::NaiveDate) -> crate::DeadlineDraft {
    crate::DeadlineDraft {
        document: doc.id.clone(),
        year: date.year(),
        month: date.month(),
        day: date.day(),
        label: doc.deadline.label.clone(),
        notice_days: doc.deadline.notice_days,
    }
}

/// Échéance trouvée dans le texte du document (gardée en mémoire tant que le
/// document ne change pas : le texte n'est pas relu à chaque image).
fn deadline_proposal(ctx: &egui::Context, doc: &Document) -> Option<chrono::NaiveDate> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    doc.id.hash(&mut h);
    doc.deadline.hash(&mut h);
    doc.date_choice.hash(&mut h);
    for page in &doc.pages {
        page.id.hash(&mut h);
        page.ocr.len().hash(&mut h);
    }
    chrono::Local::now().date_naive().hash(&mut h);
    let id = egui::Id::new(("echeance-proposee", h.finish()));
    if let Some(found) = ctx.data(|d| d.get_temp::<Option<chrono::NaiveDate>>(id)) {
        return found;
    }
    let found = doc.deadline_proposal();
    ctx.data_mut(|d| d.insert_temp(id, found));
    found
}

/// `long_date` pour une date sans heure.
fn naive_long_date(date: chrono::NaiveDate) -> String {
    long_date(date.and_hms_opt(12, 0, 0).unwrap_or_default().and_utc())
}

/// Hauteur fixe d'une carte de la liste des documents.
const DOCUMENT_CARD_HEIGHT: f32 = 95.0;

fn document_card(app: &mut Papier, ui: &mut egui::Ui, doc: &Document, order: &[String]) {
    let selected = app.selected.as_ref() == Some(&doc.id) || app.multi.contains(&doc.id);
    let width = ui.available_width();
    let height = DOCUMENT_CARD_HEIGHT;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.drag_started() {
        drag_pdf_out(app, doc, None);
    }
    // Info-bulle au survol : titre complet quand il est tronqué sur la carte,
    // et toutes les étiquettes quand il y en a plusieurs (seule la première est affichée).
    // egui la masque pendant un glisser ou quand un menu contextuel est ouvert.
    let title_cut = doc.title.chars().count() > 22;
    let response = if title_cut || doc.tags.len() > 1 {
        response.on_hover_ui(|ui| {
            ui.set_max_width(320.0);
            ui.label(egui::RichText::new(&doc.title).strong());
            if doc.tags.len() > 1 {
                let names: Vec<&str> = doc.tags.iter().map(|t| t.name.as_str()).collect();
                ui.label(egui::RichText::new(names.join(", ")).small().color(colors::muted()));
            }
        })
    } else {
        response
    };
    ui.painter().rect(
        rect,
        8.0,
        if selected {
            colors::primary_pale()
        } else {
            colors::surface()
        },
        Stroke::new(
            1.0_f32,
            if selected {
                colors::primary().gamma_multiply(0.35)
            } else {
                colors::border()
            },
        ),
        StrokeKind::Inside,
    );
    if selected {
        ui.painter().rect(
            Rect::from_min_size(rect.min, Vec2::new(3.0, height)),
            2.0,
            colors::primary(),
            Stroke::NONE,
            StrokeKind::Inside,
        );
    }
    let image_rect = Rect::from_min_size(rect.min + Vec2::new(10.0, 10.0), Vec2::new(55.0, 75.0));
    if let Some(texture) = page_texture(app, doc, 0, ui.ctx(), 110) {
        let target = fit_rect(image_rect, &texture);
        egui::Image::new(&texture)
            .fit_to_exact_size(target.size())
            .paint_at(ui, target);
    } else {
        ui.painter().rect(
            image_rect,
            3.0,
            colors::raised(),
            Stroke::NONE,
            StrokeKind::Inside,
        );
    }
    let x = rect.left() + 77.0;
    let top = rect.top() + 12.0;
    let title = truncate(&doc.title, 22);
    ui.painter().text(
        egui::pos2(x, top),
        Align2::LEFT_TOP,
        title,
        FontId::proportional(12.0),
        if selected {
            colors::primary_dark()
        } else {
            colors::text()
        },
    );
    let by_deadline = crate::query::sorted_by_deadline(&app.full_search(), app.list_view);
    let (date_text, date_color) = match (by_deadline, doc.deadline.date) {
        (true, Some(date)) => {
            let today = chrono::Local::now().date_naive();
            (deadline_text(date, today), deadline_color(doc.deadline.state(today)))
        }
        _ => (card_date(doc), colors::muted()),
    };
    ui.painter().text(
        egui::pos2(x, top + 24.0),
        Align2::LEFT_TOP,
        date_text,
        FontId::proportional(10.5),
        date_color,
    );
    // Nombre de pages, puis émetteur et montant s'ils sont saisis.
    let second_line = if doc.expense.is_empty() {
        page_count(doc.pages.len())
    } else {
        format!("{} · {}", page_count(doc.pages.len()), expense_short(&doc.expense))
    };
    ui.painter().text(
        egui::pos2(x, top + 45.0),
        Align2::LEFT_TOP,
        second_line,
        FontId::proportional(10.5),
        colors::muted(),
    );
    if let Some(tag) = doc.tags.first() {
        let r = Rect::from_min_size(egui::pos2(x, top + 65.0), Vec2::new(7.0, 7.0));
        ui.painter()
            .circle(r.center(), 3.0, tag_color(tag), Stroke::NONE);
        ui.painter().text(
            egui::pos2(x + 12.0, top + 61.0),
            Align2::LEFT_TOP,
            truncate(&tag.name, 16),
            FontId::proportional(10.0),
            colors::muted(),
        );
    }
    // Sélection multiple : numéro d'ordre (ordre des clics, utilisé par « Fusionner »).
    if app.multi.len() > 1 {
        if let Some(position) = app.multi.iter().position(|id| *id == doc.id) {
            let center = egui::pos2(rect.right() - 16.0, rect.top() + 16.0);
            ui.painter().circle(center, 10.0, colors::primary(), Stroke::new(1.5_f32, Color32::WHITE));
            ui.painter().text(
                center,
                Align2::CENTER_CENTER,
                (position + 1).to_string(),
                FontId::proportional(11.0),
                Color32::WHITE,
            );
        }
    }
    if selected && app.scroll_to_selected_doc {
        response.scroll_to_me(None);
        app.scroll_to_selected_doc = false;
    }
    if response.clicked() {
        // Conventions du système : Ctrl+clic (Cmd sur Mac) ajoute ou retire,
        // Maj+clic choisit une plage depuis le dernier document cliqué.
        let modifiers = ui.input(|i| i.modifiers);
        if modifiers.shift {
            let anchor = app.selection_anchor.clone().or_else(|| app.selected.clone());
            let start = anchor.and_then(|id| order.iter().position(|o| *o == id));
            let end = order.iter().position(|o| *o == doc.id);
            if let (Some(a), Some(b)) = (start, end) {
                let (low, high) = if a <= b { (a, b) } else { (b, a) };
                app.multi = order[low..=high].to_vec();
            }
        } else if modifiers.command {
            if app.multi.is_empty() {
                if let Some(current) = app.selected.clone() {
                    app.multi.push(current);
                }
            }
            if let Some(position) = app.multi.iter().position(|id| *id == doc.id) {
                app.multi.remove(position);
                // Le document affiché reste un des documents choisis.
                if app.selected.as_ref() == Some(&doc.id) {
                    app.selected = app.multi.last().cloned().or(Some(doc.id.clone()));
                }
            } else {
                app.multi.push(doc.id.clone());
                app.selected = Some(doc.id.clone());
            }
            app.selection_anchor = Some(doc.id.clone());
            if app.multi.len() <= 1 {
                app.multi.clear();
            }
        } else {
            app.multi.clear();
            app.selection_anchor = Some(doc.id.clone());
        }
        if !modifiers.command {
            app.selected = Some(doc.id.clone());
        }
        app.page_index = 0;
        app.editor = false;
        app.ocr_view = false;
        app.arrows_on_documents = true;
    }
    document_context_menu(app, &response, doc);
}

/// Clic droit sur une vignette : collections et suppression. Si le document
/// fait partie d'une sélection multiple, les actions portent sur toute la
/// sélection.
fn document_context_menu(app: &mut Papier, response: &egui::Response, doc: &Document) {
    if response.secondary_clicked() && !app.multi.contains(&doc.id) {
        // Clic droit hors de la sélection : on revient à ce seul document.
        app.multi.clear();
    }
    let targets: Vec<Document> = if app.multi.contains(&doc.id) {
        app.documents.iter().filter(|d| app.multi.contains(&d.id)).cloned().collect()
    } else {
        vec![doc.clone()]
    };
    let many = targets.len() > 1;
    let collections = app.collections.clone();
    let tags = app.tags.clone();
    let mut toggle: Option<(crate::model::Collection, bool)> = None;
    let mut tag_toggle: Option<(crate::model::Tag, bool)> = None;
    let mut new_tag: Option<String> = None;
    let mut open_dialog = false;
    let mut delete = false;
    let mut merge = false;
    let mut export_many = false;
    let draft_id = egui::Id::new("menu_nouvelle_etiquette");
    // Un clic dans le menu ne le ferme pas (sinon le champ « Nouvelle
    // étiquette… » se fermait dès qu'on cliquait dedans) : chaque choix
    // ferme le menu lui-même, un clic en dehors aussi.
    egui::Popup::context_menu(response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
        ui.set_min_width(230.0);
        if many {
            ui.label(egui::RichText::new(t!("{count} documents selected", count = targets.len())).color(colors::muted()));
            ui.separator();
        }
        // Étiquettes : ajouter celles qui manquent à au moins un document,
        // retirer celles que porte au moins un document.
        let tag_addable: Vec<_> = tags
            .iter()
            .filter(|t| targets.iter().any(|d| !d.tags.iter().any(|x| x.id == t.id)))
            .collect();
        let tag_removable: Vec<_> = tags
            .iter()
            .filter(|t| targets.iter().any(|d| d.tags.iter().any(|x| x.id == t.id)))
            .collect();
        ui.menu_button(t!("Add a tag"), |ui| {
            ui.set_min_width(200.0);
            let mut draft: String = ui.data(|d| d.get_temp(draft_id)).unwrap_or_default();
            let field = ui.add(
                egui::TextEdit::singleline(&mut draft)
                    .hint_text(t!("New tag…"))
                    .desired_width(180.0),
            );
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.add_enabled(!draft.trim().is_empty(), egui::Button::new(t!("Create and add"))).clicked() || enter)
                && !draft.trim().is_empty()
            {
                new_tag = Some(draft.trim().to_string());
                draft.clear();
                ui.close();
            }
            ui.data_mut(|d| d.insert_temp(draft_id, draft));
            ui.separator();
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                if tag_addable.is_empty() {
                    ui.label(egui::RichText::new(t!("No other tag.")).color(colors::muted()));
                }
                for tag in &tag_addable {
                    let text = egui::RichText::new(&tag.name).color(readable_on(tag_color(tag), colors::surface()));
                    if ui.button(text).clicked() {
                        tag_toggle = Some(((*tag).clone(), true));
                        ui.close();
                    }
                }
            });
        });
        if !tag_removable.is_empty() {
            ui.menu_button(t!("Remove a tag"), |ui| {
                ui.set_min_width(200.0);
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for tag in &tag_removable {
                        let text = egui::RichText::new(&tag.name).color(readable_on(tag_color(tag), colors::surface()));
                        if ui.button(text).clicked() {
                            tag_toggle = Some(((*tag).clone(), false));
                            ui.close();
                        }
                    }
                });
            });
        }
        ui.separator();
        // Ajouter : collections qui ne contiennent pas encore tous les documents.
        let addable: Vec<_> = collections
            .iter()
            .filter(|c| targets.iter().any(|t| !t.collections.iter().any(|d| d.id == c.id)))
            .collect();
        // Retirer : collections qui contiennent au moins un des documents.
        let removable: Vec<_> = collections
            .iter()
            .filter(|c| targets.iter().any(|t| t.collections.iter().any(|d| d.id == c.id)))
            .collect();
        ui.menu_button(t!("Add to a collection"), |ui| {
            ui.set_min_width(200.0);
            if collections.is_empty() {
                ui.label(egui::RichText::new(t!("No collection yet.")).color(colors::muted()));
            } else if addable.is_empty() {
                ui.label(egui::RichText::new(t!("Already in every collection.")).color(colors::muted()));
            }
            for collection in &addable {
                let text = egui::RichText::new(&collection.name)
                    .color(readable_on(collection_color(collection), colors::surface()));
                if ui.button(text).clicked() {
                    toggle = Some(((*collection).clone(), true));
                    ui.close();
                }
            }
            ui.separator();
            if ui.button(t!("New collection…")).clicked() {
                open_dialog = true;
                ui.close();
            }
        });
        if !removable.is_empty() {
            ui.menu_button(t!("Remove from a collection"), |ui| {
                ui.set_min_width(200.0);
                for collection in &removable {
                    let text = egui::RichText::new(&collection.name)
                        .color(readable_on(collection_color(collection), colors::surface()));
                    if ui.button(text).clicked() {
                        toggle = Some(((*collection).clone(), false));
                        ui.close();
                    }
                }
            });
        }
        if !many && ui.button(t!("Collections of the document…")).clicked() {
            open_dialog = true;
            ui.close();
        }
        ui.separator();
        if many && ui.button(t!("Export the {count} documents…", count = targets.len())).clicked() {
            export_many = true;
            ui.close();
        }
        if many && ui.button(t!("Merge the {count} documents…", count = targets.len())).clicked() {
            merge = true;
            ui.close();
        }
        let label = if many {
            t!("Delete the {count} documents…", count = targets.len())
        } else {
            t!("Delete the document…").to_string()
        };
        if ui.button(egui::RichText::new(label).color(colors::error())).clicked() {
            delete = true;
            ui.close();
        }
    });
    let ids: Vec<String> = targets.iter().map(|t| t.id.clone()).collect();
    let count = targets.len();
    if let Some((collection, inside)) = toggle {
        for target in &targets {
            app.set_in_collection(&target.id, &collection, inside);
        }
        app.notify(
            match (inside, many) {
                (true, true) => t!("{count} documents added to the collection “{name}”.", count = count, name = collection.name),
                (true, false) => t!("Document added to the collection “{name}”.", name = collection.name),
                (false, true) => t!("{count} documents removed from the collection “{name}”.", count = count, name = collection.name),
                (false, false) => t!("Document removed from the collection “{name}”.", name = collection.name),
            },
            false,
        );
    }
    if let Some(name) = new_tag {
        let color = PALETTE[app.tags.len() % PALETTE.len()];
        match app.store.create_tag(&name, color) {
            Ok(tag) => {
                app.tags = app.store.all_tags().unwrap_or_default();
                tag_toggle = Some((tag, true));
            }
            Err(error) => app.notify(t!("Could not create: {error}", error = error), true),
        }
    }
    if let Some((tag, on)) = tag_toggle {
        app.set_tag_on(&ids, &tag, on);
        app.notify(
            match (on, many) {
                (true, true) => t!("{count} documents: tag “{name}” added.", count = count, name = tag.name),
                (true, false) => t!("Document: tag “{name}” added.", name = tag.name),
                (false, true) => t!("{count} documents: tag “{name}” removed.", count = count, name = tag.name),
                (false, false) => t!("Document: tag “{name}” removed.", name = tag.name),
            },
            false,
        );
    }
    if open_dialog {
        // Sur une sélection, « Créer et ajouter » ajoute tous les documents choisis.
        app.collection_target = Some(doc.id.clone());
    }
    if export_many {
        // Dans l'ordre de la liste affichée.
        let ids: Vec<String> = app.documents.iter().filter(|d| app.multi.contains(&d.id)).map(|d| d.id.clone()).collect();
        app.open_bundle_export(t!("{count} documents", count = ids.len()), ids);
    }
    if merge {
        // L'ordre de sélection (Ctrl+clic) donne l'ordre des pages.
        app.merge_order = app
            .multi
            .iter()
            .filter(|id| app.documents.iter().any(|d| &d.id == *id))
            .cloned()
            .collect();
    }
    if delete {
        app.page_index = 0;
        app.editor = false;
        app.ocr_view = false;
        app.delete_page_modal = false;
        if many {
            app.delete_many = targets.iter().map(|t| t.id.clone()).collect();
        } else {
            // Même confirmation que le bouton « Supprimer » : elle porte sur le
            // document sélectionné, que le clic droit sélectionne d'abord.
            app.delete_many.clear();
            app.selected = Some(doc.id.clone());
        }
        app.delete_modal = true;
    }
}

fn collection_list(app: &mut Papier, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        label(ui, t!("COLLECTIONS"), 10.0, colors::muted());
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if subtle(ui, t!("+ New")).clicked() {
                app.collection_management = true;
            }
        });
    });
    space(ui, 12.0);
    if app.collection_filter.is_some() && outline(ui, t!("All documents  ×")).clicked() {
        app.collection_filter = None;
    }
    side_list_filter(app, ui, t!("Filter the collections"));
    let collections = app.collections.clone();
    // Compteurs : documents de la recherche et de l'étiquette choisie (la
    // collection choisie n'en limite pas le nombre, pour comparer les collections).
    let search = app.full_search();
    let in_scope = app
        .filter_cache
        .filter(&app.documents, &search, app.tag_filter.as_deref(), None, crate::query::ListView::All)
        .to_vec();
    let narrowed = !search.trim().is_empty() || app.tag_filter.is_some();
    egui::ScrollArea::vertical()
        .id_salt("collections")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for collection in collections {
                let count = in_scope
                    .iter()
                    .filter(|&&i| app.documents[i].collections.iter().any(|c| c.id == collection.id))
                    .count();
                let selected = app.collection_filter.as_ref() == Some(&collection.id);
                // Recherche ou étiquette active : seules les collections qui ont des
                // documents dans ce filtre sont proposées (la collection choisie reste).
                if (narrowed && count == 0 || !name_matches(&collection.name, &app.side_list_filter)) && !selected {
                    continue;
                }
                let width = ui.available_width();
                let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 48.0), Sense::click());
                if response.hovered() || selected {
                    ui.painter().rect(rect, 7.0, colors::primary_pale(), Stroke::NONE, StrokeKind::Inside);
                }
                ui.painter().rect(
                    Rect::from_center_size(rect.left_center() + Vec2::new(12.0, 0.0), Vec2::new(10.0, 10.0)),
                    2.0,
                    collection_color(&collection),
                    Stroke::NONE,
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    rect.left_center() + Vec2::new(28.0, 0.0),
                    Align2::LEFT_CENTER,
                    truncate(&collection.name, 28),
                    FontId::proportional(13.0),
                    if selected { colors::primary_dark() } else { colors::text() },
                );
                ui.painter().text(
                    rect.right_center() - Vec2::new(12.0, 0.0),
                    Align2::RIGHT_CENTER,
                    count.to_string(),
                    FontId::proportional(11.0),
                    colors::muted(),
                );
                if response.clicked() {
                    app.collection_filter = if selected { None } else { Some(collection.id.clone()) };
                    app.list_view = crate::query::ListView::All;
                    app.side_tab = SideTab::Documents;
                    app.page_index = 0;
                }
                response.context_menu(|ui| {
                    let all = app.documents.iter().filter(|d| d.collections.iter().any(|c| c.id == collection.id)).count();
                    if ui
                        .add_enabled(all > 0, egui::Button::new(t!("Export the collection ({count})…", count = all)))
                        .clicked()
                    {
                        let ids = app
                            .documents
                            .iter()
                            .filter(|d| d.collections.iter().any(|c| c.id == collection.id))
                            .map(|d| d.id.clone())
                            .collect();
                        app.open_bundle_export(collection.name.clone(), ids);
                        ui.close();
                    }
                    ui.separator();
                    collection_menu_items(app, ui, &collection);
                });
            }
            space(ui, 24.0);
            if app.collections.is_empty() {
                muted(ui, t!("A collection groups documents chosen by hand, whatever their tags."));
                space(ui, 8.0);
            }
            muted(ui, t!("Click a collection to limit the list and the search to it; right-click it to rename, convert or delete it. Right-click a document: “Add to a collection”. In the search, @name refers to a collection."));
            space(ui, 12.0);
            if outline(ui, t!("Manage collections")).clicked() {
                app.collection_management = true;
            }
        });
}
/// Langue(s) de reconnaissance OCR, dans la langue de l'interface.
pub fn ocr_language_name(language: crate::model::OcrLanguage) -> &'static str {
    use crate::model::OcrLanguage;
    match language {
        OcrLanguage::FrenchAndEnglish => t!("French + English"),
        OcrLanguage::French => t!("French"),
        OcrLanguage::English => t!("English"),
    }
}

/// « 1 page », « 3 pages » dans la langue de l'interface.
pub fn page_count(count: usize) -> String {
    if count == 1 {
        t!("1 page").to_string()
    } else {
        t!("{count} pages", count = count)
    }
}

fn truncate(text: &str, length: usize) -> String {
    if text.chars().count() > length {
        format!("{}…", text.chars().take(length - 1).collect::<String>())
    } else {
        text.to_string()
    }
}

fn tag_list(app: &mut Papier, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        label(ui, t!("TAGS"), 10.0, colors::muted());
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if subtle(ui, t!("+ New")).clicked() {
                app.tag_management = true;
            }
        });
    });
    space(ui, 12.0);
    if app.tag_filter.is_some() && outline(ui, t!("All tags  ×")).clicked() {
        app.tag_filter = None;
    }
    side_list_filter(app, ui, t!("Filter the tags"));
    let tags = app.tags.clone();
    // Compteurs : documents de la recherche et de la collection choisie (l'étiquette
    // choisie n'en limite pas le nombre, pour comparer les étiquettes).
    let search = app.full_search();
    let in_scope = app
        .filter_cache
        .filter(&app.documents, &search, None, app.collection_filter.as_deref(), crate::query::ListView::All)
        .to_vec();
    let narrowed = !search.trim().is_empty() || app.collection_filter.is_some();
    egui::ScrollArea::vertical()
        .id_salt("etiquettes")
        .auto_shrink([false, false])
        .show(ui, |ui| {
    for tag in tags {
        let count = in_scope
            .iter()
            .filter(|&&i| app.documents[i].tags.iter().any(|t| t.id == tag.id))
            .count();
        let selected = app.tag_filter.as_ref() == Some(&tag.id);
        // Recherche ou collection active : seules les étiquettes qui ont des
        // documents dans ce filtre sont proposées (l'étiquette choisie reste).
        if (narrowed && count == 0 || !name_matches(&tag.name, &app.side_list_filter)) && !selected {
            continue;
        }
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 48.0), Sense::click());
        if response.hovered() {
            ui.painter().rect(
                rect,
                7.0,
                colors::primary_pale(),
                Stroke::NONE,
                StrokeKind::Inside,
            );
        }
        ui.painter().circle(
            rect.left_center() + Vec2::new(12.0, 0.0),
            5.0,
            tag_color(&tag),
            Stroke::NONE,
        );
        ui.painter().text(
            rect.left_center() + Vec2::new(28.0, 0.0),
            Align2::LEFT_CENTER,
            &tag.name,
            FontId::proportional(13.0),
            if selected {
                colors::primary_dark()
            } else {
                colors::text()
            },
        );
        ui.painter().text(
            rect.right_center() - Vec2::new(12.0, 0.0),
            Align2::RIGHT_CENTER,
            count.to_string(),
            FontId::proportional(11.0),
            colors::muted(),
        );
        tag_context_menu(app, &response, &tag);
        if response.clicked() {
            app.tag_filter = if selected { None } else { Some(tag.id) };
            app.list_view = crate::query::ListView::All;
            app.side_tab = SideTab::Documents;
        }
    }
    space(ui, 24.0);
    muted(ui, t!("Click a tag to filter your documents. Right-click: rename, convert, delete."));
    space(ui, 12.0);
    if outline(ui, t!("Manage tags")).clicked() {
        app.tag_management = true;
    }
    space(ui, 8.0);
    if outline(ui, t!("Tagging rules"))
        .on_hover_text(t!("Tags suggested from the text of new documents"))
        .clicked()
    {
        app.rules_window = true;
    }
        });
}

/// Clic droit sur une étiquette (panneau de gauche, en-tête du document,
/// fenêtre de choix) : renommer, convertir, supprimer.
fn tag_context_menu(app: &mut Papier, response: &egui::Response, tag: &crate::model::Tag) {
    response.context_menu(|ui| {
        ui.set_min_width(200.0);
        if ui.button(t!("Rename…")).clicked() {
            app.tag_ask = Some(crate::NameAsk::Rename(tag.id.clone(), tag.name.clone()));
            ui.close();
        }
        if ui.button(t!("Convert into a collection…")).clicked() {
            app.tag_modal = false;
            app.tag_management = true;
            app.tag_convert = Some(tag.id.clone());
            app.tag_edit = None;
            app.tag_delete = None;
            app.convert_keep = false;
            ui.close();
        }
        ui.separator();
        if ui.button(egui::RichText::new(t!("Delete…")).color(colors::error())).clicked() {
            app.tag_ask = Some(crate::NameAsk::Delete(tag.id.clone()));
            ui.close();
        }
    });
}

/// Clic droit sur une collection : renommer, convertir, supprimer.
fn collection_menu_items(app: &mut Papier, ui: &mut egui::Ui, collection: &crate::model::Collection) {
    ui.set_min_width(200.0);
    if ui.button(t!("Rename…")).clicked() {
        app.collection_ask = Some(crate::NameAsk::Rename(collection.id.clone(), collection.name.clone()));
        ui.close();
    }
    if ui.button(t!("Convert into a tag…")).clicked() {
        app.collection_target = None;
        app.collection_management = true;
        app.collection_convert = Some(collection.id.clone());
        app.collection_edit = None;
        app.collection_delete = None;
        app.convert_keep = false;
        ui.close();
    }
    ui.separator();
    if ui.button(egui::RichText::new(t!("Delete…")).color(colors::error())).clicked() {
        app.collection_ask = Some(crate::NameAsk::Delete(collection.id.clone()));
        ui.close();
    }
}

/// Étiquette ou collection dont parle une des deux fenêtres ci-dessous.
struct Named<'a> {
    name: &'a str,
    color: Color32,
    count: usize,
}

/// Fenêtre « Renommer » : `note` est affichée sous le champ, `allowed` dit si
/// le nom tapé est accepté. Renvoie (enregistrer, encore ouverte).
fn rename_dialog(ctx: &egui::Context, title: &str, item: &Named, name: &mut String, note: Option<String>, button: &str, allowed: bool) -> (bool, bool) {
    let mut open = true;
    let mut save = false;
    dialog_sized(
        ctx,
        title,
        &mut open,
        480.0,
        |ui| {
            space(ui, 6.0);
            ui.horizontal(|ui| {
                pill(ui, item.name, item.color, false);
                muted(ui, t!("{count} document(s)", count = item.count));
            });
            space(ui, 14.0);
            label(ui, t!("NAME"), 10.0, colors::muted());
            space(ui, 4.0);
            let field = ui.add(
                egui::TextEdit::singleline(name)
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(10, 7)),
            );
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            // Seul champ de la fenêtre : il prend le curseur, même ouvert
            // depuis la fenêtre de choix.
            if !field.has_focus() && !enter {
                field.request_focus();
            }
            space(ui, 10.0);
            if let Some(note) = note {
                muted(ui, note);
                space(ui, 10.0);
            }
            let ready = allowed && !name.trim().is_empty() && name.trim() != item.name;
            let clicked = primary(ui, button, ready).clicked();
            save = ready && (enter || clicked);
        },
        |_| {},
    );
    (save, open)
}

/// Fenêtre « Supprimer ? » : le texte principal puis les précisions. Renvoie
/// (supprimer, encore ouverte).
fn delete_dialog(ctx: &egui::Context, title: &str, item: &Named, text: String, details: &[String]) -> (bool, bool) {
    let mut open = true;
    let mut delete = false;
    let mut cancel = false;
    dialog_sized(
        ctx,
        title,
        &mut open,
        480.0,
        |ui| {
            space(ui, 6.0);
            pill(ui, item.name, item.color, false);
            space(ui, 14.0);
            label(ui, text, 14.0, colors::text());
            for detail in details {
                space(ui, 8.0);
                muted(ui, detail.as_str());
            }
            space(ui, 18.0);
            ui.horizontal(|ui| {
                delete = danger(ui, t!("Delete")).clicked();
                cancel = outline(ui, t!("Cancel")).clicked();
            });
        },
        |_| {},
    );
    (delete, open && !cancel)
}

/// Fenêtre ouverte par le menu d'une étiquette : nouveau nom, ou confirmation
/// de la suppression avec le nombre de documents touchés.
fn tag_ask_window(app: &mut Papier, ctx: &egui::Context) {
    let Some(ask) = app.tag_ask.take() else { return };
    let (crate::NameAsk::Rename(id, _) | crate::NameAsk::Delete(id)) = &ask;
    let Some(tag) = app.tags.iter().find(|t| &t.id == id).cloned() else { return };
    let has = |d: &Document| d.tags.iter().any(|t| t.id == tag.id);
    let count = app.documents.iter().filter(|d| has(d)).count();
    let item = Named { name: &tag.name, color: tag_color(&tag), count };
    match ask {
        crate::NameAsk::Rename(id, mut name) => {
            // Même nom qu'une autre étiquette : fusion, annoncée avant.
            let new = name.trim().to_string();
            let merging = app.tags.iter().any(|t| t.id != tag.id && t.name.to_lowercase() == new.to_lowercase());
            let note = merging.then(|| t!("The tag “{name}” already exists: the two will be merged.", name = new));
            let button = if merging { t!("Merge") } else { t!("Rename") };
            let (save, open) = rename_dialog(ctx, t!("Rename the tag"), &item, &mut name, note, button, true);
            if save {
                app.rename_tag(&id, &name);
            } else if open {
                app.tag_ask = Some(crate::NameAsk::Rename(id, name));
            }
        }
        crate::NameAsk::Delete(id) => {
            let text = match count {
                0 => t!("No document has this tag.").to_string(),
                1 => t!("1 document will lose this tag. The document and its files are kept.").to_string(),
                _ => t!("{count} documents will lose this tag. The documents and their files are kept.", count = count),
            };
            let trashed = app.trash.iter().filter(|t| has(&t.document)).count();
            let rules = app.tag_rules.iter().filter(|r| r.tag_id == tag.id).count();
            let mut details = Vec::new();
            if trashed > 0 {
                details.push(t!("Documents in the trash that will also lose it: {count}.", count = trashed));
            }
            if rules > 0 {
                details.push(t!("Tagging rules deleted with it: {count}.", count = rules));
            }
            let (delete, open) = delete_dialog(ctx, t!("Delete the tag?"), &item, text, &details);
            if delete {
                app.delete_tag(&id);
            } else if open {
                app.tag_ask = Some(crate::NameAsk::Delete(id));
            }
        }
    }
}

/// La même fenêtre pour une collection (un nom déjà pris est refusé).
fn collection_ask_window(app: &mut Papier, ctx: &egui::Context) {
    let Some(ask) = app.collection_ask.take() else { return };
    let (crate::NameAsk::Rename(id, _) | crate::NameAsk::Delete(id)) = &ask;
    let Some(collection) = app.collections.iter().find(|c| &c.id == id).cloned() else { return };
    let has = |d: &Document| d.collections.iter().any(|c| c.id == collection.id);
    let count = app.documents.iter().filter(|d| has(d)).count();
    let item = Named { name: &collection.name, color: collection_color(&collection), count };
    match ask {
        crate::NameAsk::Rename(id, mut name) => {
            let new = name.trim().to_string();
            let taken = app.collections.iter().any(|c| c.id != collection.id && c.name.to_lowercase() == new.to_lowercase());
            let note = taken.then(|| t!("The collection “{name}” already exists.", name = new));
            let (save, open) = rename_dialog(ctx, t!("Rename the collection"), &item, &mut name, note, t!("Rename"), !taken);
            if save {
                app.rename_collection(&id, &name);
            } else if open {
                app.collection_ask = Some(crate::NameAsk::Rename(id, name));
            }
        }
        crate::NameAsk::Delete(id) => {
            let text = match count {
                0 => t!("This collection contains no document.").to_string(),
                1 => t!("1 document will leave this collection. The document, its files and its tags are kept.").to_string(),
                _ => t!("{count} documents will leave this collection. The documents, their files and their tags are kept.", count = count),
            };
            let trashed = app.trash.iter().filter(|t| has(&t.document)).count();
            let mut details = Vec::new();
            if trashed > 0 {
                details.push(t!("Documents in the trash that will also leave it: {count}.", count = trashed));
            }
            let (delete, open) = delete_dialog(ctx, t!("Delete the collection?"), &item, text, &details);
            if delete {
                app.delete_collection(&id);
            } else if open {
                app.collection_ask = Some(crate::NameAsk::Delete(id));
            }
        }
    }
}

fn document(app: &mut Papier, ui: &mut egui::Ui) {
    let Some(doc) = app.selected_doc().cloned() else {
        empty_document(ui);
        return;
    };
    app.page_index = app.page_index.min(doc.pages.len().saturating_sub(1));
    // Recherche : le document s'ouvre sur la première page qui contient un des mots.
    let search_terms = crate::words::terms(&app.search);
    if search_terms.is_empty() {
        app.search_jump = None;
    } else {
        let key = (doc.id.clone(), app.search.trim().to_lowercase());
        if app.search_jump.as_ref() != Some(&key) {
            if let Some(first) = doc.pages.iter().position(|p| crate::words::page_matches(p, &search_terms)) {
                app.page_index = first;
            }
            app.search_jump = Some(key);
        }
    }
    // Mode lecture : ni en-tête, ni vignettes, ni barre du bas — l'aperçu prend toute la place.
    let focus = app.fullscreen;
    if !focus {
    // En-tête compact : titre, date, étiquettes et boutons sur une seule ligne.
    // La partie gauche reçoit la place laissée par les boutons de droite
    // (largeur mesurée à l'image précédente) : elle est tronquée plutôt que
    // de passer sous les boutons.
    let right_id = ui.id().with("entete_boutons");
    let reserved = ui.ctx().data(|d| d.get_temp::<f32>(right_id)).unwrap_or(480.0);
    // Fenêtre étroite : les deux exports, aussi dans « Actions », s'effacent
    // pour laisser voir le titre. `full_id` garde la largeur de tous les boutons.
    let full_id = ui.id().with("entete_boutons_tous");
    let full = ui.ctx().data(|d| d.get_temp::<f32>(full_id)).unwrap_or(570.0);
    let compact = ui.available_width() < full + 200.0;
    // Aligné en haut : quand l'en-tête grandit (titre long, ligne des
    // étiquettes repliée), il ne remonte plus hors de vue (il était centré
    // verticalement puis coupé).
    ui.with_layout(egui::Layout::left_to_right(Align::TOP), |ui| {
        let left_width = (ui.available_width() - reserved - 16.0).max(140.0);
        ui.allocate_ui_with_layout(Vec2::new(left_width, 52.0), egui::Layout::top_down(Align::LEFT), |ui| {
            ui.set_max_width(left_width);
            // Le titre tient sur une ligne (coupé par « … » au besoin).
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            // Titre sur la première ligne (19 px ≈ 10 px par lettre), date,
            // étiquettes et collections sur la seconde.
            let title_chars = (left_width / 10.5).clamp(12.0, 80.0) as usize;
            if app.editing_title {
                let response = ui.add(
                    egui::TextEdit::singleline(&mut app.title_draft)
                        .desired_width(330.0)
                        .font(FontId::proportional(18.0)),
                );
                if response.lost_focus() {
                    let new_title = app.title_draft.trim().to_string();
                    if !new_title.is_empty() {
                        if let Some(d) = app.selected_doc_mut() {
                            d.title = new_title;
                            d.modified_at = chrono::Utc::now();
                        }
                        app.persist_selected();
                    }
                    app.editing_title = false;
                }
                response.request_focus();
            } else {
                let response = heading(ui, &truncate(&doc.title, title_chars), 19.0)
                    .on_hover_text(format!("{}\n{}", doc.title, t!("Double-click to rename")));
                if response.double_clicked() {
                    app.title_draft = doc.title.clone();
                    app.editing_title = true;
                }
            }
            ui.add_space(2.0);
            // Trop d'éléments pour une ligne : la suite passe à la ligne
            // (avant, « + Étiquette » et « + Collection » étaient coupés).
            ui.horizontal_wrapped(|ui| {
                ui.style_mut().wrap_mode = None;
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.spacing_mut().button_padding.x = 3.0;
                // Date du document : cliquer pour la corriger.
                let (date_text, date_hover) = match (doc.date_choice, doc.document_date()) {
                    (model::DateChoice::Auto, Some(date)) => (
                        naive_long_date(date),
                        t!("Document date, found in the text. Imported on {date}.", date = long_date(doc.created_at)),
                    ),
                    (_, Some(date)) => (
                        naive_long_date(date),
                        t!("Document date, chosen by hand. Imported on {date}.", date = long_date(doc.created_at)),
                    ),
                    (_, None) => (
                        long_date(doc.created_at),
                        t!("Import date: no date found in the text.").to_string(),
                    ),
                };
                let keep_hover = retention_hover(&doc);
                if subtle(ui, &date_text)
                    .on_hover_text(format!("{date_hover}\n{}{keep_hover}\n{}", page_count(doc.pages.len()), t!("Click to change the document date.")))
                    .clicked()
                {
                    let date = doc.reference_date();
                    app.date_editor = Some((doc.id.clone(), date.year(), date.month(), date.day()));
                }
                // Échéance choisie : juste après la date, en couleur si elle approche.
                let today = chrono::Local::now().date_naive();
                if let Some(date) = doc.deadline.date {
                    let state = doc.deadline.state(today);
                    let text = if doc.deadline.label.trim().is_empty() {
                        t!("Deadline {date}", date = naive_long_date(date))
                    } else {
                        format!("{} {}", truncate(doc.deadline.label.trim(), 22), naive_long_date(date))
                    };
                    let color = match state {
                        Some(model::DeadlineState::Later) | None => colors::primary_dark(),
                        other => deadline_color(other),
                    };
                    let response = ui.add(
                        egui::Button::new(egui::RichText::new(format!("·  {text}")).size(12.0).color(color))
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .corner_radius(5),
                    );
                    if response
                        .on_hover_text(format!("{}\n{}", deadline_text(date, today), t!("Click to change the deadline or its reminder.")))
                        .clicked()
                    {
                        app.deadline_editor = Some(deadline_draft(&doc, date));
                    }
                }
                for tag in doc.tags.iter().take(4) {
                    let response = pill(ui, &tag.name, tag_color(tag), true).interact(Sense::click());
                    tag_context_menu(app, &response, tag);
                }
                // Émetteur et montant : cliquer pour les corriger.
                if !doc.expense.is_empty() {
                    let response = ui.add(
                        egui::Button::new(egui::RichText::new(format!(" {} ", expense_text(&doc.expense))).size(12.0).color(colors::primary_dark()))
                            .fill(colors::primary_pale())
                            .stroke(Stroke::new(1.0_f32, tint(colors::primary(), 0.45)))
                            .corner_radius(11),
                    );
                    if response.on_hover_text(t!("Issuer and amount, counted in the totals. Click to change them.")).clicked() {
                        app.edit_expense(&doc.id);
                    }
                }
                let selection = selection_for(app, &doc.id).len();
                let tag_text = if selection > 1 { t!("+ Tag ({count} docs)", count = selection) } else { t!("+ Tag").to_string() };
                if subtle(ui, &tag_text).clicked() {
                    app.tag_modal = true;
                }
                // Collections : un seul bouton compact (« @Maison +1 » ou « + Collection »).
                let text = if selection > 1 {
                    t!("+ Collection ({count} docs)", count = selection)
                } else {
                    match doc.collections.split_first() {
                    Some((first, rest)) if rest.is_empty() => format!("@{}", truncate(&first.name, 18)),
                    Some((first, rest)) => format!("@{} +{}", truncate(&first.name, 14), rest.len()),
                    None => t!("+ Collection").to_string(),
                    }
                };
                let names = doc.collections.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ");
                let hover = if names.is_empty() {
                    t!("Add this document to a collection").to_string()
                } else {
                    t!("Collections: {names}", names = names)
                };
                let response = subtle(ui, &text).on_hover_text(hover);
                if response.clicked() {
                    app.collection_target = Some(doc.id.clone());
                }
                // Clic droit : menu de la collection, ou un sous-menu par collection.
                match doc.collections.as_slice() {
                    [] => {}
                    [collection] => {
                        response.context_menu(|ui| collection_menu_items(app, ui, collection));
                    }
                    several => {
                        response.context_menu(|ui| {
                            for collection in several {
                                ui.menu_button(&collection.name, |ui| collection_menu_items(app, ui, collection));
                            }
                        });
                    }
                }
                // Pas encore d'échéance : en ajouter une (après les étiquettes et
                // collections, plus utilisées).
                if doc.deadline.date.is_none()
                    && selection <= 1
                    && subtle(ui, t!("+ Deadline"))
                        .on_hover_text(t!("A date that matters for this document (end of warranty, renewal, expiry), with a reminder"))
                        .clicked()
                {
                    let date = doc
                        .deadline_proposal()
                        .unwrap_or_else(|| today.with_year(today.year() + 1).unwrap_or(today));
                    app.deadline_editor = Some(deadline_draft(&doc, date));
                }
                if doc.expense.is_empty()
                    && selection <= 1
                    && subtle(ui, t!("+ Amount"))
                        .on_hover_text(t!("Who sent this document and how much it costs, for the totals by tag and by year"))
                        .clicked()
                {
                    app.edit_expense(&doc.id);
                }
            });
        });
        ui.with_layout(egui::Layout::right_to_left(Align::TOP), |ui| {
            if outline(ui, t!("Actions"))
                .on_hover_text(t!("More actions"))
                .clicked()
            {
                app.more_menu = true;
            }
            if ui
                .add_enabled_ui(!doc.pages.is_empty(), |ui| outline(ui, t!("Print")))
                .inner
                .on_hover_text(if cfg!(target_os = "macos") { t!("Print this document (Cmd+P)") } else { t!("Print this document (Ctrl+P)") })
                .clicked()
            {
                app.open_print();
            }
            if !compact {
                if outline(ui, t!("Export as PDF")).clicked() {
                    app.export_modal = true;
                }
                let useful = app.native_export_useful();
                let clicked = ui
                    .add_enabled_ui(useful, |ui| outline(ui, t!("Export native format")))
                    .inner
                    .on_hover_text(t!("Exact copy of the imported file(s) (Word, ODT, images…)"))
                    .on_disabled_hover_text(t!("Document imported as PDF: its original opens with Actions › Open the original file."))
                    .clicked();
                if clicked {
                    app.export_native();
                }
            }
            if primary(ui, t!("Scan"), true).clicked() {
                app.open_scan_modal();
            }
            let width = ui.min_rect().width();
            ui.ctx().data_mut(|d| {
                d.insert_temp(right_id, width);
                if !compact {
                    d.insert_temp(full_id, width);
                }
            });
        });
    });
    tag_suggestions_band(app, ui, &doc);
    deadline_proposal_band(app, ui, &doc);
    expense_proposal_band(app, ui, &doc);
    space(ui, 10.0);
    }
    if doc.pages.is_empty() {
        empty_pages(ui);
        return;
    }
    let index = app.page_index;
    // Flèches du clavier : page précédente / suivante (sauf pendant une saisie de texte).
    if !ui.ctx().wants_keyboard_input() {
        // Haut/bas sont laissés à la liste des documents quand elle a la main.
        let vertical = !app.arrows_used_by_list;
        let (previous, next) = ui.input(|input| (
            (vertical && input.key_pressed(egui::Key::ArrowUp)) || input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::PageUp),
            (vertical && input.key_pressed(egui::Key::ArrowDown)) || input.key_pressed(egui::Key::ArrowRight) || input.key_pressed(egui::Key::PageDown),
        ));
        if previous { app.page_index = app.page_index.saturating_sub(1); }
        if next { app.page_index = (app.page_index + 1).min(doc.pages.len() - 1); }
    }
    let index = if app.page_index != index { app.page_index } else { index };
    // L'aperçu passe avant les vignettes dans la file de décodage.
    let preview_texture = page_texture(app, &doc, index, ui.ctx(), 1300);
    // Hauteur disponible pour les vignettes et l'aperçu, en gardant la barre du bas visible.
    let body_height = if focus {
        ui.available_height().max(220.0)
    } else {
        (ui.available_height() - 52.0).max(220.0)
    };
    let available = ui.available_width();
    // Un clic dans la zone des pages (vignettes ou aperçu) rend haut/bas aux pages.
    let pages_area = Rect::from_min_size(ui.cursor().min, Vec2::new(available, body_height));
    if ui.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|p| pages_area.contains(p))) {
        app.arrows_on_documents = false;
    }
    let rail_width = 142.0;
    // Page dont la texture d'aperçu a été préparée ci-dessus.
    let preview_index = index;
    ui.horizontal(|ui| {
        // Colonne des vignettes : défilement indépendant (masquée en mode lecture).
        if !focus {
        ui.allocate_ui_with_layout(
            Vec2::new(rail_width, body_height),
            egui::Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_width(rail_width);
                ui.set_height(body_height);
                label(ui, t!("DOCUMENT PAGES"), 9.5, if app.arrows_on_documents { colors::muted() } else { colors::primary() });
                // Coche « Filtre » : ne garder que les vignettes des pages touchées par la recherche.
                let hits: Vec<bool> = doc
                    .pages
                    .iter()
                    .map(|p| crate::words::page_matches(p, &search_terms))
                    .collect();
                let hit_count = hits.iter().filter(|h| **h).count();
                let searching = !search_terms.is_empty();
                let filter_text = if searching {
                    t!("Filter ({found}/{total})", found = hit_count, total = doc.pages.len())
                } else {
                    t!("Filter").to_string()
                };
                ui.add_enabled_ui(searching, |ui| {
                    ui.checkbox(&mut app.rail_filter, egui::RichText::new(filter_text).size(11.0))
                })
                .inner
                .on_hover_text(t!("Only show the thumbnails of the pages that contain a searched word. All the pages of the document can still be viewed on the right."))
                .on_disabled_hover_text(t!("Type a search to filter the thumbnails."));
                let filtering = searching && app.rail_filter;
                space(ui, 6.0);
                egui::ScrollArea::vertical()
                    .id_salt(("rail", &doc.id))
                    .auto_shrink([false, false])
                    .max_height(body_height - 52.0)
                    .show(ui, |ui| {
                        if filtering && hit_count == 0 {
                            muted(ui, t!("No page contains the searched words."));
                        }
                        // Glisser une vignette : verticalement dans la colonne, elle change
                        // de place ; sortie de la colonne, elle part en PDF vers une autre
                        // application (glisser sortant). Liste filtrée : glisser sortant seul.
                        let drag_id = egui::Id::new(("page_deplacee", &doc.id));
                        let mut moving: Option<usize> = ui.data(|d| d.get_temp(drag_id));
                        let column = ui.clip_rect();
                        let mut slots: Vec<(usize, Rect)> = Vec::new();
                        for (i, page) in doc.pages.iter().enumerate() {
                            if filtering && !hits[i] {
                                continue;
                            }
                            let selected = i == index;
                            // Le cadre prend les proportions de la page affichée.
                            let ratio = page_ratio(page).unwrap_or(297.0 / 210.0);
                            let (rect, response) =
                                ui.allocate_exact_size(rail_thumb_size(ratio), Sense::click_and_drag());
                            slots.push((i, rect));
                            if response.drag_started() {
                                if filtering || doc.pages.len() < 2 || app.read_only.is_some() {
                                    drag_pdf_out(app, &doc, Some(i));
                                } else {
                                    moving = Some(i);
                                }
                            }
                            ui.painter().rect(
                                rect,
                                4.0,
                                Color32::WHITE,
                                Stroke::new(
                                    if selected { 2.0_f32 } else { 1.0_f32 },
                                    if selected {
                                        colors::primary()
                                    } else {
                                        colors::border()
                                    },
                                ),
                                StrokeKind::Inside,
                            );
                            if let Some(texture) = page_texture(app, &doc, i, ui.ctx(), rail_thumb_pixels(ratio)) {
                                let [w, h] = texture.size();
                                let (target, uv) = fill_width(rect.shrink(RAIL_THUMB_MARGIN), w as f32, h as f32);
                                ui.painter().image(texture.id(), target, uv, Color32::WHITE);
                            }
                            // Page qui contient un mot recherché : cadre rouge.
                            if hits[i] {
                                ui.painter().rect_stroke(
                                    rect.expand(2.0),
                                    5.0,
                                    Stroke::new(2.5_f32, colors::search_hit()),
                                    StrokeKind::Outside,
                                );
                            }
                            ui.painter().circle(
                                rect.left_bottom() + Vec2::new(14.0, -13.0),
                                10.0,
                                if selected {
                                    colors::primary()
                                } else {
                                    Color32::from_rgb(106, 113, 125)
                                },
                                Stroke::NONE,
                            );
                            ui.painter().text(
                                rect.left_bottom() + Vec2::new(14.0, -13.0),
                                Align2::CENTER_CENTER,
                                (i + 1).to_string(),
                                FontId::proportional(10.0),
                                Color32::WHITE,
                            );
                            if response.clicked() {
                                app.page_index = i;
                            }
                            // Clic droit : supprimer cette page (avec confirmation).
                            let mut delete_page = false;
                            response.context_menu(|ui| {
                                ui.set_min_width(180.0);
                                if ui
                                    .button(egui::RichText::new(t!("Delete page {number}…", number = i + 1)).color(colors::error()))
                                    .clicked()
                                {
                                    delete_page = true;
                                    ui.close();
                                }
                            });
                            if delete_page {
                                app.page_index = i;
                                app.delete_page_modal = true;
                                app.delete_modal = true;
                            }
                            if selected {
                                let memory = egui::Id::new(("rail_scrolled", &doc.id));
                                let last: Option<usize> = ui.data(|d| d.get_temp(memory));
                                if last != Some(i) {
                                    response.scroll_to_me(Some(Align::Center));
                                    ui.data_mut(|d| d.insert_temp(memory, i));
                                }
                            }
                            space(ui, 13.0);
                        }
                        if let Some(from) = moving {
                            let (pointer, down) =
                                ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
                            let outside = pointer.is_some_and(|p| p.x < column.left() - 4.0 || p.x > column.right() + 4.0);
                            if outside && down {
                                // Sortie de la colonne : glisser sortant vers une autre appli.
                                moving = None;
                                drag_pdf_out(app, &doc, Some(from));
                            } else if let Some(pointer) = pointer {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                                // Emplacement d'arrivée : avant la première vignette dont le
                                // centre est sous le pointeur.
                                let slot = slots
                                    .iter()
                                    .position(|(_, r)| pointer.y < r.center().y)
                                    .unwrap_or(slots.len());
                                if let Some((_, r)) = slots.iter().find(|(i, _)| *i == from) {
                                    ui.painter().rect_filled(*r, 4.0, Color32::from_white_alpha(150));
                                }
                                let line_y = match slots.get(slot) {
                                    Some((_, r)) => r.top() - 6.5,
                                    None => slots.last().map(|(_, r)| r.bottom() + 6.5).unwrap_or(column.top()),
                                };
                                if let Some((_, r)) = slots.first() {
                                    ui.painter().line_segment(
                                        [egui::pos2(r.left() - 2.0, line_y), egui::pos2(r.right() + 2.0, line_y)],
                                        Stroke::new(3.0_f32, colors::primary()),
                                    );
                                }
                                // Défilement automatique près des bords de la colonne.
                                if pointer.y < column.top() + 30.0 {
                                    ui.scroll_with_delta(Vec2::new(0.0, 8.0));
                                    ui.ctx().request_repaint();
                                } else if pointer.y > column.bottom() - 30.0 {
                                    ui.scroll_with_delta(Vec2::new(0.0, -8.0));
                                    ui.ctx().request_repaint();
                                }
                                if !down {
                                    moving = None;
                                    // Position dans le document : l'emplacement visé, sans
                                    // compter la page déplacée elle-même.
                                    let target_page = slots.get(slot).map(|(i, _)| *i).unwrap_or(doc.pages.len());
                                    let to = if target_page > from { target_page - 1 } else { target_page };
                                    if to != from {
                                        if let Some(d) = app.selected_doc_mut() {
                                            if from < d.pages.len() {
                                                let page = d.pages.remove(from);
                                                let to = to.min(d.pages.len());
                                                d.pages.insert(to, page);
                                                d.modified_at = chrono::Utc::now();
                                            }
                                        }
                                        app.persist_selected();
                                        app.page_index = to;
                                    }
                                }
                            } else if !down {
                                moving = None;
                            }
                        }
                        ui.data_mut(|d| match moving {
                            Some(from) => d.insert_temp(drag_id, from),
                            None => d.remove::<usize>(drag_id),
                        });
                    });
            },
        );
        ui.add_space(18.0);
        }
        // Une vignette vient peut-être d'être cliquée : l'aperçu suit la page choisie.
        let index = app.page_index;
        // Aperçu de la page : toujours visible, ajusté à la hauteur de la fenêtre.
        let remaining = if focus { available } else { available - rail_width - 18.0 };
        ui.allocate_ui_with_layout(
            Vec2::new(remaining, body_height),
            egui::Layout::top_down(Align::Center),
            |ui| {
                ui.set_max_width(remaining);
                ui.set_height(body_height);
                        // Zoom : 1.0 = pages à la largeur maximale (défaut, lecture) ;
                        // « Page entière » = valeur < 1 qui fait tenir une page en hauteur.
                        // Les pages défilent en continu : le zoom vaut pour tout le document.
                        if app.preview_zoom_page.as_ref().map(|(id, _)| id) != Some(&doc.id) {
                            app.preview_zoom = 1.0;
                            app.preview_zoom_page = Some((doc.id.clone(), 0));
                        }
                        let view_height = if focus { (body_height - 46.0).max(160.0) } else { (body_height - 98.0).max(160.0) };
                        let view_width = if focus { (remaining - 4.0).max(120.0) } else { (remaining - 40.0).max(120.0) };
                        // Proportions (hauteur / largeur) de chaque page, sans décoder les images.
                        let ratios: Vec<f32> = doc
                            .pages
                            .iter()
                            .enumerate()
                            .map(|(i, page)| {
                                let from_texture = (i == preview_index)
                                    .then(|| preview_texture.as_ref())
                                    .flatten()
                                    .map(|t| t.size()[1].max(1) as f32 / t.size()[0].max(1) as f32);
                                from_texture.or_else(|| page_ratio(page)).unwrap_or(297.0 / 210.0)
                            })
                            .collect();
                        // Largeur d'une page au zoom 1, marge gardée pour la barre de défilement.
                        let base_width = (view_width - 14.0).max(100.0);
                        let page_fit = (view_width / base_width).min(view_height / (base_width * ratios[index]));
                        let whole_page = page_fit.min(1.0);
                        let zoom_steps = [1.0_f32, 1.5, 2.0, 3.0, 4.0];
                        let fit_name = |z: f32| {
                            if (z - 1.0).abs() < 0.01 {
                                t!("Width").to_string()
                            } else if (z - whole_page).abs() < 0.01 {
                                t!("Whole page").to_string()
                            } else {
                                format!("{:.0} %", z * 100.0)
                            }
                        };
                        ui.horizontal(|ui| {
                            if outline(ui, "−").on_hover_text(t!("Zoom out")).clicked() {
                                app.preview_zoom = zoom_steps
                                    .iter()
                                    .rev()
                                    .copied()
                                    .find(|z| *z < app.preview_zoom - 0.01)
                                    .unwrap_or(whole_page);
                            }
                            label(ui, fit_name(app.preview_zoom), 12.0, colors::text());
                            if outline(ui, "+").on_hover_text(t!("Zoom in (also: Ctrl + wheel, double-click)")).clicked() {
                                app.preview_zoom = zoom_steps
                                    .iter()
                                    .copied()
                                    .find(|z| *z > app.preview_zoom + 0.01)
                                    .unwrap_or(4.0);
                            }
                            if (app.preview_zoom - 1.0).abs() > 0.01 && subtle(ui, t!("Width")).clicked() {
                                app.preview_zoom = 1.0;
                            }
                            if whole_page < 0.99
                                && (app.preview_zoom - whole_page).abs() > 0.01
                                && subtle(ui, t!("Whole page")).clicked()
                            {
                                app.preview_zoom = whole_page;
                            }
                            if !focus {
                                // Boutons OCR sur la même ligne que le zoom (gain de hauteur).
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    if outline(ui, t!("Re-read the text"))
                                        .on_hover_text(t!("Run text recognition on this page"))
                                        .clicked()
                                    {
                                        app.spawn_ocr(true);
                                    }
                                    if outline(ui, t!("✓  OCR text"))
                                        .on_hover_text(t!("Show and edit the text of this page"))
                                        .clicked()
                                    {
                                        app.ocr_view = true;
                                    }
                                });
                            }
                            if focus {
                                // Mode lecture : navigation et sortie regroupées sur la même ligne.
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    if outline(ui, t!("Exit full screen"))
                                        .on_hover_text(t!("Back to the normal view (Esc or F11)"))
                                        .clicked()
                                    {
                                        app.fullscreen = false;
                                    }
                                    ui.add_space(14.0);
                                    if outline(ui, "→").on_hover_text(t!("Next page")).clicked() {
                                        app.page_index = (app.page_index + 1).min(doc.pages.len() - 1);
                                    }
                                    label(ui, format!("{} / {}", index + 1, doc.pages.len()), 12.5, colors::text());
                                    if outline(ui, "←").on_hover_text(t!("Previous page")).clicked() {
                                        app.page_index = app.page_index.saturating_sub(1);
                                    }
                                });
                            }
                        });
                        space(ui, 8.0);
                        app.preview_zoom = app.preview_zoom.clamp(whole_page, 4.0);
                        let zoom = app.preview_zoom;
                        // Pages empilées, séparées par une marge.
                        const MARGE_ENTRE_PAGES: f32 = 18.0;
                        let page_width = base_width * zoom;
                        let mut tops = Vec::with_capacity(ratios.len());
                        let mut total_height = 0.0_f32;
                        for (i, ratio) in ratios.iter().enumerate() {
                            if i > 0 {
                                total_height += MARGE_ENTRE_PAGES;
                            }
                            tops.push(total_height);
                            total_height += page_width * ratio;
                        }
                        let total = Vec2::new(page_width, total_height);
                        // Synchronisation entre la page courante et la position de défilement :
                        // (page connue, décalage vertical, zoom) de l'image précédente.
                        let sync_key = egui::Id::new(("preview_sync", &doc.id));
                        let (synced_index, last_offset, last_zoom): (usize, f32, f32) =
                            ui.data(|d| d.get_temp(sync_key)).unwrap_or((usize::MAX, 0.0, zoom));
                        let jump = synced_index != index;
                        let mut area = egui::ScrollArea::both()
                            .id_salt(("preview", &doc.id))
                            .max_height(view_height)
                            .max_width(view_width)
                            .auto_shrink([true, true])
                            .scroll_source(egui::scroll_area::ScrollSource::ALL);
                        if jump {
                            // Page choisie ailleurs (vignette, flèches, boutons) : l'amener en haut de la vue.
                            area = area.vertical_scroll_offset(tops[index]);
                        } else if (last_zoom - zoom).abs() > 0.0001 {
                            // Zoom modifié : garder le même endroit du document sous les yeux.
                            area = area.vertical_scroll_offset(last_offset * zoom / last_zoom);
                        }
                        let ctx = ui.ctx().clone();
                        let output = area.show_viewport(ui, |ui, viewport| {
                            let (rect, response) = ui.allocate_exact_size(total, Sense::click());
                            for (i, ratio) in ratios.iter().enumerate() {
                                let size = Vec2::new(page_width, page_width * ratio);
                                let top = tops[i];
                                // Seules les pages visibles (ou presque) sont décodées et dessinées.
                                if top + size.y < viewport.min.y - 300.0 || top > viewport.max.y + 300.0 {
                                    continue;
                                }
                                let page_rect = Rect::from_min_size(rect.min + Vec2::new(0.0, top), size);
                                ui.painter().rect_filled(page_rect, 0.0, Color32::WHITE);
                                // Texture plus fine dès que l'aperçu standard serait agrandi.
                                let needed = size.x * ctx.pixels_per_point();
                                let texture = if needed > 1301.0 {
                                    page_texture(app, &doc, i, &ctx, 3000)
                                        .or_else(|| page_texture(app, &doc, i, &ctx, 1300))
                                } else {
                                    page_texture(app, &doc, i, &ctx, 1300)
                                };
                                if let Some(texture) = texture {
                                    egui::Image::new(&texture).fit_to_exact_size(size).paint_at(ui, page_rect);
                                }
                                search_boxes(app, &doc.pages[i], &search_terms, ui, page_rect);
                                ui.painter().rect_stroke(
                                    page_rect,
                                    0.0,
                                    Stroke::new(1.0_f32, colors::border()),
                                    StrokeKind::Outside,
                                );
                            }
                            response
                        });
                        // Page courante = celle qui occupe le haut de la vue ; la dernière dès qu'on est en bas.
                        let offset = output.state.offset.y;
                        let max_offset = (output.content_size.y - output.inner_rect.height()).max(0.0);
                        let current = if offset >= max_offset - 1.0 && max_offset > 0.0 {
                            tops.len() - 1
                        } else {
                            let probe = offset + output.inner_rect.height() * 0.35;
                            tops.iter().rposition(|top| *top <= probe).unwrap_or(0)
                        };
                        // La page courante ne suit le défilement que si l'utilisateur a réellement
                        // fait défiler : sinon une page choisie (vignette, flèches) qui ne peut pas
                        // monter en haut de la vue (fin de document) serait aussitôt remplacée.
                        if !jump && (offset - last_offset).abs() > 0.5 {
                            app.page_index = current;
                        }
                        ui.data_mut(|d| d.insert_temp(sync_key, (app.page_index, offset, zoom)));
                        let response = output.inner;
                        if response.double_clicked() {
                            app.preview_zoom = if app.preview_zoom > 1.01 { 1.0 } else { 2.0 };
                        }
                        if response.hovered() {
                            let (zoom_delta, ctrl_scroll) = ui.input(|i| (i.zoom_delta(), if i.modifiers.ctrl { i.raw_scroll_delta.y } else { 0.0 }));
                            let factor = if (zoom_delta - 1.0).abs() > 0.001 { zoom_delta } else if ctrl_scroll != 0.0 { 1.0 + ctrl_scroll * 0.002 } else { 1.0 };
                            if (factor - 1.0).abs() > 0.0001 {
                                app.preview_zoom = (app.preview_zoom * factor).clamp(whole_page, 4.0);
                            }
                        }
                        response.on_hover_cursor(egui::CursorIcon::Grab);
                        if !focus {
                        space(ui, 12.0);
                        if !doc.pages[index].ocr.trim().is_empty() {
                            let text = doc.pages[index]
                                .ocr
                                .lines()
                                .take(2)
                                .collect::<Vec<_>>()
                                .join(" ");
                            ui.horizontal_wrapped(|ui| {
                                label(ui, t!("Text detected"), 10.5, colors::green());
                                label(ui, truncate(&text, 100), 10.5, colors::muted());
                            });
                        } else {
                            muted(ui, t!("No text detected · run OCR recognition"));
                        }
                        }
            },
        );
    });
    if focus {
        return;
    }
    space(ui, 8.0);
    line(ui);
    space(ui, 9.0);
    ui.horizontal(|ui| {
        if outline(ui, t!("←  Previous")).clicked() {
            app.page_index = app.page_index.saturating_sub(1);
        }
        ui.add_space(7.0);
        label(
            ui,
            format!("{} / {}", index + 1, doc.pages.len()),
            12.5,
            colors::text(),
        );
        ui.add_space(7.0);
        if outline(ui, t!("Next  →")).clicked() {
            app.page_index = (app.page_index + 1).min(doc.pages.len() - 1);
        }
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if outline(ui, t!("Actions"))
                .on_hover_text(t!("Delete the document"))
                .clicked()
            {
                app.delete_page_modal = false;
                app.delete_modal = true;
            }
            if primary(ui, t!("Edit the page"), true).clicked() {
                app.editor = true;
            }
            if subtle(ui, t!("[ ]  Full screen"))
                .on_hover_text(t!("Document only, on the whole screen (F11; Esc to exit)"))
                .clicked()
            {
                app.fullscreen = !app.fullscreen;
            }
        });
    });
}

fn empty_document(ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(170.0);
        label(ui, "Papier", 48.0, colors::primary());
        space(ui, 16.0);
        heading(ui, t!("Welcome to Papier"), 27.0);
        space(ui, 10.0);
        muted(ui, t!("Create your first document to start filing."));
    });
}
fn empty_pages(ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        space(ui, 140.0);
        label(ui, t!("Document"), 48.0, colors::muted());
        space(ui, 14.0);
        heading(ui, t!("This document is still empty"), 20.0);
        space(ui, 8.0);
        muted(
            ui,
            t!("Use “Scan” or the + button to add pages."),
        );
    });
}

/// Hauteur / largeur d'une page telle qu'affichée (rotation et recadrage compris),
/// calculée sans décoder l'image.
fn page_ratio(page: &crate::model::Page) -> Option<f32> {
    if page.width == 0 || page.height == 0 {
        return None;
    }
    let (w, h) = match page.rotation.rem_euclid(360) {
        90 | 270 => (page.height as f32, page.width as f32),
        _ => (page.width as f32, page.height as f32),
    };
    let crop = page.crop;
    let cw = (crop[2].clamp(0.05, 1.0) - crop[0]).max(0.01) * w;
    let ch = (crop[3].clamp(0.05, 1.0) - crop[1]).max(0.01) * h;
    Some(ch / cw)
}

/// Colonne des pages : largeur d'une vignette, hauteurs limites du cadre et
/// marge (le liseré) entre le cadre et l'image.
const RAIL_THUMB_WIDTH: f32 = 128.0;
const RAIL_THUMB_HEIGHTS: std::ops::RangeInclusive<f32> = 44.0..=180.0;
const RAIL_THUMB_MARGIN: f32 = 2.0;

/// Taille du cadre d'une vignette pour une page de ce rapport hauteur / largeur :
/// toujours toute la largeur, et la hauteur de la page. Une page plus haute
/// qu'une feuille A4 (ticket de caisse…) est rognée en bas par `fill_width`.
fn rail_thumb_size(ratio: f32) -> Vec2 {
    let image = (RAIL_THUMB_WIDTH - 2.0 * RAIL_THUMB_MARGIN) * ratio;
    let height = (image + 2.0 * RAIL_THUMB_MARGIN).clamp(*RAIL_THUMB_HEIGHTS.start(), *RAIL_THUMB_HEIGHTS.end());
    Vec2::new(RAIL_THUMB_WIDTH, height)
}

/// Taille à demander à `thumbs`, qui limite la hauteur à deux fois cette valeur :
/// une page très haute doit garder assez de largeur pour rester nette.
fn rail_thumb_pixels(ratio: f32) -> u32 {
    ((90.0 * ratio).ceil() as u32).clamp(180, crate::thumbs::DISK_CACHE_MAX)
}

/// Image de `w` × `h` posée sur toute la largeur de `area` : si elle est trop
/// haute, seul le haut est montré ; si elle est moins haute, elle est centrée.
/// Renvoie l'emplacement et la partie de la texture à dessiner.
fn fill_width(area: Rect, w: f32, h: f32) -> (Rect, Rect) {
    let full = area.width() * h.max(1.0) / w.max(1.0);
    let shown = full.min(area.height());
    let top = area.top() + (area.height() - shown) / 2.0;
    (
        Rect::from_min_size(egui::pos2(area.left(), top), Vec2::new(area.width(), shown)),
        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, shown / full)),
    )
}

fn page_texture(
    app: &mut Papier,
    doc: &Document,
    index: usize,
    ctx: &egui::Context,
    max: u32,
) -> Option<egui::TextureHandle> {
    let page = doc.pages.get(index)?;
    let key = format!("{}-{}-{:?}-{}", page.id, page.rotation, page.crop, max);
    if let Some(texture) = app.textures.get(&key) {
        return Some(texture.clone());
    }
    if app.thumb_failed.contains(&key) {
        return None;
    }
    // Décoder une page pleine résolution prend du temps : c'est confié aux fils
    // d'arrière-plan (avec cache disque pour les petites vignettes). La texture
    // apparaît dès qu'elle est prête ; l'interface reste fluide entre-temps.
    let _ = ctx;
    if app.thumb_pending.insert(key.clone()) {
        let request = crate::thumbs::Request {
            key: key.clone(),
            source: app.root().join("pages").join(&page.image),
            cache_dir: app.root().join(crate::thumbs::FOLDER),
            page: page.clone(),
            max,
        };
        if !app.thumbnailer.request(request) {
            app.thumb_pending.remove(&key);
            app.thumb_failed.insert(key);
        }
    }
    None
}

fn editor(app: &mut Papier, ui: &mut egui::Ui) {
    let Some(doc) = app.selected_doc().cloned() else {
        return;
    };
    app.page_index = app.page_index.min(doc.pages.len().saturating_sub(1));
    if doc.pages.is_empty() {
        app.editor = false;
        return;
    }
    let index = app.page_index;
    ui.horizontal(|ui| {
        if outline(ui, t!("←  Back to the document")).clicked() {
            app.editor = false;
        }
        ui.add_space(14.0);
        heading(ui, t!("Edit the page"), 25.0);
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if primary(ui, t!("Done"), true).clicked() {
                app.editor = false;
            }
        });
    });
    space(ui, 10.0);
    muted(ui, t!("Changes are saved on this device. The original page stays in your working folder."));
    space(ui, 22.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width(215.0);
            heading(ui, t!("Page tools"), 15.0);
            space(ui, 18.0);
            if primary(ui, t!("Rotate right"), true).clicked() {
                rotate(app, 90);
            }
            if outline(ui, t!("Rotate left")).clicked() {
                rotate(app, 270);
            }
            space(ui, 20.0);
            label(ui, t!("CROP THE PAGE"), 10.0, colors::muted());
            space(ui, 6.0);
            muted(
                ui,
                t!("Set the edges to keep, as a percentage of the page."),
            );
            space(ui, 8.0);
            if primary(ui, t!("Crop the white margins"), true)
                .on_hover_text(t!("Detects and removes the white edges of the scan on this page"))
                .clicked()
            {
                auto_crop(app, &[index]);
            }
            if doc.pages.len() > 1
                && outline(ui, t!("Crop all pages")).on_hover_text(t!("Same treatment on every page of the document")).clicked()
            {
                auto_crop(app, &(0..doc.pages.len()).collect::<Vec<_>>());
            }
            space(ui, 6.0);
            let mut crop_changed = false;
            for (name, i) in [(t!("Left"), 0), (t!("Top"), 1), (t!("Right"), 2), (t!("Bottom"), 3)] {
                space(ui, 8.0);
                ui.horizontal(|ui| {
                    label(ui, name, 12.0, colors::text());
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if let Some(p) = app.selected_doc_mut().and_then(|d| d.pages.get_mut(index))
                        {
                            let mut value = (p.crop[i] * 100.0) as i32;
                            if ui
                                .add(egui::DragValue::new(&mut value).range(if i < 2 { 0..=95 } else { 5..=100 }).suffix(" %"))
                                .changed()
                            {
                                p.crop[i] = (value as f32 / 100.0).clamp(0.0, 1.0);
                                if i < 2 {
                                    p.crop[i] = p.crop[i].min(p.crop[i + 2] - 0.05);
                                } else {
                                    p.crop[i] = p.crop[i].max(p.crop[i - 2] + 0.05);
                                }
                                p.crop[i] = p.crop[i].clamp(0.0, 1.0);
                                crop_changed = true;
                            }
                        }
                    });
                });
            }
            if crop_changed {
                if let Some(id) = app.selected_doc().and_then(|d| d.pages.get(index)).map(|p| p.id.clone()) {
                    app.invalidate(&id);
                }
                app.persist_selected();
            }
            space(ui, 12.0);
            if outline(ui, t!("Reset the cropping")).clicked() {
                if let Some(id) = app
                    .selected_doc_mut()
                    .and_then(|d| d.pages.get_mut(index))
                    .map(|p| {
                        p.crop = [0.0, 0.0, 1.0, 1.0];
                        p.id.clone()
                    })
                {
                    app.invalidate(&id);
                    app.persist_selected();
                }
            }
            space(ui, 28.0);
            line(ui);
            space(ui, 18.0);
            if outline(ui, t!("Delete this page")).clicked() {
                app.delete_page_modal = true;
                app.delete_modal = true;
            }
            space(ui, 10.0);
            muted(
                ui,
                t!("You can also edit the recognized text from the document view."),
            );
        });
        ui.add_space(38.0);
        ui.vertical_centered(|ui| {
            // On montre la page entière (sans rognage) et le cadre à conserver par-dessus.
            let mut plain = doc.clone();
            if let Some(page) = plain.pages.get_mut(index) {
                page.crop = [0.0, 0.0, 1.0, 1.0];
            }
            if let Some(texture) = page_texture(app, &plain, index, ui.ctx(), 1400) {
                let width = (ui.available_width() - 60.0).min(620.0);
                let ratio = texture.size()[1] as f32 / texture.size()[0] as f32;
                let height = (width * ratio).min((ui.available_height() - 50.0).clamp(200.0, 720.0));
                // Marge de prise autour de la page : les poignées posées sur un bord restent
                // entièrement visibles et faciles à attraper.
                let grip = 16.0;
                let (area, response) = ui.allocate_exact_size(
                    Vec2::new(height / ratio, height) + Vec2::splat(grip * 2.0),
                    Sense::click_and_drag(),
                );
                let rect = area.shrink(grip);
                egui::Image::new(&texture)
                    .fit_to_exact_size(rect.size())
                    .paint_at(ui, rect);
                crop_canvas(app, ui, rect, area, &response, index);
                space(ui, 8.0);
                muted(ui, t!("Drag an edge or a corner of the frame, move it, or draw a new frame on the page."));
            }
        });
    });
}
fn rotate(app: &mut Papier, amount: i32) {
    let index = app.page_index;
    if let Some(id) = app
        .selected_doc_mut()
        .and_then(|d| d.pages.get_mut(index))
        .map(|page| {
            page.rotation = (page.rotation + amount).rem_euclid(360);
            page.crop = [0.0, 0.0, 1.0, 1.0];
            page.id.clone()
        })
    {
        app.invalidate(&id);
        app.persist_selected();
    }
}

fn ocr_view(app: &mut Papier, ui: &mut egui::Ui) {
    let Some(doc) = app.selected_doc().cloned() else {
        return;
    };
    if doc.pages.is_empty() {
        app.ocr_view = false;
        return;
    }
    let index = app.page_index.min(doc.pages.len() - 1);
    app.page_index = index;
    ui.horizontal(|ui| {
        if outline(ui, t!("←  Back to the document")).clicked() {
            app.ocr_view = false;
        }
        heading(ui, t!("Recognized text"), 25.0);
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if primary(ui, t!("Re-read this page"), true).clicked() {
                app.spawn_ocr(true);
            }
        });
    });
    space(ui, 10.0);
    muted(ui, t!("Correct the text if needed. It will be used by the search and by the PDF export with text."));
    space(ui, 20.0);
    // L'image et le texte défilent chacun dans la hauteur restante de la fenêtre.
    let body_height = ui.available_height().max(200.0);
    let left_width = ((ui.available_width() - 22.0) * 0.48).max(150.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(left_width, body_height),
            egui::Layout::top_down(Align::Center),
            |ui| {
                ui.set_width(left_width);
                ui.set_height(body_height);
                egui::ScrollArea::vertical()
                    .id_salt(("ocr_image", &doc.id, index))
                    .auto_shrink([false, false])
                    .max_height(body_height)
                    .show(ui, |ui| {
                        if let Some(texture) = page_texture(app, &doc, index, ui.ctx(), 1400) {
                            // Marge pour la barre de défilement.
                            let width = (left_width - 16.0).max(100.0);
                            let ratio = texture.size()[1] as f32 / texture.size()[0].max(1) as f32;
                            ui.add(
                                egui::Image::new(&texture)
                                    .fit_to_exact_size(Vec2::new(width, width * ratio))
                                    .corner_radius(3),
                            );
                        }
                    });
            },
        );
        ui.add_space(22.0);
        let right_width = ui.available_width();
        ui.allocate_ui_with_layout(
            Vec2::new(right_width, body_height),
            egui::Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_width(right_width);
                heading(ui, &t!("Page {number}", number = index + 1), 16.0);
                space(ui, 10.0);
                // Place gardée sous le texte pour le compteur de caractères.
                let text_height = (body_height - 75.0).max(120.0);
                let mut changed = false;
                let mut characters = 0;
                if let Some(page) = app.selected_doc_mut().and_then(|d| d.pages.get_mut(index)) {
                    egui::ScrollArea::vertical()
                        .id_salt(("ocr_text", &doc.id, index))
                        .auto_shrink([false, false])
                        .max_height(text_height)
                        .show(ui, |ui| {
                            // Assez de lignes pour remplir la zone même quand le texte est court.
                            let rows = ((text_height - 12.0) / 17.0).floor().max(4.0) as usize;
                            let response = ui.add(
                                egui::TextEdit::multiline(&mut page.ocr)
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(rows)
                                    .font(FontId::monospace(13.0)),
                            );
                            changed = response.changed();
                        });
                    characters = page.ocr.chars().count();
                }
                if changed {
                    app.persist_selected();
                }
                space(ui, 10.0);
                muted(
                    ui,
                    t!(
                        "{count} characters · {language}",
                        count = characters,
                        language = ocr_language_name(app.ocr_language).to_lowercase()
                    ),
                );
            },
        );
    });
}

fn modals(app: &mut Papier, ctx: &egui::Context) {
    // Fenêtres de choix fermées : filtre et renommage oubliés.
    if !app.tag_modal && app.collection_target.is_none() {
        app.choice_filter.clear();
        app.choice_rename = None;
    }
    date_editor_window(app, ctx);
    if app.new_document_modal {
        let mut open = true;
        dialog(ctx, t!("New document"), &mut open, |ui| {
            muted(ui, t!("Give your new document a name."));
            space(ui, 18.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.new_document_name).desired_width(f32::INFINITY),
            );
            space(ui, 20.0);
            ui.horizontal(|ui| {
                if primary(
                    ui,
                    t!("Create the document"),
                    !app.new_document_name.trim().is_empty(),
                )
                .clicked()
                {
                    match app.store.new_document(app.new_document_name.trim()) {
                        Ok(doc) => {
                            app.selected = Some(doc.id.clone());
                            app.documents.insert(0, doc);
                            app.new_document_modal = false;
                            app.page_index = 0;
                        }
                        Err(e) => app.notify(e.to_string(), true),
                    }
                }
            });
        });
        if !open {
            app.new_document_modal = false;
        }
    }
    if app.tag_modal {
        let mut open = true;
        // Sélection multiple : la fenêtre agit sur tous les documents choisis.
        let ids = app.selected.clone().map(|id| selection_for(app, &id)).unwrap_or_default();
        let many = ids.len() > 1;
        let title = if many { t!("Tags of {count} documents", count = ids.len()) } else { t!("Tags of the document").to_string() };
        dialog(ctx, &title, &mut open, |ui| {
            muted(
                ui,
                if many {
                    t!("Click a tag to add it to all the chosen documents (or to remove it if they all have it). ✓ all, – some.")
                } else {
                    t!("Click a tag to add or remove it.")
                },
            );
            space(ui, 10.0);
            let enter = choice_filter_field(app, ui, t!("Type the first letters to filter the tags"));
            space(ui, 8.0);
            let tags: Vec<crate::model::Tag> = app.tags.iter().filter(|t| name_matches(&t.name, &app.choice_filter)).cloned().collect();
            if tags.is_empty() && !app.tags.is_empty() {
                muted(ui, t!("No tag starts with these letters: create it below."));
            }
            let only = (enter && tags.len() == 1).then(|| tags[0].id.clone());
            for tag in tags {
                if choice_rename_row(app, ui, &tag.id, true) {
                    continue;
                }
                let count = app
                    .documents
                    .iter()
                    .filter(|d| ids.contains(&d.id) && d.tags.iter().any(|t| t.id == tag.id))
                    .count();
                let attached = count == ids.len() && count > 0;
                let text = format!("{}  {}", membership_mark(count, ids.len()), tag.name);
                let color = tag_color(&tag);
                let response = ui
                    .add(
                        egui::Button::new(egui::RichText::new(text).color(color).size(13.0))
                            .fill(if attached {
                                color.gamma_multiply(0.12)
                            } else {
                                Color32::TRANSPARENT
                            })
                            .min_size(Vec2::new(ui.available_width(), 34.0)),
                    )
                    .on_hover_text(t!("Double-click to rename. Right-click: rename, convert, delete."));
                tag_context_menu(app, &response, &tag);
                // Double-clic : les deux clics se compensent, puis renommage sur place.
                if response.double_clicked() {
                    app.choice_rename = Some((tag.id.clone(), tag.name.clone()));
                }
                if response.clicked() || only.as_deref() == Some(tag.id.as_str()) {
                    if many {
                        app.set_tag_on(&ids, &tag, !attached);
                    } else if let Some(doc) = app.selected_doc_mut() {
                        if attached {
                            doc.tags.retain(|t| t.id != tag.id)
                        } else {
                            doc.tags.push(tag.clone())
                        }
                        app.persist_selected();
                    }
                }
            }
            space(ui, 18.0);
            line(ui);
            space(ui, 15.0);
            label(ui, t!("NEW TAG"), 10.0, colors::muted());
            space(ui, 10.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.tag_draft)
                    .hint_text(t!("Tag name"))
                    .desired_width(f32::INFINITY),
            );
            space(ui, 12.0);
            ui.horizontal(|ui| {
                for (i, color) in PALETTE.iter().enumerate() {
                    let selected = app.tag_color == i;
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::new(27.0, 27.0), Sense::click());
                    ui.painter().circle(
                        rect.center(),
                        if selected { 10.0 } else { 8.0 },
                        hex(color),
                        if selected {
                            Stroke::new(2.0_f32, colors::text())
                        } else {
                            Stroke::NONE
                        },
                    );
                    if response.clicked() {
                        app.tag_color = i;
                    }
                }
            });
            space(ui, 20.0);
            if primary(ui, t!("Create and add"), !app.tag_draft.trim().is_empty()).clicked() {
                let name = app.tag_draft.trim().to_string();
                match app.store.create_tag(&name, PALETTE[app.tag_color]) {
                    Ok(tag) => {
                        if many {
                            app.set_tag_on(&ids, &tag, true);
                        } else if let Some(doc) = app.selected_doc_mut() {
                            if !doc.tags.iter().any(|t| t.id == tag.id) {
                                doc.tags.push(tag);
                            }
                            app.persist_selected();
                        }
                        app.tags = app.store.all_tags().unwrap_or_default();
                        app.tag_draft.clear();
                    }
                    Err(e) => app.notify(e.to_string(), true),
                }
            }
        });
        if !open {
            app.tag_modal = false;
            app.choice_filter.clear();
            app.choice_rename = None;
        }
    }
    if app.scan_modal {
        let mut open = true;
        let mut report = false;
        dialog(ctx, t!("Scan a document"), &mut open, |ui| {
            ui.set_min_width(500.0);
            muted(
                ui,
                t!("Scan one or more pages with your Windows scanner."),
            );
            space(ui, 22.0);
            label(ui, t!("SCANNER"), 10.0, colors::muted());
            space(ui, 7.0);
            if app.scanners.is_empty() {
                Frame::NONE.fill(colors::background()).corner_radius(6).inner_margin(14).show(ui,|ui|{ui.horizontal(|ui|{if app.scanner_checking{ui.spinner();muted(ui,t!("Looking for Windows scanners…"));}else{label(ui,"i",14.0,colors::primary());muted(ui,t!("No Windows scanner detected. Check the connection and the driver."));}});});
            } else {
                let selected = app
                    .scanners
                    .get(app.selected_scanner)
                    .map(|d| d.name.clone())
                    .unwrap_or_default();
                let previous_scanner = app.selected_scanner;
                egui::ComboBox::from_id_salt("scanner")
                    .selected_text(selected)
                    .width(448.0)
                    .show_ui(ui, |ui| {
                        for (i, device) in app.scanners.iter().enumerate() {
                            ui.selectable_value(&mut app.selected_scanner, i, &device.name);
                        }
                    });
                if app.selected_scanner != previous_scanner {
                    app.match_scan_source();
                    app.remember_scanner();
                }
            }
            let active_title = app.selected_doc().map(|d| d.title.clone());
            if let Some(title) = active_title {
                space(ui, 18.0);
                label(ui, t!("DESTINATION"), 10.0, colors::muted());
                space(ui, 7.0);
                ui.radio_value(&mut app.scan_append, false, t!("New document"));
                ui.radio_value(
                    &mut app.scan_append,
                    true,
                    t!("Add to the active document “{title}”", title = title),
                );
            } else {
                app.scan_append = false;
            }
            space(ui, 18.0);
            label(ui, t!("SOURCE"), 10.0, colors::muted());
            space(ui, 7.0);
            ui.horizontal(|ui| {
                if app
                    .scanners
                    .get(app.selected_scanner)
                    .map(|device| device.flatbed)
                    .unwrap_or(true)
                {
                    ui.radio_value(
                        &mut app.scan_source,
                        ScanSource::Flatbed,
                        t!("Flatbed (one page)"),
                    );
                }
                if app
                    .scanners
                    .get(app.selected_scanner)
                    .map(|device| device.feeder)
                    .unwrap_or(false)
                {
                    ui.radio_value(
                        &mut app.scan_source,
                        ScanSource::Feeder,
                        t!("Feeder (several pages)"),
                    );
                }
            });
            space(ui, 18.0);
            ui.horizontal(|ui| {
                if outline(ui, t!("Refresh the list")).clicked() {
                    app.discover_scanners();
                }
                ui.add_space(12.0);
                if primary(
                    ui,
                    t!("Start scanning"),
                    !app.scanners.is_empty() && !matches!(app.work, Work::Scanning(_)),
                )
                .clicked()
                {
                    app.start_scan();
                }
            });
            if let Some(error) = app.scanner_error.clone() {
                space(ui, 14.0);
                ui.colored_label(colors::primary_dark(), error);
                space(ui, 4.0);
                if subtle(ui, t!("Report this problem…")).clicked() {
                    report = true;
                }
            } else if app.scanners.is_empty() && !app.scanner_checking {
                space(ui, 10.0);
                if subtle(ui, t!("My scanner is not in the list: report it…")).clicked() {
                    // Les étapes de la détection vont dans le rapport.
                    crate::report::scan_failed("No scanner detected");
                    report = true;
                }
            }
            space(ui, 16.0);
            if outline(ui, t!("Open the Windows Scan app")).clicked() {
                #[cfg(target_os = "windows")]
                if let Err(error) = std::process::Command::new("explorer.exe")
                    .arg("ms-scan:")
                    .spawn()
                {
                    app.scanner_error = Some(t!(
                        "Could not open the Windows Scan app: {error}",
                        error = error
                    ));
                }
            }
            space(ui, 10.0);
            muted(ui, t!("You can scan in Microsoft's Windows Scan app, then drag the saved file into the Papier window to import it."));
            space(ui, 16.0);
            muted(
                ui,
                t!("Windows scanner · modern WinRT API first, WIA only as a fallback."),
            );
        });
        if !open {
            app.scan_modal = false;
        }
        if report {
            app.open_report(false);
        }
    }
    if app.export_modal {
        let mut open = true;
        dialog(ctx, t!("Export the document"), &mut open, |ui| {
            heading(ui, t!("A PDF ready to share"), 18.0);
            space(ui, 14.0);
            muted(ui, t!("All pages will be exported in their current order, with rotations and cropping applied."));
            space(ui, 17.0);
            ui.checkbox(
                &mut app.export_searchable,
                t!("Include an OCR text layer for searching"),
            );
            space(ui, 22.0);
            ui.horizontal(|ui| {
                if primary(
                    ui,
                    t!("Choose the location and export"),
                    app.selected_doc()
                        .map(|d| !d.pages.is_empty())
                        .unwrap_or(false),
                )
                .clicked()
                {
                    app.export_modal = false;
                    app.export_pdf();
                }
            });
        });
        if !open {
            app.export_modal = false;
        }
    }
    if app.settings_modal {
        let mut open = true;
        let mut regenerate_titles = false;
        let mut repair_pdf = false;
        let mut storage_action: Option<&'static str> = None;
        dialog_with_footer(ctx, t!("Preferences"), &mut open, |ui| {
            interface_language_settings(app, ui);
            space(ui, 22.0);
            appearance_settings(app, ui);
            space(ui, 20.0);
            line(ui);
            space(ui, 16.0);
            heading(ui, t!("Document storage"), 17.0);
            space(ui, 10.0);
            muted(ui, t!("The database, the pages and the imported original files are stored in this folder."));
            space(ui, 10.0);
            let root = app.root().to_path_buf();
            ui.add(
                egui::Label::new(
                    egui::RichText::new(root.to_string_lossy()).size(13.0).color(colors::text()).monospace(),
                )
                .selectable(true)
                .wrap(),
            );
            if let Some(warning) = crate::storage::synced_folder_warning(&root) {
                space(ui, 6.0);
                label(ui, warning, 12.0, colors::warning());
            }
            space(ui, 10.0);
            ui.horizontal(|ui| {
                if outline(ui, t!("Open the folder")).clicked() {
                    storage_action = Some("ouvrir");
                }
                if outline(ui, t!("Move to…"))
                    .on_hover_text(t!("Copy the database to another folder, check the copy, then use it"))
                    .clicked()
                {
                    storage_action = Some("deplacer");
                }
                if outline(ui, t!("Open another database…"))
                    .on_hover_text(t!("Use a Papier database already present in another folder"))
                    .clicked()
                {
                    storage_action = Some("autre");
                }
            });
            if let Some(target) = app.storage_move_target.clone() {
                space(ui, 12.0);
                label(ui, t!("New folder: {folder}", folder = target.display()), 12.5, colors::text());
                space(ui, 4.0);
                muted(ui, t!(
                    "{count} document(s) will be copied and checked, then Papier will restart from this folder. The old folder is kept as is: you will delete it yourself after checking.",
                    count = app.documents.len()
                ));
                if let Some(warning) = crate::storage::synced_folder_warning(&target) {
                    space(ui, 4.0);
                    label(ui, warning, 12.0, colors::warning());
                }
                space(ui, 8.0);
                ui.horizontal(|ui| {
                    if primary(ui, t!("Copy and use this folder"), true).clicked() {
                        storage_action = Some("confirmer-deplacement");
                    }
                    if outline(ui, t!("Cancel")).clicked() {
                        storage_action = Some("annuler");
                    }
                });
            }
            if let Some(target) = app.storage_switch_target.clone() {
                space(ui, 12.0);
                label(ui, t!("Database found: {folder}", folder = target.display()), 12.5, colors::text());
                space(ui, 4.0);
                muted(ui, t!("Papier will restart on this database. The current database is not modified."));
                space(ui, 8.0);
                ui.horizontal(|ui| {
                    if primary(ui, t!("Use this database"), true).clicked() {
                        storage_action = Some("confirmer-autre");
                    }
                    if outline(ui, t!("Cancel")).clicked() {
                        storage_action = Some("annuler");
                    }
                });
            }
            if let Some(error) = &app.storage_error {
                space(ui, 10.0);
                label(ui, error.clone(), 12.0, colors::error());
            }
            space(ui, 20.0);
            line(ui);
            space(ui, 16.0);
            reference_settings(app, ui, &mut storage_action);
            space(ui, 20.0);
            line(ui);
            space(ui, 16.0);
            nas_settings(app, ui, &mut storage_action);
            space(ui, 20.0);
            line(ui);
            space(ui, 16.0);
            heading(ui, t!("Text recognition (OCR)"), 17.0);
            space(ui, 12.0);
            muted(ui, t!("Languages used for new recognitions."));
            space(ui, 10.0);
            let language_before = app.ocr_language;
            egui::ComboBox::from_id_salt("lang")
                .selected_text(ocr_language_name(app.ocr_language))
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut app.ocr_language,
                        crate::model::OcrLanguage::FrenchAndEnglish,
                        ocr_language_name(crate::model::OcrLanguage::FrenchAndEnglish),
                    );
                    ui.selectable_value(
                        &mut app.ocr_language,
                        crate::model::OcrLanguage::French,
                        ocr_language_name(crate::model::OcrLanguage::French),
                    );
                    ui.selectable_value(
                        &mut app.ocr_language,
                        crate::model::OcrLanguage::English,
                        ocr_language_name(crate::model::OcrLanguage::English),
                    );
                });
            if app.ocr_language != language_before {
                app.check_ocr_engines();
            }
            space(ui, 16.0);
            ocr_engine_settings(app, ui);
            space(ui, 10.0);
            muted(ui, t!("The text is processed locally, without any online service."));
            space(ui, 20.0);
            line(ui);
            space(ui, 16.0);
            duplicate_settings(app, ui);
            space(ui, 20.0);
            line(ui);
            space(ui, 16.0);
            originals_settings(app, ui);
            space(ui, 20.0);
            line(ui);
            space(ui, 16.0);
            heading(ui, t!("Deadline reminders"), 17.0);
            space(ui, 10.0);
            muted(ui, t!("When you open your session on this computer, a small window lists the deadlines coming up or passed. With nothing to report, nothing is shown, and nothing keeps running in the background."));
            space(ui, 10.0);
            startup_reminders_checkbox(app, ui);
            space(ui, 20.0);
            line(ui);
            space(ui, 16.0);
            heading(ui, t!("Paperwork library"), 17.0);
            space(ui, 10.0);
            muted(ui, t!("Import the pages, the existing text, the PDFs and the tags. The Paperwork folder is never modified."));
            space(ui, 10.0);
            ui.horizontal(|ui| {
                if primary(ui, t!("Import a Paperwork library"), app.paperwork_progress.is_none()).clicked() {
                    app.start_paperwork_import();
                }
                if app.paperwork_progress.is_some() && outline(ui, t!("Cancel")).clicked() {
                    app.cancel_paperwork_import();
                }
            });
            if let Some((done, total)) = app.paperwork_progress {
                space(ui, 10.0);
                progress_bar(ui, done, total, "");
                if let Some(current) = &app.paperwork_current {
                    muted(ui, t!("Current folder: {folder}", folder = current));
                }
            }
            if let Some(summary) = &app.paperwork_summary {
                space(ui, 8.0);
                muted(ui, summary.clone());
            }
            space(ui, 20.0);
            line(ui);
            space(ui, 16.0);
            heading(ui, t!("OCR re-reading"), 17.0);
            space(ui, 10.0);
            muted(ui, t!("Re-reads the copies of your pages with the engine shown above. A new text replaces the old one only if it contains more letters and digits."));
            space(ui, 10.0);
            muted(ui, t!("Each improvement is saved immediately. The Paperwork originals are never modified."));
            space(ui, 14.0);
            if primary(
                ui,
                t!("Re-read all the documents imported from Paperwork"),
                app.ocr_reread_progress.is_none(),
            ).clicked() {
                app.start_ocr_reread(crate::RereadScope::Paperwork);
            }
            if let Some(summary) = &app.ocr_reread_summary {
                space(ui, 10.0);
                muted(ui, summary.clone());
            }
            space(ui, 12.0);
            if outline(ui, t!("Regenerate the titles of imported documents")).clicked() {
                regenerate_titles = true;
            }
            space(ui, 10.0);
            muted(ui, t!("The titles you changed by hand are kept."));
            space(ui, 12.0);
            if outline(ui, t!("Repair the text of imported PDFs")).clicked() {
                repair_pdf = true;
            }
            space(ui, 10.0);
            muted(ui, t!("Older versions put all the text of a PDF on its page 1. Each page gets back its own text, read from the original PDF that was kept."));
            space(ui, 20.0);
            line(ui);
            space(ui, 16.0);
            heading(ui, t!("Updates"), 17.0);
            space(ui, 10.0);
            muted(ui, t!("Installed version: {version}", version = crate::update::current_version()));
            space(ui, 10.0);
            ui.horizontal(|ui| {
                if ui
                    .add(egui::widgets::Button::selectable(
                        app.check_updates,
                        t!("Check at startup"),
                    ))
                    .clicked()
                {
                    app.toggle_check_updates();
                }
                if outline(ui, t!("Check now")).clicked() {
                    app.skipped_version = None;
                    app.start_update_check(true);
                    app.notify(t!("Looking for a new version…"), false);
                }
            });
            space(ui, 8.0);
            muted(ui, t!("Papier only queries the project's GitHub page. Each update is signed and checked before installation."));
            space(ui, 16.0);
        }, |_| {});
        match storage_action {
            Some("ouvrir") => app.open_storage_folder(),
            Some("deplacer") => app.choose_storage_move(),
            Some("autre") => app.choose_existing_library(),
            Some("confirmer-deplacement") => app.start_storage_move(),
            Some("confirmer-autre") => app.switch_library(),
            Some("annuler") => {
                app.storage_move_target = None;
                app.storage_switch_target = None;
                app.reference_recover_confirm = None;
                app.reference_trash_confirm = None;
                app.nas.recover_confirm = false;
                app.nas.trash_confirm = None;
            }
            Some("nas-formulaire") => app.edit_nas(),
            Some("telephone") => app.open_phone_codes(),
            Some("nas-connecter") => app.connect_nas(),
            Some("nas-abandonner") => app.nas.draft = None,
            Some("nas-sync") => {
                app.nas.error = None;
                app.nas_command(crate::reference::Command::Now);
            }
            Some("nas-retirer") => app.disable_nas(),
            Some("nas-forcer") => app.nas_command(crate::reference::Command::ForcePush),
            Some("nas-sauvegarder") => {
                app.nas.backup_asked = true;
                app.nas_command(crate::reference::Command::BackupNow);
            }
            Some("nas-demande") => app.nas.recover_confirm = true,
            Some("nas-recuperer") => app.recover_reference(false, true),
            Some("nas-confirmer") => {
                let other = matches!(app.nas.status, crate::reference::Status::Foreign | crate::reference::Status::Error(_));
                app.recover_reference(other, true);
            }
            Some("nas-corbeille") => app.empty_nas_trash(false),
            Some("nas-corbeille-ok") => app.empty_nas_trash(true),
            Some("ref-choisir") => app.choose_reference(),
            Some("ref-sync") => {
                app.reference_error = None;
                app.reference_command(crate::reference::Command::Now);
            }
            Some("ref-retirer") => app.disable_reference(),
            Some("ref-forcer") => app.reference_command(crate::reference::Command::ForcePush),
            Some("ref-sauvegarder") => {
                app.reference_backup_asked = true;
                app.reference_command(crate::reference::Command::BackupNow);
            }
            Some("ref-recuperer") => app.recover_reference(false, false),
            Some("ref-demande") => {
                let other = matches!(
                    app.reference_status,
                    crate::reference::Status::Foreign | crate::reference::Status::Error(_)
                );
                app.reference_recover_confirm = Some(other);
            }
            Some("ref-corbeille") => app.ask_empty_reference_trash(),
            Some("ref-corbeille-ok") => app.empty_reference_trash(),
            Some("ref-confirmer") => {
                let other = app.reference_recover_confirm.unwrap_or(false);
                app.recover_reference(other, false);
            }
            _ => {}
        }
        if regenerate_titles {
            app.regenerate_paperwork_titles();
        }
        if repair_pdf {
            app.repair_pdf_texts();
        }
        if !open {
            app.persist_preferences();
            app.settings_modal = false;
            app.storage_move_target = None;
            app.storage_switch_target = None;
            app.reference_recover_confirm = None;
            app.nas.recover_confirm = false;
            app.nas.trash_confirm = None;
            // Saisie abandonnée, mot de passe compris (sauf essai en cours).
            if app.nas.draft.as_ref().is_some_and(|draft| !draft.connecting) {
                app.nas.draft = None;
            }
        }
    }
    if app.help_modal {
        let mut open = true;
        let mut report = false;
        let mut phone = false;
        dialog(ctx, t!("Welcome to Papier"), &mut open, |ui| {
            heading(ui, t!("Your papers, neatly filed."), 20.0);
            space(ui, 18.0);
            for (title, body) in [
                (
                    t!("1. Gather"),
                    t!("Import PDFs, images and Word, OpenDocument, RTF or text documents, or scan with your scanner. Each original file is kept."),
                ),
                (
                    t!("2. Find"),
                    t!("OCR makes the text of your pages searchable. Combine words, #tag, @collection, OR and -exclude, or open the advanced search. Save a search to find it again in one click."),
                ),
                (
                    t!("3. File"),
                    t!("Add colored tags, group your documents into collections (right-click), merge several of them and reorder the pages by dragging."),
                ),
                (
                    t!("4. Share"),
                    t!("Export as PDF or in the original format, or drag a document or a page out of Papier to drop it as a PDF. A selection, a collection or a saved search can be exported in a single PDF or a zip (right-click)."),
                ),
            ] {
                heading(ui, title, 14.0);
                space(ui, 5.0);
                muted(ui, body);
                space(ui, 13.0);
            }
            line(ui);
            space(ui, 12.0);
            muted(ui, t!("Your documents are saved on this computer. A reference copy on a NAS or an external drive can be synchronized and shared between two PCs (Preferences)."));
            space(ui, 14.0);
            ui.horizontal(|ui| {
                phone = outline(ui, t!("Papier on your phone…")).clicked();
                report = outline(ui, t!("Report a problem…")).clicked();
            });
            space(ui, 18.0);
            version_history(ui);
        });
        if !open {
            app.help_modal = false;
        }
        if report {
            app.open_report(false);
        }
        if phone {
            app.open_phone_codes();
        }
    }
    phone_window(app, ctx);
    if app.collection_target.is_some() {
        let mut open = true;
        dialog(ctx, t!("Collections of the document"), &mut open, |ui| document_collections(app, ui));
        if !open {
            app.collection_target = None;
        }
    }
    if app.collection_management {
        let mut open = true;
        dialog(ctx, t!("Manage collections"), &mut open, |ui| collection_management(app, ui));
        if !open {
            app.collection_management = false;
            app.collection_edit = None;
            app.collection_delete = None;
            app.collection_convert = None;
        }
    }
    if app.tag_management {
        let mut open = true;
        dialog(ctx, t!("Manage tags"), &mut open, |ui| tag_management(app, ui));
        if !open {
            app.tag_management = false;
            app.tag_edit = None;
            app.tag_delete = None;
            app.tag_convert = None;
        }
    }
    tag_ask_window(app, ctx);
    collection_ask_window(app, ctx);
    if !app.merge_order.is_empty() {
        merge_dialog(app, ctx);
    }
    if app.delete_modal {
        let mut open = true;
        let page_mode = app.delete_page_modal;
        let many = app.delete_many.clone();
        let many_title = t!("Delete {count} documents?", count = many.len());
        dialog(
            ctx,
            if page_mode {
                t!("Delete this page?")
            } else if !many.is_empty() {
                &many_title
            } else {
                t!("Delete this document?")
            },
            &mut open,
            |ui| {
                muted(
                    ui,
                    if page_mode {
                        t!("This page and its text will be removed from the document. This cannot be undone.")
                    } else {
                        {
                        if many.is_empty() {
                            t!("It goes to the trash with its pages, original files, tags and collections. You can restore it for 30 days; after that it is deleted permanently.")
                        } else {
                            t!("They go to the trash with their pages, original files, tags and collections. You can restore them for 30 days; after that they are deleted permanently.")
                        }
                    }
                    },
                );
                if !page_mode && !many.is_empty() {
                    space(ui, 8.0);
                    let titles: Vec<String> = app
                        .documents
                        .iter()
                        .filter(|d| many.contains(&d.id))
                        .take(6)
                        .map(|d| t!("“{title}”", title = truncate(&d.title, 50)))
                        .collect();
                    for title in titles {
                        label(ui, title, 12.5, colors::text());
                    }
                    if many.len() > 6 {
                        muted(ui, t!("… and {count} more", count = many.len() - 6));
                    }
                } else if let Some(doc) = app.selected_doc() {
                    space(ui, 8.0);
                    let text = if page_mode {
                        t!("Page {number} of {total} of “{title}”", number = app.page_index + 1, total = doc.pages.len(), title = truncate(&doc.title, 50))
                    } else {
                        t!("“{title}”", title = truncate(&doc.title, 60))
                    };
                    label(ui, text, 13.0, colors::text());
                }
                space(ui, 22.0);
                ui.horizontal(|ui| {
                    if outline(ui, t!("Cancel")).clicked() {
                        app.delete_modal = false;
                        app.delete_page_modal = false;
                        app.delete_many.clear();
                    }
                    if primary(ui, t!("Delete"), true).clicked() {
                        if page_mode {
                            let removed = {
                                let index = app.page_index;
                                app.selected_doc_mut().and_then(|doc| {
                                    if index < doc.pages.len() {
                                        Some(doc.pages.remove(index))
                                    } else {
                                        None
                                    }
                                })
                            };
                            if let Some(page) = removed {
                                let _ = std::fs::remove_file(
                                    app.root().join("pages").join(&page.image),
                                );
                                let _ = std::fs::remove_file(crate::words::path(app.root(), &page));
                                app.page_index = app.page_index.saturating_sub(1);
                                app.invalidate(&page.id);
                                app.persist_selected();
                            }
                            app.editor = false;
                        } else if !many.is_empty() {
                            app.trash_documents(&many);
                        } else if let Some(id) = app.selected.clone() {
                            app.trash_documents(&[id]);
                        }
                        app.delete_modal = false;
                        app.delete_page_modal = false;
                        app.delete_many.clear();
                    }
                });
            },
        );
        if !open {
            app.delete_modal = false;
            app.delete_page_modal = false;
            app.delete_many.clear();
        }
    }
}

/// Préférences : lieu de référence (NAS, disque externe).
/// Préférences › Langue : automatique (langue du système) ou une des 5 langues.
fn interface_language_settings(app: &mut Papier, ui: &mut egui::Ui) {
    use crate::i18n::Lang;
    heading(ui, t!("Language"), 17.0);
    space(ui, 10.0);
    let automatic = t!("Automatic ({language})", language = crate::i18n::system_language().native_name());
    let mut choice = app.ui_language;
    egui::ComboBox::from_id_salt("langue-interface")
        .width(260.0)
        .selected_text(match choice {
            Some(lang) => lang.native_name().to_string(),
            None => automatic.clone(),
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut choice, None, automatic.clone());
            for lang in Lang::ALL {
                ui.selectable_value(&mut choice, Some(lang), lang.native_name());
            }
        });
    if choice != app.ui_language {
        app.set_ui_language(choice);
    }
    space(ui, 8.0);
    muted(ui, t!("Automatic follows the language of the system, or English if it is not available."));
}

/// Préférences › Apparence : thème du bureau, clair ou sombre.
fn appearance_settings(app: &mut Papier, ui: &mut egui::Ui) {
    heading(ui, t!("Appearance"), 17.0);
    space(ui, 10.0);
    let mut choice = app.appearance;
    ui.horizontal(|ui| {
        ui.selectable_value(&mut choice, None, t!("Same as the desktop"));
        ui.selectable_value(&mut choice, Some(egui::Theme::Light), t!("Light"));
        ui.selectable_value(&mut choice, Some(egui::Theme::Dark), t!("Dark"));
    });
    if choice != app.appearance {
        app.set_appearance(choice);
    }
    space(ui, 8.0);
    muted(ui, t!("Same as the desktop follows the light or dark mode of Windows, macOS or Linux."));
}

fn reference_settings(app: &mut Papier, ui: &mut egui::Ui, action: &mut Option<&'static str>) {
    use crate::reference::Status;
    heading(ui, t!("Reference location"), 17.0);
    space(ui, 10.0);
    muted(ui, t!("A master copy of the database on a NAS or an external drive. Papier always works on the local database: as soon as the reference location can be reached, your changes are copied there. When offline, they are sent at the next connection."));
    space(ui, 10.0);
    let Some(folder) = app.reference_folder.clone() else {
        if outline(ui, t!("Choose a reference location…")).clicked() {
            *action = Some("ref-choisir");
        }
        if let Some(error) = &app.reference_error {
            space(ui, 10.0);
            label(ui, error.clone(), 12.0, colors::error());
        }
        return;
    };
    ui.add(
        egui::Label::new(
            egui::RichText::new(folder.to_string_lossy()).size(13.0).color(colors::text()).monospace(),
        )
        .selectable(true)
        .wrap(),
    );
    space(ui, 6.0);
    ui.horizontal(|ui| {
        label(ui, "•", 10.0, reference_color(&app.reference_status));
        label(ui, app.reference_status.text(), 12.5, colors::text());
    });
    space(ui, 10.0);
    ui.horizontal(|ui| {
        if outline(ui, t!("Synchronize now")).clicked() {
            *action = Some("ref-sync");
        }
        if outline(ui, t!("Change…")).clicked() {
            *action = Some("ref-choisir");
        }
        if outline(ui, t!("Stop using"))
            .on_hover_text(t!("Stops the synchronization. The reference folder is left as is."))
            .clicked()
        {
            *action = Some("ref-retirer");
        }
    });
    match &app.reference_status {
        Status::NewerOnReference => {
            space(ui, 12.0);
            muted(ui, t!("The reference location holds a more recent version of the database. Papier will restart to retrieve it; the current local database is kept in the “_avant-recuperation” folder of the database."));
            space(ui, 8.0);
            if primary(ui, t!("Retrieve and restart"), true).clicked() {
                *action = Some("ref-recuperer");
            }
        }
        Status::NeedsConfirmation { .. } => {
            space(ui, 12.0);
            muted(ui, t!("As a precaution, automatic sending is paused: the local database contains far fewer documents than the reference. If this is intended, send it; the current version of the reference will be kept in its “_conflits” folder."));
            space(ui, 8.0);
            if outline(ui, t!("Send anyway")).clicked() {
                *action = Some("ref-forcer");
            }
        }
        Status::Foreign => {
            space(ui, 12.0);
            muted(ui, t!("This folder contains the reference of another Papier database: nothing is sent to it. After a reinstallation, you can replace the local database with the one from the reference."));
        }
        Status::Unrecognized => {
            space(ui, 12.0);
            muted(ui, t!("This folder contains a Papier database that is not a reference location: Papier leaves it alone. Choose another folder."));
        }
        _ => {}
    }
    space(ui, 14.0);
    let changed = backup_settings(
        ui, &folder, &mut app.backup_active, &mut app.backup_keep, app.reference_backup.as_ref(), "ref-sauvegarder", action,
    );
    if changed {
        if let Err(error) = crate::reference::configure_backups(&crate::reference::settings_file(), app.backup_active, app.backup_keep) {
            app.reference_error = Some(format!("{error:#}"));
        }
    }
    space(ui, 12.0);
    match app.reference_recover_confirm {
        None => {
            if subtle(ui, t!("Replace my local database with the reference one…")).clicked() {
                *action = Some("ref-demande");
            }
        }
        Some(_) => {
            muted(ui, t!("Papier will restart and replace the local database with the one from the reference location. The current local database is not erased: it is kept in the “_avant-recuperation” folder of the database."));
            space(ui, 8.0);
            ui.horizontal(|ui| {
                if primary(ui, t!("Replace and restart"), true).clicked() {
                    *action = Some("ref-confirmer");
                }
                if outline(ui, t!("Cancel")).clicked() {
                    *action = Some("annuler");
                }
            });
        }
    }
    space(ui, 8.0);
    match app.reference_trash_confirm {
        None => {
            if subtle(ui, t!("Empty the trash of the reference location…"))
                .on_hover_text(t!("Files removed from the reference by synchronizations, stored in its “_corbeille” folder."))
                .clicked()
            {
                *action = Some("ref-corbeille");
            }
        }
        Some((files, bytes)) => {
            muted(ui, t!(
                "The trash of the reference location contains {files} file(s), {size}. They will be deleted permanently; your documents are not affected.",
                files = files,
                size = crate::reference::size_text(bytes)
            ));
            space(ui, 8.0);
            ui.horizontal(|ui| {
                if primary(ui, t!("Empty the trash"), true).clicked() {
                    *action = Some("ref-corbeille-ok");
                }
                if outline(ui, t!("Cancel")).clicked() {
                    *action = Some("annuler");
                }
            });
        }
    }
    if let Some(error) = &app.reference_error {
        space(ui, 10.0);
        label(ui, error.clone(), 12.0, colors::error());
    }
}

/// Sauvegardes datées du lieu de référence et contrôle « base saine ».
/// (lieu de référence ou NAS). `true` si un réglage a changé.
fn backup_settings(
    ui: &mut egui::Ui,
    folder: &std::path::Path,
    active: &mut bool,
    keep: &mut u32,
    last: Option<&crate::reference::BackupReport>,
    back_up_now: &'static str,
    action: &mut Option<&'static str>,
) -> bool {
    let nas = back_up_now == "nas-sauvegarder";
    label(ui, t!("Dated backups"), 13.5, colors::text());
    space(ui, 4.0);
    muted(ui, if nas {
        t!("Once a day, after a synchronization, Papier checks the copy on the NAS (sound database, no missing page) and saves a dated zip of the database in its “_sauvegardes” folder.")
    } else {
        t!("Once a day, after a synchronization, Papier checks the reference (sound database, no missing page) and saves a dated zip of the database in its “_sauvegardes” folder. The pages stay in the reference; files removed from it go to its “_corbeille” folder.")
    });
    space(ui, 8.0);
    let mut changed = false;
    changed |= ui.checkbox(active, t!("Daily backup and check")).changed();
    ui.horizontal(|ui| {
        muted(ui, t!("Keep the last"));
        changed |= ui
            .add(egui::DragValue::new(keep).range(1..=100).speed(0.2))
            .changed();
        muted(ui, t!("backups, plus one per month for a year"));
    });
    space(ui, 6.0);
    match last {
        Some(report) => {
            let color = if report.healthy() { colors::text() } else { colors::error() };
            label(ui, report.text(), 12.0, color);
            if !report.manquants.is_empty() {
                for file in &report.manquants {
                    label(ui, format!("  {file}"), 11.0, colors::muted());
                }
            }
        }
        None => muted(ui, t!("No backup yet.")),
    }
    space(ui, 8.0);
    ui.horizontal(|ui| {
        if outline(ui, t!("Back up and check now"))
            .on_hover_text(t!("Synchronizes first if needed, then backs up and checks the reference"))
            .clicked()
        {
            *action = Some(back_up_now);
        }
        if subtle(ui, t!("Open the backups folder")).clicked() {
            let backups = folder.join(crate::reference::BACKUPS);
            let _ = std::fs::create_dir_all(&backups);
            let _ = open::that(backups);
        }
    });
    changed
}

/// « Papier sur votre téléphone » : installer l'application Android, puis lui
/// transmettre les réglages du NAS.
fn phone_window(app: &mut Papier, ctx: &egui::Context) {
    let Some(codes) = &mut app.phone_codes else { return };
    if let Some(result) = codes.searching.as_ref().and_then(|found| found.try_recv().ok()) {
        codes.nas = result;
        codes.searching = None;
    }
    let mut open = true;
    let mut settings = false;
    dialog_sized(ctx, t!("Papier on your phone"), &mut open, 620.0, |ui| {
        muted(ui, t!("Read your documents on an Android phone (Android 8 or later), from the copy on your NAS, and send photos or documents to Papier."));
        space(ui, 14.0);
        // Un seul code à la fois : le téléphone ne peut pas lire le mauvais.
        ui.horizontal(|ui| {
            for (connect, title) in [(false, t!("1. Install the app")), (true, t!("2. Connect it to your NAS"))] {
                let button = if codes.connect == connect { primary(ui, title, true) } else { outline(ui, title) };
                if button.clicked() {
                    codes.connect = connect;
                }
            }
        });
        space(ui, 14.0);
        ui.horizontal_top(|ui| {
            if !codes.connect {
                qr_code(ui, codes.install.as_ref());
            } else if codes.searching.is_some() {
                ui.spinner();
            } else {
                qr_code(ui, codes.nas.as_ref());
            }
            ui.vertical(|ui| {
                if !codes.connect {
                    muted(ui, t!("Scan this code with the camera of the phone and open the link: the app is downloaded. Open the file; Android asks you to allow this installation, because the app does not come from the Play Store."));
                    space(ui, 6.0);
                    if subtle(ui, t!("Page of the app on GitHub")).clicked() {
                        let _ = open::that(crate::phone::PROJECT_PAGE);
                    }
                } else if codes.nas.is_some() || codes.searching.is_some() {
                    muted(ui, t!("In the app, choose “Scan the code shown by Papier”. This code holds the address of the NAS, the folder and the user name, never the password: you enter it on the phone."));
                } else {
                    muted(ui, t!("The app reads the copy of your documents on a NAS. First set up “Backup on a NAS” in the Preferences."));
                    space(ui, 6.0);
                    settings = outline(ui, t!("Preferences")).clicked();
                }
            });
        });
    }, |_| {});
    if !open || settings {
        app.phone_codes = None;
        app.settings_modal |= settings;
    }
}

/// Code QR noir sur blanc, quel que soit le thème, avec sa marge de 4 modules.
/// Chaque module occupe un nombre entier de points de l'écran : net pour la caméra.
fn qr_code(ui: &mut egui::Ui, code: Option<&crate::phone::Code>) {
    let Some(code) = code else { return };
    let scale = ui.ctx().pixels_per_point();
    let modules = (code.side + 8) as f32;
    let module = (270.0 * scale / modules).round().max(2.0) / scale;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(module * modules), Sense::hover());
    let origin = egui::pos2((rect.min.x * scale).round() / scale, (rect.min.y * scale).round() / scale);
    // Sans lissage des bords : les modules voisins se touchent exactement.
    let mut mesh = egui::Mesh::default();
    mesh.add_colored_rect(Rect::from_min_size(origin, rect.size()), Color32::WHITE);
    for index in (0..code.dark.len()).filter(|index| code.dark[*index]) {
        let corner = Vec2::new((index % code.side + 4) as f32, (index / code.side + 4) as f32) * module;
        mesh.add_colored_rect(Rect::from_min_size(origin + corner, Vec2::splat(module)), Color32::BLACK);
    }
    ui.painter().add(mesh);
}

/// Préférences › Sauvegarde sur NAS : seconde copie, connexion mémorisée.
fn nas_settings(app: &mut Papier, ui: &mut egui::Ui, action: &mut Option<&'static str>) {
    use crate::reference::Status;
    heading(ui, t!("Backup on a NAS"), 17.0);
    space(ui, 10.0);
    muted(ui, t!("A second copy of the database, in addition to the reference location. Papier opens the connection to the NAS by itself; the password is kept by the system (Windows Credential Manager, macOS Keychain, Linux keyring), never in the files of Papier."));
    muted(ui, t!("Photos and documents sent from Papier for Android wait there; Papier imports them by itself, one document per send, and reads their text."));
    space(ui, 6.0);
    if outline(ui, t!("Papier on your phone…")).clicked() {
        *action = Some("telephone");
    }
    space(ui, 10.0);
    if app.nas.draft.is_some() {
        nas_form(app, ui, action);
        return;
    }
    let (Some(folder), Some(connection)) = (app.nas.folder.clone(), app.nas.connection.clone()) else {
        if outline(ui, t!("Connect to a NAS…")).clicked() {
            *action = Some("nas-formulaire");
        }
        if let Some(error) = &app.nas.error {
            space(ui, 10.0);
            label(ui, error.clone(), 12.0, colors::error());
        }
        return;
    };
    ui.add(
        egui::Label::new(
            egui::RichText::new(crate::nas::display(&folder)).size(13.0).color(colors::text()).monospace(),
        )
        .selectable(true)
        .wrap(),
    );
    space(ui, 4.0);
    muted(ui, t!("Account: {user} · password kept by the system", user = connection.utilisateur));
    space(ui, 6.0);
    ui.horizontal(|ui| {
        label(ui, "•", 10.0, reference_color(&app.nas.status));
        label(ui, app.nas.status.nas_text(), 12.5, colors::text());
    });
    space(ui, 10.0);
    ui.horizontal(|ui| {
        if outline(ui, t!("Synchronize now")).clicked() {
            *action = Some("nas-sync");
        }
        if outline(ui, t!("Edit the connection…")).clicked() {
            *action = Some("nas-formulaire");
        }
        if outline(ui, t!("Stop using"))
            .on_hover_text(t!("Stops the backup on the NAS and erases the stored password. The copy on the NAS is left as is."))
            .clicked()
        {
            *action = Some("nas-retirer");
        }
    });
    match &app.nas.status {
        Status::Refused(reason) => {
            space(ui, 12.0);
            label(ui, reason.clone(), 12.0, colors::error());
            muted(ui, t!("Papier does not try again by itself, so that the NAS does not block this PC. Correct the connection, or click “Synchronize now” to try again."));
        }
        Status::NewerOnReference => {
            space(ui, 12.0);
            muted(ui, t!("The NAS holds a more recent version of the database. Papier will restart to retrieve it; the current local database is kept in the “_avant-recuperation” folder of the database."));
            space(ui, 8.0);
            if primary(ui, t!("Retrieve and restart"), true).clicked() {
                *action = Some("nas-recuperer");
            }
        }
        Status::NeedsConfirmation { .. } => {
            space(ui, 12.0);
            muted(ui, t!("As a precaution, automatic sending is paused: the local database contains far fewer documents than the copy on the NAS. If this is intended, send it; the current version on the NAS will be kept in its “_conflits” folder."));
            space(ui, 8.0);
            if outline(ui, t!("Send anyway")).clicked() {
                *action = Some("nas-forcer");
            }
        }
        Status::Foreign => {
            space(ui, 12.0);
            muted(ui, t!("This NAS folder contains the copy of another Papier database: nothing is sent to it. On a new PC or after a reinstallation, you can replace the local database with this copy; otherwise, choose another folder."));
        }
        Status::Unrecognized => {
            space(ui, 12.0);
            muted(ui, t!("This folder contains a Papier database that is not a reference location: Papier leaves it alone. Choose another folder."));
        }
        _ => {}
    }
    space(ui, 14.0);
    let changed = backup_settings(
        ui, &folder, &mut app.nas.backup_active, &mut app.nas.backup_keep, app.nas.backup.as_ref(), "nas-sauvegarder", action,
    );
    if changed {
        if let Err(error) = crate::reference::configure_backups(&crate::reference::nas_settings_file(), app.nas.backup_active, app.nas.backup_keep) {
            app.nas.error = Some(format!("{error:#}"));
        }
    }
    space(ui, 12.0);
    if app.nas.recover_confirm {
        muted(ui, t!("Papier will restart and replace the local database with the copy on the NAS. The current local database is not erased: it is kept in the “_avant-recuperation” folder of the database."));
        space(ui, 8.0);
        ui.horizontal(|ui| {
            if primary(ui, t!("Replace and restart"), true).clicked() {
                *action = Some("nas-confirmer");
            }
            if outline(ui, t!("Cancel")).clicked() {
                *action = Some("annuler");
            }
        });
    } else if subtle(ui, t!("Replace my local database with the copy on the NAS…")).clicked() {
        *action = Some("nas-demande");
    }
    space(ui, 8.0);
    match app.nas.trash_confirm {
        None => {
            if subtle(ui, t!("Empty the trash of the NAS…"))
                .on_hover_text(t!("Files removed from the copy by synchronizations, stored in its “_corbeille” folder."))
                .clicked()
            {
                *action = Some("nas-corbeille");
            }
        }
        Some((files, bytes)) => {
            muted(ui, t!(
                "The trash of the NAS contains {files} file(s), {size}. They will be deleted permanently; your documents are not affected.",
                files = files,
                size = crate::reference::size_text(bytes)
            ));
            space(ui, 8.0);
            ui.horizontal(|ui| {
                if primary(ui, t!("Empty the trash"), true).clicked() {
                    *action = Some("nas-corbeille-ok");
                }
                if outline(ui, t!("Cancel")).clicked() {
                    *action = Some("annuler");
                }
            });
        }
    }
    if let Some(error) = &app.nas.error {
        space(ui, 10.0);
        label(ui, error.clone(), 12.0, colors::error());
    }
}

/// Formulaire : adresse du NAS, dossier partagé, identifiant, mot de passe.
fn nas_form(app: &mut Papier, ui: &mut egui::Ui, action: &mut Option<&'static str>) {
    let Some(draft) = app.nas.draft.as_mut() else { return };
    let mut submit = false;
    ui.add_enabled_ui(!draft.connecting, |ui| {
        let mut field = |ui: &mut egui::Ui, title: &str, value: &mut String, hint: &str, hidden: bool| {
            label(ui, title, 10.0, colors::muted());
            space(ui, 4.0);
            let response = ui.add(
                egui::TextEdit::singleline(value).desired_width(340.0).margin(Margin::symmetric(8, 6)).hint_text(hint).password(hidden),
            );
            submit |= response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            space(ui, 10.0);
        };
        field(ui, t!("NAS ADDRESS"), &mut draft.address, t!("Name or IP address: NAS, 192.168.1.20…"), false);
        field(ui, t!("SHARED FOLDER"), &mut draft.folder, "documents/Papier", false);
        field(ui, t!("USER NAME ON THE NAS"), &mut draft.user, "", false);
        let hint = if draft.known { t!("Leave empty to keep the stored password") } else { "" };
        field(ui, t!("PASSWORD"), &mut draft.password, hint, !draft.show_password);
        ui.checkbox(&mut draft.show_password, t!("Show the password"));
    });
    if let Some(error) = &draft.error {
        space(ui, 10.0);
        label(ui, error.clone(), 12.0, colors::error());
    }
    space(ui, 12.0);
    let connecting = draft.connecting;
    ui.horizontal(|ui| {
        if primary(ui, t!("Connect and remember"), !connecting).clicked() || (submit && !connecting) {
            *action = Some("nas-connecter");
        }
        if connecting {
            ui.spinner();
            muted(ui, t!("Connecting to the NAS…"));
        } else if outline(ui, t!("Cancel")).clicked() {
            *action = Some("nas-abandonner");
        }
    });
}

fn more_menu(app: &mut Papier, ctx: &egui::Context) {
    if !app.more_menu {
        return;
    }
    let mut open = true;
    dialog(ctx, t!("Document actions"), &mut open, |ui| {
        if outline(ui, t!("+  Add pages (PDF, images, documents)")).clicked() {
            if let Some(paths) = rfd::FileDialog::new()
                .add_filter(t!("Documents, PDF and images"), crate::office::ALL_IMPORT_EXTENSIONS)
                .add_filter(t!("PDF and images"), &["pdf", "png", "jpg", "jpeg", "bmp", "webp", "tif", "tiff", "svg", "svgz"])
                .add_filter(t!("Word, OpenDocument and text"), crate::office::EXTENSIONS)
                .pick_files()
            {
                app.append_import(paths);
            }
            app.more_menu = false;
        }
        space(ui, 8.0);
        if outline(ui, t!("Suggest tags"))
            .on_hover_text(t!("From your tagging rules and the similar documents already tagged"))
            .clicked()
        {
            if let Some(id) = app.selected.clone() {
                app.suggest_tags(&[id], true);
            }
            app.more_menu = false;
        }
        space(ui, 8.0);
        if outline(ui, t!("Deadline and reminder…"))
            .on_hover_text(t!("A date that matters for this document (end of warranty, renewal, expiry), with a reminder"))
            .clicked()
        {
            if let Some(doc) = app.selected_doc() {
                let today = chrono::Local::now().date_naive();
                let date = doc
                    .deadline
                    .date
                    .or_else(|| doc.deadline_proposal())
                    .unwrap_or_else(|| today.with_year(today.year() + 1).unwrap_or(today));
                app.deadline_editor = Some(deadline_draft(doc, date));
            }
            app.more_menu = false;
        }
        space(ui, 8.0);
        if outline(ui, t!("Issuer and amount…"))
            .on_hover_text(t!("Who sent this document and how much it costs, for the totals by tag and by year"))
            .clicked()
        {
            if let Some(id) = app.selected.clone() {
                app.edit_expense(&id);
            }
            app.more_menu = false;
        }
        space(ui, 8.0);
        if outline(ui, t!("Straighten the pages…"))
            .on_hover_text(t!("Finds the pages upside down or on their side; nothing is turned without you"))
            .clicked()
        {
            app.start_orientation_check(app.selected.clone());
            app.more_menu = false;
        }
        space(ui, 8.0);
        if outline(ui, t!("Re-read the whole document")).on_hover_text(t!("Keep the new OCR text only if it is more complete")).clicked() {
            app.start_ocr_reread(crate::RereadScope::Selected);
            app.more_menu = false;
        }
        space(ui, 8.0);
        if outline(ui, t!("✓  Recognize the text of all pages")).clicked() {
            app.spawn_ocr(false);
            app.more_menu = false;
        }
        space(ui, 8.0);
        if app.selected_doc().and_then(|doc| doc.source_pdf.as_ref()).is_some()
            && outline(ui, t!("Open the original file")).clicked()
        {
            app.open_source_pdf();
            app.more_menu = false;
        }
        space(ui, 8.0);
        if outline(ui, t!("Export as PDF")).clicked() {
            app.export_modal = true;
            app.more_menu = false;
        }
        space(ui, 8.0);
        if app.native_export_useful() && outline(ui, t!("Export native format")).clicked() {
            app.export_native();
            app.more_menu = false;
        }
        space(ui, 8.0);
        if outline(ui, t!("Edit the title of the document")).clicked() {
            app.title_draft = app
                .selected_doc()
                .map(|d| d.title.clone())
                .unwrap_or_default();
            app.editing_title = true;
            app.more_menu = false;
        }
        space(ui, 8.0);
        if outline(ui, t!("Delete the document")).clicked() {
            app.delete_page_modal = false;
            app.delete_modal = true;
            app.more_menu = false;
        }
    });
    if !open {
        app.more_menu = false;
    }
}

/// Préférences : moteur OCR utilisé, Tesseract trouvé ou à installer.
fn ocr_engine_settings(app: &mut Papier, ui: &mut egui::Ui) {
    let warning = colors::warning();
    let good = colors::green();
    let engines = app.ocr_engines.clone();
    let usable = engines.as_ref().and_then(|list| list.iter().find(|engine| engine.usable).cloned());
    if crate::platform::tesseract_ignored() {
        label(ui, t!("Test mode: installed Tesseract engines are ignored (only an executable chosen by hand counts)."), 12.5, warning);
        space(ui, 6.0);
    }
    match (&engines, &usable) {
        (None, _) => muted(ui, t!("Looking for Tesseract…")),
        (Some(_), Some(engine)) => {
            label(ui, t!("Engine used: {engine}", engine = engine_origin(&engine.origin)), 13.0, good);
            space(ui, 6.0);
            ui.add(
                egui::Label::new(egui::RichText::new(engine.program.to_string_lossy()).size(12.0).color(colors::text()).monospace())
                    .selectable(true)
                    .wrap(),
            );
            space(ui, 4.0);
            let languages = if engine.languages.is_empty() {
                t!("unreadable list").to_string()
            } else {
                engine.languages.iter().filter(|code| code.as_str() != "osd").cloned().collect::<Vec<_>>().join(", ")
            };
            muted(ui, match &engine.version {
                Some(version) => t!("Version {version} · languages: {languages}", version = version, languages = languages),
                None => t!("Languages: {languages}", languages = languages),
            });
            let others: Vec<String> = engines
                .iter()
                .flatten()
                .filter(|other| other.program != engine.program)
                .map(|other| other.program.to_string_lossy().into_owned())
                .collect();
            if !others.is_empty() {
                space(ui, 4.0);
                muted(ui, t!("Other Tesseract engine(s) present, used as a fallback: {list}", list = others.join(" · ")));
            }
            // Un Tesseract installé à la main mais sans les langues choisies : on dit pourquoi
            // Papier lui préfère celui de NAPS2 ou de Paperwork.
            if let Some(skipped) = engines.iter().flatten().find(|other| {
                !other.usable && (other.origin == "Tesseract" || other.origin == "Tesseract (choisi)")
            }) {
                space(ui, 6.0);
                label(ui, t!(
                    "Tesseract {version} ({program}) is not used: it lacks a chosen language (languages present: {languages}). Run its installer again and tick “French” in “Additional language data (download)”.",
                    version = skipped.version.clone().unwrap_or_default(),
                    program = skipped.program.display(),
                    languages = if skipped.languages.is_empty() { t!("none").to_string() } else { skipped.languages.join(", ") },
                ), 12.5, warning);
            }
            if let Some(provider) = engine.origin.strip_prefix("Tesseract (").and_then(|rest| rest.strip_suffix(')')) {
                if provider != "choisi" {
                    space(ui, 4.0);
                    muted(ui, t!("This Tesseract is provided by {provider} and is updated with it.", provider = provider));
                }
            }
            if let Some(latest) = app.tesseract_newer.clone() {
                space(ui, 10.0);
                label(ui, t!(
                    "New version of Tesseract available: {latest} (installed: {installed}).",
                    latest = latest,
                    installed = engine.version.clone().unwrap_or_default()
                ), 12.5, warning);
                space(ui, 4.0);
                muted(ui, if engine.origin == "Tesseract" || engine.origin == "Tesseract (choisi)" {
                    t!("Install it over the old one, ticking “French” again.")
                } else {
                    t!("You can install the official Tesseract (ticking “French”): Papier will use it first.")
                });
                space(ui, 6.0);
                ui.horizontal_wrapped(|ui| {
                    if outline(ui, t!("Download the update…")).clicked() {
                        app.open_tesseract_download();
                    }
                    if outline(ui, t!("Skip this version")).clicked() {
                        app.skip_tesseract_version();
                    }
                });
            } else if let (Some(latest), Some(_)) = (app.tesseract_latest.clone(), app.updatable_tesseract()) {
                space(ui, 8.0);
                if app.tesseract_skipped_version.as_deref() == Some(latest.as_str())
                    && engine.version.as_deref().is_some_and(|installed| crate::update::is_newer(&latest, installed))
                {
                    muted(ui, t!("New version of Tesseract {latest} skipped.", latest = latest));
                } else {
                    label(ui, t!("Tesseract up to date"), 12.5, good);
                }
            }
        }
        (Some(list), None) => {
            let engine_name = crate::platform::ocr_status(app.ocr_language);
            label(ui, t!("Engine used: {engine}", engine = engine_name), 13.0, warning);
            space(ui, 6.0);
            if let Some(found) = list.first() {
                let languages = if found.languages.is_empty() { t!("none").to_string() } else { found.languages.join(", ") };
                muted(ui, t!(
                    "Tesseract is installed ({program}), but it lacks a language chosen above. Languages present: {languages}.",
                    program = found.program.display(),
                    languages = languages
                ));
                space(ui, 4.0);
                muted(ui, if cfg!(windows) {
                    t!("Run the Tesseract installer again and tick “French” in “Additional language data (download)”.")
                } else {
                    crate::platform::tesseract_install_hint()
                });
            } else {
                muted(ui, if crate::platform::has_fallback_ocr() {
                    t!("Tesseract, free and open-source software, recognizes text much better than the OCR built into Windows, especially on scanned pages. Papier does not install it itself: download it from its official page, then come back here.")
                } else {
                    t!("Papier needs Tesseract, free and open-source software, to recognize the text of scanned pages. Install it, then come back here.")
                });
                space(ui, 6.0);
                muted(ui, crate::platform::tesseract_install_hint());
            }
        }
    }
    space(ui, 10.0);
    ui.horizontal_wrapped(|ui| {
        if usable.is_none() {
            if primary(ui, t!("Download Tesseract…"), true)
                .on_hover_text(crate::platform::tesseract_download_page())
                .clicked()
            {
                app.open_tesseract_download();
            }
        }
        let checking = app.ocr_engines_checking;
        if outline(ui, if checking { t!("Checking…") } else { t!("Check again") })
            .on_hover_text(t!("Look for Tesseract on this PC and for its latest version"))
            .clicked()
            && !checking
        {
            app.recheck_ocr();
        }
        if outline(ui, t!("Choose the executable…"))
            .on_hover_text(t!("Show where tesseract is if Papier cannot find it"))
            .clicked()
        {
            app.choose_tesseract_program();
        }
        if app.tesseract_program.is_some()
            && outline(ui, t!("Automatic search"))
                .on_hover_text(t!("Forget the executable chosen by hand"))
                .clicked()
        {
            app.forget_tesseract_program();
        }
    });
    if usable.is_none() && app.tesseract_watch {
        space(ui, 8.0);
        muted(ui, t!("Papier checks every 5 seconds: it will detect Tesseract as soon as the installation is finished."));
    }
    if usable.is_some() {
        let pages: usize = app.documents.iter().map(|document| document.pages.len()).sum();
        if pages > 0 {
            space(ui, 12.0);
            if primary(
                ui,
                &t!("Re-read all documents ({pages} pages)", pages = pages),
                app.ocr_reread_progress.is_none(),
            )
            .on_hover_text(t!("A text is only replaced if the new one contains more letters and digits"))
            .clicked()
            {
                app.start_ocr_reread(crate::RereadScope::All);
            }
        }
    }
    orientation_settings(app, ui);
}

/// Préférences › OCR : redressement automatique des pages et vérification de la base.
fn orientation_settings(app: &mut Papier, ui: &mut egui::Ui) {
    use crate::platform::OrientationMethod;
    let method = crate::platform::orientation_method();
    if method == OrientationMethod::None {
        return;
    }
    space(ui, 18.0);
    let mut auto = crate::platform::auto_orientation();
    if ui
        .checkbox(&mut auto, egui::RichText::new(t!("Straighten pages automatically when scanning and importing")).size(13.0))
        .on_hover_text(t!("Pages upside down or on their side are turned the right way before the text is recognized. You can still turn them by hand."))
        .changed()
    {
        app.set_auto_orientation(auto);
    }
    space(ui, 4.0);
    muted(ui, match method {
        OrientationMethod::Tesseract => t!("Detection by Tesseract: pages upside down or on their side."),
        _ => t!("Simplified detection: only pages upside down are found. Papier will download the Tesseract orientation file (10 MB) at the next scan, import or check."),
    });
    if method == OrientationMethod::Text {
        if let Some(error) = crate::platform::osd_download_error() {
            space(ui, 4.0);
            label(ui, t!("Download of the orientation file failed: {error}", error = error), 12.0, colors::muted());
        }
        space(ui, 6.0);
        if outline(ui, t!("Download the orientation file now")).clicked() {
            let context = ui.ctx().clone();
            std::thread::spawn(move || {
                crate::platform::retry_osd_download();
                context.request_repaint();
            });
        }
    }
    space(ui, 8.0);
    if outline(ui, t!("Check the direction of all pages…"))
        .on_hover_text(t!("Finds the pages upside down or on their side; nothing is turned without you"))
        .clicked()
    {
        app.start_orientation_check(None);
    }
}

/// Fenêtre « Sens des pages » : vérification de toute la base, puis choix des
/// pages à redresser (aperçu avant / après).
fn orientation_window(app: &mut Papier, ctx: &egui::Context) {
    if !app.orientation_modal {
        return;
    }
    let mut open = true;
    let mut apply = false;
    let busy = app.orientation_progress.is_some() || app.orientation_rereading.is_some();
    let checked = app.orientation_found.iter().filter(|(_, checked)| *checked).count();
    let mut body = |ui: &mut egui::Ui| {
        heading(ui, t!("Pages upside down or on their side"), 18.0);
        space(ui, 12.0);
        muted(ui, t!("Papier looks at each page. Nothing is turned without you: untick the pages to leave as they are, then click “Straighten”. Their text is then read again in the right direction."));
        space(ui, 14.0);
        if let Some((done, total)) = app.orientation_progress {
            progress_bar(ui, done, total, t!("pages"));
            space(ui, 8.0);
            muted(ui, app.orientation_current.clone().unwrap_or_else(|| t!("Preparing…").to_string()));
            space(ui, 10.0);
            if outline(ui, t!("Cancel")).clicked() {
                app.cancel_orientation_check();
            }
            space(ui, 10.0);
        } else if let Some((done, total)) = app.orientation_rereading {
            progress_bar(ui, done, total, t!("pages"));
            space(ui, 10.0);
        }
        if let Some(summary) = &app.orientation_summary {
            label(ui, summary.clone(), 13.0, colors::text());
            space(ui, 12.0);
        }
        let ctx = ui.ctx().clone();
        for index in 0..app.orientation_found.len() {
            let (proposal, mut tick) = app.orientation_found[index].clone();
            let Some(doc) = app.documents.iter().find(|doc| doc.id == proposal.document).cloned() else { continue };
            let Some(page) = doc.pages.iter().find(|page| page.id == proposal.page).cloned() else { continue };
            let mut before = doc.clone();
            before.pages = vec![page.clone()];
            let mut after = before.clone();
            after.pages[0].rotation = proposal.rotation;
            after.pages[0].crop = [0.0, 0.0, 1.0, 1.0];
            ui.horizontal(|ui| {
                if ui.checkbox(&mut tick, "").changed() {
                    app.orientation_found[index].1 = tick;
                }
                for (shown, arrow) in [(&before, true), (&after, false)] {
                    let size = Vec2::splat(72.0);
                    match page_texture(app, shown, 0, &ctx, 160) {
                        Some(texture) => {
                            let ratio = texture.size_vec2();
                            let fit = (size.x / ratio.x).min(size.y / ratio.y);
                            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                            let image = Rect::from_center_size(rect.center(), ratio * fit);
                            egui::Image::new(&texture).fit_to_exact_size(image.size()).paint_at(ui, image);
                        }
                        None => {
                            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                            ui.painter().rect_filled(rect, 4.0, colors::primary_pale());
                        }
                    }
                    if arrow {
                        label(ui, "→", 16.0, colors::muted());
                    }
                }
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.add_space(14.0);
                    label(ui, proposal.title.clone(), 13.0, colors::text());
                    muted(ui, format!(
                        "{} · {}",
                        t!("page {number}", number = proposal.index + 1),
                        match proposal.rotation {
                            180 => t!("Upside down"),
                            90 => t!("Rotate right"),
                            _ => t!("Rotate left"),
                        }
                    ));
                });
            });
            space(ui, 6.0);
        }
    };
    dialog_with_footer(ctx, t!("Direction of the pages"), &mut open, |ui| body(ui), |ui| {
        if checked > 0
            && primary(ui, &t!("Straighten {count} page(s)", count = checked), !busy).clicked()
        {
            apply = true;
        }
    });
    if apply {
        app.apply_orientation();
    }
    if !open {
        // Fermer ne fait que masquer : une vérification en cours continue.
        app.orientation_modal = false;
    }
}

/// Préférences › Doublons : lancer la recherche dans toute la base.
fn duplicate_settings(app: &mut Papier, ui: &mut egui::Ui) {
    heading(ui, t!("Duplicates"), 17.0);
    space(ui, 10.0);
    muted(ui, t!("Finds documents that are probably the same paper (scanned twice, PDF received then scanned…), even if their files differ: text, numbers, date, number of pages and look of the first page are compared. Each pair is shown side by side; nothing is deleted without you."));
    space(ui, 10.0);
    ui.horizontal_wrapped(|ui| {
        let running = app.duplicates.progress.is_some();
        if primary(ui, if running { t!("Searching…") } else { t!("Find duplicates…") }, app.documents.len() > 1)
            .clicked()
        {
            app.start_duplicate_search();
        }
        if outline(ui, t!("Propose again the pairs kept"))
            .on_hover_text(t!("Pairs for which you chose “Keep both” will be shown again at the next search"))
            .clicked()
        {
            app.forget_ignored_duplicates();
        }
    });
    space(ui, 10.0);
    let mut similar = app.check_similar_on_import;
    if ui
        .checkbox(&mut similar, egui::RichText::new(t!("After each import or scan, check whether a similar document is already in the database")).size(12.5))
        .changed()
    {
        app.check_similar_on_import = similar;
        app.persist_preferences();
    }
}

/// Case « rappels au démarrage de l'ordinateur » (Préférences et fenêtre « Échéance »).
fn startup_reminders_checkbox(app: &mut Papier, ui: &mut egui::Ui) {
    let mut enabled = app.startup_reminders;
    if ui
        .checkbox(&mut enabled, egui::RichText::new(t!("Show the reminders when the computer starts")).size(12.5))
        .on_hover_text(t!("Setting specific to this computer"))
        .changed()
    {
        app.set_startup_reminders(enabled);
    }
}

/// Préférences › Fichiers d'origine : suivi des modifications.
fn originals_settings(app: &mut Papier, ui: &mut egui::Ui) {
    heading(ui, t!("Original files"), 17.0);
    space(ui, 10.0);
    muted(ui, t!("Papier remembers where each imported file came from. If that file still exists and has changed, an update of the document is proposed. The original file is only read, never modified."));
    space(ui, 10.0);
    let mut watch = app.watch_originals;
    if ui
        .checkbox(&mut watch, egui::RichText::new(t!("Propose an update when an original file has changed")).size(12.5))
        .changed()
    {
        app.watch_originals = watch;
        app.persist_preferences();
    }
    space(ui, 10.0);
    ui.horizontal_wrapped(|ui| {
        let checking = app.originals.checking;
        if primary(ui, if checking { t!("Checking…") } else { t!("Check now") }, app.watch_originals && !checking).clicked() {
            app.check_originals(true);
        }
        let linking = app.originals.linking;
        if outline(ui, if linking { t!("Searching…") } else { t!("Find the original files in a folder…") })
            .on_hover_text(t!("For documents imported before version 0.23.0: files identical to those imported are recognized by their content, subfolders included"))
            .clicked()
        {
            app.link_originals();
        }
    });
}

/// Libellé et couleur d'un indice de ressemblance.
fn clue_text(clue: &crate::duplicates::Clue) -> String {
    use crate::duplicates::Clue;
    match clue {
        Clue::SameFile => t!("Same original file").to_string(),
        Clue::Text(percent) => t!("Text {percent} % alike", percent = percent),
        Clue::Numbers(percent) => t!("Numbers {percent} % in common", percent = percent),
        Clue::SameDate => t!("Same date").to_string(),
        Clue::DifferentDates => t!("Different dates").to_string(),
        Clue::SamePageCount => t!("Same number of pages").to_string(),
        Clue::DifferentPageCounts => t!("Different number of pages").to_string(),
        Clue::SimilarImage => t!("First pages look alike").to_string(),
    }
}

/// Fenêtre « Doublons » : les deux documents d'une paire côte à côte ; on
/// supprime l'un des deux (après confirmation), on garde les deux (la paire
/// n'est plus proposée) ou on passe à la suivante.
fn duplicates_window(app: &mut Papier, ctx: &egui::Context) {
    if !app.duplicates.modal {
        return;
    }
    let mut open = true;
    let mut action: Option<DuplicateUi> = None;
    let pair = app.duplicates.pairs.get(app.duplicates.index).cloned();
    let documents = pair.as_ref().and_then(|pair| {
        let first = app.documents.iter().find(|doc| doc.id == pair.first)?.clone();
        let second = app.documents.iter().find(|doc| doc.id == pair.second)?.clone();
        Some([first, second])
    });
    let width = ctx.input(|input| input.viewport().inner_rect.unwrap_or(input.screen_rect()).width());
    let width = (width - 64.0).clamp(560.0, 1100.0);
    let has_pair = documents.is_some() && app.duplicates.progress.is_none();
    let mut footer_action: Option<DuplicateUi> = None;
    let mut body = |ui: &mut egui::Ui| {
        if let Some((done, total)) = app.duplicates.progress {
            if total == 0 {
                muted(ui, t!("Comparing the texts…"));
                space(ui, 8.0);
                ui.spinner();
            } else {
                muted(ui, t!("Comparing the images of the first pages…"));
                space(ui, 8.0);
                progress_bar(ui, done, total, t!("documents"));
            }
            space(ui, 10.0);
            if outline(ui, t!("Cancel")).clicked() {
                action = Some(DuplicateUi::Cancel);
            }
            return;
        }
        if let Some(summary) = &app.duplicates.summary {
            muted(ui, summary.clone());
            if app.duplicates.deleted + app.duplicates.ignored > 0 {
                muted(ui, t!(
                    "Done so far: {deleted} deleted, {kept} pair(s) kept.",
                    deleted = app.duplicates.deleted,
                    kept = app.duplicates.ignored
                ));
            }
            space(ui, 12.0);
        }
        let (Some(pair), Some(documents)) = (&pair, &documents) else {
            if !app.duplicates.pairs.is_empty() {
                // Document disparu entre-temps : paire suivante.
                action = Some(DuplicateUi::Drop);
            } else if app.duplicates.summary.is_some() && app.duplicates.deleted + app.duplicates.ignored > 0 {
                label(ui, t!("All pairs have been reviewed."), 13.0, colors::text());
            }
            return;
        };
        ui.horizontal(|ui| {
            label(
                ui,
                t!("Pair {number} of {count}", number = app.duplicates.index + 1, count = app.duplicates.pairs.len()),
                13.5,
                colors::text(),
            );
            ui.add_space(8.0);
            if app.duplicates.pairs.len() > 1 {
                if subtle(ui, t!("‹ Previous")).clicked() {
                    action = Some(DuplicateUi::Step(-1));
                }
                if subtle(ui, t!("Next ›")).clicked() {
                    action = Some(DuplicateUi::Step(1));
                }
            }
        });
        space(ui, 8.0);
        ui.horizontal_wrapped(|ui| {
            label(
                ui,
                t!("Resemblance: {percent} %", percent = (pair.score * 100.0).round() as u32),
                13.0,
                colors::primary_dark(),
            );
            ui.add_space(6.0);
            for clue in &pair.clues {
                let color = if clue.is_doubt() { colors::warning() } else { colors::green() };
                pill(ui, &clue_text(clue), color, true);
            }
        });
        space(ui, 10.0);
        let mut transfer = app.duplicates.transfer;
        if ui
            .checkbox(&mut transfer, egui::RichText::new(t!("Give the document kept the tags, collections and deadline of the deleted one")).size(12.5))
            .changed()
        {
            app.duplicates.transfer = transfer;
        }
        space(ui, 14.0);
        let confirm = app.duplicates.confirm.clone();
        let column_width = (ui.available_width() - 16.0) / 2.0;
        let ctx = ui.ctx().clone();
        ui.horizontal_top(|ui| {
            for side in 0..2 {
                let doc = &documents[side];
                let other = &documents[1 - side];
                ui.allocate_ui_with_layout(Vec2::new(column_width, 0.0), egui::Layout::top_down(Align::LEFT), |ui| {
                    ui.set_width(column_width);
                    Frame::NONE
                        .fill(colors::sunken())
                        .stroke(Stroke::new(1.0_f32, colors::border()))
                        .corner_radius(10)
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width(column_width - 26.0);
                            ui.add(
                                egui::Label::new(egui::RichText::new(&doc.title).font(strong_font(14.0)).color(colors::text()))
                                    .truncate(),
                            )
                            .on_hover_text(&doc.title);
                            space(ui, 4.0);
                            if app.duplicates.imported.contains(&doc.id) {
                                pill(ui, t!("Just added"), colors::primary_dark(), true);
                                space(ui, 4.0);
                            }
                            let date = doc
                                .document_date()
                                .map(naive_long_date)
                                .unwrap_or_else(|| t!("no date").to_string());
                            muted(ui, format!("{date} · {}", page_count(doc.pages.len())));
                            muted(ui, t!("Imported on {date}", date = long_date(doc.created_at)));
                            if !doc.tags.is_empty() || !doc.collections.is_empty() {
                                space(ui, 4.0);
                                ui.horizontal_wrapped(|ui| {
                                    for tag in &doc.tags {
                                        pill(ui, &tag.name, tag_color(tag), true);
                                    }
                                    for collection in &doc.collections {
                                        pill(ui, &collection.name, collection_color(collection), true);
                                    }
                                });
                            }
                            space(ui, 8.0);
                            if confirm.as_deref() == Some(doc.id.as_str()) {
                                label(ui, t!("Delete this document? It stays in the trash for 30 days; the other one is kept."), 12.5, colors::error());
                                space(ui, 6.0);
                                ui.horizontal(|ui| {
                                    let delete = egui::Button::new(egui::RichText::new(t!("Delete")).color(Color32::WHITE).size(13.0))
                                        .fill(colors::error())
                                        .corner_radius(7)
                                        .min_size(Vec2::new(96.0, 36.0));
                                    if ui.add(delete).clicked() {
                                        action = Some(DuplicateUi::Delete(doc.id.clone(), other.id.clone()));
                                    }
                                    if outline(ui, t!("Cancel")).clicked() {
                                        action = Some(DuplicateUi::Confirm(None));
                                    }
                                });
                            } else if outline(ui, t!("Delete this one…"))
                                .on_hover_text(t!("Keep the other document"))
                                .clicked()
                            {
                                action = Some(DuplicateUi::Confirm(Some(doc.id.clone())));
                            }
                            space(ui, 8.0);
                            let page = app.duplicates.pages[side].min(doc.pages.len().saturating_sub(1));
                            let area = Vec2::new(column_width - 26.0, 420.0);
                            let (rect, response) = ui.allocate_exact_size(area, Sense::click());
                            ui.painter().rect_filled(rect, 6.0, colors::surface());
                            match page_texture(app, doc, page, &ctx, 700) {
                                Some(texture) => {
                                    let image = fit_rect(rect.shrink(4.0), &texture);
                                    egui::Image::new(&texture).fit_to_exact_size(image.size()).paint_at(ui, image);
                                }
                                None if doc.pages.is_empty() => {
                                    ui.painter().text(rect.center(), Align2::CENTER_CENTER, t!("No page"), FontId::proportional(12.0), colors::muted());
                                }
                                None => {
                                    ui.painter().text(rect.center(), Align2::CENTER_CENTER, "…", FontId::proportional(16.0), colors::muted());
                                }
                            }
                            if response.on_hover_text(t!("Open this document")).clicked() {
                                action = Some(DuplicateUi::Open(doc.id.clone()));
                            }
                            space(ui, 6.0);
                            ui.horizontal(|ui| {
                                if doc.pages.len() > 1 {
                                    if subtle(ui, "‹").clicked() && page > 0 {
                                        action = Some(DuplicateUi::Page(side, page - 1));
                                    }
                                    muted(ui, t!("page {number} of {count}", number = page + 1, count = doc.pages.len()));
                                    if subtle(ui, "›").clicked() && page + 1 < doc.pages.len() {
                                        action = Some(DuplicateUi::Page(side, page + 1));
                                    }
                                }
                            });
                        });
                });
                if side == 0 {
                    ui.add_space(16.0);
                }
            }
        });
    };
    dialog_sized(ctx, t!("Duplicates"), &mut open, width, |ui| body(ui), |ui| {
        if has_pair {
            if outline(ui, t!("Keep both"))
                .on_hover_text(t!("These are not duplicates: this pair will no longer be proposed"))
                .clicked()
            {
                footer_action = Some(DuplicateUi::Ignore);
            }
            if outline(ui, t!("Decide later"))
                .on_hover_text(t!("Go to the next pair; this one will be proposed again at the next search"))
                .clicked()
            {
                footer_action = Some(DuplicateUi::Later);
            }
        }
    });
    match action.or(footer_action) {
        Some(DuplicateUi::Cancel) => app.cancel_duplicate_search(),
        Some(DuplicateUi::Step(step)) => app.next_duplicate(step, false),
        Some(DuplicateUi::Later) => app.next_duplicate(1, true),
        Some(DuplicateUi::Page(side, page)) => app.duplicates.pages[side] = page,
        Some(DuplicateUi::Confirm(id)) => app.duplicates.confirm = id,
        Some(DuplicateUi::Delete(doomed, kept)) => app.delete_duplicate(&doomed, &kept),
        Some(DuplicateUi::Ignore) => app.ignore_duplicate(),
        Some(DuplicateUi::Drop) => app.drop_missing_duplicate(),
        Some(DuplicateUi::Open(id)) => {
            app.show_document(&id);
            app.duplicates.modal = false;
            app.settings_modal = false;
        }
        None => {}
    }
    if !open {
        // Fermer ne fait que masquer : une recherche en cours continue.
        app.duplicates.modal = false;
    }
}

enum DuplicateUi {
    Cancel,
    Step(isize),
    Later,
    Page(usize, usize),
    Confirm(Option<String>),
    Delete(String, String),
    Ignore,
    Drop,
    Open(String),
}

/// Origine d'un Tesseract pour l'affichage (« Tesseract (choisi) » est une valeur interne).
fn engine_origin(origin: &str) -> String {
    if origin == "Tesseract (choisi)" {
        t!("Tesseract (chosen)").to_string()
    } else {
        origin.to_string()
    }
}

/// Tesseract vient d'être installé : proposer de relire toute la base.
fn tesseract_ready_window(app: &mut Papier, ctx: &egui::Context) {
    if !app.tesseract_new_modal {
        return;
    }
    let mut open = true;
    let mut start = false;
    let pages: usize = app.documents.iter().map(|document| document.pages.len()).sum();
    dialog(ctx, t!("Tesseract is ready"), &mut open, |ui| {
        heading(ui, t!("Re-read your documents with Tesseract?"), 18.0);
        space(ui, 12.0);
        muted(ui, t!(
            "The next recognitions will use Tesseract. Your {count} existing document(s) ({pages} pages) were read with a less accurate engine.",
            count = app.documents.len(),
            pages = pages
        ));
        space(ui, 8.0);
        muted(ui, t!("The new text replaces the old one only if it contains more letters and digits. You can keep working during the re-reading, and cancel it at any time."));
        space(ui, 16.0);
        ui.horizontal(|ui| {
            if primary(ui, t!("Re-read all documents"), app.ocr_reread_progress.is_none()).clicked() {
                start = true;
            }
            if outline(ui, t!("Later")).clicked() {
                app.tesseract_new_modal = false;
            }
        });
        space(ui, 8.0);
        muted(ui, t!("Re-reading remains available in Preferences › Text recognition."));
    });
    if !open {
        app.tesseract_new_modal = false;
    }
    if start {
        app.tesseract_new_modal = false;
        app.start_ocr_reread(crate::RereadScope::All);
    }
}

fn ocr_reread_window(app: &mut Papier, ctx: &egui::Context) {
    if !app.ocr_reread_modal {
        return;
    }
    let mut open = true;
    dialog(ctx, t!("OCR re-reading"), &mut open, |ui| {
        heading(ui, t!("A more complete text, without risk"), 18.0);
        space(ui, 12.0);
        muted(ui, t!("The new text is used only if it contains more letters and digits. An existing text is never emptied."));
        space(ui, 16.0);
        if let Some((done, total)) = app.ocr_reread_progress {
            progress_bar(ui, done, total, t!("pages"));
            space(ui, 10.0);
            if let Some(current) = &app.ocr_reread_current {
                muted(ui, current.clone());
            } else {
                muted(ui, t!("Preparing the recognition…"));
            }
            space(ui, 18.0);
            if outline(ui, t!("Cancel")).clicked() {
                app.cancel_ocr_reread();
            }
            space(ui, 8.0);
            muted(ui, t!("Pages already saved will be kept if you cancel."));
        } else {
            muted(ui, t!("No re-reading in progress."));
            if let Some(summary) = &app.ocr_reread_summary {
                space(ui, 10.0);
                muted(ui, summary.clone());
            }
        }
    });
    if !open {
        // Closing only hides progress; it never cancels or rolls back saved pages.
        app.ocr_reread_modal = false;
    }
}

fn toast(app: &mut Papier, ctx: &egui::Context) {
    if let Some((message, error, _)) = app.toast.clone() {
        egui::Area::new(egui::Id::new("toast"))
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -22.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                Frame::NONE
                    .fill(if error {
                        Color32::from_rgb(150, 52, 52)
                    } else {
                        colors::toast()
                    })
                    .corner_radius(8)
                    .inner_margin(Margin::symmetric(18, 12))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if matches!(app.work, Work::Idle) == false {
                                ui.spinner();
                            }
                            label(ui, message, 12.5, Color32::WHITE);
                            if error && app.toast_failure && app.report.is_none() {
                                let text = egui::RichText::new(t!("Report…")).size(12.5).color(Color32::WHITE).underline();
                                if ui.add(egui::Button::new(text).fill(Color32::TRANSPARENT)).clicked() {
                                    app.open_report(false);
                                }
                            }
                        });
                    });
            });
    }
}

/// « Signaler un problème » : l'utilisateur relit le rapport, puis ouvre une
/// issue GitHub préremplie ou l'enregistre. Papier n'envoie rien lui-même.
fn report_window(app: &mut Papier, ctx: &egui::Context) {
    let Some(mut draft) = app.report.clone() else { return };
    let mut open = true;
    let (mut publish, mut save, mut copy) = (false, false, false);
    dialog_sized(ctx, t!("Report a problem"), &mut open, 640.0, |ui| {
        if draft.after_crash {
            label(ui, t!("Papier closed unexpectedly last time. This report can help fix the problem."), 13.0, colors::text());
            space(ui, 10.0);
        }
        muted(ui, t!("Papier sends nothing by itself. The names of your documents, files and folders are replaced with […], but read the report again and delete anything you want to keep to yourself."));
        space(ui, 16.0);
        label(ui, t!("WHAT WERE YOU DOING?"), 10.0, colors::muted());
        space(ui, 6.0);
        ui.add(
            egui::TextEdit::multiline(&mut draft.note)
                .hint_text(t!("For example: I was scanning two pages with the feeder."))
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        );
        space(ui, 14.0);
        label(ui, t!("TECHNICAL REPORT"), 10.0, colors::muted());
        space(ui, 6.0);
        egui::ScrollArea::vertical().id_salt("rapport").max_height(230.0).show(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut draft.details)
                    .font(egui::TextStyle::Monospace)
                    .desired_rows(10)
                    .desired_width(f32::INFINITY),
            );
        });
        space(ui, 14.0);
        label(ui, t!("On GitHub, the report is public: anyone can read it. You need a GitHub account, and nothing is published until you confirm on the GitHub page."), 12.0, colors::warning());
        space(ui, 8.0);
        muted(ui, t!("Without an account, save the report to a file."));
    }, |ui| {
        publish = primary(ui, t!("Continue on GitHub"), true).clicked();
        save = outline(ui, t!("Save to a file…")).clicked();
        copy = outline(ui, t!("Copy")).clicked();
    });
    if publish {
        let (url, whole) = draft.issue_url();
        if !whole {
            ctx.copy_text(draft.text());
        }
        match open::that_detached(&url) {
            Ok(()) if whole => app.notify(t!("The GitHub page is open in your browser: read the report again, then confirm there."), false),
            Ok(()) => app.notify(t!("The report is too long for the GitHub page: it has been copied, paste it there."), false),
            Err(error) => app.notify(t!("Could not open the browser: {error}", error = error), true),
        }
    }
    if copy {
        ctx.copy_text(draft.text());
        app.notify(t!("Report copied."), false);
    }
    if save {
        if let Some(path) = rfd::FileDialog::new().set_file_name("papier-report.txt").add_filter("Text", &["txt"]).save_file() {
            match std::fs::write(&path, draft.text()) {
                Ok(()) => app.notify(t!("Report saved."), false),
                Err(error) => app.notify(t!("Could not save: {error}", error = error), true),
            }
        }
    }
    app.report = open.then_some(draft);
}

#[cfg(test)]
mod modal_tests {
    use super::*;

    #[test]
    fn vignettes_des_pages_sur_toute_la_largeur() {
        // A4 debout : entière. Paysage : cadre moins haut. Ticket : rogné en bas.
        for (w, h, cropped) in [(2100.0, 2970.0, false), (2970.0, 2100.0, false), (800.0, 4000.0, true)] {
            let size = super::rail_thumb_size(h / w);
            let area = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), size).shrink(super::RAIL_THUMB_MARGIN);
            let (target, uv) = super::fill_width(area, w, h);
            assert!((target.width() - area.width()).abs() < 0.01);
            assert!((target.height() - area.height()).abs() < 0.01);
            assert_eq!(uv.top(), 0.0);
            assert_eq!(uv.bottom() < 0.999, cropped);
            // Pas de déformation.
            let drawn = target.height() / target.width();
            assert!((drawn - uv.height() * h / w).abs() < 0.01);
        }
        // Bande très plate : centrée dans la hauteur minimale.
        let (target, uv) = super::fill_width(egui::Rect::from_min_size(egui::Pos2::ZERO, super::rail_thumb_size(0.1)), 1000.0, 100.0);
        assert_eq!(uv.bottom(), 1.0);
        assert!((target.center().y - 22.0).abs() < 0.01);
        // Une page haute garde environ 180 pixels de large.
        assert_eq!(super::rail_thumb_pixels(1.414), 180);
        assert_eq!(super::rail_thumb_pixels(4.0), 360);
    }

    #[test]
    fn sidebar_reserves_space_for_its_opaque_footer() {
        let available = 500.0;
        let footer = sidebar_footer_height(available);
        let list = available - footer;
        assert_eq!(footer, 112.0);
        assert_eq!(list, 388.0);
        assert!(list + footer <= available);
        // The same bounded container is used for Documents and Tags.
        assert!(sidebar_footer_height(100.0) <= 100.0);
    }

    #[test]
    fn preferences_are_a_bounded_modal_with_a_fixed_close_button() {
        let context = egui::Context::default();
        let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(1000.0, 700.0));
        let raw_input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let mut first_rect = None;
        for _ in 0..2 {
        let mut rendered_rect = None;
        let output = context.run(raw_input.clone(), |ctx| {
            let mut open = true;
            dialog(ctx, "Préférences", &mut open, |ui| {
                for index in 0..80 {
                    label(ui, format!("Ligne de préférences {index}"), 13.0, colors::text());
                }
            });
            let veil = ctx.layer_id_at(egui::pos2(10.0, 10.0))
                .expect("Le voile doit couvrir les vignettes, même près des bords");
            assert_eq!(veil.order, egui::Order::Middle);
            let rect = ctx.memory(|memory| memory.area_rect(egui::Id::new(("dialogue-modal", "Préférences"))));
            println!("Fenêtre modale : {rect:?}");
            if let Some(rect) = rect {
                assert!(rect.width() <= 560.0, "Largeur excessive : {rect:?}");
                assert!(rect.height() <= 700.0 * 0.85 + 1.0, "Hauteur excessive : {rect:?}");
                assert!(rect.bottom() >= 500.0, "Fermer doit rester sous le contenu défilant : {rect:?}");
                rendered_rect = Some(rect);
            }
        });
        if let Some(rect) = rendered_rect {
            first_rect = Some(rect);
        }
        assert!(first_rect.is_some());
        assert!(!output.shapes.is_empty(), "Le contenu doit être réellement dessiné");
        }
    }
}


/// Bandeau en bas de la fenêtre principale, visible pendant un import de
/// fichiers, un import Paperwork ou une relecture OCR, même quand les
/// Préférences sont fermées.
fn background_progress(app: &mut Papier, ctx: &egui::Context) {
    let import = app.paperwork_progress;
    let reread = app.ocr_reread_progress;
    let files = matches!(app.work, Work::Importing);
    if import.is_none() && reread.is_none() && !files {
        return;
    }
    egui::TopBottomPanel::bottom("background_progress")
        .frame(Frame::NONE.fill(colors::surface()).inner_margin(Margin::symmetric(22, 10)))
        .show(ctx, |ui| {
            if files {
                file_import_progress(app, ui);
            }
            if let Some((done, total)) = import {
                ui.horizontal(|ui| {
                    label(ui, t!("Paperwork import"), 12.5, colors::text());
                    let current = app.paperwork_current.clone().unwrap_or_default();
                    progress_bar(ui, done, total, "");
                    muted(ui, current);
                    if outline(ui, t!("Cancel")).clicked() {
                        app.cancel_paperwork_import();
                    }
                });
            }
            if let Some((done, total)) = reread {
                ui.horizontal(|ui| {
                    label(ui, t!("OCR re-reading"), 12.5, colors::text());
                    progress_bar(ui, done, total, t!("pages"));
                    if outline(ui, t!("Cancel")).clicked() {
                        app.cancel_ocr_reread();
                    }
                });
            }
        });
}


/// Import de fichiers (bouton Importer ou glisser-déposer) : fichier en cours,
/// pages traitées / total, étape (rendu ou OCR) et bouton Annuler.
fn file_import_progress(app: &mut Papier, ui: &mut egui::Ui) {
    let state = app.import_progress.clone();
    ui.horizontal(|ui| {
        ui.spinner();
        let title = match &state {
            Some(s) if s.files > 1 => t!("Importing · file {number} / {total}", number = s.file, total = s.files),
            _ => t!("Importing").to_string(),
        };
        label(ui, title, 12.5, colors::text());
        match &state {
            Some(s) if s.pages > 0 => {
                progress_bar(ui, s.page, s.pages, t!("pages"));
                let step = if s.page >= s.pages {
                    t!("Saving…").to_string()
                } else {
                    match s.step {
                        pages::ImportStep::Rendering | pages::ImportStep::Ocr => {
                            format!("{} {}", s.step.label(), s.page + 1)
                        }
                        other => other.label().to_string(),
                    }
                };
                muted(ui, format!("{step} · {}", s.name));
            }
            Some(s) => muted(ui, format!("{} · {}", s.step.label(), s.name)),
            None => muted(ui, t!("Preparing…")),
        }
        if app.import_cancel_available() && outline(ui, t!("Cancel")).clicked() {
            app.cancel_import();
        }
    });
}

/// Barre de progression lisible : piste grise bordée, remplissage bleu, et texte
/// sombre à droite de la barre (jamais par-dessus, pour rester lisible).
fn progress_bar(ui: &mut egui::Ui, done: usize, total: usize, prefix: &str) {
    let fraction = if total > 0 { (done as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(320.0, 12.0), egui::Sense::hover());
        let painter = ui.painter();
        painter.rect(rect, 6.0, colors::primary_pale(), egui::Stroke::new(1.0_f32, colors::border()), egui::StrokeKind::Inside);
        if fraction > 0.0 {
            let mut filled = rect;
            filled.set_width((rect.width() * fraction).max(12.0));
            painter.rect_filled(filled, 6.0, colors::primary());
        }
        ui.add_space(8.0);
        let prefix = if prefix.is_empty() { String::new() } else { format!("{prefix} ") };
        label(ui, format!("{prefix}{done} / {total} · {:.0} %", fraction * 100.0), 12.5, colors::text());
    });
}


/// Rectangle de taille maximale `area`, aux proportions de la texture, centré.
fn fit_rect(area: Rect, texture: &egui::TextureHandle) -> Rect {
    let [w, h] = texture.size();
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let scale = (area.width() / w).min(area.height() / h);
    Rect::from_center_size(area.center(), Vec2::new(w * scale, h * scale))
}


/// Rognage automatique des marges blanches des pages données du document affiché.
fn auto_crop(app: &mut Papier, indexes: &[usize]) {
    let root = app.root().to_path_buf();
    let mut changed = 0;
    let mut ids = Vec::new();
    if let Some(doc) = app.selected_doc_mut() {
        for &index in indexes {
            let Some(page) = doc.pages.get_mut(index) else { continue };
            let Ok(image) = image::open(root.join("pages").join(&page.image)) else { continue };
            let mut uncropped = page.clone();
            uncropped.crop = [0.0, 0.0, 1.0, 1.0];
            let rotated = pages::transformed(&image, &uncropped);
            if let Some(crop) = pages::content_bounds(&rotated) {
                page.crop = crop;
                changed += 1;
                ids.push(page.id.clone());
            }
        }
    }
    for id in ids { app.invalidate(&id); }
    app.persist_selected();
    if changed == 0 {
        app.notify(t!("No white margin to remove."), false);
    } else {
        app.notify(t!("{count} page(s) cropped. “Reset the cropping” to undo.", count = changed), false);
    }
}


#[derive(Clone, Copy, PartialEq)]
enum CropDrag {
    New,
    Move,
    Edges { left: bool, top: bool, right: bool, bottom: bool },
}

/// Cadre de rognage interactif dessiné sur la page entière (`rect`). Le cadre est
/// exprimé en fractions de la page : [gauche, haut, droite, bas].
fn crop_canvas(app: &mut Papier, ui: &mut egui::Ui, rect: Rect, area: Rect, response: &egui::Response, index: usize) {
    let Some(current) = app.selected_doc().and_then(|d| d.pages.get(index)).map(|p| p.crop) else {
        return;
    };
    let state_id = egui::Id::new(("crop_drag", index));
    let draft_id = egui::Id::new(("crop_draft", index));
    let to_screen = |c: [f32; 4]| {
        Rect::from_min_max(
            rect.lerp_inside(Vec2::new(c[0], c[1])),
            rect.lerp_inside(Vec2::new(c[2], c[3])),
        )
    };
    let to_norm = |p: egui::Pos2| {
        let v = (p - rect.min) / rect.size();
        egui::Pos2::new(v.x.clamp(0.0, 1.0), v.y.clamp(0.0, 1.0))
    };
    let tolerance = 14.0;
    let mode_at = |p: egui::Pos2, c: [f32; 4]| {
        let r = to_screen(c);
        let inside_y = p.y > r.top() - tolerance && p.y < r.bottom() + tolerance;
        let inside_x = p.x > r.left() - tolerance && p.x < r.right() + tolerance;
        let left = inside_y && (p.x - r.left()).abs() < tolerance;
        let right = inside_y && (p.x - r.right()).abs() < tolerance;
        let top = inside_x && (p.y - r.top()).abs() < tolerance;
        let bottom = inside_x && (p.y - r.bottom()).abs() < tolerance;
        if left || right || top || bottom {
            CropDrag::Edges { left, top, right, bottom }
        } else if r.contains(p) {
            CropDrag::Move
        } else {
            CropDrag::New
        }
    };
    // Début du geste : on mémorise le mode, le cadre de départ et le point de départ.
    if response.drag_started() {
        if let Some(p) = response.interact_pointer_pos() {
            let mode = mode_at(p, current);
            let start = to_norm(p);
            ui.data_mut(|d| d.insert_temp(state_id, (mode, current, start)));
        }
    }
    let mut draft: Option<[f32; 4]> = ui.data(|d| d.get_temp(draft_id));
    if response.dragged() {
        let state: Option<(CropDrag, [f32; 4], egui::Pos2)> = ui.data(|d| d.get_temp(state_id));
        if let (Some((mode, start_crop, start)), Some(p)) = (state, response.interact_pointer_pos()) {
            let now = to_norm(p);
            let mut c = start_crop;
            match mode {
                CropDrag::New => {
                    c = [start.x.min(now.x), start.y.min(now.y), start.x.max(now.x), start.y.max(now.y)];
                }
                CropDrag::Move => {
                    let (w, h) = (c[2] - c[0], c[3] - c[1]);
                    let x = (c[0] + now.x - start.x).clamp(0.0, 1.0 - w);
                    let y = (c[1] + now.y - start.y).clamp(0.0, 1.0 - h);
                    c = [x, y, x + w, y + h];
                }
                CropDrag::Edges { left, top, right, bottom } => {
                    if left { c[0] = now.x.min(c[2] - 0.05); }
                    if top { c[1] = now.y.min(c[3] - 0.05); }
                    if right { c[2] = now.x.max(c[0] + 0.05); }
                    if bottom { c[3] = now.y.max(c[1] + 0.05); }
                }
            }
            draft = Some(c);
            ui.data_mut(|d| d.insert_temp(draft_id, c));
        }
    }
    // Fin du geste : on enregistre le cadre (s'il n'est pas minuscule).
    if response.drag_stopped() {
        if let Some(c) = draft.take() {
            if c[2] - c[0] >= 0.05 && c[3] - c[1] >= 0.05 {
                let id = app.selected_doc_mut().and_then(|d| d.pages.get_mut(index)).map(|p| {
                    p.crop = [c[0].max(0.0), c[1].max(0.0), c[2].min(1.0), c[3].min(1.0)];
                    p.id.clone()
                });
                if let Some(id) = id {
                    app.invalidate(&id);
                    app.persist_selected();
                }
            }
        }
        ui.data_mut(|d| {
            d.remove::<[f32; 4]>(draft_id);
            d.remove::<(CropDrag, [f32; 4], egui::Pos2)>(state_id);
        });
    }
    // Dessin : voile sur ce qui sera retiré, cadre et poignées.
    let shown = to_screen(draft.unwrap_or(current));
    let painter = ui.painter_at(area);
    let veil = Color32::from_black_alpha(110);
    painter.rect_filled(Rect::from_min_max(rect.min, egui::Pos2::new(rect.max.x, shown.top())), 0.0, veil);
    painter.rect_filled(Rect::from_min_max(egui::Pos2::new(rect.min.x, shown.bottom()), rect.max), 0.0, veil);
    painter.rect_filled(Rect::from_min_max(egui::Pos2::new(rect.min.x, shown.top()), egui::Pos2::new(shown.left(), shown.bottom())), 0.0, veil);
    painter.rect_filled(Rect::from_min_max(egui::Pos2::new(shown.right(), shown.top()), egui::Pos2::new(rect.max.x, shown.bottom())), 0.0, veil);
    painter.rect_stroke(shown, 0.0, Stroke::new(2.0_f32, colors::primary()), StrokeKind::Middle);
    for (x, y) in [
        (shown.left(), shown.top()), (shown.center().x, shown.top()), (shown.right(), shown.top()),
        (shown.left(), shown.center().y), (shown.right(), shown.center().y),
        (shown.left(), shown.bottom()), (shown.center().x, shown.bottom()), (shown.right(), shown.bottom()),
    ] {
        let handle = Rect::from_center_size(egui::Pos2::new(x, y), Vec2::splat(12.0));
        painter.rect(handle, 1.5, Color32::WHITE, Stroke::new(1.5_f32, colors::primary()), StrokeKind::Middle);
    }
    // Curseur adapté à l'action possible.
    if let Some(p) = response.hover_pos() {
        let cursor = match mode_at(p, current) {
            CropDrag::Move => egui::CursorIcon::Grab,
            CropDrag::New => egui::CursorIcon::Crosshair,
            CropDrag::Edges { left, top, right, bottom } => match (left || right, top || bottom) {
                (true, true) if (left && top) || (right && bottom) => egui::CursorIcon::ResizeNwSe,
                (true, true) => egui::CursorIcon::ResizeNeSw,
                (true, false) => egui::CursorIcon::ResizeHorizontal,
                _ => egui::CursorIcon::ResizeVertical,
            },
        };
        ui.ctx().set_cursor_icon(cursor);
    }
}

/// Bandeau « nouvelle version disponible », au-dessus de la barre principale.
fn update_banner(app: &mut Papier, ctx: &egui::Context) {
    let Some(found) = app.update_available.clone() else {
        return;
    };
    let mut action = None;
    egui::TopBottomPanel::top("update_banner")
        .frame(
            Frame::NONE
                .fill(colors::sidebar())
                .inner_margin(Margin::symmetric(26, 8)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                label(ui, t!("Papier {version} is available.", version = found.version), 13.0, colors::text());
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if app.update_installing {
                        muted(ui, t!("Downloading and checking…"));
                        return;
                    }
                    if outline(ui, t!("Skip this version")).clicked() {
                        action = Some("ignorer");
                    }
                    if outline(ui, t!("Later")).clicked() {
                        action = Some("plus-tard");
                    }
                    let text = if found.can_install() { t!("Install") } else { t!("Download") };
                    if primary(ui, text, true).clicked() {
                        action = Some("installer");
                    }
                });
            });
            // Ce qui change : sous la ligne des boutons, sur plusieurs lignes
            // si le texte est long (il débordait de la fenêtre).
            if let Some(notes) = &found.notes {
                let first = notes.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
                let first = first.trim_start_matches(['#', '-', '*', ' ']);
                if !first.is_empty() {
                    ui.add(egui::Label::new(egui::RichText::new(first).size(12.0).color(colors::muted())).wrap());
                }
            }
        });
    match action {
        Some("installer") => app.install_update(),
        Some("plus-tard") => app.update_available = None,
        Some("ignorer") => app.skip_update(),
        _ => {}
    }
}

/// Cadres rouges autour des mots recherchés, dans l'aperçu de la page.
fn search_boxes(app: &mut Papier, page: &crate::model::Page, terms: &[String], ui: &mut egui::Ui, page_rect: Rect) {
    if !crate::words::page_matches(page, terms) {
        return;
    }
    let Some(found) = app.page_words(page) else {
        if app.words_pending(&page.id) {
            ui.painter().text(
                page_rect.right_top() + Vec2::new(-8.0, 8.0),
                Align2::RIGHT_TOP,
                t!("Locating the words…"),
                FontId::proportional(11.0),
                colors::muted(),
            );
        }
        return;
    };
    let boxes = crate::words::matching(&found, terms);
    if boxes.is_empty() {
        // Mot présent dans le texte mais pas dans les positions : on refait le
        // repérage une fois ; s'il ne le localise toujours pas, on le signale.
        let message = if app.retry_words(page) || app.words_pending(&page.id) {
            t!("Locating the words…")
        } else {
            t!("Word found in the text, but not located on the image")
        };
        ui.painter().text(
            page_rect.right_top() + Vec2::new(-8.0, 8.0),
            Align2::RIGHT_TOP,
            message,
            FontId::proportional(11.0),
            colors::muted(),
        );
        return;
    }
    for word in &boxes {
        if let Some([x0, y0, x1, y1]) = crate::words::displayed(word, page.rotation, page.crop) {
            let rect = Rect::from_min_max(
                page_rect.min + Vec2::new(x0 * page_rect.width(), y0 * page_rect.height()),
                page_rect.min + Vec2::new(x1 * page_rect.width(), y1 * page_rect.height()),
            )
            .expand(3.0);
            ui.painter().rect_stroke(rect, 2.0, Stroke::new(2.0_f32, colors::search_hit()), StrokeKind::Outside);
        }
    }
}

/// Formulaire « Recherche avancée » : il écrit la recherche dans la barre,
/// où elle reste lisible et modifiable à la main.
/// Lien du panneau de gauche qui ouvre ou ferme la fenêtre de recherche avancée.
/// Le formulaire n'est plus déplié dans le panneau : la liste des documents
/// garde toute sa hauteur.
/// Champ « Date » : deux bornes, du … au …, sur la date du document.
/// Chaque borne accepte jj/mm/aa, mm/aa, aa (ou l'année sur quatre chiffres,
/// et 2024-03-12). « Du » seul : cette période-là ; « Au » seul : jusqu'à.
/// Partagé par le panneau de gauche et la recherche avancée (`place`).
/// Rend vrai si Entrée a été pressée dans un des deux champs.
fn date_filter(app: &mut Papier, ui: &mut egui::Ui, place: &str) -> bool {
    let empty = app.date_from.trim().is_empty() && app.date_to.trim().is_empty();
    let valid = empty || crate::query::period_text(&app.date_from, &app.date_to).is_some();
    let mut enter = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        label(ui, t!("Date"), 12.0, if empty { colors::muted() } else { colors::primary() })
            .on_hover_text(t!("Document date, from … to …: 15/03/24, 03/24 or 24 (a 4-digit year works too). With only the first box, that period alone; with only the second, everything until then."));
        let clear = if empty { 0.0 } else { 40.0 };
        let half = ((ui.available_width() - clear - 4.0) / 2.0).floor();
        let field = |ui: &mut egui::Ui, value: &mut String, hint: &str, salt: &str| {
            let blank = value.trim().is_empty();
            let mut edit = egui::TextEdit::singleline(value)
                .id_salt((place, salt))
                .hint_text(hint)
                .desired_width(half - 16.0)
                .margin(Vec2::new(8.0, 6.0));
            if !valid {
                edit = edit.text_color(colors::error());
            }
            // Case vide nettement grisée : on voit tout de suite ce qui est rempli.
            if blank {
                edit = edit.background_color(colors::border());
            }
            ui.add(edit)
        };
        let from = field(ui, &mut app.date_from, t!("from 01/23"), "du");
        let to = field(ui, &mut app.date_to, t!("to 06/24"), "au");
        for response in [&from, &to] {
            if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                enter = true;
            }
        }
        if from.changed() || to.changed() {
            app.page_index = 0;
            if app.side_tab == SideTab::Searches {
                app.side_tab = SideTab::Documents;
            }
        }
        if !empty && subtle(ui, "×").on_hover_text(t!("All dates")).clicked() {
            app.date_from.clear();
            app.date_to.clear();
        }
    });
    if !valid {
        label(ui, t!("Write dd/mm/yy, mm/yy or yy."), 11.0, colors::error());
    }
    enter
}

fn advanced_search(app: &mut Papier, ui: &mut egui::Ui) {
    let text = if app.advanced.open { t!("Close the advanced search") } else { t!("Advanced search…") };
    if subtle(ui, text).clicked() {
        if app.advanced.open {
            app.advanced.open = false;
            app.advanced.editing = None;
        } else {
            open_advanced_search(app);
        }
    }
}

/// Ouvre la recherche avancée. Si une recherche enregistrée est appliquée et
/// que la fenêtre sait la montrer, elle s'y ouvre pour être modifiée.
fn open_advanced_search(app: &mut Papier) {
    let saved = app
        .active_saved_search()
        .and_then(|id| app.saved_searches.iter().find(|s| s.id == id))
        .cloned();
    match saved {
        Some(saved) if crate::query::decompose(&saved.search).is_some() => app.edit_saved_search(&saved),
        _ => app.advanced.open = true,
    }
}

/// Fenêtre « Date du document » : choisir la date à la main, revenir à la
/// date lue dans le texte, ou indiquer que le document n'a pas de date.
fn date_editor_window(app: &mut Papier, ctx: &egui::Context) {
    let Some((id, mut year, mut month, mut day)) = app.date_editor.clone() else {
        return;
    };
    let Some(doc) = app.documents.iter().find(|d| d.id == id).cloned() else {
        app.date_editor = None;
        return;
    };
    let mut open = true;
    let mut choice: Option<model::DateChoice> = None;
    dialog(ctx, t!("Document date"), &mut open, |ui| {
        muted(ui, t!("The date written on the document (invoice, letter, certificate…). It is used by the period search."));
        space(ui, 14.0);
        let detected = crate::dates::detect(
            doc.pages.iter().map(|p| p.ocr.as_str()),
            doc.created_at.with_timezone(&chrono::Local).date_naive(),
        );
        muted(ui, match detected {
            Some(date) => t!("Found in the text: {date}", date = naive_long_date(date)),
            None => t!("No date found in the text.").to_string(),
        });
        muted(ui, t!("Imported on {date}", date = long_date(doc.created_at)));
        space(ui, 16.0);
        ui.horizontal(|ui| {
            label(ui, t!("Day"), 12.0, colors::muted());
            ui.add(egui::DragValue::new(&mut day).range(1..=31));
            space(ui, 8.0);
            label(ui, t!("Month"), 12.0, colors::muted());
            egui::ComboBox::from_id_salt("date_document_mois")
                .selected_text(model::month_name(month))
                .show_ui(ui, |ui| {
                    for m in 1..=12 {
                        ui.selectable_value(&mut month, m, model::month_name(m));
                    }
                });
            space(ui, 8.0);
            label(ui, t!("Year"), 12.0, colors::muted());
            ui.add(egui::DragValue::new(&mut year).range(1900..=2100));
        });
        let valid = chrono::NaiveDate::from_ymd_opt(year, month, day);
        if valid.is_none() {
            space(ui, 6.0);
            label(ui, t!("This day does not exist in this month."), 11.0, colors::error());
        }
        space(ui, 20.0);
        ui.horizontal(|ui| {
            if primary(ui, t!("Save the date"), valid.is_some()).clicked() {
                choice = valid.map(model::DateChoice::Set);
            }
            if outline(ui, t!("Use the date from the text")).clicked() {
                choice = Some(model::DateChoice::Auto);
            }
            if outline(ui, t!("No date")).on_hover_text(t!("The import date is used instead.")).clicked() {
                choice = Some(model::DateChoice::Without);
            }
        });
    });
    app.date_editor = Some((id.clone(), year, month, day));
    if let Some(choice) = choice {
        if let Some(d) = app.documents.iter_mut().find(|d| d.id == id) {
            d.date_choice = choice;
            d.modified_at = chrono::Utc::now();
            let result = app.store.save_document(d).map_err(|e| e.to_string());
            if let Err(e) = result {
                app.notify(e, true);
            }
        }
        open = false;
    }
    if !open {
        app.date_editor = None;
    }
}

/// Bouton de droite d'une puce de recherche.
#[derive(Clone, Copy, PartialEq)]
enum ChipSide {
    /// × : exclure (ou retirer un mot).
    Cross,
    /// ↺ : revenir en arrière (étiquette exclue → neutre).
    Undo,
}

/// Puce de la recherche avancée, à trois états : `None` neutre, `Some(false)`
/// « avec » (✓), `Some(true)` « sans » (barrée, rouge). Le nom et le bouton de
/// droite se cliquent séparément ; le clic droit sur le nom vaut le bouton.
fn search_chip(
    ui: &mut egui::Ui,
    id: egui::Id,
    text: &str,
    dot: Option<Color32>,
    count: Option<usize>,
    state: Option<bool>,
    side: ChipSide,
    enabled: bool,
) -> (egui::Response, egui::Response) {
    let with = state == Some(false);
    let without = state == Some(true);
    let height = 26.0;
    let font = if with { strong_font(12.5) } else { FontId::proportional(12.5) };
    let text_color = if without { colors::error() } else { colors::text() };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, text_color);
    let mark = match state {
        Some(false) => Some(("✓", colors::primary_dark())),
        Some(true) => Some(("−", colors::error())),
        None => None,
    };
    let mark_galley = mark.map(|(m, c)| ui.painter().layout_no_wrap(m.to_string(), strong_font(12.5), c));
    let count_galley =
        count.map(|n| ui.painter().layout_no_wrap(n.to_string(), FontId::proportional(10.5), colors::muted()));
    let side_width = 22.0;
    let mut width = 9.0;
    if let Some(g) = &mark_galley {
        width += g.size().x + 5.0;
    }
    if dot.is_some() {
        width += 7.0 + 6.0;
    }
    width += galley.size().x;
    if let Some(g) = &count_galley {
        width += 5.0 + g.size().x;
    }
    width += 4.0 + side_width;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let side_rect = egui::Rect::from_min_max(egui::pos2(rect.right() - side_width, rect.top()), rect.max);
    let main_rect = egui::Rect::from_min_max(rect.min, egui::pos2(side_rect.left(), rect.bottom()));
    // Puce grisée : visible (avec son nombre) mais pas cliquable.
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let main = ui.interact(main_rect, id.with("nom"), sense);
    let side_response = ui.interact(side_rect, id.with("bouton"), sense);
    let hovered = enabled && (main.hovered() || side_response.hovered());
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (fill, edge) = if with {
        (colors::primary_pale(), colors::primary())
    } else if without {
        (tint(colors::error(), 0.16), colors::error())
    } else if hovered {
        (colors::hover(), colors::control_edge())
    } else {
        (colors::control(), colors::control_edge())
    };
    let mut painter = ui.painter().clone();
    if !enabled {
        painter.multiply_opacity(0.4);
    }
    let painter = &painter;
    painter.rect(rect, 13.0, fill, Stroke::new(1.0_f32, edge), egui::StrokeKind::Inside);
    let mid = rect.center().y;
    let mut x = rect.left() + 9.0;
    if let Some(g) = mark_galley {
        let w = g.size().x;
        painter.galley(egui::pos2(x, mid - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        x += w + 5.0;
    }
    if let Some(color) = dot {
        painter.circle_filled(egui::pos2(x + 3.5, mid), 3.5, color);
        x += 7.0 + 6.0;
    }
    let text_width = galley.size().x;
    let text_pos = egui::pos2(x, mid - galley.size().y / 2.0);
    painter.galley(text_pos, galley, Color32::PLACEHOLDER);
    if without {
        painter.line_segment(
            [egui::pos2(x, mid + 0.5), egui::pos2(x + text_width, mid + 0.5)],
            Stroke::new(1.2_f32, colors::error()),
        );
    }
    x += text_width;
    if let Some(g) = count_galley {
        painter.galley(egui::pos2(x + 5.0, mid - g.size().y / 2.0 + 0.5), g, Color32::PLACEHOLDER);
    }
    // Bouton de droite : toujours visible sur une puce choisie, au survol sinon.
    if state.is_some() || hovered {
        let line = if side_response.hovered() { edge } else { edge.gamma_multiply(0.6) };
        painter.line_segment(
            [egui::pos2(side_rect.left(), rect.top() + 5.0), egui::pos2(side_rect.left(), rect.bottom() - 5.0)],
            Stroke::new(1.0_f32, line),
        );
        let color = if without {
            colors::error()
        } else if side_response.hovered() {
            colors::text()
        } else {
            colors::muted()
        };
        let c = side_rect.center() + Vec2::new(-1.0, 0.0);
        match side {
            ChipSide::Cross => {
                let r = 3.6;
                let stroke = Stroke::new(1.4_f32, color);
                painter.line_segment([c + Vec2::new(-r, -r), c + Vec2::new(r, r)], stroke);
                painter.line_segment([c + Vec2::new(-r, r), c + Vec2::new(r, -r)], stroke);
            }
            ChipSide::Undo => {
                // Flèche en arc de cercle (↺), dessinée : le symbole manque dans Inter.
                let r = 4.4;
                let stroke = Stroke::new(1.4_f32, color);
                let at = |deg: f32| c + Vec2::new(deg.to_radians().cos() * r, deg.to_radians().sin() * r);
                let points: Vec<egui::Pos2> = (0..=12).map(|i| at(-20.0 - i as f32 * 22.0)).collect();
                painter.add(egui::Shape::line(points, stroke));
                // Pointe de flèche au début de l'arc, à droite.
                let start = at(-20.0);
                painter.line_segment([start, start + Vec2::new(0.6, 3.4)], stroke);
            }
        }
    }
    (main, side_response)
}

/// « a, b et c » (ou « a, b ni c » pour une liste d'exclusions).
fn spoken_list(items: &[String], exclusions: bool) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => {
            let list = rest.join(", ");
            if exclusions {
                t!("{list} or {last}", list = list, last = last)
            } else {
                t!("{list} and {last}", list = list, last = last)
            }
        }
    }
}

/// La recherche du formulaire relue en une phrase.
fn advanced_summary(app: &Papier, words: &[(String, bool)]) -> String {
    let mut parts = Vec::new();
    let with_tags: Vec<String> = app.advanced.tags.iter().filter(|(_, ex)| !ex).map(|(n, _)| n.clone()).collect();
    let with_words: Vec<String> = words.iter().filter(|(_, ex)| !ex).map(|(w, _)| w.clone()).collect();
    let without: Vec<String> = app
        .advanced
        .tags
        .iter()
        .chain(words.iter())
        .filter(|(_, ex)| *ex)
        .map(|(n, _)| n.clone())
        .collect();
    if !with_tags.is_empty() {
        parts.push(t!("with {tags}", tags = spoken_list(&with_tags, false)));
    }
    if !with_words.is_empty() {
        parts.push(t!("containing {words}", words = spoken_list(&with_words, false)));
    }
    if !without.is_empty() {
        parts.push(t!("without {items}", items = spoken_list(&without, true)));
    }
    if !app.advanced.issuer.is_empty() {
        parts.push(t!("issued by {issuer}", issuer = app.advanced.issuer));
    }
    let money = crate::amounts::format_amount;
    match app.advanced.amount() {
        (Some(low), Some(high)) if low == high => parts.push(t!("of {amount}", amount = money(low))),
        (Some(low), Some(high)) => parts.push(t!("from {low} to {high}", low = money(low.min(high)), high = money(low.max(high)))),
        (Some(low), None) => parts.push(t!("of at least {amount}", amount = money(low))),
        (None, Some(high)) => parts.push(t!("of at most {amount}", amount = money(high))),
        (None, None) => {}
    }
    if crate::query::period_text(&app.date_from, &app.date_to).is_some() {
        let (from, to) = (app.date_from.trim(), app.date_to.trim());
        parts.push(match (from.is_empty(), to.is_empty()) {
            (false, true) => t!("dated {period}", period = from),
            (true, false) => t!("dated up to {to}", to = to),
            _ if from == to => t!("dated {period}", period = from),
            _ => t!("dated from {from} to {to}", from = from, to = to),
        });
    }
    if parts.is_empty() {
        t!("All documents.").to_string()
    } else {
        t!("Documents {conditions}.", conditions = parts.join(", "))
    }
}

/// Raccourcis de dates : (texte du bouton, du, au).
fn date_presets() -> Vec<(String, String, String)> {
    use chrono::Datelike;
    let today = chrono::Local::now().date_naive();
    let year = today.year();
    let first = today.with_day(1).unwrap_or(today);
    let start = first.checked_sub_months(chrono::Months::new(11)).unwrap_or(first);
    vec![
        (t!("This year").to_string(), year.to_string(), String::new()),
        ((year - 1).to_string(), (year - 1).to_string(), String::new()),
        (
            t!("Last 12 months").to_string(),
            start.format("%m/%Y").to_string(),
            today.format("%m/%Y").to_string(),
        ),
    ]
}

/// Fenêtre flottante de recherche avancée, posée à côté du panneau de gauche.
/// Elle se déplace librement et ne cache pas la liste des documents.
///
/// Étiquettes et mots en puces à trois états (modèle des filtres par
/// étiquettes du magasin Steam ou de Paperless-ngx) : un clic sur le nom
/// = « avec », × = « sans ». Tout ce qui est « avec » doit être dans le
/// document (ET) ; le OU reste possible dans la barre de recherche.
fn advanced_search_window(app: &mut Papier, ctx: &egui::Context) {
    if !app.advanced.open {
        return;
    }
    let screen = ctx.input(|input| input.viewport().inner_rect.unwrap_or(input.screen_rect()));
    let left = if app.sidebar_open { 294.0 + 14.0 } else { 16.0 };
    let width = 400.0_f32.min((screen.width() - left - 16.0).max(260.0));
    let max_height = (screen.height() - 64.0 - 16.0).max(240.0);
    let mut open = true;
    let mut save = false;
    let mut launch = false;
    let mut update = false;
    // Recherche enregistrée en cours de modification.
    let editing = app
        .advanced
        .editing
        .as_ref()
        .and_then(|id| app.saved_searches.iter().find(|s| &s.id == id))
        .cloned();
    egui::Window::new(t!("Advanced search"))
        .id(egui::Id::new("fenetre_recherche_avancee"))
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .default_pos(egui::pos2(left, 64.0))
        .default_width(width)
        .frame(
            Frame::window(&ctx.style())
                .fill(colors::surface())
                .stroke(Stroke::new(1.0_f32, colors::border()))
                .shadow(egui::Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 2,
                    color: Color32::from_black_alpha(60),
                })
                .corner_radius(12)
                .inner_margin(Margin::same(14)),
        )
        .max_height(max_height)
        .min_height(max_height)
        .show(ctx, |ui| {
            // Écran bas : le contenu défile au lieu de dépasser de l'écran.
            // Toute la hauteur de la fenêtre de Papier : la liste des
            // étiquettes profite de la place ; le contenu défile s'il le faut.
            // Les boutons restent en bas, hors du défilement.
            let scroll_height = (max_height - 60.0 - 120.0).max(120.0);
            let words = egui::ScrollArea::vertical()
                .id_salt("recherche_avancee_defilement")
                .max_height(scroll_height)
                .min_scrolled_height(scroll_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
            ui.set_width(width - 28.0);
            ui.set_max_width(width - 28.0);
            if let Some(saved) = &editing {
                Frame::new()
                    .fill(tint(colors::primary(), 0.16))
                    .corner_radius(7)
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        label(ui, &t!("Changing the saved search “{name}”", name = truncate(&saved.name, 30)), 12.5, colors::primary_dark());
                    });
                space(ui, 10.0);
            }
            let section = |ui: &mut egui::Ui, title: &str, hint: &str| {
                ui.horizontal(|ui| {
                    label(ui, title, 10.0, colors::muted());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        label(ui, hint, 10.5, colors::muted());
                    });
                });
            };

            // — Étiquettes —
            section(ui, t!("TAGS"), t!("click = with · × = without"));
            space(ui, 4.0);
            if app.tags.is_empty() {
                muted(ui, t!("No tag yet."));
            } else {
                ui.add(
                    egui::TextEdit::singleline(&mut app.advanced.tag_filter)
                        .id_salt("recherche_avancee_filtre")
                        .hint_text(t!("Filter the tags…"))
                        .desired_width(f32::INFINITY)
                        .margin(Vec2::new(8.0, 5.0)),
                );
                space(ui, 6.0);
            }
            // Critères en cours dans la fenêtre (mots tapés compris) : les choix
            // qui ne laisseraient aucun document sont grisés.
            let mut current_words = app.advanced.words.clone();
            for term in crate::query::form_terms(&app.advanced.word_input) {
                if !current_words.iter().any(|(w, _)| w == &term.0) {
                    current_words.push(term);
                }
            }
            let without_issuer = app.advanced.with_expense(crate::query::compose(&app.advanced.tags, &current_words), "");
            let composed = app.advanced.query(&current_words);
            let with_period = |query: &str, from: &str, to: &str| match crate::query::period_text(from, to) {
                Some(period) if query.is_empty() => period,
                Some(period) => format!("{query} {period}"),
                None => query.to_string(),
            };
            let base_search = with_period(&composed, &app.date_from, &app.date_to);
            let base: Vec<usize> = app
                .filter_cache
                .filter(&app.documents, &base_search, app.tag_filter.as_deref(), app.collection_filter.as_deref(), app.list_view)
                .to_vec();
            let mut counts: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
            for &i in &base {
                for tag in &app.documents[i].tags {
                    *counts.entry(tag.id.as_str()).or_default() += 1;
                }
            }
            // Étiquettes choisies en tête (ordre des clics), puis les autres.
            let wanted = crate::query::normalize(app.advanced.tag_filter.trim());
            let mut shown: Vec<(&crate::model::Tag, Option<bool>)> = app
                .advanced
                .tags
                .iter()
                .filter_map(|(name, ex)| app.tags.iter().find(|t| &t.name == name).map(|t| (t, Some(*ex))))
                .collect();
            shown.extend(
                app.tags
                    .iter()
                    .filter(|t| !app.advanced.tags.iter().any(|(n, _)| n == &t.name))
                    .filter(|t| wanted.is_empty() || crate::query::normalize(&t.name).contains(&wanted))
                    .map(|t| (t, None)),
            );
            let mut tag_click: Option<(String, Option<bool>)> = None;
            egui::ScrollArea::vertical()
                .id_salt("recherche_avancee_etiquettes")
                .max_height((max_height - 730.0).max(140.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        for (tag, state) in &shown {
                            let color = readable_on(tag_color(tag), colors::control());
                            let side = if *state == Some(true) { ChipSide::Undo } else { ChipSide::Cross };
                            let count = counts.get(tag.id.as_str()).copied().unwrap_or(0);
                            // Étiquette absente des documents trouvés : la choisir ne
                            // laisserait rien (avec) ou ne changerait rien (sans).
                            let usable = state.is_some() || count > 0;
                            let (main, side_click) = search_chip(
                                ui,
                                egui::Id::new(("puce_etiquette", &tag.id)),
                                &tag.name,
                                Some(color),
                                Some(count),
                                *state,
                                side,
                                usable,
                            );
                            let main = if usable { main } else { main.on_hover_text(t!("No document found with the other criteria")) };
                            let side_click = side_click
                                .on_hover_text(if *state == Some(true) { t!("Back to neutral") } else { t!("Without this tag") });
                            let new_state = if main.clicked() {
                                // Clic sur le nom : avec ; de nouveau : neutre.
                                Some(if state.is_none() { Some(false) } else { None })
                            } else if side_click.clicked() || main.secondary_clicked() {
                                Some(if *state == Some(true) { None } else { Some(true) })
                            } else {
                                None
                            };
                            if let Some(new_state) = new_state {
                                tag_click = Some((tag.name.clone(), new_state));
                            }
                        }
                        if shown.is_empty() && !app.tags.is_empty() {
                            muted(ui, t!("No tag matches."));
                        }
                    });
                });
            if let Some((name, state)) = tag_click {
                let tags = &mut app.advanced.tags;
                match (tags.iter().position(|(n, _)| n == &name), state) {
                    (Some(i), None) => {
                        tags.remove(i);
                    }
                    (Some(i), Some(ex)) => tags[i].1 = ex,
                    (None, Some(ex)) => tags.push((name, ex)),
                    (None, None) => {}
                }
            }
            // Une étiquette supprimée ou renommée ne reste pas choisie en secret.
            let names: Vec<String> = app.tags.iter().map(|t| t.name.clone()).collect();
            app.advanced.tags.retain(|(n, _)| names.contains(n));

            // — Collection —
            space(ui, 14.0);
            section(ui, t!("COLLECTION"), "");
            space(ui, 4.0);
            if app.collections.is_empty() {
                muted(ui, t!("No collection yet."));
            } else {
                let current = app
                    .collection_filter
                    .as_ref()
                    .and_then(|id| app.collections.iter().find(|c| &c.id == id))
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| t!("All collections").to_string());
                let mut chosen = app.collection_filter.clone();
                // Nombre de documents trouvés dans chaque collection (sans tenir
                // compte de la collection choisie) : les collections vides sont grisées.
                let others: Vec<usize> = app
                    .filter_cache
                    .filter(&app.documents, &base_search, app.tag_filter.as_deref(), None, app.list_view)
                    .to_vec();
                let collections: Vec<(crate::model::Collection, usize)> = app
                    .collections
                    .iter()
                    .map(|c| {
                        let n = others.iter().filter(|&&i| app.documents[i].collections.iter().any(|d| d.id == c.id)).count();
                        (c.clone(), n)
                    })
                    .collect();
                egui::ComboBox::from_id_salt("recherche_avancee_collection")
                    .width(ui.available_width() - 8.0)
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut chosen, None, format!("{} ({})", t!("All collections"), others.len()));
                        for (collection, n) in &collections {
                            let selected = chosen.as_deref() == Some(collection.id.as_str());
                            ui.add_enabled_ui(*n > 0 || selected, |ui| {
                                ui.selectable_value(&mut chosen, Some(collection.id.clone()), format!("{} ({n})", collection.name));
                            });
                        }
                    });
                if chosen != app.collection_filter {
                    app.collection_filter = chosen;
                    app.page_index = 0;
                }
            }

            // — Émetteur et montant —
            space(ui, 12.0);
            section(ui, t!("ISSUER"), "");
            space(ui, 4.0);
            let issuers = app.known_issuers();
            if issuers.is_empty() && app.advanced.issuer.is_empty() {
                muted(ui, t!("No issuer yet."));
            } else {
                // Documents trouvés avec les autres critères, par émetteur.
                let others: Vec<String> = {
                    let search = with_period(&without_issuer, &app.date_from, &app.date_to);
                    let found = app
                        .filter_cache
                        .filter(&app.documents, &search, app.tag_filter.as_deref(), app.collection_filter.as_deref(), app.list_view);
                    found.iter().map(|&i| crate::query::tag_key(&app.documents[i].expense.issuer)).collect()
                };
                let current = app.advanced.issuer.clone();
                egui::ComboBox::from_id_salt("recherche_avancee_emetteur")
                    .width(ui.available_width() - 8.0)
                    .height(300.0)
                    .selected_text(if current.is_empty() { t!("All issuers").to_string() } else { current.clone() })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut app.advanced.issuer, String::new(), format!("{} ({})", t!("All issuers"), others.len()));
                        for (name, _) in &issuers {
                            let key = crate::query::tag_key(name);
                            // Même règle que la recherche : une partie du nom suffit.
                            let n = others.iter().filter(|issuer| !issuer.is_empty() && issuer.contains(&key)).count();
                            ui.add_enabled_ui(n > 0 || *name == current, |ui| {
                                ui.selectable_value(&mut app.advanced.issuer, name.clone(), format!("{name} ({n})"));
                            });
                        }
                    });
            }
            space(ui, 12.0);
            section(ui, t!("AMOUNT"), "");
            space(ui, 4.0);
            let mut amount_ok = true;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (value, hint, salt) in [
                    (&mut app.advanced.amount_from, t!("from 50"), "montant_de"),
                    (&mut app.advanced.amount_to, t!("to 100"), "montant_a"),
                ] {
                    let ok = value.trim().is_empty() || crate::amounts::parse_amount(value).is_some();
                    amount_ok &= ok;
                    let mut edit = egui::TextEdit::singleline(value)
                        .id_salt(salt)
                        .hint_text(hint)
                        .desired_width(110.0)
                        .margin(Vec2::new(8.0, 6.0));
                    if !ok {
                        edit = edit.text_color(colors::error());
                    }
                    if ui.add(edit).lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        launch = true;
                    }
                }
                label(ui, "€", 13.0, colors::muted());
            });
            if !amount_ok {
                label(ui, t!("This amount cannot be read (example: 84,20)."), 11.0, colors::error());
            }

            // — Mots —
            space(ui, 12.0);
            section(ui, t!("WORDS"), t!("Enter = add · click = with/without · × = remove"));
            space(ui, 4.0);
            let mut word_enter = false;
            let mut remove_word: Option<usize> = None;
            let mut toggle_word: Option<usize> = None;
            let input_id = egui::Id::new("recherche_avancee_mot");
            let focused = ctx.memory(|m| m.has_focus(input_id));
            Frame::new()
                .fill(colors::sunken())
                .stroke(Stroke::new(1.0_f32, if focused { colors::primary() } else { colors::border() }))
                .corner_radius(6)
                .inner_margin(Margin::same(5))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        for (i, (word, ex)) in app.advanced.words.iter().enumerate() {
                            let (main, side) = search_chip(
                                ui,
                                egui::Id::new(("puce_mot", i)),
                                word,
                                None,
                                None,
                                Some(*ex),
                                ChipSide::Cross,
                                true,
                            );
                            let main = main.on_hover_text(if *ex { t!("Click: look for this word") } else { t!("Click: exclude this word") });
                            if main.clicked() || main.secondary_clicked() {
                                toggle_word = Some(i);
                            }
                            if side.on_hover_text(t!("Remove")).clicked() {
                                remove_word = Some(i);
                            }
                        }
                        let was_empty = app.advanced.word_input.is_empty();
                        let hint = if app.advanced.words.is_empty() { t!("contract \"user guide\" -draft") } else { "" };
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut app.advanced.word_input)
                                .id(input_id)
                                .hint_text(hint)
                                .frame(false)
                                .desired_width(ui.available_width().max(90.0))
                                .margin(Vec2::new(4.0, 4.0)),
                        );
                        if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            word_enter = true;
                        }
                        // Retour arrière dans le champ vide : retire le dernier mot.
                        if response.has_focus() && was_empty && ui.input(|i| i.key_pressed(egui::Key::Backspace)) {
                            app.advanced.words.pop();
                        }
                    });
                });
            if let Some(i) = toggle_word {
                app.advanced.words[i].1 = !app.advanced.words[i].1;
            }
            if let Some(i) = remove_word {
                app.advanced.words.remove(i);
            }
            if word_enter {
                if app.advanced.word_input.trim().is_empty() {
                    // Entrée dans le champ vide : lancer la recherche.
                    launch = true;
                } else {
                    add_typed_words(&mut app.advanced);
                    ctx.memory_mut(|m| m.request_focus(input_id));
                }
            }

            // — Phrase récapitulative —
            let mut words = app.advanced.words.clone();
            for term in crate::query::form_terms(&app.advanced.word_input) {
                if !words.iter().any(|(w, _)| w == &term.0) {
                    words.push(term);
                }
            }
            space(ui, 10.0);
            Frame::new().fill(colors::sunken()).corner_radius(8).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                label(ui, advanced_summary(app, &words), 12.0, colors::muted());
            });

            // — Date —
            space(ui, 12.0);
            label(ui, t!("DOCUMENT DATE"), 10.0, colors::muted());
            space(ui, 4.0);
            if date_filter(app, ui, "advanced") {
                launch = true;
            }
            space(ui, 2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (text, from, to) in date_presets() {
                    let chosen = app.date_from.trim() == from && app.date_to.trim() == to;
                    let found = app
                        .filter_cache
                        .filter(&app.documents, &with_period(&composed, &from, &to), app.tag_filter.as_deref(), app.collection_filter.as_deref(), app.list_view)
                        .len();
                    let button = egui::Button::new(
                        egui::RichText::new(text).size(11.5).color(if chosen { colors::primary_dark() } else { colors::muted() }),
                    )
                    .fill(if chosen { colors::primary_pale() } else { Color32::TRANSPARENT })
                    .stroke(Stroke::new(1.0_f32, if chosen { colors::primary() } else { colors::control_edge() }))
                    .corner_radius(12);
                    let response = ui
                        .add_enabled(chosen || found > 0, button)
                        .on_hover_text(t!("{count} document(s)", count = found))
                        .on_disabled_hover_text(t!("No document found with the other criteria"));
                    if response.clicked() {
                        if chosen {
                            app.date_from.clear();
                            app.date_to.clear();
                        } else {
                            app.date_from = from;
                            app.date_to = to;
                        }
                        app.page_index = 0;
                    }
                }
            });
            words
                })
                .inner;

            // — Boutons —
            space(ui, 4.0);
            line(ui);
            let query = app.advanced.query(&words);
            let full = match crate::query::period_text(&app.date_from, &app.date_to) {
                Some(period) if query.is_empty() => period,
                Some(period) => format!("{query} {period}"),
                None => query.clone(),
            };
            let key = {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                full.hash(&mut h);
                app.tag_filter.hash(&mut h);
                app.collection_filter.hash(&mut h);
                app.list_view.hash(&mut h);
                for doc in &app.documents {
                    doc.id.hash(&mut h);
                    doc.modified_at.hash(&mut h);
                }
                h.finish()
            };
            let count = match app.advanced.count {
                Some((k, n)) if k == key => n,
                _ => {
                    let n = app
                        .filter_cache
                        .filter(&app.documents, &full, app.tag_filter.as_deref(), app.collection_filter.as_deref(), app.list_view)
                        .len();
                    app.advanced.count = Some((key, n));
                    n
                }
            };
            space(ui, 14.0);
            if let Some(saved) = &editing {
                // Modification : mettre à jour la recherche, ou en faire une nouvelle.
                muted(ui, match count {
                    0 => t!("No matching document").to_string(),
                    n => t!("{count} document(s) found today.", count = n),
                });
                space(ui, 6.0);
                ui.horizontal(|ui| {
                    if primary(ui, &t!("Update “{name}”", name = truncate(&saved.name, 20)), true)
                        .on_hover_text(t!("The search keeps its name and takes the current search, dates and filters"))
                        .clicked()
                    {
                        launch = true;
                        update = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new(t!("Save as a new search…")).size(12.5).color(colors::text()))
                                .fill(colors::surface())
                                .stroke(Stroke::new(1.0_f32, colors::border()))
                                .corner_radius(7)
                                .min_size(Vec2::new(0.0, 36.0)),
                        )
                        .clicked()
                    {
                        launch = true;
                        save = true;
                    }
                });
            } else {
            ui.horizontal(|ui| {
                let text = match count {
                    0 => t!("No matching document").to_string(),
                    1 => t!("Show 1 document").to_string(),
                    n => t!("Show {count} documents", count = n),
                };
                if primary(ui, &text, true).clicked() {
                    launch = true;
                }
                let something = app.collection_filter.is_some()
                    || !app.advanced.tags.is_empty()
                    || !app.advanced.words.is_empty()
                    || !app.advanced.issuer.is_empty()
                    || app.advanced.amount() != (None, None)
                    || !app.advanced.word_input.trim().is_empty()
                    || !app.date_from.trim().is_empty()
                    || !app.date_to.trim().is_empty();
                if ui
                    .add_enabled(
                        something,
                        egui::Button::new(egui::RichText::new(t!("Save the search…")).size(12.5).color(colors::text()))
                            .fill(colors::surface())
                            .stroke(Stroke::new(1.0_f32, colors::border()))
                            .corner_radius(7)
                            .min_size(Vec2::new(0.0, 36.0)),
                    )
                    .on_hover_text(t!("Give this search a name to find it again in the Searches tab"))
                    .clicked()
                {
                    launch = true;
                    save = true;
                }
            });
            }
            space(ui, 4.0);
            if subtle(ui, t!("Clear all")).clicked() {
                app.advanced = AdvancedSearch { open: true, editing: app.advanced.editing.clone(), ..AdvancedSearch::default() };
                app.collection_filter = None;
                app.search.clear();
                app.date_from.clear();
                app.date_to.clear();
            }
            space(ui, 8.0);
            label(ui, t!("In the bar: #tag · -#tag · -word · \"phrase\" · OR · @collection · date:2024 · issuer:edf · amount>100 · ( )"), 11.0, colors::muted());
        });
    if launch {
        add_typed_words(&mut app.advanced);
        app.search = app.advanced.query(&app.advanced.words);
        app.page_index = 0;
        if app.side_tab == SideTab::Searches {
            app.side_tab = SideTab::Documents;
        }
        // La fenêtre se ferme pour laisser voir les documents trouvés.
        app.advanced.open = false;
        app.advanced.editing = None;
        if update {
            if let Some(saved) = &editing {
                if app.has_criteria() {
                    app.replace_saved_search(&saved.id);
                } else {
                    app.notify(t!("Nothing to search: the search was not changed."), true);
                }
            }
        }
        if save && app.has_criteria() {
            app.search_draft = Some(crate::SearchDraft { id: None, name: app.suggested_search_name() });
        }
    }
    if !open {
        app.advanced.open = false;
        app.advanced.editing = None;
    }
}

/// Ajoute aux puces les mots tapés dans le champ (un `-` devant : exclu).
fn add_typed_words(advanced: &mut AdvancedSearch) {
    for (word, ex) in crate::query::form_terms(&advanced.word_input) {
        match advanced.words.iter_mut().find(|(w, _)| *w == word) {
            Some(existing) => existing.1 = ex,
            None => advanced.words.push((word, ex)),
        }
    }
    advanced.word_input.clear();
}

/// Pastilles de couleur ; `current` reste proposée si elle n'est pas dans la palette.
fn color_picker(ui: &mut egui::Ui, selected: &mut String) {
    ui.horizontal_wrapped(|ui| {
        let mut colors: Vec<String> = PALETTE.iter().map(|c| c.to_string()).collect();
        if !colors.iter().any(|c| c.eq_ignore_ascii_case(selected)) {
            colors.insert(0, selected.clone());
        }
        for color in colors {
            let chosen = color.eq_ignore_ascii_case(selected);
            let (rect, response) = ui.allocate_exact_size(Vec2::new(27.0, 27.0), Sense::click());
            ui.painter().circle(
                rect.center(),
                if chosen { 10.0 } else { 8.0 },
                hex(&color),
                if chosen { Stroke::new(2.0_f32, colors::text()) } else { Stroke::NONE },
            );
            if response.clicked() {
                *selected = color;
            }
        }
    });
}

/// Fenêtre « Gérer les étiquettes » : créer, modifier (nom, couleur), supprimer.
fn tag_management(app: &mut Papier, ui: &mut egui::Ui) {
    label(ui, t!("NEW TAG"), 10.0, colors::muted());
    space(ui, 8.0);
    let mut new_color = PALETTE[app.tag_color % PALETTE.len()].to_string();
    let name = ui.add(
        egui::TextEdit::singleline(&mut app.tag_draft)
            .hint_text(t!("Tag name"))
            .desired_width(f32::INFINITY),
    );
    space(ui, 8.0);
    color_picker(ui, &mut new_color);
    if let Some(index) = PALETTE.iter().position(|c| c.eq_ignore_ascii_case(&new_color)) {
        app.tag_color = index;
    }
    space(ui, 10.0);
    let enter = name.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    if (primary(ui, t!("Create the tag"), !app.tag_draft.trim().is_empty()).clicked() || enter)
        && !app.tag_draft.trim().is_empty()
    {
        let draft = app.tag_draft.trim().to_string();
        match app.store.create_tag(&draft, &new_color) {
            Ok(tag) if tag.name.eq_ignore_ascii_case(&draft) && app.tags.iter().any(|t| t.id == tag.id) => {
                app.notify(t!("The tag “{name}” already exists.", name = tag.name), true);
            }
            Ok(tag) => {
                app.notify(t!("Tag “{name}” created.", name = tag.name), false);
                app.tag_draft.clear();
                app.reload_tags();
            }
            Err(error) => app.notify(t!("Could not create: {error}", error = error), true),
        }
    }
    space(ui, 18.0);
    line(ui);
    usual_retentions(app, ui);
    space(ui, 14.0);
    label(ui, t!("EXISTING TAGS"), 10.0, colors::muted());
    space(ui, 6.0);
    if app.tags.is_empty() {
        muted(ui, t!("No tag yet."));
    }
    for tag in app.tags.clone() {
        let count = app.documents.iter().filter(|d| d.tags.iter().any(|t| t.id == tag.id)).count();
        let editing = app.tag_edit.as_ref().is_some_and(|(id, _, _)| id == &tag.id);
        let confirming = app.tag_delete.as_deref() == Some(tag.id.as_str());
        let converting = app.tag_convert.as_deref() == Some(tag.id.as_str());
        space(ui, 6.0);
        if converting {
            tag_conversion(app, ui, &tag, count);
        } else if editing {
            let Some((_, name, color)) = app.tag_edit.as_mut() else { continue };
            let field = ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
            space(ui, 6.0);
            color_picker(ui, color);
            space(ui, 12.0);
            retention_editor(ui, &mut app.tag_edit_retention, &tag.name);
            space(ui, 10.0);
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let mut save = enter;
            let mut cancel = false;
            ui.horizontal(|ui| {
                save |= primary(ui, t!("Save"), true).clicked();
                cancel = outline(ui, t!("Cancel")).clicked();
            });
            if save {
                if let Some((id, name, color)) = app.tag_edit.take() {
                    let merging = app.tags.iter().any(|t| t.id != id && t.name.eq_ignore_ascii_case(name.trim()));
                    match app.store.update_tag(&id, &name, &color) {
                        Ok(kept) => {
                            let mut retention = app.tag_edit_retention;
                            retention.chosen = true;
                            if let Err(error) = app.store.set_tag_retention(&kept, &retention) {
                                app.notify(t!("Could not change: {error}", error = error), true);
                            }
                            app.notify(
                                if merging {
                                    t!("Tag merged with the existing “{name}”.", name = name.trim())
                                } else {
                                    t!("Tag “{name}” changed.", name = name.trim())
                                },
                                false,
                            );
                            app.reload_tags();
                        }
                        Err(error) => {
                            app.notify(t!("Could not change: {error}", error = error), true);
                            app.tag_edit = Some((id, name, color));
                        }
                    }
                }
            } else if cancel {
                app.tag_edit = None;
            }
        } else if confirming {
            muted(ui, t!("Delete “{name}”? {count} document(s) will lose it; the documents themselves are kept.", name = tag.name, count = count));
            space(ui, 6.0);
            ui.horizontal(|ui| {
                if primary(ui, t!("Delete"), true).clicked() {
                    app.delete_tag(&tag.id);
                    app.tag_delete = None;
                }
                if outline(ui, t!("Cancel")).clicked() {
                    app.tag_delete = None;
                }
            });
        } else {
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(Vec2::new(14.0, 20.0), Sense::hover());
                ui.painter().circle(dot.center(), 5.0, tag_color(&tag), Stroke::NONE);
                label(ui, &tag.name, 13.0, colors::text());
                muted(ui, format!("· {count}"));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if subtle(ui, t!("Delete")).clicked() {
                        app.tag_delete = Some(tag.id.clone());
                        app.tag_edit = None;
                        app.tag_convert = None;
                    }
                    if subtle(ui, t!("Edit")).clicked() {
                        app.tag_edit = Some((tag.id.clone(), tag.name.clone(), tag.color.clone()));
                        app.tag_edit_retention = tag.retention;
                        app.tag_delete = None;
                        app.tag_convert = None;
                    }
                    if subtle(ui, t!("→ Collection"))
                        .on_hover_text(t!("Convert this tag into a collection"))
                        .clicked()
                    {
                        app.tag_convert = Some(tag.id.clone());
                        app.tag_edit = None;
                        app.tag_delete = None;
                        app.convert_keep = false;
                    }
                });
            });
            // Durée de conservation, sous le nom (elle chevauchait les boutons).
            if !tag.retention.is_forever() {
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    label(ui, tag.retention.describe(), 11.5, colors::muted());
                });
            }
        }
        space(ui, 6.0);
        line(ui);
    }
    space(ui, 14.0);
    muted(ui, t!("Deleting a tag deletes no document. Giving a tag the name of another one merges them."));
    space(ui, 4.0);
    muted(ui, t!("A tag with no retention period keeps its documents forever."));
    space(ui, 10.0);
    if subtle(ui, t!("Can be discarded…")).clicked() {
        app.tag_management = false;
        app.tag_edit = None;
        app.open_discard_review();
    }
    if subtle(ui, t!("Tagging rules…")).clicked() {
        app.rules_window = true;
    }
}

/// Étiquette proposée : gélule cliquable « + nom ».
fn suggestion_pill(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    let (background, foreground) = tag_colors(color);
    let font = FontId::proportional(12.0);
    let galley = ui.painter().layout_no_wrap(format!("+ {text}"), font, foreground);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(galley.size().x + 20.0, 25.0), Sense::click());
    let hovered = response.hovered();
    ui.painter().rect(
        rect,
        rect.height() / 2.0,
        if hovered { tint(color, 0.32) } else { background },
        Stroke::new(if hovered { 1.5_f32 } else { 1.0_f32 }, tint(color, 0.55)),
        StrokeKind::Inside,
    );
    let position = egui::Pos2::new(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(position, galley, foreground);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Bandeau sous l'en-tête : étiquettes proposées pour ce document, à
/// ajouter d'un clic (rien n'est ajouté sans ce clic).
fn tag_suggestions_band(app: &mut Papier, ui: &mut egui::Ui, doc: &Document) {
    let Some(list) = app.tag_suggestions.get(&doc.id) else { return };
    // Étiquettes ajoutées entre-temps à la main : plus rien à proposer.
    let list: Vec<papier::suggest::Suggestion> = list
        .iter()
        .filter(|s| !doc.tags.iter().any(|t| t.id == s.tag.id) && app.tags.iter().any(|t| t.id == s.tag.id))
        .cloned()
        .collect();
    if list.is_empty() {
        return;
    }
    let mut accept: Option<Option<String>> = None;
    let mut dismiss = false;
    space(ui, 6.0);
    Frame::new()
        .fill(colors::primary_pale())
        .corner_radius(9.0)
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                label(ui, t!("Suggested tags:"), 12.0, colors::muted());
                for suggestion in &list {
                    let reason = match &suggestion.reason {
                        papier::suggest::Reason::Rule(rule) => t!("Your rule: “{rule}”", rule = rule),
                        papier::suggest::Reason::Similar(count) => {
                            t!("Carried by {count} similar document(s)", count = count)
                        }
                    };
                    if suggestion_pill(ui, &suggestion.tag.name, tag_color(&suggestion.tag))
                        .on_hover_text(format!("{reason}\n{}", t!("Click to add this tag.")))
                        .clicked()
                    {
                        accept = Some(Some(suggestion.tag.id.clone()));
                    }
                }
                if list.len() > 1 && subtle(ui, t!("Add all")).clicked() {
                    accept = Some(None);
                }
                if subtle(ui, t!("Ignore")).on_hover_text(t!("Hide these suggestions")).clicked() {
                    dismiss = true;
                }
                if subtle(ui, t!("Rules…")).on_hover_text(t!("Tags suggested from the text of new documents")).clicked() {
                    app.rules_window = true;
                }
            });
        });
    if let Some(tag) = accept {
        app.accept_suggestion(&doc.id, tag.as_deref());
    } else if dismiss {
        app.tag_suggestions.remove(&doc.id);
    }
}

/// Bandeau sous l'en-tête : échéance trouvée dans le texte (« valable
/// jusqu'au… »), à vérifier avant de l'ajouter.
fn deadline_proposal_band(app: &mut Papier, ui: &mut egui::Ui, doc: &Document) {
    if doc.deadline.date.is_some() || selection_for(app, &doc.id).len() > 1 {
        return;
    }
    let Some(found) = deadline_proposal(ui.ctx(), doc) else { return };
    let mut add = false;
    let mut ignore = false;
    space(ui, 6.0);
    Frame::new()
        .fill(colors::primary_pale())
        .corner_radius(9.0)
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                label(ui, &t!("Deadline found in the text: {date}", date = naive_long_date(found)), 12.0, colors::muted());
                if suggestion_pill(ui, t!("Deadline"), colors::primary())
                    .on_hover_text(t!("A deadline was found in the text (valid until, expiry date…). Click to check it and set a reminder."))
                    .clicked()
                {
                    add = true;
                }
                if subtle(ui, t!("Ignore")).on_hover_text(t!("Stop suggesting the date found in the text")).clicked() {
                    ignore = true;
                }
            });
        });
    if add {
        app.deadline_editor = Some(deadline_draft(doc, found));
    } else if ignore {
        app.update_deadline(&doc.id, |deadline| deadline.proposal_dismissed = true);
    }
}

/// Liste déroulante des étiquettes (pour les règles).
fn tag_combo(ui: &mut egui::Ui, id: &str, tags: &[crate::model::Tag], selected: &mut Option<String>) {
    let current = selected
        .as_ref()
        .and_then(|id| tags.iter().find(|t| &t.id == id))
        .map(|t| t.name.clone())
        .unwrap_or_else(|| t!("Choose a tag").to_string());
    egui::ComboBox::from_id_salt(id)
        .selected_text(current)
        .width(ui.available_width().min(260.0))
        .show_ui(ui, |ui| {
            for tag in tags {
                ui.selectable_value(selected, Some(tag.id.clone()), &tag.name);
            }
        });
}

/// Fenêtre « Règles d'étiquetage » : si le texte d'un nouveau document
/// correspond, l'étiquette est proposée (ou ajoutée sans demander).
fn tag_rules_window(app: &mut Papier, ctx: &egui::Context) {
    if !app.rules_window {
        return;
    }
    let mut open = true;
    dialog(ctx, t!("Tagging rules"), &mut open, |ui| {
        muted(ui, t!("When the text of a new document matches a rule, its tag is suggested above the document. Write it like a search: several words = all of them, OR = either, \"quotes\" = exact phrase, -word = without this word. Accents and capitals are ignored."));
        space(ui, 14.0);
        label(ui, t!("NEW RULE"), 10.0, colors::muted());
        space(ui, 8.0);
        if app.tags.is_empty() {
            muted(ui, t!("Create a tag first."));
            space(ui, 6.0);
            if outline(ui, t!("Manage tags")).clicked() {
                app.tag_management = true;
            }
        } else {
            let field = ui.add(
                egui::TextEdit::singleline(&mut app.rule_draft)
                    .hint_text(t!("If the text contains… (e.g. EDF OR Engie)"))
                    .desired_width(f32::INFINITY),
            );
            space(ui, 8.0);
            let tags = app.tags.clone();
            ui.horizontal(|ui| {
                label(ui, t!("→ tag"), 13.0, colors::text());
                tag_combo(ui, "regle-nouvelle", &tags, &mut app.rule_draft_tag);
            });
            space(ui, 10.0);
            let ready = !app.rule_draft.trim().is_empty() && app.rule_draft_tag.is_some();
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (primary(ui, t!("Create the rule"), ready).clicked() || enter) && ready {
                if let Some(tag) = app.rule_draft_tag.clone() {
                    let rule = papier::suggest::Rule::new(&app.rule_draft, &tag);
                    if app.save_tag_rule(&rule) {
                        app.rule_draft.clear();
                    }
                }
            }
        }
        space(ui, 18.0);
        line(ui);
        space(ui, 14.0);
        label(ui, t!("YOUR RULES"), 10.0, colors::muted());
        space(ui, 6.0);
        if app.tag_rules.is_empty() {
            muted(ui, t!("No rule yet."));
        }
        let tags = app.tags.clone();
        for rule in app.tag_rules.clone() {
            space(ui, 6.0);
            let editing = app.rule_edit.as_ref().is_some_and(|r| r.id == rule.id);
            if editing {
                let Some(edit) = app.rule_edit.as_mut() else { continue };
                ui.add(egui::TextEdit::singleline(&mut edit.pattern).desired_width(f32::INFINITY));
                space(ui, 6.0);
                let mut tag = Some(edit.tag_id.clone());
                ui.horizontal(|ui| {
                    label(ui, t!("→ tag"), 13.0, colors::text());
                    tag_combo(ui, "regle-modifiee", &tags, &mut tag);
                });
                if let Some(tag) = tag {
                    edit.tag_id = tag;
                }
                space(ui, 8.0);
                let mut save = false;
                let mut cancel = false;
                ui.horizontal(|ui| {
                    save = primary(ui, t!("Save"), true).clicked();
                    cancel = outline(ui, t!("Cancel")).clicked();
                });
                if save {
                    if let Some(edit) = app.rule_edit.clone() {
                        if app.save_tag_rule(&edit) {
                            app.rule_edit = None;
                        }
                    }
                } else if cancel {
                    app.rule_edit = None;
                }
            } else {
                let tag = tags.iter().find(|t| t.id == rule.tag_id);
                ui.horizontal_wrapped(|ui| {
                    label(ui, &format!("“{}”", truncate(&rule.pattern, 40)), 13.0, colors::text());
                    label(ui, "→", 13.0, colors::muted());
                    if let Some(tag) = tag {
                        pill(ui, &tag.name, tag_color(tag), true);
                    }
                });
                ui.horizontal(|ui| {
                    let mut automatic = rule.automatic;
                    if ui
                        .checkbox(&mut automatic, egui::RichText::new(t!("Add without asking")).size(12.0))
                        .on_hover_text(t!("The tag is added as soon as the document is imported, without a click."))
                        .changed()
                    {
                        let mut changed = rule.clone();
                        changed.automatic = automatic;
                        app.save_tag_rule(&changed);
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if subtle(ui, t!("Delete")).clicked() {
                            app.delete_tag_rule(&rule.id);
                            app.rule_edit = None;
                        }
                        if subtle(ui, t!("Edit")).clicked() {
                            app.rule_edit = Some(rule.clone());
                        }
                    });
                });
            }
            space(ui, 6.0);
            line(ui);
        }
        space(ui, 14.0);
        let mut similar = app.suggest_similar;
        if ui
            .checkbox(&mut similar, egui::RichText::new(t!("Also suggest the tags of similar documents already tagged")).size(13.0))
            .on_hover_text(t!("Compares the words of the new document with those of your tagged documents, on this computer only."))
            .changed()
        {
            app.suggest_similar = similar;
            app.save_suggestion_preference();
        }
        space(ui, 10.0);
        muted(ui, t!("Suggestions appear after an import, a scan or a text recognition, and with Actions › Suggest tags. Nothing is added without your click, except by rules set to “Add without asking”."));
    });
    if !open {
        app.rules_window = false;
        app.rule_edit = None;
    }
}

/// Confirmation « étiquette → collection », avec ce qui va se passer.
fn tag_conversion(app: &mut Papier, ui: &mut egui::Ui, tag: &crate::model::Tag, count: usize) {
    let existing = app.collections.iter().find(|c| c.name.eq_ignore_ascii_case(tag.name.trim())).cloned();
    match &existing {
        Some(collection) => {
            let already = app
                .documents
                .iter()
                .filter(|d| d.tags.iter().any(|t| t.id == tag.id) && d.collections.iter().any(|c| c.id == collection.id))
                .count();
            muted(ui, t!("A collection “{name}” already exists: the {count} document(s) tagged “{tag}” will join it ({already} already in it).", name = collection.name, count = count, tag = tag.name, already = already));
        }
        None => muted(ui, t!("Convert “{name}” into a collection: a collection with the same name and color will group its {count} document(s).", name = tag.name, count = count)),
    }
    space(ui, 6.0);
    ui.checkbox(&mut app.convert_keep, t!("Also keep the tag on the documents"));
    space(ui, 6.0);
    ui.horizontal(|ui| {
        if primary(ui, t!("Convert"), true).clicked() {
            let keep = app.convert_keep;
            app.tag_convert = None;
            app.convert_tag(&tag.id, keep);
        }
        if outline(ui, t!("Cancel")).clicked() {
            app.tag_convert = None;
        }
    });
}

/// Confirmation « collection → étiquette », avec ce qui va se passer.
fn collection_conversion(app: &mut Papier, ui: &mut egui::Ui, collection: &crate::model::Collection, count: usize) {
    let existing = app.tags.iter().find(|t| t.name.eq_ignore_ascii_case(collection.name.trim())).cloned();
    match &existing {
        Some(tag) => {
            let already = app
                .documents
                .iter()
                .filter(|d| d.collections.iter().any(|c| c.id == collection.id) && d.tags.iter().any(|t| t.id == tag.id))
                .count();
            muted(ui, t!("A tag “{name}” already exists: it will be put on the {count} document(s) of the collection ({already} already have it).", name = tag.name, count = count, already = already));
        }
        None => muted(ui, t!("Convert “{name}” into a tag: a tag with the same name and color will be put on its {count} document(s).", name = collection.name, count = count)),
    }
    space(ui, 6.0);
    ui.checkbox(&mut app.convert_keep, t!("Also keep the collection"));
    space(ui, 6.0);
    ui.horizontal(|ui| {
        if primary(ui, t!("Convert"), true).clicked() {
            let keep = app.convert_keep;
            app.collection_convert = None;
            app.convert_collection(&collection.id, keep);
        }
        if outline(ui, t!("Cancel")).clicked() {
            app.collection_convert = None;
        }
    });
}

/// Documents visés par une action sur `doc_id` : toute la sélection multiple
/// si le document en fait partie, sinon lui seul.
fn selection_for(app: &Papier, doc_id: &str) -> Vec<String> {
    if app.multi.len() > 1 && app.multi.iter().any(|id| id == doc_id) {
        app.documents.iter().filter(|d| app.multi.contains(&d.id)).map(|d| d.id.clone()).collect()
    } else {
        vec![doc_id.to_string()]
    }
}

/// Marque d'appartenance pour plusieurs documents : ✓ tous, – certains, rien sinon.
fn membership_mark(count: usize, total: usize) -> &'static str {
    if count == total && total > 0 {
        "✓"
    } else if count > 0 {
        "–"
    } else {
        " "
    }
}

/// Fenêtre « Collections du document » (clic droit ou bouton « + Collection »).
fn document_collections(app: &mut Papier, ui: &mut egui::Ui) {
    let Some(target) = app.collection_target.clone() else { return };
    let Some(doc) = app.documents.iter().find(|d| d.id == target).cloned() else {
        app.collection_target = None;
        return;
    };
    let ids = selection_for(app, &doc.id);
    if ids.len() > 1 {
        muted(ui, t!("{count} documents selected: click a collection to add them all to it (or to remove them if they are all in it). ✓ all, – some.", count = ids.len()));
    } else {
        muted(ui, t!("“{title}”: click a collection to add it or remove it. Its tags do not change.", title = truncate(&doc.title, 40)));
    }
    space(ui, 10.0);
    let enter = choice_filter_field(app, ui, t!("Type the first letters to filter the collections"));
    space(ui, 8.0);
    let collections: Vec<crate::model::Collection> =
        app.collections.iter().filter(|c| name_matches(&c.name, &app.choice_filter)).cloned().collect();
    if collections.is_empty() && !app.collections.is_empty() {
        muted(ui, t!("No collection starts with these letters: create it below."));
    }
    let only = (enter && collections.len() == 1).then(|| collections[0].id.clone());
    for collection in collections {
        if choice_rename_row(app, ui, &collection.id, false) {
            continue;
        }
        let count = app
            .documents
            .iter()
            .filter(|d| ids.contains(&d.id) && d.collections.iter().any(|c| c.id == collection.id))
            .count();
        let inside = count == ids.len();
        let color = collection_color(&collection);
        let text = format!("{}  {}", membership_mark(count, ids.len()), collection.name);
        let response = ui
            .add(
                egui::Button::new(egui::RichText::new(text).color(readable_on(color, colors::surface())).size(13.0))
                    .fill(if inside { color.gamma_multiply(0.12) } else { Color32::TRANSPARENT })
                    .min_size(Vec2::new(ui.available_width(), 34.0)),
            )
            .on_hover_text(t!("Double-click to rename. Right-click: rename, convert, delete."));
        response.context_menu(|ui| collection_menu_items(app, ui, &collection));
        if response.double_clicked() {
            app.choice_rename = Some((collection.id.clone(), collection.name.clone()));
        }
        if response.clicked() || only.as_deref() == Some(collection.id.as_str()) {
            for id in &ids {
                app.set_in_collection(id, &collection, !inside);
            }
        }
    }
    space(ui, 18.0);
    line(ui);
    space(ui, 15.0);
    label(ui, t!("NEW COLLECTION"), 10.0, colors::muted());
    space(ui, 10.0);
    let field = ui.add(
        egui::TextEdit::singleline(&mut app.collection_draft)
            .hint_text(t!("Collection name"))
            .desired_width(f32::INFINITY),
    );
    space(ui, 8.0);
    let mut color = PALETTE[app.collection_color % PALETTE.len()].to_string();
    color_picker(ui, &mut color);
    if let Some(index) = PALETTE.iter().position(|c| c.eq_ignore_ascii_case(&color)) {
        app.collection_color = index;
    }
    space(ui, 12.0);
    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let ready = !app.collection_draft.trim().is_empty();
    if (primary(ui, t!("Create and add"), ready).clicked() || enter) && ready {
        let name = app.collection_draft.trim().to_string();
        match app.store.create_collection(&name, &color) {
            Ok(collection) => {
                app.collections = app.store.all_collections().unwrap_or_default();
                for id in &ids {
                    app.set_in_collection(id, &collection, true);
                }
                app.collection_draft.clear();
            }
            Err(error) => app.notify(t!("Could not create: {error}", error = error), true),
        }
    }
    space(ui, 12.0);
    if subtle(ui, t!("Manage collections")).clicked() {
        app.collection_target = None;
        app.collection_management = true;
    }
}

/// Champ « Filtrer » des onglets Étiquettes et Collections : les premières
/// lettres tapées limitent la liste.
fn side_list_filter(app: &mut Papier, ui: &mut egui::Ui, hint: &str) {
    ui.add(
        egui::TextEdit::singleline(&mut app.side_list_filter)
            .hint_text(hint)
            .desired_width(f32::INFINITY),
    );
    space(ui, 8.0);
}

/// Le nom contient les lettres tapées (majuscules et accents ignorés).
fn name_matches(name: &str, filter: &str) -> bool {
    let filter = crate::query::normalize(filter);
    filter.is_empty() || crate::query::normalize(name).contains(&filter)
}

/// Champ de filtre des fenêtres de choix, prêt à la saisie dès l'ouverture.
/// Renvoie vrai quand Entrée y est pressée.
fn choice_filter_field(app: &mut Papier, ui: &mut egui::Ui, hint: &str) -> bool {
    let response = ui.add(
        egui::TextEdit::singleline(&mut app.choice_filter)
            .hint_text(hint)
            .desired_width(f32::INFINITY),
    );
    if app.choice_rename.is_none() && app.tag_ask.is_none() && app.collection_ask.is_none() && ui.memory(|m| m.focused().is_none()) {
        response.request_focus();
    }
    response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

/// Ligne en cours de renommage (double-clic) : champ du nouveau nom, Entrée
/// ou clic ailleurs pour enregistrer, Échap pour annuler. Renvoie vrai si la
/// ligne `id` est en cours de renommage (elle remplace alors le bouton).
fn choice_rename_row(app: &mut Papier, ui: &mut egui::Ui, id: &str, tag: bool) -> bool {
    let Some((rename_id, mut draft)) = app.choice_rename.clone() else { return false };
    if rename_id != id {
        return false;
    }
    let response = ui.add(
        egui::TextEdit::singleline(&mut draft)
            .font(FontId::proportional(13.0))
            .desired_width(f32::INFINITY)
            .min_size(Vec2::new(0.0, 34.0)),
    );
    if response.lost_focus() {
        app.choice_rename = None;
        if !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            if tag {
                app.rename_tag(id, &draft);
            } else {
                app.rename_collection(id, &draft);
            }
        }
    } else {
        response.request_focus();
        app.choice_rename = Some((rename_id, draft));
    }
    true
}

fn collection_management(app: &mut Papier, ui: &mut egui::Ui) {
    label(ui, t!("NEW COLLECTION"), 10.0, colors::muted());
    space(ui, 8.0);
    let mut new_color = PALETTE[app.collection_color % PALETTE.len()].to_string();
    let name = ui.add(
        egui::TextEdit::singleline(&mut app.collection_draft)
            .hint_text(t!("Collection name"))
            .desired_width(f32::INFINITY),
    );
    space(ui, 8.0);
    color_picker(ui, &mut new_color);
    if let Some(index) = PALETTE.iter().position(|c| c.eq_ignore_ascii_case(&new_color)) {
        app.collection_color = index;
    }
    space(ui, 10.0);
    let enter = name.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let ready = !app.collection_draft.trim().is_empty();
    if (primary(ui, t!("Create the collection"), ready).clicked() || enter) && ready {
        let draft = app.collection_draft.trim().to_string();
        let exists = app.collections.iter().any(|c| c.name.eq_ignore_ascii_case(&draft));
        if exists {
            app.notify(t!("The collection “{name}” already exists.", name = draft), true);
        } else {
            match app.store.create_collection(&draft, &new_color) {
                Ok(collection) => {
                    app.notify(t!("Collection “{name}” created.", name = collection.name), false);
                    app.collection_draft.clear();
                    app.reload_collections();
                }
                Err(error) => app.notify(t!("Could not create: {error}", error = error), true),
            }
        }
    }
    space(ui, 18.0);
    line(ui);
    space(ui, 14.0);
    label(ui, t!("EXISTING COLLECTIONS"), 10.0, colors::muted());
    space(ui, 6.0);
    if app.collections.is_empty() {
        muted(ui, t!("No collection yet."));
    }
    for collection in app.collections.clone() {
        let count = app
            .documents
            .iter()
            .filter(|d| d.collections.iter().any(|c| c.id == collection.id))
            .count();
        let editing = app.collection_edit.as_ref().is_some_and(|(id, _, _)| id == &collection.id);
        let confirming = app.collection_delete.as_deref() == Some(collection.id.as_str());
        let converting = app.collection_convert.as_deref() == Some(collection.id.as_str());
        space(ui, 6.0);
        if converting {
            collection_conversion(app, ui, &collection, count);
        } else if editing {
            let Some((_, name, color)) = app.collection_edit.as_mut() else { continue };
            let field = ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
            space(ui, 6.0);
            color_picker(ui, color);
            space(ui, 8.0);
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let mut save = enter;
            let mut cancel = false;
            ui.horizontal(|ui| {
                save |= primary(ui, t!("Save"), true).clicked();
                cancel = outline(ui, t!("Cancel")).clicked();
            });
            if save {
                if let Some((id, name, color)) = app.collection_edit.take() {
                    match app.store.update_collection(&id, &name, &color) {
                        Ok(()) => {
                            app.notify(t!("Collection “{name}” changed.", name = name.trim()), false);
                            app.reload_collections();
                        }
                        Err(error) => {
                            app.notify(t!("Could not change: {error}", error = error), true);
                            app.collection_edit = Some((id, name, color));
                        }
                    }
                }
            } else if cancel {
                app.collection_edit = None;
            }
        } else if confirming {
            muted(ui, t!("Delete the collection “{name}”? Its {count} document(s) and their tags are kept.", name = collection.name, count = count));
            space(ui, 6.0);
            ui.horizontal(|ui| {
                if primary(ui, t!("Delete"), true).clicked() {
                    app.delete_collection(&collection.id);
                    app.collection_delete = None;
                }
                if outline(ui, t!("Cancel")).clicked() {
                    app.collection_delete = None;
                }
            });
        } else {
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(Vec2::new(14.0, 20.0), Sense::hover());
                ui.painter().rect(
                    Rect::from_center_size(dot.center(), Vec2::new(10.0, 10.0)),
                    2.0,
                    collection_color(&collection),
                    Stroke::NONE,
                    StrokeKind::Inside,
                );
                label(ui, &collection.name, 13.0, colors::text());
                muted(ui, format!("· {count}"));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if subtle(ui, t!("Delete")).clicked() {
                        app.collection_delete = Some(collection.id.clone());
                        app.collection_edit = None;
                        app.collection_convert = None;
                    }
                    if subtle(ui, t!("Edit")).clicked() {
                        app.collection_edit =
                            Some((collection.id.clone(), collection.name.clone(), collection.color.clone()));
                        app.collection_delete = None;
                        app.collection_convert = None;
                    }
                    if subtle(ui, t!("→ Tag"))
                        .on_hover_text(t!("Convert this collection into a tag"))
                        .clicked()
                    {
                        app.collection_convert = Some(collection.id.clone());
                        app.collection_edit = None;
                        app.collection_delete = None;
                        app.convert_keep = false;
                    }
                });
            });
        }
        space(ui, 6.0);
        line(ui);
    }
    space(ui, 14.0);
    muted(ui, t!("Deleting a collection deletes no document and no tag. A document can belong to several collections."));
    space(ui, 6.0);
    muted(ui, t!("“→ Tag” turns a collection into a tag put on its documents; “→ Collection”, in Manage tags, does the opposite."));
}

#[cfg(test)]
mod pill_tests {
    use super::*;

    #[test]
    fn tag_text_is_readable_on_its_pill() {
        for color in ["f0e10c", "0ec552", "33d17a", "C17E5E", "ef9c11", "6B7C93", "000000", "ffffff"] {
            let (background, text) = tag_colors(hex(color));
            assert!(contrast(text, background) >= 4.5, "{color} : {}", contrast(text, background));
        }
    }
}

/// Vignette glissée hors de Papier : le document (ou la page) devient un PDF
/// que Windows dépose dans l'application ou le dossier visé.
fn drag_pdf_out(app: &mut Papier, doc: &Document, page: Option<usize>) {
    let root = app.root().to_path_buf();
    let result = papier::drag_out::prepare(&root, doc, page, app.export_searchable)
        .and_then(|path| papier::drag_out::start(&path));
    if let Err(error) = result {
        app.notify(t!("Could not drag: {error}", error = error), true);
    }
}

/// Confirmation de « Fusionner les documents » : ordre modifiable, puis fusion.
fn merge_dialog(app: &mut Papier, ctx: &egui::Context) {
    let mut open = true;
    let mut order = app.merge_order.clone();
    let mut confirmed = false;
    let mut cancel = false;
    let title = t!("Merge {count} documents?", count = order.len());
    dialog(ctx, &title, &mut open, |ui| {
        muted(
            ui,
            t!("The pages will be gathered in this order into a single document, which keeps the title and the date of the first one. It also receives the tags, the collections, the text and the original files of the others, then the other documents disappear. This cannot be undone."),
        );
        space(ui, 8.0);
        muted(ui, t!("To change the order, drag a line to its new place, or use “Up” and “Down”."));
        space(ui, 8.0);
        let mut swap: Option<(usize, usize)> = None;
        // Glisser-déposer d'une ligne : ligne d'origine et emplacement visé.
        let drag_id = egui::Id::new("fusion_ligne_glissee");
        let mut moving: Option<usize> = ui.data(|d| d.get_temp(drag_id));
        let mut rows: Vec<Rect> = Vec::new();
        for (index, id) in order.iter().enumerate() {
            let Some(doc) = app.documents.iter().find(|d| &d.id == id) else { continue };
            let row = ui.horizontal(|ui| {
                if ui.add_enabled(index > 0, egui::Button::new(t!("Up")).small()).on_hover_text(t!("Move this document one position up")).clicked() {
                    swap = Some((index, index - 1));
                }
                if ui
                    .add_enabled(index + 1 < order.len(), egui::Button::new(t!("Down")).small())
                    .on_hover_text(t!("Move this document one position down"))
                    .clicked()
                {
                    swap = Some((index, index + 1));
                }
                // Poignée (six points) et titre : zone à glisser.
                let (grip, grip_response) = ui.allocate_exact_size(Vec2::new(12.0, 18.0), Sense::click_and_drag());
                for column in 0..2 {
                    for line in 0..3 {
                        ui.painter().circle_filled(
                            egui::pos2(grip.left() + 3.0 + column as f32 * 5.0, grip.center().y - 5.0 + line as f32 * 5.0),
                            1.4,
                            colors::muted(),
                        );
                    }
                }
                let pages = doc.pages.len();
                let text = egui::RichText::new(format!(
                    "{}. {} · {}",
                    index + 1,
                    t!("“{title}”", title = truncate(&doc.title, 46)),
                    page_count(pages)
                ))
                .size(12.5)
                .color(if index == 0 { colors::primary_dark() } else { colors::text() });
                let title_response = ui.add(egui::Label::new(text).selectable(false).sense(Sense::click_and_drag()));
                for response in [&grip_response, &title_response] {
                    if response.hovered() && moving.is_none() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                    }
                    if response.drag_started() {
                        moving = Some(index);
                    }
                }
            });
            rows.push(row.response.rect);
        }
        if let Some(from) = moving {
            let (pointer, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
            if let (Some(pointer), Some(first)) = (pointer, rows.first()) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                if let Some(r) = rows.get(from) {
                    ui.painter().rect_filled(r.expand(1.0), 3.0, colors::primary().gamma_multiply(0.12));
                }
                let slot = rows.iter().position(|r| pointer.y < r.center().y).unwrap_or(rows.len());
                let line_y = match rows.get(slot) {
                    Some(r) => r.top() - 2.0,
                    None => rows.last().map(|r| r.bottom() + 2.0).unwrap_or(first.top()),
                };
                ui.painter().line_segment(
                    [egui::pos2(first.left(), line_y), egui::pos2(rows.iter().map(|r| r.right()).fold(first.right(), f32::max), line_y)],
                    Stroke::new(3.0_f32, colors::primary()),
                );
                if !down {
                    moving = None;
                    let to = if slot > from { slot - 1 } else { slot };
                    if to != from && from < order.len() {
                        let id = order.remove(from);
                        order.insert(to.min(order.len()), id);
                    }
                }
            } else if !down {
                moving = None;
            }
        }
        ui.data_mut(|d| match moving {
            Some(from) => d.insert_temp(drag_id, from),
            None => d.remove::<usize>(drag_id),
        });
        if let Some((a, b)) = swap {
            order.swap(a, b);
        }
        let total: usize = order
            .iter()
            .filter_map(|id| app.documents.iter().find(|d| &d.id == id))
            .map(|d| d.pages.len())
            .sum();
        space(ui, 8.0);
        muted(ui, t!("Result: one document of {total} pages.", total = total));
        space(ui, 22.0);
        ui.horizontal(|ui| {
            if outline(ui, t!("Cancel")).clicked() {
                cancel = true;
            }
            if primary(ui, t!("Merge"), order.len() > 1).clicked() {
                confirmed = true;
            }
        });
    });
    if confirmed {
        app.merge_order.clear();
        app.merge_documents(&order);
    } else if cancel || !open {
        app.merge_order.clear();
    } else {
        app.merge_order = order;
    }
}

/// Ligne ajoutée à l'info-bulle de la date : jusqu'à quand le document est gardé.
fn retention_hover(doc: &Document) -> String {
    if doc.retention_keep {
        return format!("\n{}", t!("Kept by choice: never proposed in “Can be discarded”."));
    }
    match crate::retention::expiry(doc, || doc.reference_date()) {
        Some(expiry) => format!(
            "\n{}",
            t!("To keep until {date} ({tag}: {rule}).", date = naive_long_date(expiry.date), tag = expiry.tag.name, rule = expiry.tag.retention.describe())
        ),
        None => String::new(),
    }
}

/// Texte d'une durée dans la liste de choix.
fn retention_choice_text(months: Option<u32>) -> String {
    match months {
        None => t!("forever").to_string(),
        Some(0) => t!("until the deadline").to_string(),
        Some(months) => crate::retention::duration(months),
    }
}

/// Réglage de la durée de conservation d'une étiquette (Gérer les étiquettes › Modifier).
fn retention_editor(ui: &mut egui::Ui, retention: &mut crate::retention::Retention, name: &str) {
    use crate::retention::{Retention, CHOICES};
    label(ui, t!("RETENTION PERIOD"), 10.0, colors::muted());
    space(ui, 6.0);
    ui.horizontal(|ui| {
        label(ui, t!("Keep"), 13.0, colors::text());
        let mut months = retention.months;
        egui::ComboBox::from_id_salt("conservation_duree")
            .selected_text(retention_choice_text(months))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut months, None, retention_choice_text(None));
                ui.separator();
                for choice in CHOICES {
                    if choice == 0 {
                        ui.separator();
                    }
                    ui.selectable_value(&mut months, Some(choice), retention_choice_text(Some(choice)));
                }
            });
        if months != retention.months {
            *retention = match months {
                None => Retention::ALWAYS,
                Some(0) => Retention::new(0, true),
                Some(m) => Retention::new(m, retention.after_deadline && retention.months != Some(0)),
            };
        }
        if let Some(m) = retention.months.filter(|m| *m > 0) {
            label(ui, t!("after"), 13.0, colors::text());
            let mut after = retention.after_deadline;
            let text = |after: bool| if after { t!("the deadline") } else { t!("the document date") };
            egui::ComboBox::from_id_salt("conservation_depart")
                .selected_text(text(after))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut after, false, text(false));
                    ui.selectable_value(&mut after, true, text(true));
                });
            if after != retention.after_deadline {
                *retention = Retention::new(m, after);
            }
        }
    });
    space(ui, 6.0);
    let explanation = match (retention.months, retention.after_deadline) {
        (None, _) => t!("Documents with this tag are kept forever.").to_string(),
        (Some(0), _) => t!("Proposed in “Can be discarded” once their deadline has passed. Documents with no deadline are kept.").to_string(),
        (Some(m), true) => t!(
            "Proposed in “Can be discarded” {duration} after their deadline. Documents with no deadline are kept.",
            duration = crate::retention::duration(m)
        ),
        (Some(m), false) => t!(
            "Proposed in “Can be discarded” {duration} after their date (the import date if no date was found).",
            duration = crate::retention::duration(m)
        ),
    };
    muted(ui, explanation);
    if let Some(usual) = crate::retention::usual(name).filter(|u| u.months != retention.months || u.after_deadline != retention.after_deadline) {
        ui.horizontal(|ui| {
            muted(ui, t!("Usual period: {rule}.", rule = usual.describe()));
            if subtle(ui, t!("Use it")).clicked() {
                *retention = usual;
            }
        });
    }
}

/// Durées habituelles proposées pour les étiquettes qui n'en ont pas encore :
/// cochées par défaut, modifiables ensuite avec « Modifier ».
fn usual_retentions(app: &mut Papier, ui: &mut egui::Ui) {
    let proposals: Vec<(model::Tag, crate::retention::Retention)> = app
        .tags
        .iter()
        .filter_map(|tag| crate::retention::usual_for(tag).map(|r| (tag.clone(), r)))
        .collect();
    if proposals.is_empty() {
        return;
    }
    space(ui, 14.0);
    label(ui, t!("USUAL RETENTION PERIODS"), 10.0, colors::muted());
    space(ui, 4.0);
    muted(ui, t!("Common periods for these tags. Check those you want; you can change them afterwards with Edit."));
    space(ui, 6.0);
    for (tag, retention) in &proposals {
        let mut checked = !app.usual_retention_unchecked.contains(&tag.id);
        ui.horizontal(|ui| {
            if ui.checkbox(&mut checked, egui::RichText::new(&tag.name).size(13.0)).changed() {
                if checked {
                    app.usual_retention_unchecked.remove(&tag.id);
                } else {
                    app.usual_retention_unchecked.insert(tag.id.clone());
                }
            }
            label(ui, format!("→ {}", retention.describe()), 12.5, colors::muted());
        });
    }
    space(ui, 6.0);
    muted(ui, t!("Unchecked tags keep their documents forever (no longer proposed)."));
    space(ui, 8.0);
    if primary(ui, t!("Apply"), true).clicked() {
        let mut applied = 0;
        for (tag, retention) in proposals {
            let chosen = if app.usual_retention_unchecked.contains(&tag.id) {
                crate::retention::Retention::ALWAYS
            } else {
                applied += 1;
                retention
            };
            if !app.set_tag_retention(&tag.id, chosen) {
                return;
            }
        }
        app.usual_retention_unchecked.clear();
        app.notify(t!("Retention period set for {count} tag(s).", count = applied), false);
    }
    space(ui, 14.0);
    line(ui);
}

/// Fenêtre « Peut être jeté » : documents dont la durée de conservation est
/// dépassée ; liste à gauche, décision à droite, un document à la fois.
fn discard_window(app: &mut Papier, ctx: &egui::Context) {
    if !app.discard.modal {
        return;
    }
    let mut open = true;
    let mut action: Option<DiscardUi> = None;
    let candidates = app.discard_candidates();
    let selected = app
        .discard
        .selected
        .clone()
        .filter(|id| candidates.iter().any(|c| &c.id == id))
        .or_else(|| candidates.first().map(|c| c.id.clone()));
    let current = selected.as_ref().and_then(|id| {
        let candidate = candidates.iter().find(|c| &c.id == id)?.clone();
        let doc = app.documents.iter().find(|d| &d.id == id)?.clone();
        Some((candidate, doc))
    });
    let kept_count = app.documents.iter().filter(|d| d.retention_keep).count();
    let any_period = app.tags.iter().any(|t| !t.retention.is_forever());
    let width = ctx.input(|input| input.viewport().inner_rect.unwrap_or(input.screen_rect()).width());
    let width = (width - 64.0).clamp(560.0, 1060.0);
    let body = |ui: &mut egui::Ui| {
        if app.discard.deleted + app.discard.kept > 0 {
            muted(ui, t!(
                "Done so far: {deleted} deleted, {kept} kept.",
                deleted = app.discard.deleted,
                kept = app.discard.kept
            ));
            space(ui, 6.0);
        }
        let Some((candidate, doc)) = &current else {
            if !any_period {
                muted(ui, t!("No tag has a retention period yet. Set one in Manage tags, with Edit."));
            } else {
                label(ui, t!("No document has passed the retention period of its tags."), 13.0, colors::text());
            }
            return;
        };
        muted(ui, t!(
            "{count} document(s) have passed the retention period of their tags. Nothing is deleted without your agreement, one document at a time.",
            count = candidates.len()
        ));
        space(ui, 14.0);
        let list_width = 330.0_f32.min(ui.available_width() * 0.4);
        let height = (ui.available_height() - 8.0).clamp(300.0, 600.0);
        let ctx = ui.ctx().clone();
        ui.horizontal_top(|ui| {
            // Liste, groupée par étiquette.
            ui.allocate_ui_with_layout(Vec2::new(list_width, height), egui::Layout::top_down(Align::LEFT), |ui| {
                ui.set_width(list_width);
                Frame::NONE
                    .fill(colors::sunken())
                    .stroke(Stroke::new(1.0_f32, colors::border()))
                    .corner_radius(10)
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_width(list_width - 14.0);
                        egui::ScrollArea::vertical().id_salt("a_jeter").max_height(height - 14.0).auto_shrink([false, false]).show(ui, |ui| {
                            let mut group: Option<String> = None;
                            for item in &candidates {
                                if group.as_deref() != Some(item.expiry.tag.id.as_str()) {
                                    group = Some(item.expiry.tag.id.clone());
                                    space(ui, 6.0);
                                    label(
                                        ui,
                                        format!("{} · {}", item.expiry.tag.name.to_uppercase(), item.expiry.tag.retention.describe().to_uppercase()),
                                        9.5,
                                        colors::muted(),
                                    );
                                    space(ui, 2.0);
                                }
                                let Some(row_doc) = app.documents.iter().find(|d| d.id == item.id) else { continue };
                                let chosen = item.id == doc.id;
                                let row = Frame::NONE
                                    .fill(if chosen { colors::primary_pale() } else { Color32::TRANSPARENT })
                                    .corner_radius(7)
                                    .inner_margin(Margin::symmetric(8, 5))
                                    .show(ui, |ui| {
                                        ui.set_width(list_width - 46.0);
                                        ui.add(egui::Label::new(egui::RichText::new(&row_doc.title).size(12.5).color(colors::text())).truncate().selectable(false));
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(t!("limit passed on {date}", date = naive_long_date(item.expiry.date)))
                                                    .size(11.0)
                                                    .color(colors::warning()),
                                            )
                                            .truncate()
                                            .selectable(false),
                                        );
                                    })
                                    .response;
                                let response = ui
                                    .interact(row.rect, ui.id().with(("a_jeter", &item.id)), Sense::click())
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(&row_doc.title);
                                if response.clicked() && !chosen {
                                    action = Some(DiscardUi::Select(item.id.clone()));
                                }
                            }
                        });
                    });
            });
            ui.add_space(16.0);
            // Document choisi.
            ui.vertical(|ui| {
                let column = ui.available_width();
                ui.add(egui::Label::new(egui::RichText::new(&doc.title).font(strong_font(15.0)).color(colors::text())).truncate())
                    .on_hover_text(&doc.title);
                space(ui, 3.0);
                muted(ui, format!(
                    "{} · {} · {}",
                    card_date(doc),
                    page_count(doc.pages.len()),
                    t!("Imported on {date}", date = long_date(doc.created_at))
                ));
                space(ui, 6.0);
                ui.horizontal_wrapped(|ui| {
                    pill(
                        ui,
                        &t!(
                            "{tag}: {rule} → until {date}",
                            tag = candidate.expiry.tag.name,
                            rule = candidate.expiry.tag.retention.describe(),
                            date = naive_long_date(candidate.expiry.date)
                        ),
                        tag_color(&candidate.expiry.tag),
                        true,
                    );
                    for tag in doc.tags.iter().filter(|t| t.id != candidate.expiry.tag.id) {
                        pill(ui, &tag.name, tag_color(tag), true);
                    }
                });
                space(ui, 10.0);
                if app.discard.confirm {
                    label(ui, t!("Delete this document? It stays in the trash for 30 days."), 12.5, colors::error());
                    space(ui, 6.0);
                    ui.horizontal(|ui| {
                        let delete = egui::Button::new(egui::RichText::new(t!("Delete")).color(Color32::WHITE).size(13.0))
                            .fill(colors::error())
                            .corner_radius(7)
                            .min_size(Vec2::new(96.0, 36.0));
                        if ui.add(delete).clicked() {
                            action = Some(DiscardUi::Delete(doc.id.clone()));
                        }
                        if outline(ui, t!("Cancel")).clicked() {
                            action = Some(DiscardUi::Confirm(false));
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        if outline(ui, t!("Delete this document…")).clicked() {
                            action = Some(DiscardUi::Confirm(true));
                        }
                        if outline(ui, t!("Keep it"))
                            .on_hover_text(t!("This document will no longer be proposed, even if the retention period changes"))
                            .clicked()
                        {
                            action = Some(DiscardUi::Keep(doc.id.clone()));
                        }
                        if outline(ui, t!("Open")).clicked() {
                            action = Some(DiscardUi::Open(doc.id.clone()));
                        }
                        if candidates.len() > 1 {
                            let index = candidates.iter().position(|c| c.id == doc.id).unwrap_or(0);
                            if subtle(ui, t!("‹ Previous")).clicked() {
                                let i = (index + candidates.len() - 1) % candidates.len();
                                action = Some(DiscardUi::Select(candidates[i].id.clone()));
                            }
                            if subtle(ui, t!("Next ›")).clicked() {
                                let i = (index + 1) % candidates.len();
                                action = Some(DiscardUi::Select(candidates[i].id.clone()));
                            }
                        }
                    });
                }
                space(ui, 10.0);
                let page = app.discard.page.min(doc.pages.len().saturating_sub(1));
                let area = Vec2::new(column, (ui.available_height() - 40.0).clamp(220.0, 460.0));
                let (rect, response) = ui.allocate_exact_size(area, Sense::click());
                ui.painter().rect_filled(rect, 6.0, colors::sunken());
                match page_texture(app, doc, page, &ctx, 700) {
                    Some(texture) => {
                        let image = fit_rect(rect.shrink(6.0), &texture);
                        egui::Image::new(&texture).fit_to_exact_size(image.size()).paint_at(ui, image);
                    }
                    None if doc.pages.is_empty() => {
                        ui.painter().text(rect.center(), Align2::CENTER_CENTER, t!("No page"), FontId::proportional(12.0), colors::muted());
                    }
                    None => {
                        ui.painter().text(rect.center(), Align2::CENTER_CENTER, "…", FontId::proportional(16.0), colors::muted());
                    }
                }
                if response.on_hover_text(t!("Open this document")).clicked() {
                    action = Some(DiscardUi::Open(doc.id.clone()));
                }
                if doc.pages.len() > 1 {
                    space(ui, 4.0);
                    ui.horizontal(|ui| {
                        if subtle(ui, "‹").clicked() && page > 0 {
                            action = Some(DiscardUi::Page(page - 1));
                        }
                        muted(ui, t!("page {number} of {count}", number = page + 1, count = doc.pages.len()));
                        if subtle(ui, "›").clicked() && page + 1 < doc.pages.len() {
                            action = Some(DiscardUi::Page(page + 1));
                        }
                    });
                }
            });
        });
    };
    let mut footer_action: Option<DiscardUi> = None;
    dialog_sized(ctx, t!("Can be discarded"), &mut open, width, body, |ui| {
        if outline(ui, t!("Manage tags…")).on_hover_text(t!("The retention periods are set in Manage tags")).clicked() {
            footer_action = Some(DiscardUi::Tags);
        }
        if kept_count > 0
            && outline(ui, &t!("Propose again ({count})", count = kept_count))
                .on_hover_text(t!("The documents you chose to keep will be proposed again"))
                .clicked()
        {
            footer_action = Some(DiscardUi::Forget);
        }
    });
    match action.or(footer_action) {
        Some(DiscardUi::Select(id)) => {
            app.discard.selected = Some(id);
            app.discard.page = 0;
            app.discard.confirm = false;
        }
        Some(DiscardUi::Page(page)) => app.discard.page = page,
        Some(DiscardUi::Confirm(on)) => {
            app.discard.confirm = on;
            if on {
                app.discard.selected = selected.clone();
            }
        }
        Some(DiscardUi::Delete(id)) => app.delete_expired(&id),
        Some(DiscardUi::Keep(id)) => app.keep_expired(&id, true),
        Some(DiscardUi::Open(id)) => {
            app.show_document(&id);
            app.discard.modal = false;
        }
        Some(DiscardUi::Tags) => {
            app.discard.modal = false;
            app.tag_management = true;
        }
        Some(DiscardUi::Forget) => app.forget_retention_keeps(),
        None => {}
    }
    if !open {
        app.discard.modal = false;
    }
}

enum DiscardUi {
    Select(String),
    Page(usize),
    Confirm(bool),
    Delete(String),
    Keep(String),
    Open(String),
    Tags,
    Forget,
}

/// Fenêtre « Imprimer » (macOS et Linux) : imprimante, pages, copies.
#[cfg(not(windows))]
fn print_window(app: &mut Papier, ctx: &egui::Context) {
    use crate::PrintPages;
    let Some(mut draft) = app.print_draft.take() else { return };
    let Some(doc) = app.documents.iter().find(|d| d.id == draft.document) else { return };
    let count = doc.pages.len();
    let title = doc.title.clone();
    let current = app.page_index.min(count.saturating_sub(1));
    let mut open = true;
    let mut print: Option<Vec<usize>> = None;
    let mut pdf = false;
    dialog(ctx, t!("Print"), &mut open, |ui| {
        ui.add(egui::Label::new(egui::RichText::new(&title).size(13.0).color(colors::text())).truncate());
        space(ui, 14.0);
        let names = match &draft.printers {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    muted(ui, t!("Looking for the printers…"));
                });
                return;
            }
            Some(Ok(names)) if !names.is_empty() => names,
            found => {
                if let Some(Err(error)) = found {
                    label(ui, error, 12.0, colors::error());
                    space(ui, 4.0);
                }
                label(ui, t!("No printer found."), 13.0, colors::text());
                space(ui, 4.0);
                muted(ui, t!("Add one in the system settings, or export the document as PDF to print it elsewhere."));
                space(ui, 16.0);
                pdf = outline(ui, t!("Export as PDF")).clicked();
                return;
            }
        };
        label(ui, t!("PRINTER"), 10.0, colors::muted());
        space(ui, 4.0);
        egui::ComboBox::from_id_salt("imprimante")
            .width(300.0)
            .selected_text(&draft.options.printer)
            .show_ui(ui, |ui| {
                for name in names {
                    ui.selectable_value(&mut draft.options.printer, name.clone(), name);
                }
            });
        let mut pages: Option<Vec<usize>> = Some((0..count).collect());
        if count > 1 {
            space(ui, 14.0);
            label(ui, t!("PAGES"), 10.0, colors::muted());
            space(ui, 4.0);
            ui.radio_value(&mut draft.choice, PrintPages::All, t!("All ({count})", count = count));
            ui.radio_value(&mut draft.choice, PrintPages::Current, t!("Page shown ({number})", number = current + 1));
            ui.horizontal(|ui| {
                ui.radio_value(&mut draft.choice, PrintPages::Range, t!("Pages:"));
                let field = ui.add(egui::TextEdit::singleline(&mut draft.range).desired_width(140.0).hint_text("1-3, 5"));
                if field.gained_focus() || field.changed() {
                    draft.choice = PrintPages::Range;
                }
            });
            pages = match draft.choice {
                PrintPages::All => pages,
                PrintPages::Current => Some(vec![current]),
                PrintPages::Range => crate::print::parse_pages(&draft.range, count),
            };
            if pages.is_none() && !draft.range.trim().is_empty() {
                label(ui, t!("Write page numbers from 1 to {count}, such as 1-3, 5.", count = count), 11.0, colors::error());
            }
        }
        space(ui, 14.0);
        ui.horizontal(|ui| {
            label(ui, t!("Copies"), 13.0, colors::text());
            ui.add(egui::DragValue::new(&mut draft.options.copies).range(1..=99));
            ui.add_space(18.0);
            ui.checkbox(&mut draft.options.two_sided, t!("Print on both sides"));
        });
        space(ui, 20.0);
        if primary(ui, t!("Print"), pages.is_some()).clicked() {
            print = pages;
        }
    });
    if open && !pdf {
        app.print_draft = Some(draft);
    }
    if pdf {
        app.export_modal = true;
    }
    if let Some(pages) = print {
        app.print_draft_pages(pages);
    }
}

enum TrashUi {
    Select(String),
    Page(usize),
    Confirm(Option<crate::TrashConfirm>),
    Restore(Vec<String>),
    Delete(Vec<String>),
}

/// Bouton rouge d'une suppression confirmée.
fn danger(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(egui::RichText::new(text).color(Color32::WHITE).size(13.0))
            .fill(colors::error())
            .corner_radius(7)
            .min_size(Vec2::new(96.0, 36.0)),
    )
}

/// Fenêtre « Corbeille » : documents supprimés depuis moins de 30 jours ;
/// liste à gauche, aperçu et décision à droite.
fn trash_window(app: &mut Papier, ctx: &egui::Context) {
    if !app.trash_review.modal {
        return;
    }
    let now = chrono::Utc::now();
    let mut open = true;
    let mut action: Option<TrashUi> = None;
    let mut footer_action: Option<TrashUi> = None;
    let rows: Vec<(String, String, String, bool)> = app
        .trash
        .iter()
        .map(|t| {
            let days = t.days_left(now);
            let left = match days {
                0 => t!("deleted permanently soon").to_string(),
                1 => t!("1 day left").to_string(),
                n => t!("{count} days left", count = n),
            };
            (t.document.id.clone(), t.document.title.clone(), left, days <= 3)
        })
        .collect();
    let all: Vec<String> = rows.iter().map(|row| row.0.clone()).collect();
    let current = app
        .trash_review
        .selected
        .as_ref()
        .and_then(|id| app.trash.iter().find(|t| &t.document.id == id))
        .or(app.trash.first())
        .cloned();
    let confirm = app.trash_review.confirm;
    let width = ctx.input(|input| input.viewport().inner_rect.unwrap_or(input.screen_rect()).width());
    let width = (width - 64.0).clamp(560.0, 1060.0);
    let body = |ui: &mut egui::Ui| {
        let Some(trashed) = &current else {
            label(ui, t!("The trash is empty."), 13.0, colors::text());
            return;
        };
        let doc = &trashed.document;
        muted(ui, t!("Deleted documents stay here for 30 days with their pages, original files, tags and collections, then they are deleted permanently."));
        space(ui, 14.0);
        let list_width = 330.0_f32.min(ui.available_width() * 0.4);
        let height = (ui.available_height() - 8.0).clamp(300.0, 600.0);
        let ctx = ui.ctx().clone();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(list_width, height), egui::Layout::top_down(Align::LEFT), |ui| {
                ui.set_width(list_width);
                Frame::NONE
                    .fill(colors::sunken())
                    .stroke(Stroke::new(1.0_f32, colors::border()))
                    .corner_radius(10)
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_width(list_width - 14.0);
                        egui::ScrollArea::vertical().id_salt("corbeille").max_height(height - 14.0).auto_shrink([false, false]).show(ui, |ui| {
                            for (id, title, left, soon) in &rows {
                                let chosen = id == &doc.id;
                                let row = Frame::NONE
                                    .fill(if chosen { colors::primary_pale() } else { Color32::TRANSPARENT })
                                    .corner_radius(7)
                                    .inner_margin(Margin::symmetric(8, 5))
                                    .show(ui, |ui| {
                                        ui.set_width(list_width - 46.0);
                                        ui.add(egui::Label::new(egui::RichText::new(title).size(12.5).color(colors::text())).truncate().selectable(false));
                                        let color = if *soon { colors::warning() } else { colors::muted() };
                                        ui.add(egui::Label::new(egui::RichText::new(left).size(11.0).color(color)).truncate().selectable(false));
                                    })
                                    .response;
                                let response = ui
                                    .interact(row.rect, ui.id().with(("corbeille", id)), Sense::click())
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(title);
                                if response.clicked() && !chosen {
                                    action = Some(TrashUi::Select(id.clone()));
                                }
                            }
                        });
                    });
            });
            ui.add_space(16.0);
            ui.vertical(|ui| {
                let column = ui.available_width();
                ui.add(egui::Label::new(egui::RichText::new(&doc.title).font(strong_font(15.0)).color(colors::text())).truncate())
                    .on_hover_text(&doc.title);
                space(ui, 3.0);
                muted(ui, format!(
                    "{} · {} · {}",
                    card_date(doc),
                    page_count(doc.pages.len()),
                    t!("Deleted on {date}", date = long_date(trashed.deleted_at))
                ));
                if !doc.tags.is_empty() || !doc.collections.is_empty() {
                    space(ui, 6.0);
                    ui.horizontal_wrapped(|ui| {
                        for tag in &doc.tags {
                            pill(ui, &tag.name, tag_color(tag), true);
                        }
                        for collection in &doc.collections {
                            pill(ui, &collection.name, collection_color(collection), true);
                        }
                    });
                }
                space(ui, 10.0);
                if confirm == Some(crate::TrashConfirm::One) {
                    label(ui, t!("Delete this document permanently? This cannot be undone."), 12.5, colors::error());
                    space(ui, 6.0);
                    ui.horizontal(|ui| {
                        if danger(ui, t!("Delete permanently")).clicked() {
                            action = Some(TrashUi::Delete(vec![doc.id.clone()]));
                        }
                        if outline(ui, t!("Cancel")).clicked() {
                            action = Some(TrashUi::Confirm(None));
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        if primary(ui, t!("Restore"), true)
                            .on_hover_text(t!("Put it back among the documents, with its tags and collections"))
                            .clicked()
                        {
                            action = Some(TrashUi::Restore(vec![doc.id.clone()]));
                        }
                        if outline(ui, t!("Delete permanently…")).clicked() {
                            action = Some(TrashUi::Confirm(Some(crate::TrashConfirm::One)));
                        }
                    });
                }
                space(ui, 10.0);
                let page = app.trash_review.page.min(doc.pages.len().saturating_sub(1));
                let area = Vec2::new(column, (ui.available_height() - 40.0).clamp(220.0, 460.0));
                let (rect, _) = ui.allocate_exact_size(area, Sense::hover());
                ui.painter().rect_filled(rect, 6.0, colors::sunken());
                match page_texture(app, doc, page, &ctx, 700) {
                    Some(texture) => {
                        let image = fit_rect(rect.shrink(6.0), &texture);
                        egui::Image::new(&texture).fit_to_exact_size(image.size()).paint_at(ui, image);
                    }
                    None if doc.pages.is_empty() => {
                        ui.painter().text(rect.center(), Align2::CENTER_CENTER, t!("No page"), FontId::proportional(12.0), colors::muted());
                    }
                    None => {
                        ui.painter().text(rect.center(), Align2::CENTER_CENTER, "…", FontId::proportional(16.0), colors::muted());
                    }
                }
                if doc.pages.len() > 1 {
                    space(ui, 4.0);
                    ui.horizontal(|ui| {
                        if subtle(ui, "‹").clicked() && page > 0 {
                            action = Some(TrashUi::Page(page - 1));
                        }
                        muted(ui, t!("page {number} of {count}", number = page + 1, count = doc.pages.len()));
                        if subtle(ui, "›").clicked() && page + 1 < doc.pages.len() {
                            action = Some(TrashUi::Page(page + 1));
                        }
                    });
                }
            });
        });
    };
    dialog_sized(ctx, t!("Trash"), &mut open, width, body, |ui| {
        if all.is_empty() {
            return;
        }
        if confirm == Some(crate::TrashConfirm::All) {
            label(ui, t!("Delete the {count} document(s) of the trash permanently? This cannot be undone.", count = all.len()), 12.5, colors::error());
            if danger(ui, t!("Empty the trash")).clicked() {
                footer_action = Some(TrashUi::Delete(all.clone()));
            }
            if outline(ui, t!("Cancel")).clicked() {
                footer_action = Some(TrashUi::Confirm(None));
            }
        } else {
            if all.len() > 1 && outline(ui, t!("Restore all")).clicked() {
                footer_action = Some(TrashUi::Restore(all.clone()));
            }
            if outline(ui, t!("Empty the trash…")).clicked() {
                footer_action = Some(TrashUi::Confirm(Some(crate::TrashConfirm::All)));
            }
        }
    });
    match action.or(footer_action) {
        Some(TrashUi::Select(id)) => {
            app.trash_review.selected = Some(id);
            app.trash_review.page = 0;
            app.trash_review.confirm = None;
        }
        Some(TrashUi::Page(page)) => app.trash_review.page = page,
        Some(TrashUi::Confirm(confirm)) => {
            app.trash_review.confirm = confirm;
            app.trash_review.selected = current.map(|t| t.document.id);
        }
        Some(TrashUi::Restore(ids)) => app.restore_documents(&ids),
        Some(TrashUi::Delete(ids)) => app.delete_from_trash(&ids),
        None => {}
    }
    if !open {
        app.trash_review.modal = false;
    }
}

/// Étoile à cinq branches dessinée (le glyphe manque dans Inter) : pleine
/// avec `fill`, sinon le contour seul.
fn draw_star(painter: &egui::Painter, center: egui::Pos2, radius: f32, fill: Option<Color32>, stroke: Color32) {
    let points: Vec<egui::Pos2> = (0..10)
        .map(|i| {
            let r = if i % 2 == 0 { radius } else { radius * 0.45 };
            let angle = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            center + Vec2::new(angle.cos() * r, angle.sin() * r)
        })
        .collect();
    match fill {
        // Forme non convexe : un triangle par branche autour du centre.
        Some(color) => {
            for i in 0..10 {
                let a = points[i];
                let b = points[(i + 1) % 10];
                painter.add(egui::Shape::convex_polygon(vec![center, a, b], color, Stroke::NONE));
            }
        }
        None => {
            painter.add(egui::Shape::closed_line(points, Stroke::new(1.1_f32, stroke)));
        }
    }
}

/// Bandeau de la recherche enregistrée appliquée, au-dessus de la liste.
fn saved_search_banner(app: &mut Papier, ui: &mut egui::Ui, saved: &crate::model::SavedSearch, changed: bool) {
    let fill = tint(colors::primary(), 0.16);
    let ink = colors::primary_dark();
    let mut clear = false;
    let mut modify = false;
    let mut update = false;
    Frame::new()
        .fill(fill)
        .corner_radius(7)
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.set_min_height(24.0);
            ui.set_min_width(ui.available_width());
            // Les liens à droite d'abord, le nom tronqué dans la place qui reste.
            ui.horizontal(|ui| ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let close = ui
                    .add(egui::Button::new(egui::RichText::new("×").size(15.0).color(ink)).frame(false))
                    .on_hover_text(t!("Back to all documents"));
                clear = close.clicked();
                let link = |ui: &mut egui::Ui, text: &str| {
                    ui.add(egui::Button::new(egui::RichText::new(text).size(12.0).color(ink).underline()).frame(false))
                };
                if changed {
                    update = link(ui, t!("Update"))
                        .on_hover_text(t!("The search keeps its name and takes the current search, dates and filters"))
                        .clicked();
                } else {
                    modify = link(ui, t!("Modify…"))
                        .on_hover_text(t!("Open it in the advanced search to change its tags, words, collection or dates"))
                        .clicked();
                }
                ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                    let name = if changed {
                        t!("Search: {name} (changed)", name = saved.name.as_str())
                    } else {
                        t!("Search: {name}", name = saved.name.as_str())
                    };
                    ui.add(egui::Label::new(egui::RichText::new(name).size(12.5).color(ink)).truncate())
                        .on_hover_text(&saved.name);
                });
            }));
        });
    if clear {
        app.clear_criteria();
    }
    if modify {
        app.edit_saved_search(saved);
    }
    if update {
        app.replace_saved_search(&saved.id);
    }
}

/// Onglet « Recherches » : les recherches enregistrées, avec leur nombre de
/// documents. Un clic l'applique (et montre les documents), un clic sur la
/// recherche appliquée revient à tous les documents ; clic droit : exporter,
/// renommer, remplacer, supprimer.
fn saved_search_list(app: &mut Papier, ui: &mut egui::Ui) {
    label(ui, t!("MY SEARCHES"), 10.0, colors::muted());
    space(ui, 10.0);
    // Toujours une action possible : enregistrer la recherche en cours, ou en
    // composer une dans la recherche avancée.
    if let Some(changed) = app.modified_saved_search() {
        // Recherche enregistrée appliquée puis changée : la mettre à jour, ou
        // garder les deux.
        let summary = app.criteria_summary();
        if primary(ui, &t!("Update “{name}”", name = truncate(&changed.name, 20)), true)
            .on_hover_text(t!("The search keeps its name and takes the current search, dates and filters"))
            .clicked()
        {
            app.replace_saved_search(&changed.id);
        }
        space(ui, 4.0);
        if subtle(ui, t!("Save as a new search…")).clicked() {
            app.search_draft = Some(crate::SearchDraft { id: None, name: app.suggested_search_name() });
        }
        space(ui, 2.0);
        ui.add(egui::Label::new(egui::RichText::new(summary).size(11.5).color(colors::muted())).truncate());
    } else if app.has_criteria() && app.active_saved_search().is_none() {
        let summary = app.criteria_summary();
        if primary(ui, t!("Save the current search…"), true).clicked() {
            app.search_draft = Some(crate::SearchDraft { id: None, name: app.suggested_search_name() });
        }
        space(ui, 4.0);
        ui.add(egui::Label::new(egui::RichText::new(summary).size(11.5).color(colors::muted())).truncate());
    } else {
        if primary(ui, t!("New search…"), true)
            .on_hover_text(t!("Choose tags, words or dates in the advanced search, then save it"))
            .clicked()
        {
            app.clear_criteria();
            app.advanced = AdvancedSearch { open: true, ..AdvancedSearch::default() };
        }
        space(ui, 4.0);
        muted(ui, t!("Or type a search above, then click “Save…”."));
    }
    if app.has_criteria() {
        let search = app.full_search();
        let found = app
            .filter_cache
            .filter(&app.documents, &search, app.tag_filter.as_deref(), app.collection_filter.as_deref(), app.list_view)
            .len();
        space(ui, 2.0);
        if subtle(ui, &t!("→ Show the {count} document(s) found", count = found)).clicked() {
            app.side_tab = SideTab::Documents;
        }
    }
    space(ui, 12.0);
    if app.saved_searches.len() > 6 {
        side_list_filter(app, ui, t!("Filter the searches"));
    }
    let active = app.active_saved_search();
    let searches = app.saved_searches.clone();
    let counts = app.saved_search_counts();
    let can_replace = app.has_criteria();
    let mut apply: Option<crate::model::SavedSearch> = None;
    let mut clear = false;
    let mut rename: Option<crate::model::SavedSearch> = None;
    let mut modify: Option<crate::model::SavedSearch> = None;
    let mut replace: Option<String> = None;
    let mut delete: Option<String> = None;
    let mut export: Option<crate::model::SavedSearch> = None;
    egui::ScrollArea::vertical()
        .id_salt("recherches")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (saved, count) in searches.iter().zip(counts.iter().copied()) {
                if !name_matches(&saved.name, &app.side_list_filter) {
                    continue;
                }
                let on = active.as_deref() == Some(saved.id.as_str());
                let width = ui.available_width();
                let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 48.0), Sense::click());
                if response.hovered() || on {
                    ui.painter().rect(rect, 7.0, colors::primary_pale(), Stroke::NONE, StrokeKind::Inside);
                }
                // Étoile dessinée (le glyphe manque dans Inter).
                let star = if on { colors::primary() } else { colors::warning() };
                draw_star(ui.painter(), rect.left_center() + Vec2::new(12.0, 0.0), 6.0, Some(star), star);
                ui.painter().text(
                    rect.left_center() + Vec2::new(28.0, 0.0),
                    Align2::LEFT_CENTER,
                    truncate(&saved.name, 28),
                    FontId::proportional(13.0),
                    if on { colors::primary_dark() } else { colors::text() },
                );
                ui.painter().text(
                    rect.right_center() - Vec2::new(12.0, 0.0),
                    Align2::RIGHT_CENTER,
                    count.to_string(),
                    FontId::proportional(11.0),
                    colors::muted(),
                );
                let response = response.on_hover_text(if on {
                    t!("Click again to show all the documents.")
                } else {
                    t!("Click to show them. Right-click: export, modify, rename, delete.")
                });
                if response.clicked() {
                    if on {
                        clear = true;
                    } else {
                        apply = Some(saved.clone());
                    }
                }
                response.context_menu(|ui| {
                    ui.set_min_width(230.0);
                    if ui
                        .add_enabled(count > 0, egui::Button::new(t!("Export the documents ({count})…", count = count)))
                        .clicked()
                    {
                        export = Some(saved.clone());
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .button(t!("Modify…"))
                        .on_hover_text(t!("Open it in the advanced search to change its tags, words, collection or dates"))
                        .clicked()
                    {
                        modify = Some(saved.clone());
                        ui.close();
                    }
                    if ui.button(t!("Rename…")).clicked() {
                        rename = Some(saved.clone());
                        ui.close();
                    }
                    if ui
                        .add_enabled(can_replace && !on, egui::Button::new(t!("Replace with the current search")))
                        .on_hover_text(t!("The search keeps its name and takes the current search, dates and filters"))
                        .clicked()
                    {
                        replace = Some(saved.id.clone());
                        ui.close();
                    }
                    if ui
                        .button(egui::RichText::new(t!("Delete the search")).color(colors::error()))
                        .on_hover_text(t!("Only the search is deleted, never the documents"))
                        .clicked()
                    {
                        delete = Some(saved.id.clone());
                        ui.close();
                    }
                });
            }
            space(ui, 24.0);
            muted(ui, t!("A saved search keeps the words, the dates and the chosen tag or collection, not the list: new documents that match appear in it. Right-click a search to export its documents."));
        });
    if let Some(saved) = apply {
        app.apply_saved_search(&saved);
    }
    if clear {
        app.clear_criteria();
    }
    if let Some(saved) = rename {
        app.search_draft = Some(crate::SearchDraft { id: Some(saved.id), name: saved.name });
    }
    if let Some(saved) = modify {
        app.edit_saved_search(&saved);
    }
    if let Some(id) = replace {
        app.replace_saved_search(&id);
    }
    if let Some(id) = delete {
        app.delete_saved_search(&id);
    }
    if let Some(saved) = export {
        let ids = app.saved_search_documents(&saved);
        app.open_bundle_export(saved.name.clone(), ids);
    }
}

/// Fenêtre « Enregistrer la recherche » (ou « Renommer la recherche »).
fn search_draft_window(app: &mut Papier, ctx: &egui::Context) {
    let Some(mut draft) = app.search_draft.clone() else {
        return;
    };
    let renaming = draft.id.is_some();
    let title = if renaming { t!("Rename the search") } else { t!("Save the search") };
    let count = if renaming { 0 } else { app.saved_search_documents(&app.current_criteria()).len() };
    let mut open = true;
    let mut save = false;
    dialog_sized(
        ctx,
        title,
        &mut open,
        480.0,
        |ui| {
            if !renaming {
                let summary = app.criteria_summary();
                space(ui, 6.0);
                if !summary.is_empty() {
                    label(ui, summary, 13.0, colors::text());
                    space(ui, 4.0);
                }
                muted(ui, t!("{count} document(s) found today.", count = count));
                space(ui, 14.0);
            }
            label(ui, t!("NAME"), 10.0, colors::muted());
            space(ui, 4.0);
            let response = ui.add(
                egui::TextEdit::singleline(&mut draft.name)
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(10, 7)),
            );
            if ui.memory(|m| m.focused().is_none()) {
                response.request_focus();
            }
            if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                save = true;
            }
            space(ui, 10.0);
            if !renaming {
                muted(ui, t!("The search is kept, not the list: a document added later that matches it will appear in it."));
                space(ui, 16.0);
            }
            if primary(ui, if renaming { t!("Rename") } else { t!("Save") }, !draft.name.trim().is_empty()).clicked() {
                save = true;
            }
        },
        |_| {},
    );
    app.search_draft = Some(draft.clone());
    if save && !draft.name.trim().is_empty() {
        let done = match &draft.id {
            Some(id) => app.rename_saved_search(id, &draft.name),
            None => app.save_current_search(&draft.name),
        };
        if done {
            app.search_draft = None;
        }
    }
    if !open {
        app.search_draft = None;
    }
}

/// Montre le fichier exporté dans l'Explorateur (le dossier ailleurs).
fn reveal_in_folder(path: &std::path::Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn()
            .is_ok()
        {
            return;
        }
    }
    if let Some(folder) = path.parent() {
        if let Err(error) = open::that_detached(folder) {
            crate::report::background("folder opening", &error);
        }
    }
}

/// Fenêtre « Exporter » pour plusieurs documents : un seul PDF, un zip d'un
/// PDF par document, ou un zip des fichiers d'origine.
fn bundle_window(app: &mut Papier, ctx: &egui::Context) {
    use papier::bundle::{Format, Order};
    let Some(mut bundle) = app.bundle.clone() else {
        return;
    };
    let docs: Vec<&Document> = bundle.ids.iter().filter_map(|id| app.documents.iter().find(|d| &d.id == id)).collect();
    let count = docs.len();
    let pages: usize = docs.iter().map(|d| d.pages.len()).sum();
    let title = t!("Export “{name}”", name = truncate(&bundle.name, 36));
    let mut open = true;
    let mut start = false;
    let mut cancel = false;
    let mut reset = false;
    let mut reveal: Option<std::path::PathBuf> = None;
    let busy = bundle.progress.is_some();
    dialog_sized(
        ctx,
        &title,
        &mut open,
        580.0,
        |ui| {
            muted(ui, format!("{} · {}", t!("{count} document(s)", count = count), page_count(pages)));
            space(ui, 16.0);
            if let Some((done, total)) = bundle.progress {
                label(ui, t!("Exporting… document {done} of {total}", done = done, total = total.max(1)), 13.0, colors::text());
                space(ui, 8.0);
                ui.add(egui::ProgressBar::new(done as f32 / total.max(1) as f32).desired_width(ui.available_width()));
                space(ui, 10.0);
                muted(ui, t!("You can close this window: the export continues and a message tells you when it is finished."));
                return;
            }
            match &bundle.result {
                Some(Ok((report, path))) => {
                    label(ui, t!("Export finished."), 15.0, colors::green());
                    space(ui, 6.0);
                    muted(ui, path.display().to_string());
                    if report.files > 1 {
                        muted(ui, t!("{files} files in the zip.", files = report.files));
                    }
                    space(ui, 16.0);
                    ui.horizontal(|ui| {
                        if primary(ui, t!("Show in the folder"), true).clicked() {
                            reveal = Some(path.clone());
                        }
                        if outline(ui, t!("Export again")).on_hover_text(t!("Back to the options")).clicked() {
                            reset = true;
                        }
                    });
                    return;
                }
                Some(Err(error)) => {
                    label(ui, t!("Export failed: {error}", error = error), 13.0, colors::error());
                    space(ui, 16.0);
                    if outline(ui, t!("Back to the options")).clicked() {
                        reset = true;
                    }
                    return;
                }
                None => {}
            }
            label(ui, t!("FORMAT"), 10.0, colors::muted());
            space(ui, 6.0);
            let choices = [
                (Format::SinglePdf, t!("A single PDF"), t!("The documents one after the other, a bookmark for each.")),
                (Format::ZipPdf, t!("A zip, one PDF per document"), t!("Files named like “2024-03-12 Deed of sale.pdf”.")),
                (
                    Format::ZipOriginals,
                    t!("A zip of the original files"),
                    t!("PDF, Word, photos… as they were imported (scans as PDF)."),
                ),
            ];
            for (format, name, detail) in choices {
                ui.radio_value(&mut bundle.format, format, egui::RichText::new(name).size(13.0));
                ui.horizontal(|ui| {
                    ui.add_space(26.0);
                    label(ui, detail, 11.5, colors::muted());
                });
                space(ui, 6.0);
            }
            space(ui, 8.0);
            label(ui, t!("ORDER"), 10.0, colors::muted());
            space(ui, 6.0);
            let order_name = |order: Order| match order {
                Order::OldestFirst => t!("Document date, oldest first"),
                Order::NewestFirst => t!("Document date, newest first"),
                Order::AsListed => t!("Order of the list"),
            };
            egui::ComboBox::from_id_salt("export_ordre")
                .width(300.0)
                .selected_text(order_name(bundle.order))
                .show_ui(ui, |ui| {
                    for order in [Order::OldestFirst, Order::NewestFirst, Order::AsListed] {
                        ui.selectable_value(&mut bundle.order, order, order_name(order));
                    }
                });
            space(ui, 16.0);
            ui.checkbox(&mut bundle.summary, t!("Start with a table of contents"));
            ui.horizontal(|ui| {
                ui.add_space(26.0);
                label(
                    ui,
                    if bundle.format == Format::SinglePdf {
                        t!("A page with the title, date, tags and page number of each document.")
                    } else {
                        t!("A file “00 Contents.pdf”: title, date and tags of each document.")
                    },
                    11.5,
                    colors::muted(),
                );
            });
            space(ui, 20.0);
            if primary(ui, t!("Choose the location and export"), count > 0).clicked() {
                start = true;
            }
        },
        |ui| {
            if busy && outline(ui, t!("Cancel the export")).clicked() {
                cancel = true;
            }
        },
    );
    if reset {
        bundle.result = None;
    }
    app.bundle = Some(bundle);
    if let Some(path) = reveal {
        reveal_in_folder(&path);
    }
    if cancel {
        app.cancel_bundle_export();
    }
    if start {
        app.run_bundle_export();
    }
    if !open {
        // Fermée pendant l'export : il continue, un message annonce la fin.
        app.bundle = None;
    }
}

// ---------------------------------------------------------------------------
// Émetteur, montant et totaux (voir `amounts`).
// ---------------------------------------------------------------------------

/// « EDF · 84,20 € » (ou l'un des deux seulement).
fn expense_text(expense: &crate::amounts::Expense) -> String {
    let issuer = expense.issuer.trim();
    match (issuer.is_empty(), expense.amount) {
        (false, Some(cents)) => format!("{} · {}", truncate(issuer, 28), crate::amounts::format_amount(cents)),
        (false, None) => truncate(issuer, 28),
        (true, Some(cents)) => crate::amounts::format_amount(cents),
        (true, None) => String::new(),
    }
}

/// Version courte pour les cartes de la liste.
fn expense_short(expense: &crate::amounts::Expense) -> String {
    let issuer = expense.issuer.trim();
    match (issuer.is_empty(), expense.amount) {
        (false, Some(cents)) => format!("{} · {}", truncate(issuer, 12), crate::amounts::format_amount(cents)),
        (false, None) => truncate(issuer, 16),
        (true, Some(cents)) => crate::amounts::format_amount(cents),
        (true, None) => String::new(),
    }
}

/// Émetteur et montant trouvés dans le texte (gardés en mémoire tant que le
/// document et les émetteurs connus ne changent pas).
fn expense_proposal(app: &Papier, ctx: &egui::Context, doc: &Document) -> Option<crate::amounts::Found> {
    use std::hash::{Hash, Hasher};
    if !doc.expense.is_empty() || doc.expense.proposal_dismissed {
        return None;
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    doc.id.hash(&mut h);
    doc.expense.hash(&mut h);
    for page in &doc.pages {
        page.id.hash(&mut h);
        page.ocr.len().hash(&mut h);
    }
    app.issuer_aliases.hash(&mut h);
    app.documents.iter().filter(|d| !d.expense.issuer.trim().is_empty()).count().hash(&mut h);
    let id = egui::Id::new(("montant-propose", h.finish()));
    if let Some(found) = ctx.data(|d| d.get_temp::<Option<crate::amounts::Found>>(id)) {
        return found;
    }
    let found = doc.expense_proposal(&app.issuer_hints());
    ctx.data_mut(|d| d.insert_temp(id, found.clone()));
    found
}

/// Bandeau sous l'en-tête : émetteur et montant trouvés dans le texte, à
/// ajouter d'un clic (rien n'est ajouté sans ce clic).
fn expense_proposal_band(app: &mut Papier, ui: &mut egui::Ui, doc: &Document) {
    if selection_for(app, &doc.id).len() > 1 {
        return;
    }
    let Some(found) = expense_proposal(app, ui.ctx(), doc) else { return };
    let shown = crate::amounts::Expense {
        issuer: found.issuer.as_ref().map(|f| f.0.clone()).unwrap_or_default(),
        amount: found.amount,
        proposal_dismissed: false,
    };
    let mut add = false;
    let mut correct = false;
    let mut ignore = false;
    space(ui, 6.0);
    Frame::new()
        .fill(colors::primary_pale())
        .corner_radius(9.0)
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                label(ui, &t!("Found in the text: {found}", found = expense_text(&shown)), 12.0, colors::muted());
                if suggestion_pill(ui, t!("Add"), colors::primary())
                    .on_hover_text(t!("Add this issuer and this amount to the document, for the totals"))
                    .clicked()
                {
                    add = true;
                }
                if subtle(ui, t!("Correct…")).clicked() {
                    correct = true;
                }
                if subtle(ui, t!("Ignore")).on_hover_text(t!("Stop suggesting what was found in the text")).clicked() {
                    ignore = true;
                }
            });
        });
    if add {
        app.set_expense(&doc.id, &shown.issuer, shown.amount, None);
    } else if correct {
        app.edit_expense(&doc.id);
    } else if ignore {
        app.dismiss_expense_proposal(&doc.id);
    }
}

/// Montant en texte modifiable (« 84,20 », ou « 84.20 » en anglais).
fn amount_input(cents: i64) -> String {
    let decimal = if crate::i18n::current() == crate::i18n::Lang::En { '.' } else { ',' };
    crate::amounts::plain_amount(cents, decimal)
}

/// Fenêtre « Émetteur et montant ».
fn amount_editor_window(app: &mut Papier, ctx: &egui::Context) {
    let Some(mut draft) = app.amount_editor.clone() else {
        return;
    };
    let Some(doc) = app.documents.iter().find(|d| d.id == draft.document).cloned() else {
        app.amount_editor = None;
        return;
    };
    let known = app.known_issuers();
    let mut open = true;
    // Some(true) : enregistrer ; Some(false) : tout effacer.
    let mut action: Option<bool> = None;
    let parsed = crate::amounts::parse_amount(&draft.amount);
    let amount_ok = draft.amount.trim().is_empty() || parsed.is_some();
    dialog(ctx, t!("Issuer and amount"), &mut open, |ui| {
        ui.add(egui::Label::new(egui::RichText::new(&doc.title).size(13.0).color(colors::text())).truncate());
        space(ui, 4.0);
        muted(ui, t!("Who sent this document and how much it costs. The amounts are added up by tag and by year in Totals."));
        space(ui, 14.0);
        label(ui, t!("ISSUER"), 10.0, colors::muted());
        space(ui, 4.0);
        let response = ui.add(
            egui::TextEdit::singleline(&mut draft.issuer)
                .desired_width(300.0)
                .hint_text(t!("EDF, Orange, your insurer…")),
        );
        if ui.memory(|m| m.focused().is_none()) && draft.issuer.is_empty() {
            response.request_focus();
        }
        // Émetteurs déjà saisis : un clic les reprend (filtrés par ce qui est tapé).
        let typed = crate::query::tag_key(&draft.issuer);
        let exact = known.iter().any(|(name, _)| crate::query::tag_key(name) == typed);
        let choices: Vec<&String> = known
            .iter()
            .map(|(name, _)| name)
            // Nom déjà complet : les autres restent proposés.
            .filter(|name| typed.is_empty() || exact || crate::query::tag_key(name).contains(&typed))
            .filter(|name| crate::query::tag_key(name) != typed)
            .take(8)
            .collect();
        if !choices.is_empty() {
            space(ui, 6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                label(ui, t!("Already used:"), 11.0, colors::muted());
                for name in choices {
                    if subtle(ui, name).clicked() {
                        draft.issuer = name.clone();
                    }
                }
            });
        }
        space(ui, 14.0);
        label(ui, t!("AMOUNT"), 10.0, colors::muted());
        space(ui, 4.0);
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut draft.amount).desired_width(120.0).horizontal_align(Align::RIGHT).hint_text("0,00"));
            label(ui, "€", 13.0, colors::text());
            if let Some(cents) = parsed {
                label(ui, crate::amounts::format_amount(cents), 11.0, colors::muted());
            }
        });
        if !amount_ok {
            space(ui, 4.0);
            label(ui, t!("This amount cannot be read (example: 84,20)."), 11.0, colors::error());
        }
        if !draft.read.is_empty() {
            space(ui, 6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                label(ui, t!("Amounts read in the text:"), 11.0, colors::muted());
                for &cents in &draft.read {
                    if subtle(ui, &crate::amounts::format_amount(cents)).clicked() {
                        draft.amount = amount_input(cents);
                    }
                }
            });
        }
        space(ui, 20.0);
        ui.horizontal(|ui| {
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            if primary(ui, t!("Save"), amount_ok).clicked() || (enter && amount_ok) {
                action = Some(true);
            }
            if !doc.expense.is_empty()
                && outline(ui, t!("Clear"))
                    .on_hover_text(t!("Remove the issuer and the amount; nothing will be suggested any more for this document"))
                    .clicked()
            {
                action = Some(false);
            }
        });
    });
    match action {
        Some(true) => {
            app.set_expense(&draft.document, &draft.issuer, parsed, draft.proposed.clone());
            open = false;
        }
        Some(false) => {
            app.set_expense(&draft.document, "", None, None);
            open = false;
        }
        None => {}
    }
    app.amount_editor = if open { Some(draft) } else { None };
}

/// Empreinte de ce que les totaux lisent dans les documents.
fn totals_signature(docs: &[Document], grouping: crate::amounts::Grouping) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    grouping.hash(&mut h);
    crate::i18n::current().hash(&mut h);
    for doc in docs {
        doc.id.hash(&mut h);
        doc.expense.hash(&mut h);
        doc.date_choice.hash(&mut h);
        doc.created_at.hash(&mut h);
        for tag in &doc.tags {
            tag.id.hash(&mut h);
            tag.name.hash(&mut h);
            tag.color.hash(&mut h);
        }
        // La date lue dans le texte peut changer avec l'OCR.
        if doc.date_choice == model::DateChoice::Auto && (doc.expense.amount.is_some() || !doc.tags.is_empty()) {
            for page in &doc.pages {
                page.ocr.len().hash(&mut h);
            }
        }
    }
    h.finish()
}

/// Tableau des totaux, recalculé seulement si les documents changent.
fn totals_table(app: &mut Papier) -> crate::amounts::Table {
    let key = totals_signature(&app.documents, app.totals.grouping);
    if let Some((cached, table)) = &app.totals.cache {
        if *cached == key {
            return table.clone();
        }
    }
    let table = crate::amounts::table(
        &app.documents,
        app.totals.grouping,
        crate::amounts::year_of,
        t!("No tag"),
        t!("No issuer"),
    );
    app.totals.cache = Some((key, table.clone()));
    table
}

/// Case du tableau : montant aligné à droite, cliquable.
fn totals_cell(ui: &mut egui::Ui, text: &str, width: f32, chosen: bool, strong: bool, muted_text: bool, bar: Option<f32>) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::click());
    if chosen {
        ui.painter().rect_filled(rect, 5.0, colors::primary_pale());
    } else if response.hovered() && !text.is_empty() {
        ui.painter().rect_filled(rect, 5.0, colors::hover());
    }
    let font = if strong { strong_font(12.5) } else { FontId::proportional(12.5) };
    let color = if chosen {
        colors::primary_dark()
    } else if muted_text {
        colors::muted()
    } else {
        colors::text()
    };
    ui.painter().text(egui::pos2(rect.right() - 8.0, rect.center().y - 1.0), Align2::RIGHT_CENTER, text, font, color);
    if let Some(share) = bar {
        let length = (width - 16.0) * share.clamp(0.0, 1.0);
        let bar = Rect::from_min_size(egui::pos2(rect.right() - 8.0 - length, rect.bottom() - 4.0), Vec2::new(length, 2.5));
        ui.painter().rect_filled(bar, 1.0, tint(colors::primary(), 0.7));
    }
    if text.is_empty() {
        response
    } else {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

enum TotalsUi {
    Grouping(crate::amounts::Grouping),
    Toggle(String),
    Cell(String, Option<String>, i32),
    Shift(usize),
    Open(String),
    Edit(String),
    ShowList,
    Review,
    Export,
}

/// Fenêtre « Totaux » : étiquettes (ou émetteurs) × années.
fn totals_window(app: &mut Papier, ctx: &egui::Context) {
    if !app.totals.open {
        return;
    }
    let table = totals_table(app);
    let grouping = app.totals.grouping;
    let mut open = true;
    let mut action: Option<TotalsUi> = None;
    let width = ctx.input(|input| input.viewport().inner_rect.unwrap_or(input.screen_rect()).width());
    let width = (width - 64.0).clamp(620.0, 1100.0);
    // Années montrées : 4 au plus, les plus récentes d'abord (décalage avec ‹ ›).
    const SHOWN: usize = 4;
    let shift = app.totals.year_shift.min(table.years.len().saturating_sub(SHOWN));
    let end = table.years.len() - shift;
    let years: Vec<i32> = table.years[end.saturating_sub(SHOWN)..end].to_vec();
    let last_year = years.last().copied();
    // Case choisie (par défaut : rien).
    let chosen = app.totals.cell.clone();
    let body = |ui: &mut egui::Ui| {
        ui.horizontal(|ui| {
            for (value, text) in [(crate::amounts::Grouping::Tag, t!("By tag")), (crate::amounts::Grouping::Issuer, t!("By issuer"))] {
                if side_tab(ui, text, grouping == value, 130.0).clicked() && grouping != value {
                    action = Some(TotalsUi::Grouping(value));
                }
            }
        });
        space(ui, 8.0);
        if table.with_amount == 0 {
            space(ui, 10.0);
            label(ui, t!("No document has an amount yet."), 13.0, colors::text());
            space(ui, 6.0);
            muted(ui, t!("Papier suggests the issuer and the amount when you open a bill. To fill in the documents already filed, use “Read the amounts of the whole base…” below."));
            return;
        }
        let summary = if table.without_amount > 0 {
            t!(
                "Amounts of the documents, by document date. {with} document(s) have an amount; {without} of the same tags don't yet.",
                with = table.with_amount,
                without = table.without_amount
            )
        } else {
            t!("Amounts of the documents, by document date. {with} document(s) have an amount.", with = table.with_amount)
        };
        muted(ui, summary);
        space(ui, 12.0);
        let height = (ui.available_height() - 8.0).clamp(260.0, 620.0);
        let detail_width = (ui.available_width() * 0.38).clamp(240.0, 380.0);
        let table_width = ui.available_width() - detail_width - 16.0;
        let count_width = 58.0;
        let year_width = ((table_width - 190.0 - count_width - 24.0) / SHOWN as f32).clamp(78.0, 120.0);
        let name_width = (table_width - year_width * years.len() as f32 - count_width - 24.0).max(140.0);
        let max_last: i64 = table
            .rows
            .iter()
            .filter_map(|r| last_year.and_then(|y| r.cells.get(&y)).map(|c| c.total))
            .max()
            .unwrap_or(0)
            .max(1);
        ui.horizontal_top(|ui| {
            // Tableau.
            ui.allocate_ui_with_layout(Vec2::new(table_width, height), egui::Layout::top_down(Align::LEFT), |ui| {
                ui.set_width(table_width);
                // En-tête : années.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(name_width, 22.0), Sense::hover());
                    let label_text = if grouping == crate::amounts::Grouping::Tag { t!("Tag") } else { t!("Issuer") };
                    ui.painter().text(egui::pos2(rect.left() + 4.0, rect.center().y), Align2::LEFT_CENTER, label_text, FontId::proportional(11.0), colors::muted());
                    if shift + SHOWN < table.years.len() {
                        if ui.add(egui::Button::new(egui::RichText::new("‹").size(13.0).color(colors::primary_dark())).frame(false)).on_hover_text(t!("Earlier years")).clicked() {
                            action = Some(TotalsUi::Shift(shift + 1));
                        }
                    }
                    for year in &years {
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(year_width, 22.0), Sense::hover());
                        ui.painter().text(egui::pos2(rect.right() - 8.0, rect.center().y), Align2::RIGHT_CENTER, year.to_string(), FontId::proportional(11.0), colors::muted());
                    }
                    if shift > 0 {
                        if ui.add(egui::Button::new(egui::RichText::new("›").size(13.0).color(colors::primary_dark())).frame(false)).on_hover_text(t!("Later years")).clicked() {
                            action = Some(TotalsUi::Shift(shift - 1));
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical().id_salt("totaux").max_height(height - 70.0).auto_shrink([false, true]).show(ui, |ui| {
                    for row in &table.rows {
                        let expandable = row.details.len() > 1 || row.details.first().is_some_and(|d| !d.key.is_empty());
                        let expanded = app.totals.expanded.contains(&row.key);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            let (rect, response) = ui.allocate_exact_size(Vec2::new(name_width, 26.0), if expandable { Sense::click() } else { Sense::hover() });
                            if response.hovered() && expandable {
                                ui.painter().rect_filled(rect, 5.0, colors::hover());
                            }
                            let mut x = rect.left() + 4.0;
                            if expandable {
                                ui.painter().text(egui::pos2(x, rect.center().y), Align2::LEFT_CENTER, if expanded { "▾" } else { "▸" }, FontId::proportional(11.0), colors::muted());
                            }
                            x += 14.0;
                            if let Some(color) = &row.color {
                                ui.painter().circle_filled(egui::pos2(x + 3.0, rect.center().y), 4.0, hex(color));
                                x += 13.0;
                            }
                            let name = truncate(&row.name, ((name_width - (x - rect.left())) / 7.0).max(6.0) as usize);
                            ui.painter().text(egui::pos2(x, rect.center().y), Align2::LEFT_CENTER, name, FontId::proportional(12.5), colors::text());
                            let response = if expandable {
                                response.on_hover_text(t!("Show the detail by issuer")).on_hover_cursor(egui::CursorIcon::PointingHand)
                            } else {
                                response.on_hover_text(&row.name)
                            };
                            if response.clicked() {
                                action = Some(TotalsUi::Toggle(row.key.clone()));
                            }
                            for year in &years {
                                let cell = row.cells.get(year);
                                let text = cell.map(|c| crate::amounts::format_amount(c.total)).unwrap_or_default();
                                let is_chosen = chosen.as_ref().is_some_and(|(k, d, y)| k == &row.key && d.is_none() && y == year);
                                let bar = (Some(*year) == last_year).then(|| cell.map_or(0.0, |c| c.total as f32 / max_last as f32));
                                let response = totals_cell(ui, &text, year_width, is_chosen, false, false, bar);
                                if cell.is_some() && response.clicked() {
                                    action = Some(TotalsUi::Cell(row.key.clone(), None, *year));
                                }
                                if let Some(cell) = cell.filter(|c| !c.missing.is_empty()) {
                                    // Point orange : des documents de cette case n'ont pas de montant.
                                    ui.painter().circle_filled(egui::pos2(response.rect.left() + 6.0, response.rect.top() + 7.0), 2.5, colors::warning());
                                    response.on_hover_text(t!("{count} document(s) without amount", count = cell.missing.len()));
                                }
                            }
                            let (rect, _) = ui.allocate_exact_size(Vec2::new(count_width, 26.0), Sense::hover());
                            ui.painter().text(
                                egui::pos2(rect.right() - 4.0, rect.center().y),
                                Align2::RIGHT_CENTER,
                                t!("{count} doc.", count = row.count()),
                                FontId::proportional(11.0),
                                colors::muted(),
                            );
                        });
                        if expanded {
                            for detail in &row.details {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    let (rect, _) = ui.allocate_exact_size(Vec2::new(name_width, 24.0), Sense::hover());
                                    let name = truncate(&detail.name, ((name_width - 36.0) / 7.0).max(6.0) as usize);
                                    ui.painter().text(egui::pos2(rect.left() + 32.0, rect.center().y), Align2::LEFT_CENTER, name, FontId::proportional(12.0), colors::muted());
                                    for year in &years {
                                        let cell = detail.cells.get(year);
                                        let text = cell.map(|c| crate::amounts::format_amount(c.total)).unwrap_or_default();
                                        let is_chosen = chosen.as_ref().is_some_and(|(k, d, y)| k == &row.key && d.as_deref() == Some(detail.key.as_str()) && y == year);
                                        if totals_cell(ui, &text, year_width, is_chosen, false, true, None).clicked() && cell.is_some() {
                                            action = Some(TotalsUi::Cell(row.key.clone(), Some(detail.key.clone()), *year));
                                        }
                                    }
                                    let (rect, _) = ui.allocate_exact_size(Vec2::new(count_width, 24.0), Sense::hover());
                                    ui.painter().text(egui::pos2(rect.right() - 4.0, rect.center().y), Align2::RIGHT_CENTER, detail.count().to_string(), FontId::proportional(11.0), colors::muted());
                                });
                            }
                        }
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(name_width, 26.0), Sense::hover());
                        ui.painter().text(egui::pos2(rect.left() + 18.0, rect.center().y), Align2::LEFT_CENTER, t!("Total"), strong_font(12.5), colors::text());
                        for year in &years {
                            let text = table.totals.get(year).map(|c| crate::amounts::format_amount(*c)).unwrap_or_default();
                            totals_cell(ui, &text, year_width, false, true, false, None)
                                .on_hover_text(t!("Each document is counted once, even with several tags"));
                        }
                    });
                });
            });
            ui.add_space(16.0);
            // Documents de la case choisie.
            ui.allocate_ui_with_layout(Vec2::new(detail_width, height), egui::Layout::top_down(Align::LEFT), |ui| {
                Frame::NONE
                    .fill(colors::sunken())
                    .stroke(Stroke::new(1.0_f32, colors::border()))
                    .corner_radius(10)
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(detail_width - 22.0);
                        ui.set_min_height(height - 22.0);
                        let Some((key, detail, year)) = &chosen else {
                            space(ui, 20.0);
                            muted(ui, t!("Click an amount to see its documents."));
                            return;
                        };
                        let Some(row) = table.rows.iter().find(|r| &r.key == key) else { return };
                        let (name, cell) = match detail {
                            Some(d) => match row.details.iter().find(|x| &x.key == d) {
                                Some(x) => (format!("{} · {}", row.name, x.name), x.cells.get(year)),
                                None => return,
                            },
                            None => (row.name.clone(), row.cells.get(year)),
                        };
                        let Some(cell) = cell else { return };
                        label(
                            ui,
                            format!("{} · {} · {}", name.to_uppercase(), year, crate::amounts::format_amount(cell.total)),
                            10.0,
                            colors::muted(),
                        );
                        if !cell.missing.is_empty() {
                            space(ui, 4.0);
                            label(ui, t!("{count} document(s) without amount", count = cell.missing.len()), 11.0, colors::warning());
                        }
                        space(ui, 6.0);
                        egui::ScrollArea::vertical().id_salt("totaux_documents").max_height(height - 110.0).auto_shrink([false, true]).show(ui, |ui| {
                            let mut items: Vec<(usize, bool)> = cell.missing.iter().map(|&i| (i, false)).collect();
                            let mut with: Vec<usize> = cell.documents.clone();
                            with.sort_by_key(|&i| std::cmp::Reverse(app.documents[i].reference_date()));
                            items.extend(with.into_iter().map(|i| (i, true)));
                            for (i, has_amount) in items {
                                let doc = &app.documents[i];
                                let row_width = ui.available_width();
                                let frame = Frame::NONE.corner_radius(6).inner_margin(Margin::symmetric(6, 4)).show(ui, |ui| {
                                    ui.set_width(row_width - 12.0);
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.set_width(row_width - 110.0);
                                            ui.add(egui::Label::new(egui::RichText::new(&doc.title).size(12.5).color(colors::text())).truncate().selectable(false));
                                            let issuer = doc.expense.issuer.trim();
                                            let mut line = card_date(doc);
                                            if !issuer.is_empty() {
                                                line = format!("{line} · {issuer}");
                                            }
                                            ui.add(egui::Label::new(egui::RichText::new(line).size(10.5).color(colors::muted())).truncate().selectable(false));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                            if has_amount {
                                                label(ui, crate::amounts::format_amount(doc.expense.amount.unwrap_or(0)), 12.5, colors::text());
                                            } else if subtle(ui, t!("Add the amount")).clicked() {
                                                action = Some(TotalsUi::Edit(doc.id.clone()));
                                            }
                                        });
                                    });
                                });
                                let response = ui
                                    .interact(frame.response.rect, ui.id().with(("totaux_doc", &doc.id)), Sense::click())
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(t!("Open this document"));
                                if response.hovered() {
                                    ui.painter().rect_stroke(frame.response.rect, 6.0, Stroke::new(1.0_f32, colors::border()), StrokeKind::Inside);
                                }
                                if response.clicked() && action.is_none() {
                                    action = Some(TotalsUi::Open(doc.id.clone()));
                                }
                            }
                        });
                        space(ui, 8.0);
                        if !(grouping == crate::amounts::Grouping::Tag && key.is_empty())
                            && outline(ui, t!("Show in the list"))
                                .on_hover_text(t!("Closes this window and searches these documents in the list"))
                                .clicked()
                        {
                            action = Some(TotalsUi::ShowList);
                        }
                    });
            });
        });
    };
    let mut footer_action: Option<TotalsUi> = None;
    dialog_sized(ctx, t!("Totals"), &mut open, width, body, |ui| {
        if outline(ui, t!("Read the amounts of the whole base…"))
            .on_hover_text(t!("Finds the issuer and the amount in the documents that have none yet; you check them before they are added"))
            .clicked()
        {
            footer_action = Some(TotalsUi::Review);
        }
        if outline(ui, t!("Export to a spreadsheet (CSV)"))
            .on_hover_text(t!("One line per document with an amount: date, title, issuer, amount, tags"))
            .clicked()
        {
            footer_action = Some(TotalsUi::Export);
        }
    });
    match action.or(footer_action) {
        Some(TotalsUi::Grouping(value)) => {
            app.totals.grouping = value;
            app.totals.cell = None;
        }
        Some(TotalsUi::Toggle(key)) => {
            if !app.totals.expanded.remove(&key) {
                app.totals.expanded.insert(key);
            }
        }
        Some(TotalsUi::Cell(key, detail, year)) => app.totals.cell = Some((key, detail, year)),
        Some(TotalsUi::Shift(value)) => app.totals.year_shift = value,
        Some(TotalsUi::Open(id)) => {
            app.show_document(&id);
            app.totals.open = false;
        }
        Some(TotalsUi::Edit(id)) => app.edit_expense(&id),
        Some(TotalsUi::ShowList) => {
            if let Some((key, detail, year)) = chosen {
                let mut parts = Vec::new();
                let issuer_token = |name: &str| format!("{}\"{}\"", t!("issuer:"), name);
                match grouping {
                    crate::amounts::Grouping::Tag => {
                        if let Some(tag) = app.tags.iter().find(|t| t.id == key) {
                            parts.push(crate::query::tag_token(&tag.name));
                        }
                        if let Some(row) = table.rows.iter().find(|r| r.key == key) {
                            if let Some(d) = detail.as_ref().and_then(|d| row.details.iter().find(|x| &x.key == d)) {
                                parts.push(if d.key.is_empty() { format!("-{}", t!("issuer:")) } else { issuer_token(&d.name) });
                            }
                        }
                    }
                    crate::amounts::Grouping::Issuer => {
                        if let Some(row) = table.rows.iter().find(|r| r.key == key) {
                            parts.push(if row.key.is_empty() { format!("-{}", t!("issuer:")) } else { issuer_token(&row.name) });
                        }
                    }
                }
                parts.push(format!("date:{year}"));
                app.list_view = crate::query::ListView::All;
                app.tag_filter = None;
                app.collection_filter = None;
                app.date_from.clear();
                app.date_to.clear();
                app.search = parts.join(" ");
                app.totals.open = false;
            }
        }
        Some(TotalsUi::Review) => app.open_amount_review(),
        Some(TotalsUi::Export) => app.export_amounts_csv(),
        None => {}
    }
    if !open {
        app.totals.open = false;
    }
}

/// « Relire les montants de toute la base » : propositions à cocher.
fn amount_review_window(app: &mut Papier, ctx: &egui::Context) {
    let Some(mut rows) = app.amount_review.clone() else {
        return;
    };
    let mut open = true;
    let mut apply = false;
    let width = ctx.input(|input| input.viewport().inner_rect.unwrap_or(input.screen_rect()).width());
    let width = (width - 64.0).clamp(560.0, 900.0);
    let checked = rows.iter().filter(|r| r.checked).count();
    let body = |ui: &mut egui::Ui| {
        if rows.is_empty() {
            label(ui, t!("Nothing new found."), 13.0, colors::text());
            space(ui, 6.0);
            muted(ui, t!("Every document already has an issuer or an amount, or its text says nothing clear."));
            return;
        }
        muted(ui, t!(
            "{count} document(s) without issuer or amount have something in their text. Check the lines to add; the others stay suggested when you open them.",
            count = rows.len()
        ));
        space(ui, 8.0);
        ui.horizontal(|ui| {
            if subtle(ui, t!("Check all")).clicked() {
                rows.iter_mut().for_each(|r| r.checked = true);
            }
            if subtle(ui, t!("Uncheck all")).clicked() {
                rows.iter_mut().for_each(|r| r.checked = false);
            }
        });
        space(ui, 4.0);
        let height = (ui.available_height() - 8.0).clamp(200.0, 560.0);
        egui::ScrollArea::vertical().id_salt("montants_base").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            for row in rows.iter_mut() {
                let Some(doc) = app.documents.iter().find(|d| d.id == row.document) else { continue };
                ui.horizontal(|ui| {
                    ui.checkbox(&mut row.checked, "");
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 230.0).max(160.0));
                        ui.add(egui::Label::new(egui::RichText::new(&doc.title).size(12.5).color(colors::text())).truncate().selectable(false));
                        let tags = doc.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ");
                        let line = if tags.is_empty() { card_date(doc) } else { format!("{} · {}", card_date(doc), tags) };
                        ui.add(egui::Label::new(egui::RichText::new(line).size(10.5).color(colors::muted())).truncate().selectable(false));
                    });
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        match row.amount {
                            Some(cents) => label(ui, crate::amounts::format_amount(cents), 12.5, colors::text()),
                            None => label(ui, t!("no amount"), 11.0, colors::warning()),
                        };
                        ui.add_space(10.0);
                        label(ui, truncate(row.issuer.as_deref().unwrap_or("—"), 22), 12.0, colors::muted());
                    });
                });
                space(ui, 2.0);
            }
        });
    };
    dialog_sized(ctx, t!("Amounts found in the text"), &mut open, width, body, |ui| {
        if checked > 0 && primary(ui, &t!("Add {count} checked line(s)", count = checked), true).clicked() {
            apply = true;
        }
    });
    if apply {
        app.amount_review = Some(rows);
        app.apply_amount_review();
    } else {
        app.amount_review = if open { Some(rows) } else { None };
    }
}
