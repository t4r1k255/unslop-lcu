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
            ui.set_width((available_width - sidebar_width - ui.spacing().item_spacing.x).max(400.0));

            let current = state
                .queues
                .as_ref()
                .and_then(|qs| qs.iter().find(|q| q.id == state.selected_queue.as_i32()));
            let queue_label = current.map(|q| q.label()).unwrap_or_else(|| {
                format!(
                    "{} (#{})",
                    state.selected_queue.label_tr(),
                    state.selected_queue.as_i32()
                )
            });
            let slots = current.is_some_and(|q| q.show_quick_play_slot_selection);
            let positions = current
                .and_then(|q| q.show_position_selector)
                .unwrap_or_else(|| state.selected_queue.uses_position_prefs());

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
                let mut choice = None;
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(
                        state.connected
                            && matches!(state.phase, GameflowPhase::Lobby | GameflowPhase::None),
                        |ui| {
                            egui::ComboBox::from_id_salt("queue_picker")
                                .selected_text(if state.lobby.is_some() {
                                    &queue_label
                                } else {
                                    "Harita ve mod seç"
                                })
                                .width((ui.available_width() - 80.0).clamp(160.0, 380.0))
                                .height(320.0)
                                .show_ui(ui, |ui| {
                                    if let Some(queues) = &state.queues {
                                        if queues.is_empty() {
                                            ui.weak("Etkin kuyruk yok");
                                        }
                                        let mut map = None;
                                        for q in queues {
                                            if map.is_some() && map != Some(q.map_id) {
                                                ui.separator();
                                            }
                                            map = Some(q.map_id);
                                            let id = QueueId::from_i32(q.id);
                                            let button = egui::Button::new(q.label()).selected(
                                                state.lobby.is_some() && state.selected_queue == id,
                                            );
                                            if ui.add(button).clicked() {
                                                choice = Some(id);
                                            }
                                        }
                                    } else {
                                        ui.weak("Canlı liste yok · varsayılan modlar");
                                        for id in QueueId::ALL {
                                            if ui.button(id.label_tr()).clicked() {
                                                choice = Some(id);
                                            }
                                        }
                                    }
                                });
                        },
                    );
                    if ui.small_button("Yenile").clicked() {
                        state.send_command(LcuCommand::RefreshQueues);
                        state.send_command(LcuCommand::RefreshUx);
                    }
                });
                if let Some(id) = choice {
                    state.send_command(LcuCommand::CreateLobby(id));
                }

                if slots && state.lobby.is_some() {
                    ui.weak("Şampiyon ve rol yuvalarını orijinal istemcide ayarla.");
                }
                if positions && state.lobby.is_some() {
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
            let in_queue = state.phase == GameflowPhase::Matchmaking;

            theme::gold_card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if in_queue {
                        let elapsed = state.queue_elapsed();
                        let est = state
                            .search_state
                            .as_ref()
                            .map(|s| s.estimated_queue_time.round() as u64)
                            .filter(|&secs| secs > 0)
                            .map(|secs| format!("{}:{:02}", secs / 60, secs % 60))
                            .unwrap_or_else(|| "—".into());
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new("Maç Aranıyor…")
                                    .size(14.0)
                                    .strong()
                                    .color(theme::TEAL),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "Geçen: {}:{:02}  •  Tahmini: {est}",
                                    elapsed / 60,
                                    elapsed % 60,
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
                                egui::RichText::new(if state.lobby.is_some() {
                                    &queue_label
                                } else {
                                    "Mod seç"
                                })
                                .size(14.0)
                                .strong()
                                .color(theme::GOLD_BRIGHT),
                            );
                            if positions && state.lobby.is_some() {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} / {}",
                                        state.first_position.label_tr(),
                                        state.second_position.label_tr()
                                    ))
                                    .size(11.5)
                                    .color(theme::TEXT_MUTED),
                                );
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_enabled(
                                    state.lobby.is_some() && state.phase == GameflowPhase::Lobby,
                                    theme::teal_button("Sıraya Gir")
                                        .min_size(Vec2::new(165.0, 38.0)),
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

        // A frame inherits its parent's layout. Start a vertical column so
        // the list goes below the heading, inside the available screen width.
        ui.vertical(|ui| {
            ui.set_width(sidebar_width.min(ui.available_width()));
            theme::card_frame().show(ui, |ui| friends_panel(ui, state));
        });
    });

    // ReadyCheck Modal
    if state.phase == GameflowPhase::ReadyCheck {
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
                    } else if state.ready_check.as_ref().is_some_and(|r| r.pending()) {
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
                    } else if state
                        .ready_check
                        .as_ref()
                        .is_some_and(|r| r.player_response.eq_ignore_ascii_case("Declined"))
                    {
                        ui.label("Maç reddedildi");
                    } else {
                        ui.label("LCU yanıtı bekleniyor…");
                    }
                });
            });
    }
}


fn friends_panel(ui: &mut egui::Ui, state: &mut AppState) {
    ui.set_width(ui.available_width());
    let count = state.friends.iter().filter(|f| f.is_online()).count();
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Çevrimiçi Arkadaşlar").size(13.0).strong().color(theme::GOLD));
        if state.friends_loaded {
            ui.label(egui::RichText::new(format!("{count}/{}", state.friends.len()))
                .size(11.5).color(theme::TEAL)).on_hover_text("Çevrimiçi / toplam arkadaş");
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_enabled(state.connected, egui::Button::new("Yenile").small()).clicked() {
                state.send_command(LcuCommand::RefreshFriends);
            }
        });
    });
    ui.separator();
    if !state.connected {
        ui.label("LCU bağlantısı bekleniyor.");
        return;
    }
    if state.friends_unavailable {
        ui.colored_label(theme::WARNING, if state.friends_loaded {
            "Liste güncellenemedi. Son alınan liste gösteriliyor."
        } else {
            "Arkadaş listesi alınamadı."
        });
    } else if !state.friends_loaded {
        ui.label("Arkadaşlar yükleniyor…");
    } else if count == 0 {
        ui.label("Şu anda çevrimiçi arkadaş yok.");
    }

    let mut invite_target = None;
    egui::ScrollArea::vertical()
        .id_salt("friends_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for friend in state.friends.iter().filter(|f| f.is_online()) {
                let (color, status) = match friend.availability.as_str() {
                    "chat" | "online" => (theme::SUCCESS, "Çevrimiçi"),
                    "mobile" => (theme::TEAL, "Mobil"),
                    "away" | "extendedAway" => (theme::WARNING, "Uzakta"),
                    "dnd" => (theme::WARNING, "Meşgul"),
                    "inGame" => (theme::WARNING, "Oyunda"),
                    other => (theme::TEAL, other),
                };
                ui.horizontal(|ui| {
                    // Reserve the invite button before allocating text, even for long Riot IDs.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let can_invite = state.connected && friend.summoner_id != 0
                            && matches!(state.phase, GameflowPhase::Lobby | GameflowPhase::None);
                        if ui.add_enabled(can_invite, egui::Button::new("Davet Et").small()).clicked() {
                            invite_target = Some(friend.summoner_id);
                        }
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_width(ui.available_width());
                            let name = friend.display_name();
                            ui.add(egui::Label::new(egui::RichText::new(&name).size(12.5)).truncate())
                                .on_hover_text(name);
                            let detail = if friend.status_message.trim().is_empty() {
                                status.to_owned()
                            } else {
                                format!("{status} · {}", friend.status_message)
                            };
                            ui.add(egui::Label::new(egui::RichText::new(&detail).size(11.0).color(color)).truncate())
                                .on_hover_text(detail);
                        });
                    });
                });
                ui.add_space(4.0);
            }
        });
    if let Some(id) = invite_target {
        state.send_command(LcuCommand::InviteFriend(id));
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use unslop_proto::{FriendDto, LcuEvent};

    #[test]
    fn friends_render_below_header_and_fit_the_window() {
        for (width, height, online) in [(900.0, 440.0, 8), (1080.0, 550.0, 8), (900.0, 440.0, 25)] {
            let ctx = egui::Context::default();
            theme::apply_theme(&ctx);
            let mut state = AppState::new(None, None, None);
            state.connected = true;
            state.phase = GameflowPhase::Lobby;
            let rows = (0..73).map(|i| FriendDto {
                game_name: if i == 0 { "Contact".repeat(12) } else { format!("Contact{i}") },
                summoner_id: i + 1,
                availability: if i >= online { "offline" } else if i < 5 { "dnd" } else { "mobile" }.into(),
                ..Default::default()
            }).collect();
            state.apply_event(LcuEvent::Friends(rows));
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, height));
            let render = |state: &mut AppState| ctx.run(egui::RawInput {
                screen_rect: Some(screen), ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show(ui, ctx, state));
            });
            let _ = render(&mut state);
            let output = render(&mut state);
            let mut header = None;
            let mut names = Vec::new();
            let mut buttons = Vec::new();
            for shape in output.shapes {
                if let egui::Shape::Text(t) = shape.shape {
                    let text = t.galley.text();
                    let rect = egui::Rect::from_min_size(t.pos, t.galley.size());
                    if text == "Çevrimiçi Arkadaşlar" { header = Some(rect); }
                    if text.starts_with("Contact") || text == "Davet Et" {
                        assert!(rect.right() <= width && rect.right() <= shape.clip_rect.right()+1.0, "{rect:?} clipped at {:?}",shape.clip_rect);
                        if text == "Davet Et" { buttons.push(rect); } else { names.push(rect); }
                    }
                }
            }
            assert_eq!(names.len(), buttons.len());
            assert!(names.len() >= 8, "visible names {names:?}");
            assert!(names[0].top() > header.unwrap().bottom());
            for (name, button) in names.iter().zip(&buttons) {
                assert!(name.right() < button.left());
            }
        }
    }
}
