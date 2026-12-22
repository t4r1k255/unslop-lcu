use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use unslop_lcu::tls::build_loopback_agent;
use unslop_lcu::LcuHandle;
use unslop_proto::{
    GameflowPhase, LcuCommand, LcuEvent, QueueId, ServiceSnapshotEnvelope,
};
use unslop_service::{QueueScenario, ServiceConfig, ServiceServer};

fn unique_temp_path(label: &str, ext: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "unslop_svc_{label}_{}_{nanos}.{ext}",
        std::process::id()
    ))
}

fn recv_matching<F>(rx: &Receiver<LcuEvent>, timeout: Duration, mut pred: F) -> Option<LcuEvent>
where
    F: FnMut(&LcuEvent) -> bool,
{
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let rem = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(rem.min(Duration::from_millis(50))) {
            Ok(ev) if pred(&ev) => return Some(ev),
            Ok(_) | Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue,
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return None,
        }
    }
    None
}

fn post_json_status(server: &ServiceServer, path: &str, body: &serde_json::Value) -> u16 {
    let agent = build_loopback_agent();
    let url = format!("{}{}", server.lockfile().base_https_url(), path);
    agent
        .post(&url)
        .header("Authorization", &server.lockfile().basic_auth_header())
        .send_json(body)
        .expect("POST request")
        .status()
        .as_u16()
}

fn patch_json_status(server: &ServiceServer, path: &str, body: &serde_json::Value) -> u16 {
    let agent = build_loopback_agent();
    let url = format!("{}{}", server.lockfile().base_https_url(), path);
    agent
        .patch(&url)
        .header("Authorization", &server.lockfile().basic_auth_header())
        .send_json(body)
        .expect("PATCH request")
        .status()
        .as_u16()
}

fn get_snapshot(server: &ServiceServer) -> ServiceSnapshotEnvelope {
    let agent = build_loopback_agent();
    let url = format!("{}/unslop-service/v1/snapshot", server.lockfile().base_https_url());
    agent
        .get(&url)
        .header("Authorization", &server.lockfile().basic_auth_header())
        .call()
        .expect("GET snapshot")
        .body_mut()
        .read_json::<ServiceSnapshotEnvelope>()
        .expect("parse snapshot")
}

#[test]
fn normal_aram_450_acceptance_flow() {
    let lockfile = unique_temp_path("aram450", "lockfile");
    let server = ServiceServer::start(ServiceConfig {
        lockfile_path: lockfile.clone(),
        state_path: None,
        port: 0,
        scenario: QueueScenario::Aram,
    })
    .expect("start service");

    let handle = LcuHandle::start_service(lockfile.clone(), Arc::new(|| {}));
    let rx = handle.events();

    assert!(recv_matching(rx, Duration::from_secs(3), |ev| {
        matches!(ev, LcuEvent::ServiceSnapshot(s) if s.instance_id == server.instance_id())
    })
    .is_some());

    // Lobby -> search -> cancel -> search
    handle.send(LcuCommand::CreateLobby(QueueId::Aram));
    assert!(recv_matching(rx, Duration::from_secs(3), |ev| {
        matches!(ev, LcuEvent::Lobby(Some(l)) if l.game_config.queue_id == 450)
    })
    .is_some());

    handle.send(LcuCommand::StartSearch);
    assert!(recv_matching(rx, Duration::from_secs(3), |ev| {
        matches!(ev, LcuEvent::GameflowPhase(GameflowPhase::Matchmaking))
    })
    .is_some());

    handle.send(LcuCommand::CancelSearch);
    assert!(recv_matching(rx, Duration::from_secs(3), |ev| {
        matches!(ev, LcuEvent::GameflowPhase(GameflowPhase::Lobby))
    })
    .is_some());

    handle.send(LcuCommand::StartSearch);
    assert!(recv_matching(rx, Duration::from_secs(3), |ev| {
        matches!(ev, LcuEvent::GameflowPhase(GameflowPhase::Matchmaking))
    })
    .is_some());

    // ReadyCheck arrives within 2s without polling.
    let rc_start = Instant::now();
    server.set_phase(GameflowPhase::ReadyCheck);
    assert!(recv_matching(rx, Duration::from_secs(2), |ev| {
        matches!(ev, LcuEvent::ReadyCheck(Some(_)))
    })
    .is_some());
    assert!(rc_start.elapsed() < Duration::from_secs(2));

    // User accepts manually -> ChampSelect with assigned champ + bench (no Mayhem cards).
    handle.send(LcuCommand::AcceptReadyCheck);
    assert!(recv_matching(rx, Duration::from_secs(3), |ev| {
        matches!(ev, LcuEvent::ChampSelect(Some(cs)) if cs.bench_enabled && cs.local_player().is_some_and(|p| p.champion_id == 22))
    })
    .is_some());

    let snap = get_snapshot(&server);
    assert!(snap.state.aram_cards.is_none());

    // Invalid bench swap returns 400.
    let bad = post_json_status(&server, "/lol-champ-select/v1/session/bench/swap/9999", &serde_json::json!({}));
    assert_eq!(bad, 400);

    // Valid bench swap updates local champion to 145 (Kai'Sa).
    let ok = post_json_status(&server, "/lol-champ-select/v1/session/bench/swap/145", &serde_json::json!({}));
    assert_eq!(ok, 200);
    let snap2 = get_snapshot(&server);
    let cs = snap2.state.champ_select.expect("champ select");
    assert_eq!(cs.local_player().unwrap().champion_id, 145);

    // Advance to GameStart.
    assert_eq!(server.advance_phase(), GameflowPhase::GameStart);
    assert!(recv_matching(rx, Duration::from_secs(3), |ev| {
        matches!(ev, LcuEvent::GameflowPhase(GameflowPhase::GameStart))
    })
    .is_some());

    drop(handle);
    server.shutdown();
}

#[test]
fn aram_mayhem_2400_card_validation_and_flow() {
    let lockfile = unique_temp_path("mayhem2400", "lockfile");
    let server = ServiceServer::start(ServiceConfig {
        lockfile_path: lockfile.clone(),
        state_path: None,
        port: 0,
        scenario: QueueScenario::Mayhem,
    })
    .expect("start service");

    assert_eq!(post_json_status(&server, "/lol-lobby/v2/lobby", &serde_json::json!({ "queueId": 2400 })), 200);
    server.set_phase(GameflowPhase::ReadyCheck);
    assert_eq!(post_json_status(&server, "/lol-matchmaking/v1/ready-check/accept", &serde_json::json!({})), 200);

    let snap = get_snapshot(&server);
    let (_, _, cards) = snap.state.aram_cards.expect("mayhem cards");
    assert!(cards.len() >= 2 && cards.len() <= 3);

    // Invalid card rejected with 400 without mutating champion assignment.
    let bad = patch_json_status(
        &server,
        "/lol-champ-select/v1/session/actions/1",
        &serde_json::json!({ "championId": 9999 }),
    );
    assert_eq!(bad, 400);
    assert_eq!(get_snapshot(&server).state.champ_select.unwrap().local_player().unwrap().champion_id, 0);

    // Valid card pick accepted and locks local champion.
    let chosen = cards[0];
    let ok = patch_json_status(
        &server,
        "/lol-champ-select/v1/session/actions/1",
        &serde_json::json!({ "championId": chosen }),
    );
    assert_eq!(ok, 200);
    assert_eq!(get_snapshot(&server).state.champ_select.unwrap().local_player().unwrap().champion_id, chosen);

    assert_eq!(server.advance_phase(), GameflowPhase::GameStart);
    server.shutdown();
}

#[test]
fn restart_persists_state_without_replaying_actions() {
    let lockfile = unique_temp_path("restart", "lockfile");
    let state_path = unique_temp_path("restart", "json");

    // Start, enter ReadyCheck, then stop before accepting.
    {
        let server = ServiceServer::start(ServiceConfig {
            lockfile_path: lockfile.clone(),
            state_path: Some(state_path.clone()),
            port: 0,
            scenario: QueueScenario::Mayhem,
        })
        .expect("start server 1");
        assert_eq!(post_json_status(&server, "/lol-lobby/v2/lobby", &serde_json::json!({ "queueId": 2400 })), 200);
        server.set_phase(GameflowPhase::ReadyCheck);
        let id1 = server.instance_id().to_string();
        server.shutdown();
        assert!(!id1.is_empty());
    }

    // Restart with same state file: new instance_id, ReadyCheck still pending (NOT auto-accepted).
    let server2 = ServiceServer::start(ServiceConfig {
        lockfile_path: lockfile.clone(),
        state_path: Some(state_path.clone()),
        port: 0,
        scenario: QueueScenario::Mayhem,
    })
    .expect("start server 2");

    let snap = get_snapshot(&server2);
    assert_eq!(snap.state.phase, GameflowPhase::ReadyCheck);
    assert_eq!(
        snap.state.ready_check.unwrap().player_response,
        "None",
        "reboot must never replay accept"
    );

    server2.shutdown();
    let _ = std::fs::remove_file(&state_path);
}

#[test]
fn stale_instance_ignored_and_revision_regression_resyncs_snapshot() {
    let lockfile = unique_temp_path("resync", "lockfile");
    let server = ServiceServer::start(ServiceConfig {
        lockfile_path: lockfile.clone(),
        state_path: None,
        port: 0,
        scenario: QueueScenario::Aram,
    })
    .expect("start service");

    let handle = LcuHandle::start_service(lockfile.clone(), Arc::new(|| {}));
    let rx = handle.events();

    assert!(recv_matching(rx, Duration::from_secs(3), |ev| {
        matches!(ev, LcuEvent::ServiceSnapshot(_))
    })
    .is_some());

    server.set_phase(GameflowPhase::Lobby);
    assert!(recv_matching(rx, Duration::from_secs(3), |ev| {
        matches!(ev, LcuEvent::GameflowPhase(GameflowPhase::Lobby))
    })
    .is_some());

    // 1. Stale event from a previous instance_id must be ignored completely.
    server.inject_wamp_event_for_test(
        "/lol-gameflow/v1/gameflow-phase",
        serde_json::json!("TerminatedInError"),
        "old-stale-instance",
        999,
    );
    assert!(recv_matching(rx, Duration::from_millis(250), |ev| {
        matches!(ev, LcuEvent::GameflowPhase(GameflowPhase::TerminatedInError))
    })
    .is_none());

    // 2. Advance revision so regression is strictly lower.
    let active_inst = server.instance_id().to_string();
    server.set_phase(GameflowPhase::Matchmaking);
    assert!(recv_matching(rx, Duration::from_secs(3), |ev| {
        matches!(ev, LcuEvent::GameflowPhase(GameflowPhase::Matchmaking))
    })
    .is_some());

    // Same instance_id with lower revision triggers defensive fresh ServiceSnapshot!
    server.inject_wamp_event_for_test(
        "/lol-gameflow/v1/gameflow-phase",
        serde_json::json!("None"),
        &active_inst,
        1,
    );
    assert!(
        recv_matching(rx, Duration::from_secs(3), |ev| {
            matches!(ev, LcuEvent::ServiceSnapshot(s) if s.instance_id == active_inst && s.state.phase == GameflowPhase::Matchmaking)
        })
        .is_some(),
        "expected defensive fresh ServiceSnapshot on revision regression"
    );

    drop(handle);
    server.shutdown();
}
