//! Petite fenêtre de rappels affichée à l'ouverture de session (voir
//! papier::reminders). Sans rappel à montrer, rien ne s'affiche.
use crate::ui::{self, colors};
use eframe::egui::{self, Align, Frame, Margin};
use papier::reminders::{self, Reminder, Request, Snooze, SNOOZE_DAYS};
use papier::{i18n, model, report, storage, t};
use std::time::Duration;

const WIDTH: f32 = 570.0;
const ROW: f32 = 69.0;

/// `papier --rappels` : cherche les rappels du jour, les montre, puis se termine.
pub fn run() -> eframe::Result {
    let root = storage::resolve_root();
    // Un disque externe ou réseau peut arriver après l'ouverture de session.
    for _ in 0..12 {
        if storage::contains_database(&root) || root == storage::default_root() {
            break;
        }
        std::thread::sleep(Duration::from_secs(5));
    }
    // Papier déjà ouvert : son bandeau montre les mêmes rappels.
    if !storage::contains_database(&root) || papier::instance::papier_running() {
        return Ok(());
    }
    let settings = model::AppSettings::load(&root);
    i18n::set_language(settings.language.as_deref().and_then(i18n::Lang::from_tag));
    let list = match reminders::due(&root, chrono::Local::now().date_naive()) {
        Ok(list) => list,
        Err(error) => {
            report::background("startup reminders", error);
            return Ok(());
        }
    };
    if list.is_empty() {
        return Ok(());
    }
    let size = egui::vec2(WIDTH, 116.0 + ROW * list.len().min(5) as f32);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(t!("Papier — Reminders"))
        .with_inner_size(size)
        .with_resizable(false)
        .with_maximize_button(false)
        // Visible sans prendre le clavier à ce que l'utilisateur fait déjà.
        .with_window_level(egui::WindowLevel::AlwaysOnTop)
        .with_active(false)
        .with_icon(crate::window_icon());
    let corner = papier::platform::work_area_corner();
    if let Some((right, bottom)) = corner {
        viewport = viewport.with_position([right - size.x - 24.0, bottom - size.y - 56.0]);
    }
    let options = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Glow, run_and_return: true, ..Default::default() };
    let outcome = eframe::run_native(
        "Papier rappels",
        options,
        Box::new(move |cc| {
            ui::setup(&cc.egui_ctx);
            ui::set_appearance(&cc.egui_ctx, match settings.appearance.as_deref() {
                Some("light") => Some(egui::Theme::Light),
                Some("dark") => Some(egui::Theme::Dark),
                _ => None,
            });
            Ok(Box::new(ReminderWindow { list, placed: corner.is_some(), error: None }))
        }),
    );
    if let Err(error) = &outcome {
        report::background("startup reminders window", error);
    }
    outcome
}

struct ReminderWindow {
    list: Vec<Reminder>,
    /// Fenêtre déjà mise en bas à droite de l'écran.
    placed: bool,
    error: Option<String>,
}

impl ReminderWindow {
    /// Hors Windows, la taille de l'écran n'est connue qu'une fois la fenêtre ouverte.
    fn place(&mut self, ctx: &egui::Context) {
        if self.placed {
            return;
        }
        let (monitor, outer) = ctx.input(|i| (i.viewport().monitor_size, i.viewport().outer_rect));
        if let (Some(monitor), Some(outer)) = (monitor, outer) {
            self.placed = true;
            let position = egui::pos2(monitor.x - outer.width() - 24.0, monitor.y - outer.height() - 90.0);
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(position));
        }
    }
}

impl eframe::App for ReminderWindow {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        colors::set_dark(ctx.style().visuals.dark_mode);
        self.place(ctx);
        let today = chrono::Local::now().date_naive();
        let mut request = None;
        let mut snoozed = None;
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::TopBottomPanel::bottom("rappels_bas")
            .show_separator_line(false)
            .frame(Frame::NONE.fill(colors::surface()).inner_margin(Margin::symmetric(18, 12)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui::primary(ui, t!("Show all deadlines"), true).clicked() {
                        request = Some(Request::Deadlines);
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        close |= ui::outline(ui, t!("Close")).clicked();
                    });
                });
            });
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(colors::surface()).inner_margin(Margin::symmetric(18, 14)))
            .show(ctx, |ui| {
                ui::heading(ui, &t!("Deadlines coming up ({count})", count = self.list.len()), 15.0);
                if let Some(error) = &self.error {
                    ui::label(ui, error, 11.5, colors::error());
                }
                ui::space(ui, 8.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    for (index, reminder) in self.list.iter().enumerate() {
                        let deadline = &reminder.deadline;
                        let Some(date) = deadline.date else { continue };
                        let label = deadline.label.trim();
                        let what = if label.is_empty() { reminder.title.clone() } else { format!("{} · {label}", reminder.title) };
                        ui.add(
                            egui::Label::new(egui::RichText::new(&what).size(13.0).color(colors::text()))
                                .truncate()
                                .selectable(false),
                        );
                        ui.horizontal(|ui| {
                            ui::label(ui, &ui::deadline_text(date, today), 12.0, ui::deadline_color(deadline.state(today)));
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if ui::subtle(ui, t!("Remind me in a week")).clicked() {
                                    snoozed = Some(index);
                                }
                                if ui::subtle(ui, t!("Open")).clicked() {
                                    request = Some(Request::Document(reminder.id.clone()));
                                }
                            });
                        });
                        ui::space(ui, 8.0);
                    }
                });
            });
        if let Some(index) = snoozed {
            let reminder = &self.list[index];
            let result = reminders::add_snooze(Snooze {
                document: reminder.id.clone(),
                deadline: reminder.deadline.date.unwrap_or(today),
                until: today + chrono::Duration::days(SNOOZE_DAYS),
            });
            match result {
                Ok(()) => {
                    self.list.remove(index);
                    close |= self.list.is_empty();
                }
                Err(error) => self.failed(error),
            }
        }
        if let Some(request) = request {
            match reminders::open_in_papier(&request) {
                Ok(()) => close = true,
                Err(error) => self.failed(error),
            }
        }
        if close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl ReminderWindow {
    fn failed(&mut self, error: anyhow::Error) {
        report::background("startup reminders", &error);
        self.error = Some(format!("{error:#}"));
    }
}
