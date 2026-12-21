use mock_lcu::{MockLcuConfig, MockLcuServer};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use unslop_proto::GameflowPhase;

#[test]
fn bridge_tracks_connection_and_cards_without_mutating_ux() {
    let path = std::env::temp_dir().join(format!("unslop_bridge_{}.lockfile", std::process::id()));
    let mut child = Command::new(env!("CARGO_BIN_EXE_unslop-bridge"))
        .arg("--lockfile")
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    writeln!(input, r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2025-06-18"}}}}"#).unwrap();
    let init: Value = serde_json::from_str(&output.next().unwrap().unwrap()).unwrap();
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    writeln!(
        input,
        r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#
    )
    .unwrap();
    let mut call = |id: u32, name: &str| -> Value {
        let req = json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":{}}});
        writeln!(input, "{req}").unwrap();
        let res: Value = serde_json::from_str(&output.next().unwrap().unwrap()).unwrap();
        assert_eq!(res["id"], id);
        assert_eq!(res["result"]["isError"], false, "{res}");
        serde_json::from_str(res["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    assert_eq!(call(2, "lcu_status"), json!({"connected":false}));
    let server = MockLcuServer::start(MockLcuConfig {
        lockfile_path: path,
        ..Default::default()
    })
    .unwrap();
    assert_eq!(call(3, "lcu_status"), json!({"connected":true}));
    server.set_phase(GameflowPhase::ChampSelect);
    server.offer_aram_cards();
    assert_eq!(call(4, "gameflow_phase"), json!({"phase":"ChampSelect"}));
    assert_eq!(call(5, "aram_cards"), json!({"championIds":[63,223,164]}));
    drop(input);
    assert!(child.wait().unwrap().success());
    assert_eq!(server.ux_kill_count(), 0);
    assert_eq!(server.ux_launch_count(), 0);
    assert!(!server.quit_called());
}
