#![windows_subsystem = "windows"]

#[path = "../crates/desktop/src/splash.rs"]
mod splash;

use std::{path::PathBuf, time::Duration};

fn main() {
    let mut state_file: Option<PathBuf> = None;
    let mut owner_pid: Option<u32> = None;
    let mut initial_stage = "正在启动斐常有数…".to_owned();
    let mut timeout_ms: u64 = 45_000;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--state-file" => {
                if let Some(p) = args.next() {
                    state_file = Some(PathBuf::from(p));
                }
            }
            "--owner-pid" => {
                if let Some(v) = args.next().and_then(|s| s.parse::<u32>().ok()) {
                    owner_pid = Some(v);
                }
            }
            "--stage" => {
                if let Some(s) = args.next() {
                    initial_stage = s;
                }
            }
            "--timeout-ms" => {
                if let Some(v) = args.next().and_then(|s| s.parse::<u64>().ok()) {
                    timeout_ms = v.clamp(1_000, 180_000);
                }
            }
            _ => {}
        }
    }

    splash::run_splash_loop(splash::SplashLoopOptions {
        initial_stage,
        shared_stage: None,
        state_file,
        owner_pid,
        max_lifetime: Duration::from_millis(timeout_ms),
        hwnd_slot: None,
        closed_flag: None,
    });
}
