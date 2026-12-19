use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use mock_lcu::{MockLcuConfig, MockLcuServer};
use unslop_lcu::LcuHandle;
use unslop_proto::{
    ExitAction, GameflowPhase, HonorSubmitDto, LcuCommand, LcuEvent, QueueId, RuneTemplate,
    UNSLOP_RUNE_PAGE_NAME,
};

fn unique_lockfile_path(label: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "unslop_e2e_{label}_{}_{nanos}.lockfile",
        std::process::id()
    ))
}

fn wait_until(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if pred() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    pred()
}

fn recv_matching<F>(rx: &Receiver<LcuEvent>, timeout: Duration, mut pred: F) -> Option<LcuEvent>
where
    F: FnMut(&LcuEvent) -> bool,
{
    let deadline = Instant::now() + timeout;
    loop {
        let now = Instant::now();
        if now >= deadline {
            return None;
        }
        let rem = deadline - now;
        match rx.recv_timeout(rem.min(Duration::from_millis(50))) {
            Ok(ev) => {
                if pred(&ev) {
                    return Some(ev);
                }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue,
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return None,
        }
    }
}

#[test]
fn full_lcu_lifecycle_over_tls_and_wamp() {
    let lockfile_path = unique_lockfile_path("lifecycle");
    let server = MockLcuServer::start(MockLcuConfig {
        lockfile_path: lockfile_path.clone(),
        port: 0,
        auto_login_delay_ms: 150,
        initial_phase: GameflowPhase::Lobby,
    })
    .expect("start mock-lcu server");

    let lcu = LcuHandle::start(Some(lockfile_path.clone()), Arc::new(|| {}));
    let rx = lcu.events();

    // 1. Wait for auto-login SUCCEEDED to gate and trigger automatic kill-ux.
    assert!(
        wait_until(Duration::from_secs(4), || server.ux_killed()),
        "expected auto kill-ux after login SUCCEEDED"
    );
    assert_eq!(server.ux_kill_count(), 1);

    // 2. Lobby -> invite -> start matchmaking search.
    lcu.send(LcuCommand::CreateLobby(QueueId::SoloDuo));
    lcu.send(LcuCommand::InviteFriend(42));
    lcu.send(LcuCommand::StartSearch);
    assert!(
        recv_matching(rx, Duration::from_secs(3), |ev| {
            matches!(ev, LcuEvent::GameflowPhase(GameflowPhase::Matchmaking))
        })
        .is_some(),
        "expected GameflowPhase::Matchmaking event"
    );

    // 3. Opt-in Auto-Accept accepts ReadyCheck automatically.
    lcu.send(LcuCommand::SetAutoAccept(true));
    std::thread::sleep(Duration::from_millis(50));
    server.set_phase(GameflowPhase::ReadyCheck);
    assert!(
        recv_matching(rx, Duration::from_secs(3), |ev| {
            matches!(
                ev,
                LcuEvent::ReadyCheck(Some(rc)) if rc.player_response.eq_ignore_ascii_case("Accepted")
            )
        })
        .is_some(),
        "expected auto-accepted ReadyCheck event"
    );

    // 4. ChampSelect: hover/lock + rune template PUT into [Unslop] page + chat.
    server.set_phase(GameflowPhase::ChampSelect);
    assert!(
        recv_matching(rx, Duration::from_secs(3), |ev| {
            matches!(ev, LcuEvent::GameflowPhase(GameflowPhase::ChampSelect))
        })
        .is_some(),
        "expected GameflowPhase::ChampSelect event"
    );

    let tpl = RuneTemplate {
        name: "Kai'Sa E2E".to_string(),
        champion_id: Some(145),
        is_default_for_champ: true,
        primary_style_id: 8100,
        sub_style_id: 8000,
        selected_perk_ids: [9923, 8139, 8137, 8135, 9111, 9104, 5005, 5008, 5011],
        preferred_spells: Some((4, 21)),
    };
    lcu.send(LcuCommand::PushRuneTemplate(tpl.clone()));
    lcu.send(LcuCommand::ChampSelectAction {
        action_id: 1,
        champion_id: 145,
        completed: true,
    });
    lcu.send(LcuCommand::SendChatMessage {
        conversation_id: "champ-select-1".to_string(),
        body: "glhf!".to_string(),
    });

    assert!(
        wait_until(Duration::from_secs(3), || {
            server.perk_pages().iter().any(|p| {
                p.name == UNSLOP_RUNE_PAGE_NAME && p.selected_perk_ids == tpl.selected_perk_ids.to_vec()
            })
        }),
        "expected [Unslop] rune page updated in mock-lcu: {:?}",
        server.perk_pages()
    );

    // 5. InProgress: QuitLeagueCompletely must be blocked by quit lock.
    server.set_phase(GameflowPhase::InProgress);
    assert!(
        recv_matching(rx, Duration::from_secs(3), |ev| {
            matches!(ev, LcuEvent::GameflowPhase(GameflowPhase::InProgress))
        })
        .is_some(),
        "expected GameflowPhase::InProgress event"
    );

    lcu.send(LcuCommand::ExecuteExit(ExitAction::QuitLeagueCompletely));
    assert!(
        recv_matching(rx, Duration::from_secs(3), |ev| {
            matches!(ev, LcuEvent::Toast { is_error: true, .. })
        })
        .is_some(),
        "expected error toast when attempting quit during InProgress"
    );
    assert!(!server.quit_called(), "quit endpoint MUST NOT be called in InProgress");

    // 6. PreEndOfGame honor -> EndOfGame stats -> PlayAgain.
    server.set_phase(GameflowPhase::PreEndOfGame);
    lcu.send(LcuCommand::SubmitHonor(HonorSubmitDto {
        game_id: 1001,
        honor_category: "HEART".to_string(),
        summoner_id: 102,
        puuid: "ally-puuid-1".to_string(),
    }));
    assert!(
        wait_until(Duration::from_secs(3), || server.submitted_honors().len() == 1),
        "expected submitted honor recorded on mock-lcu"
    );

    server.set_phase(GameflowPhase::EndOfGame);
    assert!(
        recv_matching(rx, Duration::from_secs(3), |ev| {
            matches!(ev, LcuEvent::EndOfGame(Some(_)))
        })
        .is_some(),
        "expected EndOfGame stats event"
    );

    lcu.send(LcuCommand::PlayAgain);
    assert!(
        recv_matching(rx, Duration::from_secs(3), |ev| {
            matches!(ev, LcuEvent::GameflowPhase(GameflowPhase::Lobby))
        })
        .is_some(),
        "expected Lobby phase after PlayAgain"
    );

    // 7. Safe exit RestoreUxAndExit fires launch-ux.
    lcu.send(LcuCommand::ExecuteExit(ExitAction::RestoreUxAndExit));
    assert!(
        recv_matching(rx, Duration::from_secs(3), |ev| {
            matches!(ev, LcuEvent::ExitCompleted(ExitAction::RestoreUxAndExit))
        })
        .is_some(),
        "expected ExitCompleted(RestoreUxAndExit)"
    );
    assert!(server.ux_launch_count() >= 1);
    assert!(!server.ux_killed());

    drop(lcu);
    server.shutdown();
    let _ = std::fs::remove_file(&lockfile_path);
}
