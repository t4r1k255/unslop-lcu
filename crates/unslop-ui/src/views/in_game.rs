//! Zero-resource `InProgress` sleep screen.
//!
//! While a match is running, `AppState::atlas_texture` is dropped to `None`
//! and zero continuous repaints are scheduled (`0 FPS` idle).

use eframe::egui;
use unslop_proto::GameflowPhase;

use crate::state::AppState;
use crate::theme;

pub fn show(ui: &mut egui::Ui, state: &AppState) {
    ui.vertical_centered(|ui| {
        ui.add_space(90.0);
        theme::gold_card_frame().show(ui, |ui| {
            ui.set_max_width(480.0);
            ui.vertical_centered(|ui| {
                ui.add_space(8.0);
                let title = match state.phase {
                    GameflowPhase::GameStart => "Oyun Başlıyor…",
                    GameflowPhase::Reconnect => "Oyuna Yeniden Bağlanın",
                    _ => "Maç Devam Ediyor — Sıfır Kaynak Uyku Modu",
                };
                ui.label(
                    egui::RichText::new(title)
                        .size(18.0)
                        .strong()
                        .color(theme::GOLD_BRIGHT),
                );
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(
                        "GPU Micro-Atlas dokusu serbest bırakıldı ve arayüz 0 FPS uyku moduna geçti.\n\
                         Maç bittiğinde ekran otomatik olarak uyanacaktır.",
                    )
                    .size(12.5)
                    .color(theme::TEXT_MUTED),
                );
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    ui.add_space(70.0);
                    let atlas_status = if state.atlas_texture.is_none() {
                        "Atlas GPU: Serbest (0 MB)"
                    } else {
                        "Atlas GPU: Yüklü"
                    };
                    theme::pill_badge(ui, atlas_status, theme::SUCCESS, theme::BG_PANEL);
                    theme::pill_badge(ui, "Yenileme: 0 FPS", theme::TEAL, theme::BG_PANEL);
                });
                ui.add_space(10.0);
            });
        });
    });
}
