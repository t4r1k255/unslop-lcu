//! Persistent top control bar: connection badge, GameflowPhase pill,
//! UX lifecycle controls, opt-in Auto-Accept toggle, mock advance button,
//! and lockfile override selector.

use std::path::PathBuf;

use eframe::egui::{self, Color32, Margin, Stroke};
use unslop_proto::{GameflowPhase, LcuCommand, UxState};

use crate::state::AppState;
use crate::theme;

pub fn show(ctx: &egui::Context, state: &mut AppState, mock_only: bool) {
    egui::TopBottomPanel::top("top_bar")
        .frame(
            egui::Frame::NONE
                .fill(theme::BG_PANEL)
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .inner_margin(Margin::symmetric(12, 8)),
        )
        .show(ctx, |ui| {
            // Row 1: Primary status & action controls
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("UNSLOP LCU")
                        .size(14.5)
                        .strong()
                        .color(theme::GOLD),
                );
                ui.separator();

                // Connection badge
                let (conn_fg, conn_bg) = if state.connected {
                    (theme::SUCCESS, Color32::from_rgb(0x14, 0x2A, 0x1A))
                } else {
                    (theme::WARNING, Color32::from_rgb(0x2E, 0x25, 0x12))
                };
                theme::pill_badge(ui, &state.connection_status, conn_fg, conn_bg);

                // Active GameflowPhase pill
                let phase_color = match state.phase {
                    GameflowPhase::InProgress | GameflowPhase::GameStart => theme::SUCCESS,
                    GameflowPhase::ReadyCheck | GameflowPhase::ChampSelect => theme::TEAL,
                    GameflowPhase::Matchmaking => theme::GOLD,
                    GameflowPhase::TerminatedInError | GameflowPhase::FailedToLaunch => theme::DANGER,
                    _ => theme::TEXT_MUTED,
                };
                theme::pill_badge(
                    ui,
                    state.phase.label_tr(),
                    phase_color,
                    theme::BG_CARD,
                );

                // UX status pill
                let (ux_label, ux_color) = match state.ux_state {
                    UxState::Quit => ("UX: Quit", theme::TEXT_MUTED),
                    UxState::MinimizeAll => ("UX: MinimizeAll", theme::WARNING),
                    UxState::ShowMain => ("UX: ShowMain", theme::WARNING),
                    UxState::Killed => ("UX: Kapalı", theme::SUCCESS),
                    UxState::Running => ("UX: Açık", theme::WARNING),
                    UxState::Unknown => ("UX: Bilinmiyor", theme::TEXT_MUTED),
                };
                theme::pill_badge(ui, ux_label, ux_color, theme::BG_CARD);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Only show development controls for an explicit mock lockfile.
                    if (mock_only || state.lockfile_path_input.contains("mock")) && ui
                        .button(
                            egui::RichText::new("Mock İlerlet ⏭")
                                .size(11.5)
                                .color(theme::GOLD_BRIGHT),
                        )
                        .on_hover_text("mock-lcu üzerinde POST /__mock/advance çağırır")
                        .clicked()
                    {
                        state.send_command(LcuCommand::MockAdvancePhase);
                    }

                    // Opt-in Auto-Accept toggle (default OFF)
                    let mut auto_accept = state.auto_accept;
                    if ui
                        .toggle_value(
                            &mut auto_accept,
                            egui::RichText::new("Otomatik Kabul").size(11.5),
                        )
                        .on_hover_text("Varsayılan KAPALI. Maç bulunduğunda otomatik kabul eder.")
                        .changed()
                    {
                        state.auto_accept = auto_accept;
                        state.send_command(LcuCommand::SetAutoAccept(auto_accept));
                    }

                    // Auto kill-ux toggle (enabled by default in live mode)
                    let mut auto_kill = state.auto_kill_ux;
                    if ui
                        .toggle_value(
                            &mut auto_kill,
                            egui::RichText::new("Oto UX Kapat").size(11.5),
                        )
                        .on_hover_text(
                            "Maç onayı ve seçimde yeniden açılan League penceresini küçültür ve arayüzü kapatmayı dener. ARAM kart seçiminde Unslop üstte kalır.",
                        )
                        .changed()
                    {
                        state.auto_kill_ux = auto_kill;
                        state.send_command(LcuCommand::SetAutoKillUx(auto_kill));
                    }

                    ui.separator();

                    // UX Lifecycle buttons
                    if ui
                        .button(egui::RichText::new("Mağaza/Ganimet Aç").size(11.5))
                        .on_hover_text("POST /riotclient/launch-ux ile orijinal arayüzü açar")
                        .clicked()
                    {
                        state.send_command(LcuCommand::LaunchUx);
                    }

                    let can_kill = state.can_kill_ux();
                    let kill_btn = egui::Button::new(
                        egui::RichText::new("UX Kapat")
                            .size(11.5)
                            .strong()
                            .color(if can_kill {
                                theme::BG_OBSIDIAN
                            } else {
                                theme::TEXT_MUTED
                            }),
                    )
                    .fill(if can_kill {
                        theme::GOLD
                    } else {
                        theme::BG_CARD
                    });

                    if ui
                        .add_enabled(can_kill, kill_btn)
                        .on_disabled_hover_text(
                            "Güvenlik kilidi: Oturum SUCCEEDED ve yama boşta olmadan UX kapatılamaz.",
                        )
                        .on_hover_text("POST /riotclient/kill-ux ile Chromium arayüzünü kapatır")
                        .clicked()
                    {
                        state.send_command(LcuCommand::KillUx);
                    }
                });
            });

            if mock_only || (state.connected && state.phase == GameflowPhase::ChampSelect) {
                return;
            }
            // Row 2: Compact lockfile override selector
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Lockfile:")
                        .size(11.0)
                        .color(theme::TEXT_MUTED),
                );
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut state.lockfile_path_input)
                        .desired_width(360.0)
                        .hint_text("Otomatik keşif (veya --lockfile yolu girin)"),
                );
                if ui.small_button("Bağlan").clicked()
                    || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    let trimmed = state.lockfile_path_input.trim();
                    let path = if trimmed.is_empty() {
                        None
                    } else {
                        Some(PathBuf::from(trimmed))
                    };
                    state.send_command(LcuCommand::SetLockfilePath(path));
                }
                if ui.small_button("Yenile").clicked() {
                    state.send_command(LcuCommand::RefreshAll);
                }

                if !state.login_session.username.is_empty() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("@{}", state.login_session.username))
                                .size(11.0)
                                .color(theme::TEXT_MUTED),
                        );
                    });
                }
            });
        });
}
