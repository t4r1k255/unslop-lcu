//! Read-only MCP stdio server. No GUI, background polling or UX lifecycle calls.
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::io::{self, BufRead, Read, Write};
use std::path::PathBuf;
use unslop_lcu::{discover_lockfile, read_lockfile_from_path, tls};
use unslop_proto::{ChampSelectSessionDto, GameflowPhase, LockfileInfo};

const TOOLS: [(&str, &str); 4] = [
    (
        "lcu_status",
        "Check whether the local League client responds.",
    ),
    (
        "gameflow_phase",
        "Read the current League client gameflow phase.",
    ),
    (
        "aram_cards",
        "Read the current player's active ARAM offer IDs.",
    ),
    (
        "game_stats",
        "Read live game statistics without the League client API.",
    ),
];

struct Bridge {
    game_only: bool,
    path: Option<PathBuf>,
    agent: ureq::Agent,
}

fn cards(data: Value) -> Option<Vec<i32>> {
    let rows = data
        .get("subsetChampionIds")
        .or_else(|| data.get("championIds"))
        .unwrap_or(&data)
        .as_array()
        .filter(|a| matches!(a.len(), 2 | 3))?;
    let mut ids = Vec::with_capacity(rows.len());
    for row in rows {
        let raw = row
            .get("championId")
            .or_else(|| row.get("id"))
            .unwrap_or(row);
        let id = i32::try_from(raw.as_i64()?).ok()?;
        if id <= 0 || ids.contains(&id) {
            return None;
        }
        ids.push(id);
    }
    Some(ids)
}

impl Bridge {
    fn tools(&self) -> impl Iterator<Item = (&'static str, &'static str)> + '_ {
        TOOLS
            .into_iter()
            .filter(|(name, _)| !self.game_only || *name == "game_stats")
    }
    fn get<T: DeserializeOwned>(&self, lock: &LockfileInfo, path: &str) -> Option<T> {
        let url = format!("{}{path}", lock.base_https_url());
        tls::ensure_loopback_url(&url).ok()?;
        let mut response = self
            .agent
            .get(&url)
            .header("Authorization", &lock.basic_auth_header())
            .call()
            .ok()?;
        if response.status().as_u16() != 200 {
            return None;
        }
        response
            .body_mut()
            .with_config()
            .limit(1024 * 1024)
            .read_json()
            .ok()
    }

    fn call(&self, name: &str) -> Result<Value, &'static str> {
        if name == "game_stats" {
            return unslop_lcu::live_game::game_stats().ok_or("Live game data unavailable");
        }
        let lock = match &self.path {
            Some(path) => read_lockfile_from_path(path).ok(),
            None => discover_lockfile(None).map(|(_, lock)| lock),
        };
        if name == "aram_cards" {
            let session: ChampSelectSessionDto = lock
                .as_ref()
                .and_then(|l| self.get(l, "/lol-champ-select/v1/session"))
                .ok_or("Champion select unavailable")?;
            if session.card_pick().is_none() {
                return Ok(json!({"championIds":[]}));
            }
            let ids = [
                "/lol-lobby-team-builder/champ-select/v1/subset-champion-list",
                "/lol-champ-select/v1/pickable-champion-ids",
            ]
            .into_iter()
            .find_map(|path| self.get(lock.as_ref()?, path).and_then(cards))
            .ok_or("Offer unavailable")?;
            return Ok(json!({"championIds":ids}));
        }
        let phase: Option<GameflowPhase> = lock
            .as_ref()
            .and_then(|l| self.get(l, "/lol-gameflow/v1/gameflow-phase"));
        if name == "lcu_status" {
            Ok(json!({"connected":phase.is_some()}))
        } else {
            phase
                .map(|p| json!({"phase":p}))
                .ok_or("League client unavailable")
        }
    }

    fn respond(&self, request: Value) -> Option<Value> {
        let id = &request["id"];
        let method = request["method"].as_str();
        if request["jsonrpc"] != "2.0" || method.is_none() {
            return Some(error(&Value::Null, -32600, "Invalid request"));
        }
        if request.get("id").is_none() {
            return None; // Notifications never execute tools.
        }
        if !id.is_string() && !id.is_number() {
            return Some(error(&Value::Null, -32600, "Invalid id"));
        }
        let params = &request["params"];
        let result = match method? {
            "initialize" => {
                let version = match params["protocolVersion"].as_str() {
                    Some(v @ ("2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25")) => v,
                    _ => "2025-06-18",
                };
                json!({"protocolVersion":version, "capabilities":{"tools":{}},
                    "serverInfo":{"name":"unslop-bridge","version":env!("CARGO_PKG_VERSION")}})
            }
            "ping" => json!({}),
            "tools/list" => {
                let tools: Vec<_> = self.tools().map(|(name, description)| json!({
                    "name":name, "description":description,
                    "inputSchema":{"type":"object","properties":{},"additionalProperties":false},
                    "annotations":{"readOnlyHint":true}
                })).collect();
                json!({"tools":tools})
            }
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or_default();
                if !self.tools().any(|(tool, _)| tool == name)
                    || params
                        .get("arguments")
                        .is_some_and(|v| !v.as_object().is_some_and(|m| m.is_empty()))
                {
                    return Some(error(id, -32602, "Unknown tool or invalid arguments"));
                }
                let call = self.call(name);
                let failed = call.is_err();
                let text = match call {
                    Ok(data) => data.to_string(),
                    Err(message) => message.to_owned(),
                };
                json!({"isError":failed,"content":[{"type":"text","text":text}]})
            }
            _ => return Some(error(id, -32601, "Method not found")),
        };
        Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let (game_only, path) = match (args.next(), args.next(), args.next()) {
        (None, None, None) => (false, None),
        (Some(flag), None, None) if flag == "--game-only" => (true, None),
        (Some(flag), Some(path), None) if flag == "--lockfile" => {
            (false, Some(PathBuf::from(path)))
        }
        _ => {
            eprintln!("Usage: unslop-bridge [--game-only | --lockfile <path>]");
            std::process::exit(2);
        }
    };
    let bridge = Bridge {
        game_only,
        path,
        agent: tls::build_loopback_agent(),
    };
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut line = Vec::new();
    const LIMIT: u64 = 64 * 1024;
    loop {
        line.clear();
        let size = input
            .by_ref()
            .take(LIMIT + 1)
            .read_until(b'\n', &mut line)?;
        if size == 0 {
            return Ok(());
        }
        let response = if size as u64 > LIMIT {
            if !line.ends_with(b"\n") {
                input.skip_until(b'\n')?;
            }
            Some(error(&Value::Null, -32600, "Request too large"))
        } else {
            match serde_json::from_slice(&line) {
                Ok(request) => bridge.respond(request),
                Err(_) => Some(error(&Value::Null, -32700, "Parse error")),
            }
        };
        if let Some(message) = response {
            writeln!(output, "{message}")?;
            output.flush()?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_exclude_full_pool_and_empty_slots() {
        assert_eq!(cards(json!({"championIds":[{"id":1},2]})), Some(vec![1, 2]));
        for data in [
            json!([1, 2, 3, 4]),
            json!([0, 1]),
            json!([2, 2]),
            json!([1, null]),
        ] {
            assert_eq!(cards(data), None);
        }
    }

    #[test]
    fn game_only_rejects_lcu_tools() {
        let bridge = Bridge {
            game_only: true,
            path: None,
            agent: tls::build_loopback_agent(),
        };
        assert_eq!(
            bridge.tools().map(|(name, _)| name).collect::<Vec<_>>(),
            ["game_stats"]
        );
        let req =
            json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"lcu_status"}});
        assert_eq!(bridge.respond(req).unwrap()["error"]["code"], -32602);
    }

    #[test]
    fn disconnected_status_and_restricted_methods() {
        let bridge = Bridge {
            game_only: false,
            path: Some(PathBuf::from("")),
            agent: tls::build_loopback_agent(),
        };
        let mut req = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        assert!(bridge.respond(req.clone()).is_none());
        req["id"] = json!(1);
        req["method"] = json!("tools/call");
        req["params"] = json!({"name":"lcu_status","arguments":{}});
        let response = bridge.respond(req.clone()).unwrap();
        assert_eq!(
            response["result"]["content"][0]["text"],
            r#"{"connected":false}"#
        );
        req["params"]["arguments"] = json!({"url":"http://invalid"});
        assert_eq!(bridge.respond(req).unwrap()["error"]["code"], -32602);
    }
}
