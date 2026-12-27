// SPDX-License-Identifier: MPL-2.0
//! Bwliss shell: native Wayland bar and Configure System window.

mod anr_ui;
mod clock_dialog;
#[allow(dead_code)]
mod control_centre;
#[allow(dead_code)]
mod idle;
mod loading;
mod onboarding;
use bwliss_shell::render;
#[allow(dead_code)]
mod lockscreen;
#[allow(dead_code)]
mod media_dialog;
#[allow(dead_code)]
mod notify_ui;
mod osd;
#[allow(dead_code)]
mod overview;
#[allow(dead_code)]
mod polkit;
#[allow(dead_code)]
mod polkit_ui;
mod screenshot_view;
#[allow(dead_code)]
mod session;
#[allow(dead_code)]
mod switcher;
#[allow(dead_code)]
mod tray_ui;
mod wayland;
mod widget_layer;

use std::process::ExitCode;

const HELP: &str = "\
bwliss-shell — a native Wayland shell for KitWM

usage:
  bwliss-shell                 run the bar and Configure System
  bwliss-shell --onboarding    launch with the first-run onboarding screen
  bwliss-shell --check-renderer  select the hardware Vulkan adapter and exit
  bwliss-shell --version       print the version
  bwliss-shell --help          show this help

Configure System is controlled with bwlissctl (for example
`bwlissctl settings open`, `toggle`, `close`, `show bar`).";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            atomical::log_error!("bwliss: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--help" | "-h") => {
            println!("{HELP}");
            Ok(())
        }
        Some("--version" | "-V") => {
            println!("bwliss-shell {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("--check-renderer") => {
            render::Renderer::new()?;
            atomical::log_prod!("bwliss: hardware Vulkan adapter accepted");
            Ok(())
        }
        Some("--onboarding") => wayland::run_with_onboarding(true),
        Some(other) => Err(format!("unknown argument `{other}` (try --help)").into()),
        None => {
            let env_onboard = std::env::var_os("BWLISS_ONBOARDING")
                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
            wayland::run_with_onboarding(env_onboard)
        }
    }
}
