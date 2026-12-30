mod ble;
mod protocol;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use ble::{Cmd, Shared};
use protocol::*;

fn main() -> eframe::Result {
    let shared = Arc::new(Mutex::new(Shared::default()));
    let tx = ble::spawn(shared.clone());

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([780.0, 680.0])
            .with_min_inner_size([640.0, 520.0])
            .with_title("Sonarion"),
        ..Default::default()
    };

    eframe::run_native(
        "Sonarion",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            cc.egui_ctx.all_styles_mut(|style| {
                style.spacing.item_spacing = egui::vec2(8.0, 8.0);
                style.spacing.button_padding = egui::vec2(10.0, 5.0);
            });
            Ok(Box::new(App::new(shared, tx)))
        }),
    )
}

#[derive(Default)]
struct UiSync {
    safe_sound: bool,
    eq_idx: usize,
    smart_idx: Option<usize>,
    va_level: u8,
    auto_on: bool,
    auto_min: u32,
    vp_lang: bool,
}

impl UiSync {
    fn from_state(st: &DeviceState) -> Self {
        let mut s = UiSync {
            safe_sound: st.safe_sound,
            eq_idx: st
                .eq_preset
                .and_then(eq_preset_index_by_cmd_index)
                .unwrap_or(0),
            smart_idx: st.smart.as_ref().and_then(smart_mode_index),
            va_level: if st.voice_aware_on {
                st.voice_aware_level.clamp(1, 3)
            } else {
                0
            },
            auto_on: st.auto_off_on,
            auto_min: if st.auto_off_min > 0 {
                st.auto_off_min
            } else {
                30
            },
            vp_lang: st.voice_prompt_language.unwrap_or(true),
        };
        if s.auto_min == 0 {
            s.auto_min = 30;
        }
        s
    }
}

struct App {
    shared: Arc<Mutex<Shared>>,
    tx: tokio::sync::mpsc::UnboundedSender<Cmd>,
    selected_dev: Option<String>,
    sync: UiSync,
    last_rev: u64,
    last_connected: Option<String>,
}

impl App {
    fn new(shared: Arc<Mutex<Shared>>, tx: tokio::sync::mpsc::UnboundedSender<Cmd>) -> Self {
        Self {
            shared,
            tx,
            selected_dev: None,
            sync: UiSync::default(),
            last_rev: u64::MAX,
            last_connected: None,
        }
    }
}

struct Snapshot {
    devices: Vec<ble::BleDevice>,
    scanning: bool,
    connected_addr: Option<String>,
    status: String,
    error: Option<String>,
    state: DeviceState,
}

fn section<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.add_space(2.0);
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.strong(egui::RichText::new(title).size(16.0));
            ui.add_space(4.0);
            add(ui)
        })
        .inner
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let snap = {
            let s = match self.shared.lock() {
                Ok(s) => s,
                Err(p) => p.into_inner(),
            };
            Snapshot {
                devices: s.devices.clone(),
                scanning: s.scanning,
                connected_addr: s.connected_addr.clone(),
                status: s.status.clone(),
                error: s.error.clone(),
                state: s.state.clone(),
            }
        };

        // Re-sync the UI model whenever the device state changes.
        if snap.connected_addr != self.last_connected {
            self.last_connected = snap.connected_addr.clone();
            self.last_rev = u64::MAX;
        }
        if snap.connected_addr.is_some() && snap.state.rev != self.last_rev {
            self.sync = UiSync::from_state(&snap.state);
            self.last_rev = snap.state.rev;
        }
        if snap.connected_addr.is_none() {
            self.sync = UiSync::default();
            self.last_rev = u64::MAX;
        }

        // Default selection: first connected device, otherwise first device in the list.
        if self.selected_dev.is_none() {
            if let Some(d) = snap
                .devices
                .iter()
                .find(|d| d.connected)
                .or_else(|| snap.devices.first())
            {
                self.selected_dev = Some(d.address.clone());
            }
        }

        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Sonarion");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new("v0.1.0").small().weak());
                });
            });
            ui.add_space(6.0);

            // ---------- Device selection ----------
            section(ui, "Device", |ui| {
                let selected_label = snap
                    .devices
                    .iter()
                    .find(|d| Some(&d.address) == self.selected_dev.as_ref())
                    .map(|d| {
                        format!(
                            "{} ({}){}",
                            d.name,
                            d.address,
                            if d.connected { " — connected" } else { "" }
                        )
                    })
                    .unwrap_or_else(|| "Select a JBL device".to_string());

                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("device_select")
                        .width(380.0)
                        .selected_text(selected_label)
                        .show_ui(ui, |ui| {
                            if snap.devices.is_empty() {
                                ui.label("No JBL devices found");
                            }
                            for d in &snap.devices {
                                let label = format!(
                                    "{} — {}{}",
                                    d.name,
                                    d.address,
                                    if d.connected { "  (connected)" } else { "" }
                                );
                                let selected =
                                    self.selected_dev.as_deref() == Some(d.address.as_str());
                                if ui.selectable_label(selected, label).clicked() {
                                    self.selected_dev = Some(d.address.clone());
                                }
                            }
                        });

                    if ui
                        .add_enabled(
                            !snap.scanning,
                            egui::Button::new(if snap.scanning { "Scanning…" } else { "Scan for devices" }),
                        )
                        .on_hover_text("Search for nearby JBL devices over Bluetooth Low Energy")
                        .clicked()
                    {
                        let _ = self.tx.send(Cmd::RefreshDevices);
                    }
                });

                ui.horizontal(|ui| {
                    let can_connect = self.selected_dev.is_some()
                        && snap.connected_addr.as_deref() != self.selected_dev.as_deref();
                    if ui
                        .add_enabled(can_connect, egui::Button::new("Connect"))
                        .clicked()
                    {
                        if let Some(addr) = self.selected_dev.clone() {
                            let _ = self.tx.send(Cmd::Connect(addr));
                        }
                    }
                    if ui
                        .add_enabled(snap.connected_addr.is_some(), egui::Button::new("Disconnect"))
                        .clicked()
                    {
                        let _ = self.tx.send(Cmd::Disconnect);
                    }
                    if ui
                        .add_enabled(snap.connected_addr.is_some(), egui::Button::new("Refresh state"))
                        .clicked()
                    {
                        let _ = self.tx.send(Cmd::RefreshState);
                    }
                });

                if snap.scanning {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Scanning for nearby JBL devices…");
                    });
                }

                if !snap.status.is_empty() {
                    let color = if snap.connected_addr.is_some() {
                        egui::Color32::from_rgb(120, 220, 140)
                    } else {
                        egui::Color32::from_rgb(230, 200, 120)
                    };
                    ui.colored_label(color, &snap.status);
                }
                if let Some(err) = &snap.error {
                    ui.colored_label(egui::Color32::from_rgb(255, 120, 120), err);
                }
                if snap.devices.is_empty() && !snap.scanning {
                    ui.label(
                        egui::RichText::new(
                            "Make sure the device is powered on and within range. Audio playback is not interrupted.",
                        )
                        .small()
                        .weak(),
                    );
                }
            });

            if snap.connected_addr.is_none() {
                ui.add_space(8.0);
                ui.label("Connect a JBL device to access its settings.");
                ctx.request_repaint_after(Duration::from_millis(200));
                return;
            }

            let st = &snap.state;

            egui::ScrollArea::vertical().show(ui, |ui| {
                // ---------- Battery & device information ----------
                section(ui, "Battery & Device", |ui| {
                    ui.horizontal(|ui| {
                        let level = st.battery.unwrap_or(0);
                        ui.add(
                            egui::ProgressBar::new(level as f32 / 100.0)
                                .desired_width(280.0)
                                .text(if st.battery.is_some() {
                                    format!(
                                        "{}%{}",
                                        level,
                                        if st.charging { " (charging)" } else { "" }
                                    )
                                } else {
                                    "Level unavailable".to_string()
                                }),
                        );
                        if let Some(name) = &st.name {
                            ui.label(egui::RichText::new(name).weak());
                        }
                    });
                    ui.add_space(4.0);
                    egui::Grid::new("device_info_grid")
                        .num_columns(2)
                        .spacing([18.0, 4.0])
                        .show(ui, |ui| {
                            if let Some(pid) = &st.pid {
                                ui.label("Product ID");
                                ui.monospace(pid);
                                ui.end_row();
                            }
                            if let Some(fw) = &st.firmware {
                                ui.label("Firmware");
                                ui.monospace(fw);
                                ui.end_row();
                            }
                            if let Some(mac) = &st.mac {
                                ui.label("Bluetooth address");
                                ui.monospace(mac);
                                ui.end_row();
                            }
                            if let Some(addr) = &snap.connected_addr {
                                ui.label("Connection address");
                                ui.monospace(addr);
                                ui.end_row();
                            }
                        });
                });

                // ---------- Safe Sound (volume limit) ----------
                section(ui, "Volume Limit (Safe Sound)", |ui| {
                    let before = self.sync.safe_sound;
                    ui.checkbox(
                        &mut self.sync.safe_sound,
                        "Enable volume limit (hearing protection)",
                    );
                    if self.sync.safe_sound != before {
                        let _ = self.tx.send(Cmd::SetSafeSound(self.sync.safe_sound));
                    }
                    ui.label(
                        egui::RichText::new(
                            "Restricts the maximum output level of the headphones.",
                        )
                        .small()
                        .weak(),
                    );
                });

                // ---------- Equalizer ----------
                section(ui, "Equalizer", |ui| {
                    let current = PRESETS
                        .get(self.sync.eq_idx)
                        .map(|p| p.name)
                        .unwrap_or("Unknown");
                    ui.horizontal(|ui| {
                        ui.label("Preset");
                        egui::ComboBox::from_id_salt("eq_select")
                            .width(240.0)
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                for (i, p) in PRESETS.iter().enumerate() {
                                    if ui
                                        .selectable_label(self.sync.eq_idx == i, p.name)
                                        .clicked()
                                        && self.sync.eq_idx != i
                                    {
                                        self.sync.eq_idx = i;
                                        let _ = self.tx.send(Cmd::SetEqPreset(p.cmd_index));
                                    }
                                }
                            });
                    });
                });

                // ---------- Smart Audio / Video ----------
                section(ui, "Smart Audio / Video", |ui| {
                    let current = self
                        .sync
                        .smart_idx
                        .and_then(|i| SMART_MODES.get(i))
                        .map(|m| m.name)
                        .unwrap_or("Unknown");
                    ui.horizontal(|ui| {
                        ui.label("Mode");
                        let before = self.sync.smart_idx;
                        egui::ComboBox::from_id_salt("smart_select")
                            .width(240.0)
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                for (i, m) in SMART_MODES.iter().enumerate() {
                                    let selected = self.sync.smart_idx == Some(i);
                                    if ui.selectable_label(selected, m.name).clicked() {
                                        self.sync.smart_idx = Some(i);
                                    }
                                }
                            });
                        if self.sync.smart_idx != before {
                            if let Some(i) = self.sync.smart_idx {
                                let _ = self.tx.send(Cmd::SetSmartMode(i));
                            }
                        }
                    });
                    ui.label(
                        egui::RichText::new(
                            "Normal: balanced • Audio: music priority (AAC 256 kbps) • Video: reduced latency",
                        )
                        .small()
                        .weak(),
                    );
                });

                // ---------- VoiceAware ----------
                section(ui, "VoiceAware", |ui| {
                    const LEVELS: [&str; 4] = ["Off", "Low", "Medium", "High"];
                    let current = LEVELS
                        .get(self.sync.va_level as usize)
                        .copied()
                        .unwrap_or("Off");
                    ui.horizontal(|ui| {
                        ui.label("Level");
                        let before = self.sync.va_level;
                        egui::ComboBox::from_id_salt("va_select")
                            .width(240.0)
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                for (i, name) in LEVELS.iter().enumerate() {
                                    if ui
                                        .selectable_label(self.sync.va_level as usize == i, *name)
                                        .clicked()
                                    {
                                        self.sync.va_level = i as u8;
                                    }
                                }
                            });
                        if self.sync.va_level != before {
                            let _ = self.tx.send(Cmd::SetVoiceAware(self.sync.va_level));
                        }
                    });
                    ui.label(
                        egui::RichText::new("Controls how much of your own voice you hear during calls.")
                            .small()
                            .weak(),
                    );
                });

                // ---------- Auto Power Off ----------
                section(ui, "Auto Power Off", |ui| {
                    ui.horizontal(|ui| {
                        let before_on = self.sync.auto_on;
                        ui.checkbox(&mut self.sync.auto_on, "Enable auto power off");
                        if self.sync.auto_on != before_on {
                            let _ = self.tx.send(Cmd::SetAutoOff(
                                self.sync.auto_on,
                                self.sync.auto_min as u16,
                            ));
                        }
                        if self.sync.auto_on {
                            ui.label("after");
                            let before = self.sync.auto_min;
                            let label = format!("{} min", self.sync.auto_min);
                            egui::ComboBox::from_id_salt("auto_off_min")
                                .width(110.0)
                                .selected_text(label)
                                .show_ui(ui, |ui| {
                                    for m in AUTO_OFF_MINUTES {
                                        if ui
                                            .selectable_label(
                                                self.sync.auto_min == *m,
                                                format!("{} min", m),
                                            )
                                            .clicked()
                                        {
                                            self.sync.auto_min = *m;
                                        }
                                    }
                                });
                            if self.sync.auto_min != before {
                                let _ =
                                    self.tx.send(Cmd::SetAutoOff(true, self.sync.auto_min as u16));
                            }
                        }
                    });
                    ui.label(
                        egui::RichText::new(
                            "The headphones power off automatically after the selected period of inactivity.",
                        )
                        .small()
                        .weak(),
                    );
                });

                // ---------- Voice Prompts ----------
                section(ui, "Voice Prompts", |ui| {
                    let before = self.sync.vp_lang;
                    ui.checkbox(&mut self.sync.vp_lang, "Enable voice prompts");
                    if self.sync.vp_lang != before {
                        let _ = self
                            .tx
                            .send(Cmd::SetVoicePromptLanguage(self.sync.vp_lang));
                    }
                    if let Some((lang, ver)) = &st.voice_prompt_lang {
                        ui.label(
                            egui::RichText::new(format!(
                                "Language pack {} • version {}",
                                lang, ver
                            ))
                            .small()
                            .weak(),
                        );
                    }
                });

                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(
                        "Connection uses Bluetooth Low Energy; audio playback is not interrupted.",
                    )
                    .small()
                    .weak(),
                );
            });

            ctx.request_repaint_after(Duration::from_millis(150));
        });
    }
}
