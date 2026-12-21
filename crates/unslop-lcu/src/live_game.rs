//! Read-only Riot Live Client Data. No lockfile, LCU credentials or player data.
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stats {
    game_mode: String,
    game_time: f64,
    map_name: String,
    map_number: u32,
}

fn project(bytes: &[u8]) -> Option<Value> {
    let stats: Stats = serde_json::from_slice(bytes).ok()?;
    Some(json!({
        "gameMode": stats.game_mode,
        "gameTime": stats.game_time,
        "mapName": stats.map_name,
        "mapNumber": stats.map_number,
    }))
}

pub fn game_stats() -> Option<Value> {
    let mut response = crate::tls::build_loopback_agent()
        .get("https://127.0.0.1:2999/liveclientdata/gamestats")
        .call()
        .ok()?;
    if response.status().as_u16() != 200 {
        return None;
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(8192)
        .read_to_vec()
        .ok()?;
    project(&bytes)
}

#[test]
fn projects_only_game_fields() {
    let stats = project(
        br#"{"gameMode":"ARAM","gameTime":34.5,"mapName":"Map12","mapNumber":12,"extra":"omit"}"#,
    )
    .unwrap();
    assert_eq!(
        stats,
        json!({"gameMode":"ARAM","gameTime":34.5,"mapName":"Map12","mapNumber":12})
    );
    assert!(project(br#"{"gameTime":0}"#).is_none());
}
