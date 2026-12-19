//! Filesystem-only League Client lockfile discovery.
//!
//! Strictly zero process inspection (`OpenProcess`, `sysinfo`, memory reading,
//! or command-line scraping). Reads only from disk paths.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;
use unslop_proto::{LockfileInfo, ProtoError};

/// Errors encountered while reading or parsing a lockfile on disk.
#[derive(Debug, Error)]
pub enum DiscoveryError {
    #[error("failed to read lockfile at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid lockfile content at {path}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: ProtoError,
    },
}

/// Partial schema for `%PROGRAMDATA%\Riot Games\RiotClientInstalls.json`.
#[derive(Debug, Default, Deserialize)]
struct RiotClientInstalls {
    #[serde(default)]
    associated_client: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    rc_default: Option<String>,
    #[serde(default)]
    rc_live: Option<String>,
}

/// Parse `product_install_full_path` from Riot's `product_settings.yaml` using
/// a minimal zero-dependency line parser.
pub fn parse_product_settings_yaml(content: &str) -> Option<PathBuf> {
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if key.trim() != "product_install_full_path" {
            continue;
        }
        let trimmed = value
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    None
}

/// Parse potential League of Legends install directories from
/// `RiotClientInstalls.json`.
pub fn parse_riot_client_installs_json(content: &str) -> Vec<PathBuf> {
    let Ok(parsed) = serde_json::from_str::<RiotClientInstalls>(content) else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    for key in parsed.associated_client.keys() {
        let p = Path::new(key);
        if !key.trim().is_empty() {
            dirs.push(p.to_path_buf());
        }
    }
    // Sometimes values or rc_live/rc_default sit adjacent to the install root.
    for val in [parsed.rc_live, parsed.rc_default].into_iter().flatten() {
        let path = Path::new(&val);
        if let Some(riot_dir) = path.parent().and_then(|p| p.parent()) {
            let league = riot_dir.join("League of Legends");
            if !dirs.contains(&league) {
                dirs.push(league);
            }
        }
    }
    dirs
}

/// Build an ordered list of candidate `lockfile` paths using filesystem-only
/// sources:
/// 1. Explicit CLI override (`--lockfile <path>`).
/// 2. `%PROGRAMDATA%\Riot Games\Metadata\league_of_legends.live\league_of_legends.live.product_settings.yaml`.
/// 3. `%PROGRAMDATA%\Riot Games\RiotClientInstalls.json`.
/// 4. Common install roots (`C:\Riot Games\League of Legends\lockfile`, etc.).
pub fn candidate_lockfile_paths(cli_override: Option<&Path>) -> Vec<PathBuf> {
    let mut candidates = Vec::new();

    if let Some(override_path) = cli_override {
        candidates.push(override_path.to_path_buf());
    }

    if let Ok(program_data) = std::env::var("PROGRAMDATA") {
        let base = PathBuf::from(program_data).join("Riot Games");

        let product_settings = base
            .join("Metadata")
            .join("league_of_legends.live")
            .join("league_of_legends.live.product_settings.yaml");
        if let Ok(yaml) = fs::read_to_string(&product_settings) {
            if let Some(install_dir) = parse_product_settings_yaml(&yaml) {
                push_unique(&mut candidates, install_dir.join("lockfile"));
            }
        }

        let installs_json = base.join("RiotClientInstalls.json");
        if let Ok(json) = fs::read_to_string(&installs_json) {
            for install_dir in parse_riot_client_installs_json(&json) {
                push_unique(&mut candidates, install_dir.join("lockfile"));
            }
        }
    }

    // Standard Windows drive install roots.
    for root in [
        r"C:\Riot Games\League of Legends\lockfile",
        r"D:\Riot Games\League of Legends\lockfile",
        r"E:\Riot Games\League of Legends\lockfile",
        r"F:\Riot Games\League of Legends\lockfile",
    ] {
        push_unique(&mut candidates, PathBuf::from(root));
    }

    candidates
}

fn push_unique(list: &mut Vec<PathBuf>, path: PathBuf) {
    if !list.iter().any(|existing| existing == &path) {
        list.push(path);
    }
}

/// Read and parse a lockfile from the given filesystem path.
pub fn read_lockfile_from_path(path: &Path) -> Result<LockfileInfo, DiscoveryError> {
    let raw = fs::read_to_string(path).map_err(|source| DiscoveryError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    LockfileInfo::parse(&raw).map_err(|source| DiscoveryError::Parse {
        path: path.to_path_buf(),
        source,
    })
}

/// Search candidate lockfile paths in priority order and return the first valid
/// lockfile found on disk.
pub fn discover_lockfile(cli_override: Option<&Path>) -> Option<(PathBuf, LockfileInfo)> {
    for path in candidate_lockfile_paths(cli_override) {
        if !path.is_file() {
            continue;
        }
        if let Ok(info) = read_lockfile_from_path(&path) {
            return Some((path, info));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_file(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time went backwards")
            .as_nanos();
        std::env::temp_dir().join(format!("unslop_lcu_test_{name}_{nanos}"))
    }

    #[test]
    fn parse_product_settings_quoted_and_unquoted() {
        let quoted = r#"
# comment
product_install_full_path: "C:/Riot Games/League of Legends"
product_install_root: "C:/Riot Games"
"#;
        assert_eq!(
            parse_product_settings_yaml(quoted),
            Some(PathBuf::from("C:/Riot Games/League of Legends"))
        );

        let unquoted = "product_install_full_path: D:\\Games\\League of Legends\n";
        assert_eq!(
            parse_product_settings_yaml(unquoted),
            Some(PathBuf::from(r"D:\Games\League of Legends"))
        );

        let missing = "other_key: value\n";
        assert_eq!(parse_product_settings_yaml(missing), None);
    }

    #[test]
    fn parse_riot_client_installs_extracts_associated_client() {
        let json = r#"{
            "associated_client": {
                "C:/Riot Games/League of Legends/": "C:/Riot Games/Riot Client/RiotClientServices.exe"
            },
            "rc_default": "C:/Riot Games/Riot Client/RiotClientServices.exe"
        }"#;
        let dirs = parse_riot_client_installs_json(json);
        assert!(dirs.contains(&PathBuf::from("C:/Riot Games/League of Legends/")));
    }

    #[test]
    fn cli_override_is_first_candidate_and_discovered() {
        let temp_path = unique_temp_file("lockfile");
        fs::write(&temp_path, "LeagueClient:4242:29999:secret_tok:https\n")
            .expect("write temp lockfile");

        let candidates = candidate_lockfile_paths(Some(&temp_path));
        assert_eq!(candidates.first().map(PathBuf::as_path), Some(temp_path.as_path()));

        let (found_path, info) =
            discover_lockfile(Some(&temp_path)).expect("discover temp lockfile");
        assert_eq!(found_path, temp_path);
        assert_eq!(info.pid, 4242);
        assert_eq!(info.port, 29999);
        assert_eq!(info.token, "secret_tok");

        let _ = fs::remove_file(&temp_path);
    }

    #[test]
    fn invalid_lockfile_returns_parse_error() {
        let temp_path = unique_temp_file("bad_lockfile");
        fs::write(&temp_path, "not-a-valid-lockfile").expect("write bad lockfile");

        let err = read_lockfile_from_path(&temp_path).expect_err("must fail parse");
        assert!(matches!(err, DiscoveryError::Parse { .. }));

        let _ = fs::remove_file(&temp_path);
    }
}
