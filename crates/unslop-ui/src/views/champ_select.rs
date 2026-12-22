//! Champ Select view:
//! - Sub-ms Turkish-folded champion search + Role filter tabs + 32x32 UV-cropped Micro-Atlas grid
//! - Ally/Enemy pick & ban rails + live countdown bar
//! - [Hover] / [Banla] / [Kilitle] actions
//! - ARAM bench strip + trade buttons
//! - Text-only fast Kostüm (Skin) dropdown
//! - Sihirdar Büyüleri (D/F) selector
//! - Compact 9-slot interactive Rune Editor + template selector + Save / Default / Push
//! - Mini Champ Select chat box

use eframe::egui::{self, Color32, Stroke, Vec2};
use unslop_proto::{ChampSelectPlayerDto, LcuCommand, MySelectionUpdateDto};

use crate::state::{AppState, RoleFilter};
use crate::theme;

/// Returns `true` only for summoner spells valid in the given mode.
/// ARAM / Şamata (`is_aram == true`) excludes Smite (11) and Teleport (12);
/// Summoner's Rift excludes Mark/Snowball (32) and Clarity (13).
pub fn spell_allowed_for_mode(spell_id: i32, is_aram: bool) -> bool {
    if is_aram {
        !matches!(spell_id, 11 | 12)
    } else {
        !matches!(spell_id, 13 | 32)
    }
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState) {
    // Top countdown strip & phase summary
    let (timer_phase, time_left_ms, total_ms) = state
        .champ_select
        .as_ref()
        .map(|s| {
            (
                if s.card_pick().is_some() {
                    "KARTINI SEÇ".to_owned()
                } else {
                    match s.timer.phase.as_str() {
                        "FINALIZATION" => "SON HAZIRLIKLAR".to_owned(),
                        "GAME_STARTING" => "OYUN BAŞLIYOR".to_owned(),
                        "BAN_PICK" => "SEÇİM".to_owned(),
                        "PLANNING" => "HAZIRLIK".to_owned(),
                        _ => s.timer.phase.clone(),
                    }
                },
                (s.timer.adjusted_time_left_in_phase
                    - state.champ_timer_updated.elapsed().as_millis() as i64)
                    .max(0),
                s.timer.total_time_in_phase.max(1),
            )
        })
        .unwrap_or_else(|| ("PLANNING".to_string(), 30_000, 30_000));

    let secs_left = (time_left_ms as f64 / 1000.0).ceil() as i64;
    let progress = (time_left_ms as f32 / total_ms as f32).clamp(0.0, 1.0);

    theme::card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("ŞAMPİYON SEÇİMİ — {timer_phase}"))
                    .size(13.0)
                    .strong()
                    .color(theme::GOLD),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!("{secs_left} sn"))
                        .size(14.0)
                        .strong()
                        .color(if secs_left <= 10 {
                            theme::DANGER
                        } else {
                            theme::TEAL
                        }),
                );
            });
        });
        ui.add(
            egui::ProgressBar::new(progress)
                .fill(if secs_left <= 10 {
                    theme::DANGER
                } else {
                    theme::TEAL
                })
                .desired_height(6.0),
        );
    });

    ui.add_space(6.0);

    // 3-column layout: Left Ally Rail | Center Grid + Loadout + Runes | Right Enemy Rail + Chat
    let total_w = ui.available_width();
    let rail_w = 158.0;
    let center_w = (total_w - rail_w * 2.0 - 20.0).max(460.0);

    ui.horizontal_top(|ui| {
        // Left: Ally team rail + trade buttons
        ui.vertical(|ui| {
            ui.set_width(rail_w);
            render_team_rail(ui, state, true);
        });

        ui.add_space(6.0);

        // Center: ARAM bench, Search + Micro-Atlas grid, Action buttons, Skin/Spells, Runes
        ui.vertical(|ui| {
            ui.set_width(center_w);

            if state.is_aram() {
                render_aram_selection(ui, state);
                if !state
                    .champ_select
                    .as_ref()
                    .and_then(|s| s.local_player())
                    .is_some_and(|p| p.champion_id > 0)
                {
                    return;
                }
            } else if state.show_champion_picker() {
                render_champion_picker(ui, state, center_w);
            } else {
                ui.weak("Şampiyon seçimi bekleniyor…");
            }

            ui.add_space(6.0);

            // Text-only Skin Dropdown + Summoner Spells (D/F)
            theme::card_frame().show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("Kostüm:")
                            .size(11.5)
                            .color(theme::TEXT_MUTED),
                    );
                    let skins: Vec<(i32, String)> = state
                        .selected_champion_skins()
                        .iter()
                        .map(|s| (s.id, s.name.clone()))
                        .collect();
                    let current_skin_label = skins
                        .iter()
                        .find(|(id, _)| *id == state.selected_skin_id)
                        .map(|(_, n)| n.as_str())
                        .unwrap_or("Klasik");
                    let mut skin_changed = false;
                    egui::ComboBox::from_id_salt("skin_select_combo")
                        .selected_text(current_skin_label)
                        .width(170.0)
                        .show_ui(ui, |ui| {
                            if skins.is_empty() {
                                ui.label("Önce şampiyon seçin");
                            }
                            for (sid, sname) in &skins {
                                if ui
                                    .selectable_value(&mut state.selected_skin_id, *sid, sname)
                                    .clicked()
                                {
                                    skin_changed = true;
                                }
                            }
                        });
                    if skin_changed {
                        state.send_command(LcuCommand::UpdateMySelection(MySelectionUpdateDto {
                            selected_skin_id: Some(state.selected_skin_id),
                            ..Default::default()
                        }));
                    }

                    ui.separator();

                    // Spells D & F (filtered strictly to valid spells for this game mode)
                    let is_aram = state.is_aram();
                    let spells: Vec<(i32, String)> = state
                        .catalog
                        .spells
                        .iter()
                        .filter(|s| spell_allowed_for_mode(s.id, is_aram))
                        .map(|s| (s.id, s.name.clone()))
                        .collect();

                    let prev_d = state.spell1_id;
                    let prev_f = state.spell2_id;

                    ui.label(egui::RichText::new("D:").strong().color(theme::GOLD));
                    let d_label = state.catalog.spell_name(state.spell1_id).to_string();
                    let mut d_changed = false;
                    egui::ComboBox::from_id_salt("spell_d_combo")
                        .selected_text(d_label)
                        .width(115.0)
                        .show_ui(ui, |ui| {
                            for (id, name) in &spells {
                                if ui
                                    .selectable_value(&mut state.spell1_id, *id, name)
                                    .clicked()
                                {
                                    d_changed = true;
                                }
                            }
                        });

                    ui.label(egui::RichText::new("F:").strong().color(theme::GOLD));
                    let f_label = state.catalog.spell_name(state.spell2_id).to_string();
                    let mut f_changed = false;
                    egui::ComboBox::from_id_salt("spell_f_combo")
                        .selected_text(f_label)
                        .width(115.0)
                        .show_ui(ui, |ui| {
                            for (id, name) in &spells {
                                if ui
                                    .selectable_value(&mut state.spell2_id, *id, name)
                                    .clicked()
                                {
                                    f_changed = true;
                                }
                            }
                        });

                    if d_changed && state.spell1_id == state.spell2_id {
                        state.spell2_id = prev_d;
                    } else if f_changed && state.spell2_id == state.spell1_id {
                        state.spell1_id = prev_f;
                    }

                    if d_changed || f_changed {
                        state.send_command(LcuCommand::UpdateMySelection(MySelectionUpdateDto {
                            spell1_id: Some(state.spell1_id),
                            spell2_id: Some(state.spell2_id),
                            ..Default::default()
                        }));
                    }
                });
            });

            ui.add_space(6.0);

            // Compact 9-slot Interactive Rune Editor
            if state.is_aram() {
                egui::CollapsingHeader::new("Rünler")
                    .id_salt(("aram_runes", state.selected_champion_id))
                    .show(ui, |ui| render_rune_editor(ui, state));
            } else {
                render_rune_editor(ui, state);
            }
        });

        ui.add_space(6.0);

        // Right: Enemy rail + Mini Champ Select Chat
        ui.vertical(|ui| {
            ui.set_width(rail_w);
            if !state.is_aram()
                || state
                    .champ_select
                    .as_ref()
                    .is_some_and(|s| s.their_team.iter().any(|p| p.champion_id > 0))
            {
                render_team_rail(ui, state, false);
                ui.add_space(6.0);
            }
            render_mini_chat(ui, state);
        });
    });
}

fn render_aram_selection(ui: &mut egui::Ui, state: &mut AppState) {
    let Some(session) = state.champ_select.as_ref() else {
        ui.weak("ARAM kadrosu bekleniyor…");
        return;
    };
    if let Some((game_id, action_id)) = session.card_pick() {
        if state.aram_cards.is_empty()
            && state
                .cards_requested
                .is_none_or(|t| t.elapsed().as_secs() >= 1)
        {
            state.cards_requested = Some(std::time::Instant::now());
            state.send_command(LcuCommand::RefreshCards(game_id, action_id));
        }
        let mut choice = None;
        theme::gold_card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.heading("Şampiyonunu seç");
            ui.add_space(8.0);
            if state.aram_cards.is_empty() {
                ui.weak("Kartlar bekleniyor…");
            } else {
                ui.horizontal_wrapped(|ui| {
                    for &id in &state.aram_cards {
                        let name = state
                            .catalog
                            .champion_by_id(id)
                            .map(|c| c.name.clone())
                            .unwrap_or_else(|| format!("#{id}"));
                        if ui
                            .add_sized([138.0, 54.0], theme::teal_button(&name))
                            .clicked()
                        {
                            choice = Some(id);
                        }
                    }
                });
            }
            ui.add_space(6.0);
            if ui.small_button("Orijinal istemciyi aç").clicked() {
                state.send_command(LcuCommand::LaunchUx);
            }
        });
        if let Some(champion_id) = choice {
            state.send_command(LcuCommand::PickCard {
                game_id,
                action_id,
                champion_id,
            });
        }
        return;
    }
    let mut swap = None;
    theme::card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Şampiyonun").color(theme::TEXT_MUTED));
            let id = session.local_player().map_or(0, |p| p.champion_id);
            let name = state.catalog.champion_by_id(id).map(|c| c.name.as_str());
            ui.label(
                egui::RichText::new(name.unwrap_or("Bekleniyor…"))
                    .size(16.0)
                    .strong()
                    .color(theme::GOLD_BRIGHT),
            );
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Yedekler").color(theme::TEAL));
            let mut any = false;
            for slot in &session.bench_champions {
                let id = slot.champion_id;
                if id <= 0 {
                    continue;
                }
                any = true;
                if let Some(champ) = state.catalog.champion_by_id(id) {
                    if ui
                        .add_enabled(session.can_swap_bench(id), egui::Button::new(&champ.name))
                        .clicked()
                    {
                        swap = Some(id);
                    }
                } else {
                    ui.weak(format!("#{id}"));
                }
            }
            if !any {
                ui.weak("Henüz yedek yok");
            }
        });
    });
    if let Some(id) = swap {
        state.send_command(LcuCommand::BenchSwap(id));
    }
}

fn render_champion_picker(ui: &mut egui::Ui, state: &mut AppState, center_w: f32) {
    // Champion Search + Role Filter + Micro-Atlas Grid
    theme::card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Ara:")
                    .size(11.5)
                    .color(theme::TEXT_MUTED),
            );
            let search_changed = ui
                .add(
                    egui::TextEdit::singleline(&mut state.search_query)
                        .desired_width(170.0)
                        .hint_text("Şampiyon ara (örn. kaisa)"),
                )
                .changed();
            if search_changed {
                state.refilter_champions();
            }
            ui.separator();
            for role in RoleFilter::ALL {
                let active = state.role_filter == role;
                if ui
                    .selectable_label(active, egui::RichText::new(role.label_tr()).size(11.0))
                    .clicked()
                    && !active
                {
                    state.role_filter = role;
                    state.refilter_champions();
                }
            }
        });

        ui.add_space(6.0);

        // 32x32 UV-cropped Micro-Atlas champion grid
        let atlas_id = state.atlas_texture.as_ref().map(|t| t.id());
        let cols = ((center_w - 28.0) / 56.0).floor().max(4.0) as usize;

        egui::ScrollArea::vertical()
            .id_salt("champ_grid_scroll")
            .max_height(150.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut clicked_champ = None;
                egui::Grid::new("champ_atlas_grid")
                    .spacing(Vec2::new(6.0, 6.0))
                    .show(ui, |ui| {
                        for (grid_idx, &champ_idx) in
                            state.filtered_champ_indices.iter().enumerate()
                        {
                            let champ = &state.catalog.champions[champ_idx];
                            let selected = state.selected_champion_id == Some(champ.id);
                            let stroke = if selected {
                                Stroke::new(2.0_f32, theme::GOLD_BRIGHT)
                            } else {
                                Stroke::new(1.0_f32, theme::BORDER_SUBTLE)
                            };
                            let frame_resp = egui::Frame::NONE
                                .fill(if selected {
                                    theme::BG_CARD_HOVER
                                } else {
                                    theme::BG_CARD
                                })
                                .stroke(stroke)
                                .corner_radius(4.0)
                                .inner_margin(3.0)
                                .show(ui, |ui| {
                                    ui.set_width(48.0);
                                    ui.vertical_centered(|ui| {
                                        if let (Some(tex_id), Some(uv)) =
                                            (atlas_id, state.atlas_uvs.get(&champ.id))
                                        {
                                            let img = egui::Image::from_texture((
                                                tex_id,
                                                Vec2::splat(32.0),
                                            ))
                                            .uv(uv.rect)
                                            .corner_radius(3.0);
                                            ui.add(img);
                                        } else {
                                            let (rect, _) = ui.allocate_exact_size(
                                                Vec2::splat(32.0),
                                                egui::Sense::hover(),
                                            );
                                            let [r, g, b] = champ.accent_rgb;
                                            ui.painter().rect_filled(
                                                rect,
                                                3.0,
                                                Color32::from_rgb(r, g, b),
                                            );
                                            ui.painter().text(
                                                rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                champ
                                                    .name
                                                    .chars()
                                                    .take(2)
                                                    .collect::<String>()
                                                    .to_uppercase(),
                                                egui::FontId::proportional(13.0),
                                                theme::TEXT_PRIMARY,
                                            );
                                        }
                                        ui.label(egui::RichText::new(&champ.name).size(9.5).color(
                                            if selected {
                                                theme::GOLD_BRIGHT
                                            } else {
                                                theme::TEXT_PRIMARY
                                            },
                                        ));
                                    });
                                })
                                .response
                                .interact(egui::Sense::click());

                            if frame_resp.clicked() {
                                clicked_champ = Some(champ.id);
                            }

                            if (grid_idx + 1) % cols == 0 {
                                ui.end_row();
                            }
                        }
                    });
                if let Some(cid) = clicked_champ {
                    state.selected_champion_id = Some(cid);
                    state.selected_skin_id = cid * 1000;
                }
            });

        ui.add_space(6.0);

        // Hover / Ban / Lock buttons
        let (active_action_id, active_action_type) = state
            .champ_select
            .as_ref()
            .and_then(|s| s.local_active_action())
            .map(|a| (a.id, a.action_type.clone()))
            .unwrap_or((0, String::new()));
        let has_champ = state.selected_champion_id.is_some();
        let can_pick = has_champ && active_action_type.eq_ignore_ascii_case("pick");
        let can_ban = has_champ && active_action_type.eq_ignore_ascii_case("ban");
        let selected_name = state
            .selected_champion_id
            .map(|id| state.catalog.champion_name(id).to_string())
            .unwrap_or_else(|| "Seçilmedi".to_string());

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("Seçili: {selected_name}"))
                    .size(12.0)
                    .strong()
                    .color(theme::GOLD_BRIGHT),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(can_pick, theme::teal_button("Kilitle"))
                    .clicked()
                {
                    if let Some(cid) = state.selected_champion_id {
                        state.send_command(LcuCommand::ChampSelectAction {
                            action_id: active_action_id,
                            champion_id: cid,
                            completed: true,
                        });
                        if !active_action_type.eq_ignore_ascii_case("ban") {
                            state.auto_push_default_runes_for(cid);
                        }
                    }
                }
                if ui
                    .add_enabled(can_ban, theme::danger_button("Banla"))
                    .clicked()
                {
                    if let Some(cid) = state.selected_champion_id {
                        state.send_command(LcuCommand::ChampSelectAction {
                            action_id: active_action_id,
                            champion_id: cid,
                            completed: true,
                        });
                    }
                }
                if ui
                    .add_enabled(can_pick || can_ban, egui::Button::new("Hover"))
                    .clicked()
                {
                    if let Some(cid) = state.selected_champion_id {
                        state.send_command(LcuCommand::ChampSelectAction {
                            action_id: active_action_id,
                            champion_id: cid,
                            completed: false,
                        });
                    }
                }
            });
        });
    });
}

fn render_team_rail(ui: &mut egui::Ui, state: &mut AppState, is_ally: bool) {
    let title = if is_ally { "TAKIMIM" } else { "RAKİP TAKIM" };
    let title_color = if is_ally { theme::TEAL } else { theme::DANGER };
    let players: Vec<ChampSelectPlayerDto> = state
        .champ_select
        .as_ref()
        .map(|s| {
            if is_ally {
                s.my_team.clone()
            } else {
                s.their_team.clone()
            }
        })
        .unwrap_or_default();
    let local_cell = state
        .champ_select
        .as_ref()
        .map(|s| s.local_player_cell_id)
        .unwrap_or(-1);
    let trades = state
        .champ_select
        .as_ref()
        .map(|s| s.trades.clone())
        .unwrap_or_default();

    theme::card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            egui::RichText::new(title)
                .size(11.5)
                .strong()
                .color(title_color),
        );
        ui.separator();

        if players.is_empty() {
            for slot in 1..=5 {
                ui.label(
                    egui::RichText::new(format!("{slot}. Bekleniyor…"))
                        .size(11.0)
                        .color(theme::TEXT_MUTED),
                );
                ui.add_space(4.0);
            }
            return;
        }

        let mut trade_to_request = None;
        for p in &players {
            let champ_id = if p.champion_id > 0 {
                p.champion_id
            } else {
                p.champion_pick_intent
            };
            let champ_label = if champ_id > 0 {
                let name = state
                    .catalog
                    .champion_by_id(champ_id)
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| format!("#{champ_id}"));
                if p.champion_id > 0 {
                    name.to_string()
                } else {
                    format!("{name} (hover)")
                }
            } else {
                "Seçiyor…".to_string()
            };
            let is_me = is_ally && p.cell_id == local_cell;
            ui.vertical(|ui| {
                let pos = if p.assigned_position.is_empty() {
                    ""
                } else {
                    p.assigned_position.as_str()
                };
                let name_line = if is_me {
                    format!("★ {} {pos}", p.display_name)
                } else {
                    format!("{} {pos}", p.display_name)
                };
                ui.label(
                    egui::RichText::new(name_line.trim())
                        .size(10.5)
                        .color(if is_me {
                            theme::GOLD
                        } else {
                            theme::TEXT_MUTED
                        }),
                );
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(champ_label).size(11.5).strong());
                    if is_ally && !is_me {
                        if let Some(tr) = trades.iter().find(|t| {
                            t.cell_id == p.cell_id
                                && state
                                    .champ_select
                                    .as_ref()
                                    .is_some_and(|s| s.available_trade(t.id))
                        }) {
                            if ui.small_button("Takas").clicked() {
                                trade_to_request = Some(tr.id);
                            }
                        }
                    }
                });
            });
            ui.separator();
        }
        if let Some(tid) = trade_to_request {
            state.send_command(LcuCommand::RequestTrade(tid));
        }
    });
}

fn render_rune_editor(ui: &mut egui::Ui, state: &mut AppState) {
    theme::card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        // Header: Template selector + actions
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new("9-Slot Rün Düzenleyici")
                    .size(12.5)
                    .strong()
                    .color(theme::GOLD),
            );

            let tpl_names: Vec<String> = state
                .rune_editor
                .templates
                .iter()
                .map(|t| {
                    if t.is_default_for_champ {
                        format!("★ {}", t.name)
                    } else {
                        t.name.clone()
                    }
                })
                .collect();
            let current_tpl_label = tpl_names
                .get(state.rune_editor.selected_template_idx)
                .map(|s| s.as_str())
                .unwrap_or("Şablon");
            let mut load_idx = None;
            egui::ComboBox::from_id_salt("rune_tpl_combo")
                .selected_text(current_tpl_label)
                .width(145.0)
                .show_ui(ui, |ui| {
                    for (idx, label) in tpl_names.iter().enumerate() {
                        if state.is_aram()
                            && state.rune_editor.templates[idx].champion_id
                                != state.selected_champion_id
                        {
                            continue;
                        }
                        if ui
                            .selectable_value(
                                &mut state.rune_editor.selected_template_idx,
                                idx,
                                label,
                            )
                            .clicked()
                        {
                            load_idx = Some(idx);
                        }
                    }
                });
            if let Some(idx) = load_idx {
                if let Some(tpl) = state.rune_editor.templates.get(idx).cloned() {
                    state.rune_editor.load_template(&tpl);
                }
            }

            ui.add(
                egui::TextEdit::singleline(&mut state.rune_editor.template_name_input)
                    .desired_width(115.0)
                    .hint_text("Şablon adı"),
            );

            if ui.small_button("Şablon Kaydet").clicked() {
                state.rune_editor.save_current_template(
                    state.selected_champion_id,
                    Some((state.spell1_id, state.spell2_id)),
                );
                state.persist_rune_templates();
                state.toast = Some((false, "Rün şablonu yerel olarak kaydedildi.".to_string()));
            }
            if ui
                .add_enabled(
                    state.rune_editor.selected_template_idx < state.rune_editor.templates.len(),
                    egui::Button::new("Varsayılan Yap").small(),
                )
                .clicked()
            {
                if let Some(cid) = state.selected_champion_id {
                    state.rune_editor.mark_default_for_champion(cid);
                    state.persist_rune_templates();
                    state.toast = Some((
                        false,
                        format!(
                            "{} için varsayılan şablon atandı.",
                            state.catalog.champion_name(cid)
                        ),
                    ));
                } else {
                    state.toast = Some((true, "Önce bir şampiyon seçin.".to_string()));
                }
            }
            if ui.add(theme::teal_button("LCU'ya Gönder")).clicked() {
                let tpl = state.rune_editor.to_template(
                    state.selected_champion_id,
                    false,
                    Some((state.spell1_id, state.spell2_id)),
                );
                state.send_command(LcuCommand::PushRuneTemplate(tpl));
            }
        });

        ui.separator();

        // Clone trees minimally for immediate click handling without borrow conflicts
        let trees = state.catalog.rune_trees.clone();
        let shards = state.catalog.stat_shards.clone();

        ui.horizontal_top(|ui| {
            // Primary Tree (Slots 0..=3)
            ui.vertical(|ui| {
                ui.set_min_width(ui.available_width() * 0.56);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Birincil:")
                            .size(11.0)
                            .color(theme::TEXT_MUTED),
                    );
                    for tree in &trees {
                        let active = state.rune_editor.primary_style_id == tree.id;
                        if ui
                            .selectable_label(
                                active,
                                egui::RichText::new(&tree.name).size(11.0).color(if active {
                                    tree.color
                                } else {
                                    theme::TEXT_PRIMARY
                                }),
                            )
                            .clicked()
                            && !active
                        {
                            state.rune_editor.primary_style_id = tree.id;
                            state.rune_editor.selected_perk_ids[0] = tree.keystones[0].id;
                            for r in 0..3 {
                                state.rune_editor.selected_perk_ids[1 + r] = tree.rows[r][0].id;
                            }
                            if state.rune_editor.sub_style_id == tree.id {
                                if let Some(other) = trees.iter().find(|t| t.id != tree.id) {
                                    state.rune_editor.sub_style_id = other.id;
                                    state.rune_editor.selected_perk_ids[4] = other.rows[0][0].id;
                                    state.rune_editor.selected_perk_ids[5] = other.rows[1][0].id;
                                }
                            }
                        }
                    }
                });

                if let Some(primary) = trees
                    .iter()
                    .find(|t| t.id == state.rune_editor.primary_style_id)
                {
                    // Keystone row (slot 0)
                    ui.horizontal_wrapped(|ui| {
                        for perk in &primary.keystones {
                            let active = state.rune_editor.selected_perk_ids[0] == perk.id;
                            if ui
                                .selectable_label(
                                    active,
                                    egui::RichText::new(&perk.name).size(10.5).strong(),
                                )
                                .clicked()
                            {
                                state.rune_editor.selected_perk_ids[0] = perk.id;
                            }
                        }
                    });
                    // 3 Minor rows (slots 1, 2, 3)
                    for r in 0..3 {
                        ui.horizontal_wrapped(|ui| {
                            for perk in &primary.rows[r] {
                                let active = state.rune_editor.selected_perk_ids[1 + r] == perk.id;
                                if ui
                                    .selectable_label(
                                        active,
                                        egui::RichText::new(&perk.name).size(10.5),
                                    )
                                    .clicked()
                                {
                                    state.rune_editor.selected_perk_ids[1 + r] = perk.id;
                                }
                            }
                        });
                    }
                }
            });

            ui.separator();

            // Secondary Tree (Slots 4..=5) + Stat Shards (Slots 6..=8)
            ui.vertical(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("İkincil:")
                            .size(11.0)
                            .color(theme::TEXT_MUTED),
                    );
                    for tree in trees
                        .iter()
                        .filter(|t| t.id != state.rune_editor.primary_style_id)
                    {
                        let active = state.rune_editor.sub_style_id == tree.id;
                        if ui
                            .selectable_label(
                                active,
                                egui::RichText::new(&tree.name).size(11.0).color(if active {
                                    tree.color
                                } else {
                                    theme::TEXT_PRIMARY
                                }),
                            )
                            .clicked()
                            && !active
                        {
                            state.rune_editor.sub_style_id = tree.id;
                            state.rune_editor.selected_perk_ids[4] = tree.rows[0][0].id;
                            state.rune_editor.selected_perk_ids[5] = tree.rows[1][0].id;
                        }
                    }
                });

                if let Some(sub) = trees
                    .iter()
                    .find(|t| t.id == state.rune_editor.sub_style_id)
                {
                    let s1 = state.rune_editor.selected_perk_ids[4];
                    let s2 = state.rune_editor.selected_perk_ids[5];
                    for row in &sub.rows {
                        ui.horizontal_wrapped(|ui| {
                            for perk in row {
                                let active = perk.id == s1 || perk.id == s2;
                                if ui
                                    .selectable_label(
                                        active,
                                        egui::RichText::new(&perk.name).size(10.0),
                                    )
                                    .clicked()
                                    && !active
                                {
                                    // Rotate secondary picks: push old s2 into s1, new into s2
                                    state.rune_editor.selected_perk_ids[4] = s2;
                                    state.rune_editor.selected_perk_ids[5] = perk.id;
                                }
                            }
                        });
                    }
                }

                ui.add_space(3.0);
                ui.label(
                    egui::RichText::new("Özellik Parçaları:")
                        .size(10.5)
                        .color(theme::TEXT_MUTED),
                );
                for (row_idx, shard_row) in shards.iter().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        for shard in shard_row {
                            let active =
                                state.rune_editor.selected_perk_ids[6 + row_idx] == shard.id;
                            if ui
                                .selectable_label(
                                    active,
                                    egui::RichText::new(&shard.name).size(9.5),
                                )
                                .clicked()
                            {
                                state.rune_editor.selected_perk_ids[6 + row_idx] = shard.id;
                            }
                        }
                    });
                }
            });
        });
    });
}

fn render_mini_chat(ui: &mut egui::Ui, state: &mut AppState) {
    theme::card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            egui::RichText::new("SOHBET")
                .size(11.0)
                .strong()
                .color(theme::GOLD),
        );
        ui.separator();

        egui::ScrollArea::vertical()
            .id_salt("cs_chat_scroll")
            .max_height(155.0)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                if state.chat_messages.is_empty() {
                    ui.label(
                        egui::RichText::new("Henüz mesaj yok.")
                            .size(10.5)
                            .color(theme::TEXT_MUTED),
                    );
                } else {
                    for msg in &state.chat_messages {
                        ui.horizontal_wrapped(|ui| {
                            if !msg.from_summoner_name.is_empty() {
                                ui.label(
                                    egui::RichText::new(format!("{}:", msg.from_summoner_name))
                                        .size(10.5)
                                        .strong()
                                        .color(theme::TEAL),
                                );
                            }
                            ui.label(egui::RichText::new(&msg.body).size(10.5));
                        });
                    }
                }
            });

        let conv_id = state
            .champ_select
            .as_ref()
            .map(|s| s.chat_details.multi_user_chat_id.clone())
            .unwrap_or_default();

        ui.horizontal(|ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut state.chat_input)
                    .desired_width(96.0)
                    .hint_text("Mesaj…"),
            );
            let enter_hit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.small_button("Gönder").clicked() || enter_hit)
                && !state.chat_input.trim().is_empty()
            {
                let body = state.chat_input.trim().to_string();
                state.chat_input.clear();
                state.send_command(LcuCommand::SendChatMessage {
                    conversation_id: conv_id,
                    body,
                });
                resp.request_focus();
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use unslop_proto::{BenchChampionDto, ChampSelectSessionDto, GameflowPhase, QueueId};

    #[test]
    fn two_cards_are_visible_before_assignment_without_unrelated_runes() {
        let mut state = AppState::new(None, None, None);
        state.phase = GameflowPhase::ChampSelect;
        let mut session = ChampSelectSessionDto {
            queue_id: 2400,
            game_id: 123,
            allow_subset_champion_picks: true,
            my_team: vec![ChampSelectPlayerDto::default()],
            actions: vec![vec![unslop_proto::ChampSelectActionDto {
                is_in_progress: true,
                action_type: "pick".into(),
                ..Default::default()
            }]],
            ..Default::default()
        };
        state.apply_event(unslop_proto::LcuEvent::ChampSelect(Some(session.clone())));
        state.apply_event(unslop_proto::LcuEvent::AramCards(123, 0, vec![24, 157]));
        let ctx = egui::Context::default();
        let frame = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut state));
        });
        let labels: Vec<_> = frame
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    Some(text.galley.text())
                } else {
                    None
                }
            })
            .collect();
        for label in ["Şampiyonunu seç", "Jax", "Yasuo"] {
            assert!(labels.contains(&label), "{labels:?}");
        }
        assert!(!labels
            .iter()
            .any(|t| t.contains("Kai'Sa") || t.contains("Kostüm")));
        session.my_team[0].champion_id = 24;
        session.actions[0][0].completed = true;
        state.apply_event(unslop_proto::LcuEvent::ChampSelect(Some(session)));
        state.apply_event(unslop_proto::LcuEvent::AramCards(123, 0, vec![24, 157]));
        assert!(state.aram_cards.is_empty());
        assert_eq!(state.rune_editor.template_name_input, "Jax ARAM");
    }

    #[test]
    fn mayhem_draws_assignment_and_bench_instead_of_draft_controls() {
        let mut state = AppState::new(None, None, None);
        state.phase = GameflowPhase::ChampSelect;
        state.selected_queue = QueueId::from_i32(2400);
        state.champ_select = Some(ChampSelectSessionDto {
            bench_enabled: true,
            my_team: vec![ChampSelectPlayerDto {
                champion_id: 157,
                ..Default::default()
            }],
            bench_champions: vec![BenchChampionDto {
                champion_id: 24,
                ..Default::default()
            }],
            ..Default::default()
        });
        let ctx = egui::Context::default();
        let frame = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut state));
        });
        let labels: Vec<_> = frame
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    Some(text.galley.text())
                } else {
                    None
                }
            })
            .collect();
        for label in ["Şampiyonun", "Yasuo", "Yedekler", "Jax"] {
            assert!(labels.contains(&label), "{label} missing: {labels:?}");
        }
        for label in ["Ara:", "Kilitle", "Banla", "Hover", "Aatrox"] {
            assert!(!labels.contains(&label), "unexpected draft label: {label}");
        }
    }

    #[test]
    fn summoner_spells_are_filtered_by_mode() {
        // ARAM / Mayhem allows Snowball (32) & Clarity (13), excludes Smite (11) & TP (12).
        assert!(spell_allowed_for_mode(4, true));
        assert!(spell_allowed_for_mode(32, true));
        assert!(spell_allowed_for_mode(13, true));
        assert!(!spell_allowed_for_mode(11, true));
        assert!(!spell_allowed_for_mode(12, true));

        // Summoner's Rift excludes Snowball (32) & Clarity (13), allows Smite (11) & TP (12).
        assert!(spell_allowed_for_mode(4, false));
        assert!(spell_allowed_for_mode(11, false));
        assert!(spell_allowed_for_mode(12, false));
        assert!(!spell_allowed_for_mode(32, false));
        assert!(!spell_allowed_for_mode(13, false));
    }
}
