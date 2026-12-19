//! Post-game views:
//! - `PreEndOfGame`: quick Honor buttons + [Takdiri Geç]
//! - `EndOfGame`: 10-player compact KDA/Damage/Gold/CS scoreboard table + [Tekrar Oyna]

use eframe::egui::{self, Vec2};
use unslop_proto::{GameflowPhase, HonorSubmitDto, LcuCommand};

use crate::state::AppState;
use crate::theme;

const HONOR_CATEGORIES: [(&str, &str); 3] = [
    ("COOL", "Sakin Kaldı"),
    ("SHOTCALLER", "İyi Liderlik"),
    ("HEART", "GG <3"),
];

pub fn show(ui: &mut egui::Ui, state: &mut AppState) {
    if state.phase == GameflowPhase::PreEndOfGame {
        show_honor(ui, state);
    } else {
        show_scoreboard(ui, state);
    }
}

fn show_honor(ui: &mut egui::Ui, state: &mut AppState) {
    ui.vertical_centered(|ui| {
        ui.add_space(40.0);
        theme::gold_card_frame().show(ui, |ui| {
            ui.set_max_width(640.0);
            ui.label(
                egui::RichText::new("Takım Arkadaşını Takdir Et")
                    .size(17.0)
                    .strong()
                    .color(theme::GOLD_BRIGHT),
            );
            ui.add_space(6.0);

            // Category selector
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Kategori:")
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
                for (code, label) in HONOR_CATEGORIES {
                    let active = state.honor_category == code;
                    if ui
                        .selectable_label(active, egui::RichText::new(label).strong())
                        .clicked()
                    {
                        state.honor_category = code.to_string();
                    }
                }
            });

            ui.add_space(12.0);

            if state.honor_submitted {
                theme::pill_badge(
                    ui,
                    "Takdir gönderildi — maç sonu tablosu yükleniyor…",
                    theme::SUCCESS,
                    theme::BG_PANEL,
                );
            } else if let Some(ballot) = state.honor_ballot.clone() {
                ui.horizontal_wrapped(|ui| {
                    for p in &ballot.eligible_players {
                        theme::card_frame().show(ui, |ui| {
                            ui.set_width(135.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    egui::RichText::new(&p.champion_name)
                                        .size(13.0)
                                        .strong()
                                        .color(theme::GOLD),
                                );
                                ui.label(egui::RichText::new(&p.summoner_name).size(11.5));
                                ui.add_space(6.0);
                                if ui.add(theme::teal_button("Takdir Et")).clicked() {
                                    state.honor_submitted = true;
                                    state.send_command(LcuCommand::SubmitHonor(HonorSubmitDto {
                                        game_id: ballot.game_id,
                                        honor_category: state.honor_category.clone(),
                                        summoner_id: p.summoner_id,
                                        puuid: p.puuid.clone(),
                                    }));
                                }
                            });
                        });
                    }
                });
            } else {
                ui.label(
                    egui::RichText::new("Takdir edilebilir oyuncu verisi bekleniyor…")
                        .color(theme::TEXT_MUTED),
                );
            }

            ui.add_space(16.0);
            if ui
                .add_sized(Vec2::new(150.0, 32.0), egui::Button::new("Takdiri Geç"))
                .clicked()
            {
                state.send_command(LcuCommand::SkipHonor);
            }
        });
    });
}

fn show_scoreboard(ui: &mut egui::Ui, state: &mut AppState) {
    ui.horizontal(|ui| {
        if let Some(ref eog) = state.end_of_game {
            let mins = eog.game_length / 60;
            let secs = eog.game_length % 60;
            ui.label(
                egui::RichText::new(format!(
                    "MAÇ SONU  •  {}  •  {mins}:{secs:02}",
                    eog.game_mode
                ))
                .size(16.0)
                .strong()
                .color(theme::GOLD_BRIGHT),
            );
        } else {
            ui.label(
                egui::RichText::new("MAÇ SONU")
                    .size(16.0)
                    .strong()
                    .color(theme::GOLD_BRIGHT),
            );
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_sized(Vec2::new(145.0, 34.0), theme::teal_button("Tekrar Oyna"))
                .clicked()
            {
                state.send_command(LcuCommand::PlayAgain);
            }
        });
    });

    ui.add_space(8.0);

    egui::ScrollArea::vertical()
        .id_salt("eog_scroll")
        .show(ui, |ui| {
            if let Some(ref eog) = state.end_of_game {
                for team in &eog.teams {
                    let (team_title, team_color) = if team.is_winning_team {
                        ("ZAFER", theme::SUCCESS)
                    } else {
                        ("BOZGUN", theme::DANGER)
                    };
                    theme::card_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            egui::RichText::new(format!(
                                "{team_title} (Takım {})",
                                team.team_id
                            ))
                            .size(13.0)
                            .strong()
                            .color(team_color),
                        );
                        ui.add_space(4.0);

                        egui::Grid::new(format!("eog_team_{}", team.team_id))
                            .num_columns(6)
                            .spacing(Vec2::new(18.0, 5.0))
                            .striped(true)
                            .show(ui, |ui| {
                                ui.label(egui::RichText::new("Sihirdar").strong().color(theme::GOLD));
                                ui.label(egui::RichText::new("Şampiyon").strong().color(theme::GOLD));
                                ui.label(egui::RichText::new("K / D / A").strong().color(theme::GOLD));
                                ui.label(egui::RichText::new("Hasar").strong().color(theme::GOLD));
                                ui.label(egui::RichText::new("Altın").strong().color(theme::GOLD));
                                ui.label(egui::RichText::new("CS").strong().color(theme::GOLD));
                                ui.end_row();

                                for p in &team.players {
                                    ui.label(&p.summoner_name);
                                    ui.label(&p.champion_name);
                                    ui.label(format!("{} / {} / {}", p.kills, p.deaths, p.assists));
                                    ui.label(format!("{}", p.total_damage_to_champions));
                                    ui.label(format!("{}", p.gold_earned));
                                    ui.label(format!("{}", p.minions_killed));
                                    ui.end_row();
                                }
                            });
                    });
                    ui.add_space(8.0);
                }
            } else {
                theme::card_frame().show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Maç sonu istatistikleri bekleniyor…")
                            .color(theme::TEXT_MUTED),
                    );
                });
            }
        });
}
