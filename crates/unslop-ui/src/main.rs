#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod state;
mod theme;
mod views;
mod ux_window;

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui;
use unslop_proto::GameflowPhase;

use state::AppState;

enum Connection {
    League(Option<PathBuf>),
    Mock(PathBuf),
}

struct UnslopApp {
    cards_on_top: bool,
    mock_only: bool,
    state: AppState,
    _lcu: unslop_lcu::LcuHandle,
}

impl UnslopApp {
    fn new(cc: &eframe::CreationContext<'_>, connection: Connection) -> Self {
        theme::apply_theme(&cc.egui_ctx);
        let ctx_clone = cc.egui_ctx.clone();
        let wakeup: unslop_lcu::WakeupCallback = std::sync::Arc::new(move || {
            ctx_clone.request_repaint();
        });
        let (lcu, lockfile_path, mock_only) = match connection {
            Connection::League(path) => {
                (unslop_lcu::LcuHandle::start(path.clone(), wakeup), path, false)
            }
            Connection::Mock(path) => (
                unslop_lcu::LcuHandle::start_mock(path.clone(), wakeup),
                Some(path),
                true,
            ),
        };
        let mut state = AppState::new(
            lockfile_path,
            Some(lcu.command_sender()),
            Some(lcu.events().clone()),
        );
        if mock_only {
            state.auto_kill_ux = true;
        } else {
            unslop_lcu::install_panic_ux_restore_hook(lcu.active_lockfile());
            state.attach_live_stores();
        }
        Self {
            state,
            _lcu: lcu,
            cards_on_top: false,
            mock_only,
        }
    }
}

impl eframe::App for UnslopApp {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        // Bound egui's font atlas width even on GPUs advertising 16K textures.
        input.max_texture_side = Some(input.max_texture_side.unwrap_or(2048).min(2048));
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Intercept window close button to show the 3-choice safe exit dialog.
        if ctx.input(|i| i.viewport().close_requested()) && !self.state.exit_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.state.show_exit_modal = true;
        }
        if self.state.exit_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        // Process any incoming LCU worker events.
        self.state.drain_events();

        // ARAM uses only the assigned champion and text-only bench.
        if self.state.show_champion_picker() {
            self.state.ensure_atlas_loaded(ctx);
        } else if self.state.phase == GameflowPhase::InProgress {
            self.state.enter_in_progress_sleep();
        } else {
            self.state.atlas_texture = None;
            self.state.atlas_uvs.clear();
        }

        // Top persistent control bar.
        views::top_bar::show(ctx, &mut self.state, self.mock_only);

        // Optional compact bottom toast bar.
        if let Some((is_error, msg)) = self.state.toast.clone() {
            egui::TopBottomPanel::bottom("toast_bar")
                .frame(
                    egui::Frame::NONE
                        .fill(if is_error {
                            theme::DANGER_BG
                        } else {
                            theme::BG_CARD
                        })
                        .stroke(egui::Stroke::new(
                            1.0_f32,
                            if is_error {
                                theme::DANGER
                            } else {
                                theme::TEAL
                            },
                        ))
                        .inner_margin(egui::Margin::symmetric(12, 5)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(msg).size(11.5).color(if is_error {
                                theme::DANGER
                            } else {
                                theme::GOLD_BRIGHT
                            }),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("✕").clicked() {
                                self.state.toast = None;
                            }
                        });
                    });
                });
        }

        // Main phase-routed content panel.
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(theme::BG_OBSIDIAN)
                    .inner_margin(egui::Margin::same(10)),
            )
            .show(ctx, |ui| match self.state.phase {
                GameflowPhase::ChampSelect => {
                    views::champ_select::show(ui, &mut self.state);
                }
                GameflowPhase::GameStart | GameflowPhase::InProgress | GameflowPhase::Reconnect => {
                    views::in_game::show(ui, &self.state);
                }
                GameflowPhase::PreEndOfGame
                | GameflowPhase::EndOfGame
                | GameflowPhase::WaitingForStats => {
                    views::post_game::show(ui, &mut self.state);
                }
                _ => {
                    views::lobby::show(ui, ctx, &mut self.state);
                }
            });

        // 3-choice safe exit modal.
        views::exit_modal::show(ctx, &mut self.state);

        // Uses existing event repaints and the ready/card countdown, never a polling thread.
        if !self.mock_only && self.state.watch_ux_window() {
            ux_window::minimize_if_visible();
        }

        let pin = self.state.pin_cards();
        if pin != self.cards_on_top {
            self.cards_on_top = pin;
            let level = if pin { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
        }

        // STRICT REACTIVE RENDERING:
        // Never call `ctx.request_repaint()` unconditionally inside `update()`.
        // Schedule a 1 Hz tick ONLY while ReadyCheck or ChampSelect timers are active.
        if self.state.phase.has_countdown_timer() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
}

fn parse_connection() -> Result<Connection, &'static str> {
    let mut args = std::env::args().skip(1);
    let mut selected = None;
    while let Some(arg) = args.next() {
        let (flag, inline_path) = match arg.split_once('=') {
            Some((flag, path)) => (flag, Some(path)),
            None => (arg.as_str(), None),
        };
        if !matches!(flag, "--lockfile" | "--mock-lockfile") {
            return Err("Bilinmeyen seçenek. --lockfile veya --mock-lockfile kullanın.");
        }
        if selected.is_some() {
            return Err("Yalnız bir lockfile seçeneği kullanılabilir.");
        }
        let path = inline_path
            .map(str::to_owned)
            .or_else(|| args.next())
            .filter(|path| !path.is_empty() && !path.starts_with("--"))
            .map(PathBuf::from)
            .ok_or("Lockfile yolu eksik.")?;
        selected = Some(if flag == "--mock-lockfile" {
            Connection::Mock(path)
        } else {
            Connection::League(Some(path))
        });
    }
    Ok(selected.unwrap_or(Connection::League(None)))
}

fn main() -> eframe::Result {
    env_logger::init();
    let connection = match parse_connection() {
        Ok(selection) => selection,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    let title = if matches!(&connection, Connection::Mock(_)) {
        "Unslop LCU — Mock"
    } else {
        "Unslop LCU"
    };
    log::info!("starting {title}");
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 700.0])
            .with_min_inner_size([900.0, 600.0])
            .with_title(title),
        ..Default::default()
    };

    eframe::run_native(
        title,
        options,
        Box::new(move |cc| Ok(Box::new(UnslopApp::new(cc, connection)))),
    )
}
