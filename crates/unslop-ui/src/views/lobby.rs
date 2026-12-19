//! Lobby view: queue selector, lane dropdowns, party list, online friends
//! sidebar with 1-click invite, queue search/cancel button, and ReadyCheck modal.

use eframe::egui::{self, Color32, Vec2};
use unslop_proto::{GameflowPhase, LcuCommand, PositionPref, QueueId};

use crate::state::AppState;
use crate::theme;

pub fn show(ui: &mut egui::Ui, ctx: &egui::Context, state: &mut AppState) {
    let available_width = ui.available_width();
    let sidebar_width = (available_width * 0.30).clamp(240.0, 320.0);

    ui.horizontal_top(|ui| {
        // Main left column: Queue, Positions, Party, Search CTA
        ui.vertical(|ui| {
            ui.set_width((available_width - sidebar_width - 14.0).max(400.0));

            // Queue selector card
            theme::card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    egui::RichText::new("Oyun Modu & Kuyruk")
                        .size(13.0)
                        .strong()
                        .color(theme::GOLD),
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for queue in QueueId::ALL {
                        let selected = state.selected_queue == queue;
                        let btn = if selected {
                            theme::gold_button(queue.label_tr())
                        } else {
                            egui::Button::new(queue.label_tr())
                        };
                        if ui.add(btn).clicked() {
                            state.selected_queue = queue;
                            state.send_command(LcuCommand::CreateLobby(queue));
                        }
                    }
                });

                // Position preferences
                if state.selected_queue.uses_position_prefs() {
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("1. Koridor:")
                                .color(theme::TEXT_MUTED),
                        );
                        let mut changed = false;
                        egui::ComboBox::from_id_salt("first_pos")
                            .selected_text(state.first_position.label_tr())
                            .width(120.0)
                            .show_ui(ui, |ui| {
                                for pos in PositionPref::SELECTABLE {
                                    if ui
                                        .selectable_value(
                                            &mut state.first_position,
                                            pos,
                                            pos.label_tr(),
                                        )
                                        .clicked()
                                    {
                                        changed = true;
                                    }
                                }
                            });

                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new("2. Koridor:")
                                .color(theme::TEXT_MUTED),
                        );
                        egui::ComboBox::from_id_salt("second_pos")
                            .selected_text(state.second_position.label_tr())
                            .width(120.0)
                            .show_ui(ui, |ui| {
                                for pos in PositionPref::SELECTABLE {
                                    if ui
                                        .selectable_value(
                                            &mut state.second_position,
                                            pos,
                                            pos.label_tr(),
                                        )
                                        .clicked()
                                    {
                                        changed = true;
                                    }
                                }
                            });

                        if changed {
                            state.send_command(LcuCommand::SetPositionPreferences {
                                first: state.first_position,
                                second: state.second_position,
                            });
                        }
                    });
                }
            });

            ui.add_space(8.0);

            // Party list card
            theme::card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    egui::RichText::new("Grup Üyeleri")
                        .size(13.0)
                        .strong()
                        .color(theme::GOLD),
                );
                ui.add_space(6.0);

                if let Some(ref lobby) = state.lobby {
                    if lobby.members.is_empty() {
                        ui.label(
                            egui::RichText::new("Lobi henüz boş.").color(theme::TEXT_MUTED),
                        );
                    } else {
                        for member in &lobby.members {
                            ui.horizontal(|ui| {
                                let role_tag = if member.is_leader { "★" } else { "•" };
                                ui.label(
                                    egui::RichText::new(role_tag).color(if member.is_leader {
                                        theme::GOLD
                                    } else {
                                        theme::TEXT_MUTED
                                    }),
                                );
                                ui.label(
                                    egui::RichText::new(if member.summoner_name.is_empty() {
                                        "Sihirdar"
                                    } else {
                                        &member.summoner_name
                                    })
                                    .strong(),
                                );
                                if !member.first_position_preference.is_empty() {
                                    let p1 = PositionPref::from_lcu_str(
                                        &member.first_position_preference,
                                    )
                                    .short_label();
                                    let p2 = PositionPref::from_lcu_str(
                                        &member.second_position_preference,
                                    )
                                    .short_label();
                                    ui.label(
                                        egui::RichText::new(format!("{p1} / {p2}"))
                                            .size(11.0)
                                            .color(theme::TEXT_MUTED),
                                    );
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let (txt, fg) = if member.ready {
                                            ("Hazır", theme::SUCCESS)
                                        } else {
                                            ("Bekliyor", theme::WARNING)
                                        };
                                        theme::pill_badge(ui, txt, fg, theme::BG_CARD);
                                    },
                                );
                            });
                        }
                    }
                } else {
                    ui.label(
                        egui::RichText::new("Bir kuyruk seçip lobi oluşturun veya maç aratın.")
                            .color(theme::TEXT_MUTED),
                    );
                }
            });

            ui.add_space(10.0);

            // Matchmaking search / cancel CTA bar
            let in_queue = state.phase == GameflowPhase::Matchmaking
                || state
                    .search_state
                    .as_ref()
                    .is_some_and(|s| s.is_currently_in_queue);

            theme::gold_card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if in_queue {
                        let elapsed = state
                            .search_state
                            .as_ref()
                            .map(|s| s.time_in_queue as i32)
                            .unwrap_or(0);
                        let est = state
                            .search_state
                            .as_ref()
                            .map(|s| s.estimated_queue_time as i32)
                            .unwrap_or(0);
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new("Maç Aranıyor…")
                                    .size(14.0)
                                    .strong()
                                    .color(theme::TEAL),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "Geçen: {}:{:02}  •  Tahmini: {}:{:02}",
                                    elapsed / 60,
                                    elapsed % 60,
                                    est / 60,
                                    est % 60
                                ))
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_sized(Vec2::new(150.0, 38.0), theme::danger_button("İptal"))
                                .clicked()
                            {
                                state.send_command(LcuCommand::CancelSearch);
                            }
                        });
                    } else {
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new(state.selected_queue.label_tr())
                                    .size(14.0)
                                    .strong()
                                    .color(theme::GOLD_BRIGHT),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} / {}",
                                    state.first_position.label_tr(),
                                    state.second_position.label_tr()
                                ))
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_sized(
                                    Vec2::new(165.0, 38.0),
                                    theme::teal_button("Sıraya Gir"),
                                )
                                .clicked()
                            {
                                state.send_command(LcuCommand::StartSearch);
                            }
                        });
                    }
                });
            });
        });

        ui.add_space(10.0);

        // Right sidebar: Online Friends
        theme::card_frame().show(ui, |ui| {
            ui.set_width(sidebar_width);
            ui.set_min_height(380.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Çevrimiçi Arkadaşlar")
                        .size(13.0)
                        .strong()
                        .color(theme::GOLD),
                );
                let online_count = state.friends.iter().filter(|f| f.is_online()).count();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!("{online_count}"))
                            .size(11.5)
                            .color(theme::TEAL),
                    );
                });
            });
            ui.separator();

            egui::ScrollArea::vertical()
                .id_salt("friends_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut invite_target = None;
                    let mut any_online = false;
                    for friend in state.friends.iter().filter(|f| f.is_online()) {
                        any_online = true;
                        ui.horizontal(|ui| {
                            let dot_color = match friend.availability.as_str() {
                                "chat" | "online" => theme::SUCCESS,
                                "dnd" | "inGame" => theme::WARNING,
                                _ => theme::TEAL,
                            };
                            ui.label(egui::RichText::new("●").size(10.0).color(dot_color));
                            ui.vertical(|ui| {
                                ui.label(egui::RichText::new(friend.display_name()).size(12.0));
                                if !friend.status_message.is_empty() {
                                    ui.label(
                                        egui::RichText::new(&friend.status_message)
                                            .size(10.0)
                                            .color(theme::TEXT_MUTED),
                                    );
                                }
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("Davet Et").clicked() {
                                        invite_target = Some(friend.summoner_id);
                                    }
                                },
                            );
                        });
                        ui.add_space(4.0);
                    }
                    if !any_online {
                        ui.label(
                            egui::RichText::new("Şu anda çevrimiçi arkadaş yok.")
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                        );
                    }
                    if let Some(id) = invite_target {
                        state.send_command(LcuCommand::InviteFriend(id));
                    }
                });
        });
    });

    // ReadyCheck Modal
    if state.phase == GameflowPhase::ReadyCheck || state.ready_check.is_some() {
        let timer = state
            .ready_check
            .as_ref()
            .map(|r| r.timer)
            .unwrap_or(10.0)
            .max(0.0);
        let accepted = state
            .ready_check
            .as_ref()
            .is_some_and(|r| r.player_response.eq_ignore_ascii_case("Accepted"));

        egui::Window::new("MAÇ BULUNDU")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(340.0, 170.0))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(format!("{timer:.0} sn"))
                            .size(28.0)
                            .strong()
                            .color(theme::TEAL),
                    );
                    let progress = (timer / 12.0).clamp(0.0, 1.0) as f32;
                    ui.add(
                        egui::ProgressBar::new(progress)
                            .fill(theme::TEAL)
                            .desired_width(280.0),
                    );
                    ui.add_space(12.0);
                    if accepted {
                        theme::pill_badge(
                            ui,
                            "Kabul edildi — diğer oyuncular bekleniyor…",
                            theme::SUCCESS,
                            Color32::from_rgb(0x14, 0x2A, 0x1A),
                        );
                    } else {
                        ui.horizontal(|ui| {
                            ui.add_space(28.0);
                            if ui
                                .add_sized(
                                    Vec2::new(130.0, 36.0),
                                    theme::teal_button("Kabul Et"),
                                )
                                .clicked()
                            {
                                state.send_command(LcuCommand::AcceptReadyCheck);
                            }
                            ui.add_space(12.0);
                            if ui
                                .add_sized(
                                    Vec2::new(130.0, 36.0),
                                    theme::danger_button("Reddet"),
                                )
                                .clicked()
                            {
                                state.send_command(LcuCommand::DeclineReadyCheck);
                            }
                        });
                    }
                });
            });
    }
}
