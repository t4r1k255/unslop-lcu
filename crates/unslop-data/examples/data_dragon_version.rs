//! Print the newest version listed by the public Data Dragon API.

use std::process::ExitCode;

fn main() -> ExitCode {
    match unslop_data::fetch_latest_patch() {
        Ok(version) => {
            println!("{version}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Data Dragon version lookup failed: {error}");
            ExitCode::FAILURE
        }
    }
}
