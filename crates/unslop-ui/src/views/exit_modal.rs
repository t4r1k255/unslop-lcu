//! Safe 3-choice exit dialog.
//!
//! Intercepts `close_requested()` via `ViewportCommand::CancelClose` so closing
//! `unslop-lcu` never silently leaves an orphaned headless `LeagueClient.exe`
//! or kills an active match.

use eframe::egui::{self, Align2, Vec2};
use unslop_proto::{ExitAction, LcuCommand};

use crate::state::AppState;
use crate::theme;

pub fn show(ctx: &egui::Context, state: &mut AppState) {
    if !state.show_exit_modal {
        return;
    }

    let quit_locked = state.phase.is_quit_locked();

    egui::Window::new("Çıkış Seçenekleri")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(420.0, 265.0))
        .show(ctx, |ui| {
            ui.label(
                egui::RichText::new("Uygulamadan çıkmadan önce League Client için ne yapılsın?")
                    .size(13.0)
                    .color(theme::TEXT_PRIMARY),
            );
            ui.add_space(8.0);

            if quit_locked {
                theme::pill_badge(
                    ui,
                    "Maç aktif: LoL'ü tamamen kapatma güvenlik kilidinde.",
                    theme::WARNING,
                    theme::DANGER_BG,
                );
                ui.add_space(6.0);
            }

            // Choice 1: Restore original UX and exit
            if ui
                .add_sized(
                    Vec2::new(390.0, 38.0),
                    theme::gold_button("Orijinal UX'i Aç ve Çık"),
                )
                .clicked()
            {
                state.send_command(LcuCommand::ExecuteExit(ExitAction::RestoreUxAndExit));
                state.exit_requested = true;
                state.show_exit_modal = false;
            }
            ui.add_space(6.0);

            // Choice 2: Quit League completely (disabled during GameStart/InProgress/Reconnect)
            let quit_btn = egui::Button::new(
                egui::RichText::new("LoL'ü Tamamen Kapat")
                    .strong()
                    .color(if quit_locked {
                        theme::TEXT_MUTED
                    } else {
                        theme::DANGER
                    }),
            )
            .fill(if quit_locked {
                theme::BG_CARD
            } else {
                theme::DANGER_BG
            })
            .min_size(Vec2::new(390.0, 38.0));

            if ui
                .add_enabled(!quit_locked, quit_btn)
                .on_disabled_hover_text(
                    "Aktif maç (GameStart / InProgress / Reconnect) sırasında devre dışıdır.",
                )
                .clicked()
            {
                state.send_command(LcuCommand::ExecuteExit(ExitAction::QuitLeagueCompletely));
                state.exit_requested = true;
                state.show_exit_modal = false;
            }
            ui.add_space(6.0);

            // Choice 3: Leave UX closed in background
            if ui
                .add_sized(
                    Vec2::new(390.0, 36.0),
                    egui::Button::new("UX Kapalı Arkada Bırak"),
                )
                .clicked()
            {
                state.send_command(LcuCommand::ExecuteExit(ExitAction::LeaveHeadlessAndExit));
                state.exit_requested = true;
                state.show_exit_modal = false;
            }
            ui.add_space(8.0);

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("İptal").clicked() {
                    state.show_exit_modal = false;
                }
            });
        });
}
