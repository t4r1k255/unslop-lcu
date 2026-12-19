#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod state;
mod theme;
mod views;

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui;
use unslop_proto::GameflowPhase;

use state::AppState;

struct UnslopApp {
    state: AppState,
    _lcu: unslop_lcu::LcuHandle,
}

impl UnslopApp {
    fn new(cc: &eframe::CreationContext<'_>, lockfile_path: Option<PathBuf>) -> Self {
        theme::apply_theme(&cc.egui_ctx);
        let ctx_clone = cc.egui_ctx.clone();
        let wakeup: unslop_lcu::WakeupCallback = std::sync::Arc::new(move || {
            ctx_clone.request_repaint();
        });
        let lcu = unslop_lcu::LcuHandle::start(lockfile_path.clone(), wakeup);
        unslop_lcu::install_panic_ux_restore_hook(lcu.active_lockfile());
        let mut state = AppState::new(
            lockfile_path,
            Some(lcu.command_sender()),
            Some(lcu.events().clone()),
        );
        state.attach_live_stores();
        Self { state, _lcu: lcu }
    }
}

impl eframe::App for UnslopApp {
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

        // Manage GPU Micro-Atlas lifecycle: drop in InProgress, lazily load otherwise.
        if self.state.phase == GameflowPhase::InProgress {
            self.state.enter_in_progress_sleep();
        } else {
            self.state.ensure_atlas_loaded(ctx);
        }

        // Top persistent control bar.
        views::top_bar::show(ctx, &mut self.state);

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

        // STRICT REACTIVE RENDERING:
        // Never call `ctx.request_repaint()` unconditionally inside `update()`.
        // Schedule a 1 Hz tick ONLY while ReadyCheck or ChampSelect timers are active.
        if self.state.phase.has_countdown_timer() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
}

fn parse_lockfile_arg() -> Option<PathBuf> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--lockfile" {
            return args.next().map(PathBuf::from);
        }
        if let Some(rest) = arg.strip_prefix("--lockfile=") {
            return Some(PathBuf::from(rest));
        }
    }
    None
}

fn main() -> eframe::Result {
    env_logger::init();
    let lockfile_path = parse_lockfile_arg();
    log::info!("starting unslop-lcu (lockfile override: {lockfile_path:?})");

    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 700.0])
            .with_min_inner_size([900.0, 600.0])
            .with_title("Unslop LCU"),
        ..Default::default()
    };

    eframe::run_native(
        "Unslop LCU",
        options,
        Box::new(move |cc| Ok(Box::new(UnslopApp::new(cc, lockfile_path)))),
    )
}
