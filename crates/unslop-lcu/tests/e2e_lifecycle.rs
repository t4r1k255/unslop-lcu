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

    let lcu = LcuHandle::start_mock(lockfile_path.clone(), Arc::new(|| {}));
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
                p.name == UNSLOP_RUNE_PAGE_NAME
                    && p.selected_perk_ids == tpl.selected_perk_ids.to_vec()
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
    assert!(
        !server.quit_called(),
        "quit endpoint MUST NOT be called in InProgress"
    );

    // 6. PreEndOfGame honor -> EndOfGame stats -> PlayAgain.
    server.set_phase(GameflowPhase::PreEndOfGame);
    lcu.send(LcuCommand::SubmitHonor(HonorSubmitDto {
        game_id: 1001,
        honor_category: "HEART".to_string(),
        summoner_id: 102,
        puuid: "ally-puuid-1".to_string(),
    }));
    assert!(
        wait_until(Duration::from_secs(3), || server.submitted_honors().len()
            == 1),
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

#[test]
fn mock_connection_waits_for_its_own_lockfile_and_ignores_path_changes() {
    let path = unique_lockfile_path("mock-isolated");
    let other = MockLcuServer::start(MockLcuConfig {
        lockfile_path: unique_lockfile_path("mock-other"),
        port: 0,
        ..MockLcuConfig::default()
    })
    .expect("other synthetic server");
    std::fs::write(&path, "LeagueClient:1:1:invalid:https").expect("synthetic non-mock file");
    let lcu = LcuHandle::start_mock(path.clone(), Arc::new(|| {}));
    let rx = lcu.events();
    assert!(
        recv_matching(rx, Duration::from_secs(2), |ev| {
            matches!(ev, LcuEvent::Disconnected(msg) if msg.starts_with("Mock LCU"))
        })
        .is_some()
    );

    let server = MockLcuServer::start(MockLcuConfig {
        lockfile_path: path,
        port: 0,
        ..MockLcuConfig::default()
    })
    .expect("selected synthetic server");
    let connected = recv_matching(rx, Duration::from_secs(3), |ev| {
        matches!(ev, LcuEvent::Connected(_))
    });
    assert!(
        matches!(connected, Some(LcuEvent::Connected(info)) if info.port == server.lockfile().port)
    );

    lcu.send(LcuCommand::SetLockfilePath(Some(
        other.lockfile_path().to_path_buf(),
    )));
    assert!(
        recv_matching(rx, Duration::from_secs(2), |ev| {
            matches!(ev, LcuEvent::Disconnected(_) | LcuEvent::Connected(_))
        })
        .is_none(),
        "mock connection changed after a path override"
    );

    server.shutdown();
    assert!(
        recv_matching(rx, Duration::from_secs(3), |ev| {
            matches!(ev, LcuEvent::Disconnected(msg) if msg.starts_with("Mock LCU"))
        })
        .is_some(),
        "worker did not wait for the mock file after disconnect"
    );
    let restarted = MockLcuServer::start(MockLcuConfig {
        lockfile_path: server.lockfile_path().to_path_buf(),
        port: 0,
        ..MockLcuConfig::default()
    })
    .expect("restart selected synthetic server");
    let connected = recv_matching(rx, Duration::from_secs(3), |ev| {
        matches!(ev, LcuEvent::Connected(_))
    });
    assert!(
        matches!(connected, Some(LcuEvent::Connected(info)) if info.port == restarted.lockfile().port)
    );
}

#[test]
fn live_queue_ids_ux_feedback_and_external_decline() {
    let server = MockLcuServer::start(MockLcuConfig {
        lockfile_path: unique_lockfile_path("queues"),
        port: 0,
        auto_login_delay_ms: 150,
        initial_phase: GameflowPhase::Lobby,
    })
    .unwrap();
    let lcu = LcuHandle::start_mock(server.lockfile_path().to_owned(), Arc::new(|| {}));
    let rx = lcu.events();
    let timeout = Duration::from_secs(5);
    assert!(
        recv_matching(rx, timeout, |ev| matches!(ev, LcuEvent::Queues(qs)
        if qs.iter().map(|q| q.id).collect::<Vec<_>>() == [420,450,2400]))
        .is_some()
    );
    assert!(recv_matching(rx, timeout, |ev| matches!(
        ev,
        LcuEvent::UxState(unslop_proto::UxState::Quit)
    ))
    .is_some());
    lcu.send(LcuCommand::CreateLobby(QueueId::from_i32(2400)));
    assert!(recv_matching(rx, timeout, |ev| matches!(ev,
        LcuEvent::Lobby(Some(l)) if l.game_config.queue_id == 2400))
    .is_some());
    server.set_phase(GameflowPhase::ReadyCheck);
    assert!(recv_matching(rx, timeout, |ev| matches!(ev,
        LcuEvent::ReadyCheck(Some(rc)) if rc.pending()))
    .is_some());
    server.decline_silently();
    lcu.send(LcuCommand::AcceptReadyCheck);
    assert!(recv_matching(rx, timeout, |ev| matches!(ev,
        LcuEvent::ReadyCheck(Some(rc)) if rc.player_response == "Declined"))
    .is_some());
}

#[test]
fn matchmaking_clock_and_aram_swaps_follow_live_session() {
    let server = MockLcuServer::start(MockLcuConfig {
        lockfile_path: unique_lockfile_path("aram"),
        port: 0,
        auto_login_delay_ms: 100,
        initial_phase: GameflowPhase::Lobby,
    })
    .unwrap();
    let lcu = LcuHandle::start_mock(server.lockfile_path().to_owned(), Arc::new(|| {}));
    let rx = lcu.events();
    let timeout = Duration::from_secs(5);
    assert!(recv_matching(rx, timeout, |ev| matches!(ev,
        LcuEvent::Champions(cs) if cs.len() == 2 && cs[0].name == "Brand"))
    .is_some());
    assert!(wait_until(timeout, || server.ux_kill_count() == 1));
    lcu.send(LcuCommand::CreateLobby(QueueId::from_i32(2400)));
    lcu.send(LcuCommand::StartSearch);
    assert!(recv_matching(rx, timeout, |ev| matches!(ev,
        LcuEvent::SearchState(Some(s)) if s.time_in_queue > 0.0 && s.estimated_queue_time == 120.0))
    .is_some());
    server.set_phase(GameflowPhase::ReadyCheck);
    assert!(wait_until(timeout, || server.ux_kill_count() == 2));
    server.set_phase(GameflowPhase::ChampSelect);
    assert!(wait_until(timeout, || server.ux_kill_count() == 3));
    lcu.send(LcuCommand::BenchSwap(157));
    assert!(recv_matching(rx, timeout, |ev| matches!(ev,
        LcuEvent::ChampSelect(Some(s)) if s.local_player().is_some_and(|p| p.champion_id == 157)
        && !s.can_swap_bench(157) && !s.can_swap_bench(0)))
    .is_some());
    lcu.send(LcuCommand::BenchSwap(157));
    assert!(recv_matching(rx, timeout, |ev| matches!(ev,
        LcuEvent::Toast { is_error: true, message } if message.contains("artık")))
    .is_some());
    lcu.send(LcuCommand::RequestTrade(10));
    assert!(recv_matching(rx, timeout, |ev| matches!(ev,
        LcuEvent::ChampSelect(Some(s)) if s.trades.iter().any(|t| t.state == "SENT")))
    .is_some());
}

#[test]
fn ready_check_closes_after_startup_and_accept_does_not_rearm_it() {
    let server = MockLcuServer::start(MockLcuConfig {
        lockfile_path: unique_lockfile_path("accepted-ux"),
        auto_login_delay_ms: 100,
        ..Default::default()
    }).unwrap();
    let lcu = LcuHandle::start_mock(server.lockfile_path().to_owned(), Arc::new(|| {}));
    let timeout = Duration::from_secs(5);
    assert!(wait_until(timeout, || server.ux_kill_count() == 1));
    let start = Instant::now();
    server.set_phase(GameflowPhase::ReadyCheck);
    assert!(wait_until(timeout, || server.ux_kill_count() == 2));
    assert!(start.elapsed() >= Duration::from_millis(320));
    assert!(server.ux_killed());
    lcu.send(LcuCommand::AcceptReadyCheck);
    assert!(recv_matching(lcu.events(), timeout, |ev| matches!(ev,
        LcuEvent::ReadyCheck(Some(rc)) if rc.player_response == "Accepted"))
    .is_some());
    std::thread::sleep(Duration::from_millis(950));
    assert_eq!(server.ux_kill_count(), 2);
    assert!(!server.quit_called());
}

#[test]
fn leaving_ready_check_and_manual_launch_cancel_scheduled_closes() {
    let server = MockLcuServer::start(MockLcuConfig {
        lockfile_path: unique_lockfile_path("ux-watch"),
        auto_login_delay_ms: 100,
        ..Default::default()
    }).unwrap();
    let lcu = LcuHandle::start_mock(server.lockfile_path().to_owned(), Arc::new(|| {}));
    let timeout = Duration::from_secs(5);
    assert!(wait_until(timeout, || server.ux_kill_count() == 1));
    let wait_phase = |phase| {
        server.set_phase(phase);
        assert!(recv_matching(lcu.events(), timeout, |ev| matches!(ev,
            LcuEvent::GameflowPhase(p) if *p == phase))
        .is_some());
    };
    wait_phase(GameflowPhase::ReadyCheck);
    wait_phase(GameflowPhase::Lobby);
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(server.ux_kill_count(), 1);

    wait_phase(GameflowPhase::ChampSelect);
    lcu.send(LcuCommand::LaunchUx);
    assert!(wait_until(timeout, || server.ux_launch_count() == 1));
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(server.ux_kill_count(), 1);
    assert!(!server.ux_killed());
}

#[test]
fn champ_select_closes_at_start_and_once_after_the_ban_pick_timer() {
    let server = MockLcuServer::start(MockLcuConfig {
        lockfile_path: unique_lockfile_path("ux-ban-pick"),
        auto_login_delay_ms: 100,
        ..Default::default()
    }).unwrap();
    let lcu = LcuHandle::start_mock(server.lockfile_path().to_owned(), Arc::new(|| {}));
    let timeout = Duration::from_secs(5);
    assert!(wait_until(timeout, || server.ux_kill_count() == 1));
    let start = Instant::now();
    server.set_phase(GameflowPhase::ChampSelect);
    assert!(wait_until(timeout, || server.ux_kill_count() == 2));
    assert!(start.elapsed() >= Duration::from_millis(320));
    // Simulate the UI reopening silently just before the five-second reminder.
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(server.ux_kill_count(), 2);
    server.reopen_ux(false);
    assert!(wait_until(Duration::from_secs(8), || server.ux_kill_count() == 3));
    assert!(start.elapsed() >= Duration::from_millis(5320));
    assert!(server.ux_killed());
    drop(lcu);
}

#[test]
fn initial_aram_cards_allow_only_an_offered_pick() {
    let server = MockLcuServer::start(MockLcuConfig {
        lockfile_path: unique_lockfile_path("cards"),
        port: 0,
        auto_login_delay_ms: 100,
        initial_phase: GameflowPhase::Lobby,
    })
    .unwrap();
    let lcu = LcuHandle::start_mock(server.lockfile_path().to_owned(), Arc::new(|| {}));
    let rx = lcu.events();
    let timeout = Duration::from_secs(5);
    assert!(wait_until(timeout, || server.ux_kill_count() == 1));
    server.set_phase(GameflowPhase::ChampSelect);
    server.offer_aram_cards();
    assert!(recv_matching(rx, timeout, |ev| matches!(ev,
        LcuEvent::ChampSelect(Some(s)) if s.card_pick() == Some((99001, 0))))
    .is_some());
    lcu.send(LcuCommand::RefreshCards(99001, 0));
    assert!(recv_matching(rx, timeout, |ev| matches!(ev,
        LcuEvent::AramCards(99001, 0, ids) if ids == &[63,223,164]))
    .is_some());
    let pick = |champion_id| LcuCommand::PickCard {
        game_id: 99001,
        action_id: 0,
        champion_id,
    };
    lcu.send(pick(145));
    assert!(recv_matching(rx, timeout, |ev| matches!(ev,
        LcuEvent::Toast { is_error: true, message } if message.contains("Kart artık")))
    .is_some());
    lcu.send(pick(164));
    assert!(recv_matching(rx, timeout, |ev| matches!(ev,
        LcuEvent::ChampSelect(Some(s)) if s.card_pick().is_none()
        && s.local_player().unwrap().champion_id == 164))
    .is_some());
    lcu.send(pick(223));
    assert!(recv_matching(rx, timeout, |ev| matches!(ev,
        LcuEvent::Toast { is_error: true, message } if message.contains("sona erdi")))
    .is_some());
}
