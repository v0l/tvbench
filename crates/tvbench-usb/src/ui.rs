use crate::devices::{self, Candidate};
use crate::job::{Handle, Phase, Plan, Target, start};
use crate::source::Source;
use egui::{Color32, Ui};
use egui_bench::prelude::*;
use std::path::PathBuf;
use tvbench_flash::device::human;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Release,
    File,
}

pub struct Maker {
    pub devices: Vec<Candidate>,
    pub scan_error: Option<String>,
    pub selected: Option<usize>,
    pub source_kind: SourceKind,
    pub image_path: String,
    pub download_dir: PathBuf,
    pub release_url: String,
    pub confirming: bool,
    pub confirm_text: String,
    pub handle: Handle,
}

impl Maker {
    pub fn new(download_dir: PathBuf) -> Maker {
        Maker {
            devices: Vec::new(),
            scan_error: None,
            selected: None,
            source_kind: SourceKind::Release,
            image_path: String::new(),
            download_dir,
            release_url: crate::source::RELEASE_URL.to_string(),
            confirming: false,
            confirm_text: String::new(),
            handle: Handle::default(),
        }
    }

    pub fn rescan(&mut self) {
        match devices::scan() {
            Ok(list) => self.set_devices(list),
            Err(err) => {
                self.scan_error = Some(err);
                self.devices.clear();
                self.selected = None;
            }
        }
    }

    pub fn set_devices(&mut self, list: Vec<Candidate>) {
        let kept = self
            .selected
            .and_then(|i| self.devices.get(i))
            .map(|c| c.path.clone());
        self.devices = list;
        self.scan_error = None;
        self.selected = kept
            .and_then(|path| self.devices.iter().position(|c| c.path == path))
            .filter(|i| self.devices[*i].allowed());
    }

    pub fn source(&self) -> Option<Source> {
        match self.source_kind {
            SourceKind::Release => Some(Source::release_at(
                &self.release_url,
                self.download_dir.clone(),
            )),
            SourceKind::File => {
                let path = self.image_path.trim();
                (!path.is_empty()).then(|| Source::Local(PathBuf::from(path)))
            }
        }
    }

    pub fn target(&self) -> Option<&Candidate> {
        self.selected
            .and_then(|i| self.devices.get(i))
            .filter(|c| c.allowed())
    }

    pub fn ready(&self) -> bool {
        self.source().is_some() && self.target().is_some() && !self.handle.phase().running()
    }

    pub fn confirm_matches(&self) -> bool {
        self.target()
            .is_some_and(|target| self.confirm_text.trim() == target.path)
    }

    pub fn begin(&mut self) -> Option<std::thread::JoinHandle<()>> {
        if !self.confirm_matches() {
            return None;
        }
        self.confirming = false;
        self.confirm_text.clear();
        self.handle.reset();
        let source = self.source()?;
        let target = self.target()?.clone();
        Some(start(
            Plan {
                source,
                target: Target::Device(target),
            },
            self.handle.clone(),
        ))
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let phase = self.handle.phase();
        if phase.running() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                self.image_section(ui, !phase.running());
                self.device_section(ui, !phase.running());
                self.progress_section(ui, &phase);
                self.action_row(ui);
            });
        self.confirm_modal(ui.ctx());
    }

    fn image_section(&mut self, ui: &mut Ui, enabled: bool) {
        section(ui, "image", "what goes on the card", |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if chip(
                        ui,
                        "latest release",
                        READOUT,
                        self.source_kind == SourceKind::Release,
                    )
                    .interact(egui::Sense::click())
                    .clicked()
                    {
                        self.source_kind = SourceKind::Release;
                    }
                    if chip(
                        ui,
                        "image file",
                        READOUT,
                        self.source_kind == SourceKind::File,
                    )
                    .interact(egui::Sense::click())
                    .clicked()
                    {
                        self.source_kind = SourceKind::File;
                    }
                });
                match self.source_kind {
                    SourceKind::Release => {
                        hint(
                            ui,
                            "Downloaded from the tvbench releases page, then written.",
                        );
                    }
                    SourceKind::File => {
                        field(ui, &mut self.image_path, "path to tvbench-pi5.img");
                    }
                }
            });
        });
    }

    fn device_section(&mut self, ui: &mut Ui, enabled: bool) {
        section(ui, "device", "everything on it is erased", |ui| {
            if let Some(err) = &self.scan_error {
                status(ui, false, err);
            } else if self.devices.is_empty() {
                note(
                    ui,
                    "No disks found. Plug in a card or stick and rescan.",
                    LEGEND,
                );
            }
            for (i, device) in self.devices.iter().enumerate() {
                let picked = self.selected == Some(i);
                ui.add_enabled_ui(enabled && device.allowed(), |ui| {
                    if chip(ui, &device.title, READOUT, picked)
                        .interact(egui::Sense::click())
                        .clicked()
                    {
                        self.selected = Some(i);
                    }
                });
                if !device.allowed() {
                    note(
                        ui,
                        format!("{} refused: {}", device.path, device.refused.join("; ")),
                        FAULT,
                    );
                }
            }
            if ui
                .add_enabled(enabled, Key::new("rescan").outline(VALUE))
                .clicked()
            {
                self.rescan();
            }
        });
    }

    fn progress_section(&mut self, ui: &mut Ui, phase: &Phase) {
        match phase {
            Phase::Idle => {}
            Phase::Done { bytes, .. } => {
                status(
                    ui,
                    true,
                    &format!("written and verified, {}", human(*bytes)),
                );
            }
            Phase::Failed(message) => status(ui, false, message),
            running => {
                if let Some((done, total)) = running.fraction() {
                    let said = match total {
                        Some(total) => format!("{} of {}", human(done), human(total)),
                        None => human(done),
                    };
                    progress(
                        ui,
                        running.label(),
                        done as f32,
                        total.map(|t| t as f32),
                        &said,
                    );
                }
            }
        }
    }

    fn action_row(&mut self, ui: &mut Ui) {
        let running = self.handle.phase().running();
        ui.horizontal_wrapped(|ui| {
            if matches!(self.handle.phase(), Phase::Downloading { .. }) {
                if ui.add(Key::new("stop").outline(FAULT)).clicked() {
                    self.handle.cancel();
                }
            } else if !running
                && ui
                    .add(
                        Key::new("write to device")
                            .solid(READOUT)
                            .enabled(self.ready()),
                    )
                    .clicked()
            {
                self.confirming = true;
                self.confirm_text.clear();
            }
        });
    }

    fn confirm_modal(&mut self, ctx: &egui::Context) {
        if !self.confirming {
            return;
        }
        let Some(target) = self.target().cloned() else {
            self.confirming = false;
            return;
        };
        let mut go = false;
        let mut close = false;
        let width = (ctx.content_rect().width() - 32.0).clamp(240.0, 400.0);
        let response = egui::Modal::new(egui::Id::unique("tvbench-usb-confirm"))
            .backdrop_color(Color32::from_black_alpha(150))
            .show(ctx, |ui| {
                ui.set_width(width);
                modal_title(ui, &format!("Erase {}?", target.path));
                note(
                    ui,
                    format!(
                        "Everything on {} ({}) is erased and replaced with tvbench.",
                        target.title,
                        human(target.size_bytes)
                    ),
                    FAULT,
                );
                note(ui, format!("Type {} to confirm.", target.path), LEGEND);
                field(ui, &mut self.confirm_text, &target.path);
                let matches = self.confirm_text.trim() == target.path;
                footer(ui, |ui| {
                    if ui
                        .add(
                            Key::new("erase and write")
                                .solid(FAULT)
                                .min_width(100.0)
                                .enabled(matches),
                        )
                        .clicked()
                    {
                        go = true;
                    }
                    if ui
                        .add(Key::new("keep it").outline(VALUE).min_width(100.0))
                        .clicked()
                    {
                        close = true;
                    }
                });
            });
        if response.should_close() {
            close = true;
        }
        if go {
            self.begin();
        } else if close {
            self.confirming = false;
            self.confirm_text.clear();
        }
    }
}
