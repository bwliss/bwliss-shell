// SPDX-License-Identifier: MPL-2.0

extern crate self as bwliss_shell;
pub mod apps;
pub mod render;
pub use glint::design;
pub mod display;
pub mod dock;
pub mod effects;
pub mod emoji;
pub mod env_fonts;
pub mod gif;
pub use bwliss_core::ipc;
pub use bwliss_core::kit;
pub use glint::icons;
pub mod keybind_store;
pub mod launcher;
pub mod shell_prefs;
pub use configure_system::defaults;
pub use configure_system::health;
pub use configure_system::keybinds;
pub use configure_system::matugen;
pub use configure_system::preferences;
pub use configure_system::prefs_schema;
pub use glint::motion;
pub mod status;
pub use glint::theme;
pub use glint::typography;
pub mod desktop_icons;
pub mod wallpaper;
pub mod workspaces;
pub use configure_system::look;
pub use glint::shapes;
pub mod media_art;
pub mod notify;
pub mod widget_paint;
pub mod widgets;
pub use bwliss_screenshot::screenshot;
pub use systematics::tray;

mod anr_ui;
mod clock_dialog;
#[allow(dead_code)]
mod control_centre;
#[allow(dead_code)]
mod idle;
mod loading;
#[allow(dead_code)]
mod lockscreen;
#[allow(dead_code)]
mod media_dialog;
#[allow(dead_code)]
mod notify_ui;
mod onboarding;
mod osd;
#[allow(dead_code)]
mod overview;
mod part;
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

const HELP: &str = "\
bwliss-shell — a native Wayland shell for KitWM

usage:
  bwliss-shell                 run the bar and Configure System
  bwliss-shell --onboarding    launch with the first-run onboarding screen
  bwliss-shell --part <name>   run one part only (used by Separate processes)
  bwliss-shell --check-renderer  select the hardware Vulkan adapter and exit
  bwliss-shell --version       print the version
  bwliss-shell --help          show this help

Configure System is controlled with bwlissctl (for example
`bwlissctl settings open`, `toggle`, `close`, `show bar`).";

pub fn run_cli() -> Result<(), Box<dyn std::error::Error>> {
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
        Some("--onboarding") => run(true),
        Some("--part") => {
            let part = args
                .get(1)
                .and_then(|name| part::Part::from_name(name))
                .ok_or("`--part` needs the name of a shell part")?;
            part::become_part(part);
            wayland::run_with_onboarding(onboarding_requested())
        }
        Some(other) => Err(format!("unknown argument `{other}` (try --help)").into()),
        None => run(onboarding_requested()),
    }
}

fn onboarding_requested() -> bool {
    std::env::var_os("BWLISS_ONBOARDING")
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

/// Runs the shell in this process, or as separate ones when that is switched on.
fn run(onboarding: bool) -> Result<(), Box<dyn std::error::Error>> {
    if part::wanted() {
        return Ok(part::supervise(onboarding)?);
    }
    wayland::run_with_onboarding(onboarding)
}

/// Signal an embedded shell loop to exit cleanly.
#[no_mangle]
pub extern "C" fn bwliss_shell_request_exit() {
    wayland::request_exit();
}

/// Run bwliss-shell inside the compositor process, optionally sharing its VkDevice.
#[no_mangle]
pub extern "C" fn bwliss_shell_run_embedded(
    vk: *const glint::shared_vk::SharedVulkanDesc,
    force_onboarding: bool,
) -> i32 {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let shared = (!vk.is_null()).then(|| unsafe { *vk });
        wayland::run_with_shared_vulkan(force_onboarding, shared.as_ref())
    }));
    match result {
        Ok(Ok(())) => 0,
        Ok(Err(err)) => {
            atomical::log_error!("bwliss (embedded): {err}");
            1
        }
        Err(_) => {
            atomical::log_error!("bwliss (embedded): panicked");
            2
        }
    }
}
