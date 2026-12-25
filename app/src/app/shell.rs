//! What is around the pages: the list of pages, the status bar and the app's own settings. The same
//! in all apps that use tidy-ui.

use super::{App, Tab};
use crate::settings::{Look, Settings};
use eframe::egui::{self, Ui};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
use tidy_ui::{Button, Glyph, Row, Status};
use tidy_update_ui::{update, Asked, Options, Updates};

/// Hands the updates out of the window, to start the new version once it is closed.
pub type Restart = Rc<RefCell<Option<Updates>>>;

#[derive(Clone, Copy, PartialEq)]
pub enum Section {
    General,
    Updates,
}

const PAGE: &str = "https://github.com/clawntl/can-bench";

pub fn updates() -> Updates {
    Updates::new("CAN Bench", update::App::new("clawntl/can-bench", "can-bench", env!("CARGO_PKG_VERSION")))
}

fn options(s: &Settings) -> Options {
    Options { preview: s.previews, automatic: s.update_check }
}

impl App {
    pub(super) fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.apply_look(&ctx);
        self.poll_updates(&ctx);
        self.status_bar(ui);
        tidy_ui::sidebar(ui, |ui| self.sidebar(ui));
        tidy_ui::page(ui, |ui| {
            tidy_ui::appear(ui, "page", self.tab as u8, |ui| match self.tab {
                Tab::Connection => self.connection_ui(ui),
                Tab::Traffic => self.traffic_ui(ui),
                Tab::Device => self.device_ui(ui),
                Tab::Firmware => self.firmware_ui(ui),
                Tab::Settings => self.settings_ui(ui),
            });
        });
        // not for every step of a drag
        if !ctx.input(|i| i.pointer.any_down()) {
            self.save_settings();
        }
    }

    pub(super) fn save_settings(&mut self) {
        if self.live {
            self.settings.save_changes();
        }
    }

    fn apply_look(&self, ctx: &egui::Context) {
        let set = self.settings.value.look;
        let shown = self.look_once.filter(|(_, was)| *was == set).map_or(set, |(look, _)| look);
        let look = match shown {
            Look::System => egui::ThemePreference::System,
            Look::Light => egui::ThemePreference::Light,
            Look::Dark => egui::ThemePreference::Dark,
        };
        if ctx.options(|o| o.theme_preference) != look {
            ctx.set_theme(look);
        }
    }

    fn poll_updates(&mut self, ctx: &egui::Context) {
        let mut options = options(&self.settings.value);
        // `--updates` looks even if the user does not want that at every start
        options.automatic = self.look_for_updates && (options.automatic || self.tab == Tab::Settings);
        self.updates.poll(ctx, &options);
        let updating = matches!(self.updates.updater().progress(), update::Progress::Downloading(..) | update::Progress::Installing);
        // nothing goes on sending while the program is replaced
        if updating && !std::mem::replace(&mut self.updating, updating) {
            self.stop_periodic();
        }
        self.updating = updating;
    }

    fn entry(&mut self, ui: &mut Ui, tab: Tab, name: &str, icon: Glyph, changed: bool) {
        let row = Row { name, icon: Some(icon.into()), selected: self.tab == tab, changed, ..Row::default() };
        if tidy_ui::list_row(ui, row).clicked() {
            self.tab = tab;
        }
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        tidy_ui::groove(ui, |ui| {
            self.entry(ui, Tab::Connection, "Connection", Glyph::Globe, self.problem.is_some());
            self.entry(ui, Tab::Traffic, "Traffic", Glyph::Swap, false);
            self.entry(ui, Tab::Device, "Device", Glyph::Sliders, false);
            self.entry(ui, Tab::Firmware, "Firmware", Glyph::Download, false);
        });
        let news = self.updates.available(&options(&self.settings.value));
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            tidy_ui::groove(ui, |ui| self.entry(ui, Tab::Settings, "Settings", Glyph::Gear, news));
            ui.add_space(8.0);
            self.open_button(ui);
        });
    }

    fn status_bar(&self, ui: &mut Ui) {
        tidy_ui::status_bar(
            ui,
            |ui| {
                let (state, level) = &self.bus_state;
                if self.is_open {
                    let kind = [Status::Good, Status::Warning, Status::Error][usize::from(*level).min(2)];
                    tidy_ui::status(ui, kind, &format!("Adapter open: {state}"));
                } else if self.link.is_some() {
                    tidy_ui::status(ui, Status::Warning, "Opening the adapter");
                } else {
                    tidy_ui::status(ui, Status::Idle, "Adapter closed");
                }
                ui.add_space(8.0);
                for (name, n) in [("Received", self.rx_count), ("Sent", self.tx_count), ("Acknowledged", self.echo_count)] {
                    tidy_ui::status(ui, Status::Plain, &format!("{name} {n}"));
                    ui.add_space(4.0);
                }
                if self.is_open {
                    let load = self.busload.filter(|(_, t)| t.elapsed() < Duration::from_secs(5)).map_or(0, |b| b.0);
                    tidy_ui::status(ui, Status::Plain, &format!("Bus load {load} %"));
                }
            },
            |ui| {
                if let Some(e) = self.settings.error() {
                    tidy_ui::status(ui, Status::Error, e);
                } else if let Some(r) = &self.dev.running {
                    tidy_ui::status(ui, Status::Warning, &format!("Running: {}. Esc stops it", r.name));
                } else if self.is_open {
                    tidy_ui::status(ui, Status::Plain, &self.link_desc);
                }
            },
        );
    }

    fn settings_ui(&mut self, ui: &mut Ui) {
        tidy_ui::heading(ui, "Settings", "");
        tidy_ui::tabs(ui, &mut self.section, &[(Section::General, "General"), (Section::Updates, "Updates")]);
        match self.section {
            Section::General => self.general(ui),
            Section::Updates => self.updates_page(ui),
        }
    }

    fn general(&mut self, ui: &mut Ui) {
        tidy_ui::card(ui, Some("Appearance"), |ui| {
            let hint = "System follows the light or dark mode of your desktop";
            tidy_ui::row(ui, "Theme", hint, |ui| {
                let looks = [(Look::System, "System"), (Look::Light, "Light"), (Look::Dark, "Dark")];
                if tidy_ui::segments(ui, &mut self.settings.value.look, &looks) {
                    self.look_once = None;
                }
            });
        });
        tidy_ui::card(ui, Some("Files"), |ui| {
            let folder = self.own_fw_dir.display().to_string();
            tidy_ui::row(ui, "Firmware files", &folder, |ui| {
                if tidy_ui::icon_button(ui, Glyph::Folder, "Open folder", Button::Normal).clicked() {
                    self.open_firmware_folder();
                }
            });
        });
        tidy_ui::card(ui, Some("About"), |ui| {
            tidy_ui::row(ui, "CAN Bench", concat!("Version ", env!("CARGO_PKG_VERSION"), ", AGPL-3.0-or-later"), |ui| {
                if tidy_ui::button(ui, "View on GitHub", Button::Normal).clicked() {
                    self.browse(PAGE);
                }
                if tidy_ui::button(ui, "User guide", Button::Normal).clicked() {
                    self.browse(concat!("https://github.com/clawntl/can-bench", "/blob/main/docs/user-guide.md"));
                }
            });
        });
    }

    pub(super) fn browse(&mut self, page: &str) {
        if let Err(e) = update::open_page(page) {
            self.note(super::Kind::Err, &format!("The browser does not open: {e}"));
        }
    }

    fn updates_page(&mut self, ui: &mut Ui) {
        let mut options = options(&self.settings.value);
        let asked = self.updates.page(ui, &mut options);
        self.settings.value.previews = options.preview;
        self.settings.value.update_check = options.automatic;
        let Some(asked) = asked else { return };
        self.stop_periodic();
        self.close();
        if asked == Asked::Restart {
            let updates = std::mem::replace(&mut self.updates, updates());
            *self.restart.borrow_mut() = Some(updates);
        }
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
    }
}
