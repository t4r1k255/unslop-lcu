use std::path::PathBuf;
use std::time::Duration;

use mock_lcu::{MockLcuConfig, MockLcuServer};
use unslop_proto::GameflowPhase;

fn main() {
    let mut lockfile_path = PathBuf::from("/tmp/unslop-mock.lockfile");
    let mut port: u16 = 0;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--lockfile" => {
                if let Some(val) = args.next() {
                    lockfile_path = PathBuf::from(val);
                } else {
                    eprintln!("error: --lockfile requires a path argument");
                    std::process::exit(2);
                }
            }
            "--port" => {
                if let Some(val) = args.next() {
                    match val.parse::<u16>() {
                        Ok(p) => port = p,
                        Err(_) => {
                            eprintln!("error: invalid port '{val}'");
                            std::process::exit(2);
                        }
                    }
                } else {
                    eprintln!("error: --port requires a numeric argument");
                    std::process::exit(2);
                }
            }
            "-h" | "--help" => {
                println!("Usage: mock-lcu [--lockfile <path>] [--port <port>]");
                return;
            }
            other => {
                eprintln!("warning: ignoring unknown argument '{other}'");
            }
        }
    }

    let cfg = MockLcuConfig {
        lockfile_path,
        port,
        auto_login_delay_ms: 0,
        initial_phase: GameflowPhase::Lobby,
    };

    let server = match MockLcuServer::start(cfg) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("mock-lcu failed to start: {e}");
            std::process::exit(1);
        }
    };

    println!(
        "mock-lcu listening on https://127.0.0.1:{} (lockfile: {})",
        server.lockfile().port,
        server.lockfile_path().display()
    );
    println!("Press Ctrl+C to stop.");

    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}
