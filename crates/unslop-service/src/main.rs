use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use unslop_service::{QueueScenario, ServiceConfig, ServiceServer};

fn main() {
    let mut lockfile_path = PathBuf::from("/tmp/unslop-service.lockfile");
    let mut state_path: Option<PathBuf> = None;
    let mut port: u16 = 0;
    let mut scenario = QueueScenario::Aram;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--lockfile" => {
                if let Some(p) = args.next() {
                    lockfile_path = PathBuf::from(p);
                }
            }
            "--state" => {
                if let Some(p) = args.next() {
                    state_path = Some(PathBuf::from(p));
                }
            }
            "--port" => {
                if let Some(p) = args.next() {
                    if let Ok(parsed) = p.parse::<u16>() {
                        port = parsed;
                    }
                }
            }
            "--scenario" => {
                if let Some(s) = args.next() {
                    scenario = QueueScenario::from_cli(&s).unwrap_or_else(|| {
                        eprintln!("invalid --scenario '{s}', expected aram|mayhem");
                        std::process::exit(2);
                    });
                }
            }
            _ => {}
        }
    }

    let server = ServiceServer::start(ServiceConfig {
        lockfile_path,
        state_path,
        port,
        scenario,
    })
    .unwrap_or_else(|err| {
        eprintln!("unslop-service failed to start: {err}");
        std::process::exit(1);
    });

    println!(
        "unslop-service listening on 127.0.0.1:{} (instance={}, lockfile={})",
        server.lockfile().port,
        server.instance_id(),
        server.lockfile_path().display()
    );

    loop {
        thread::sleep(Duration::from_secs(3600));
    }
}
