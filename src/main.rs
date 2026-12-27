// SPDX-License-Identifier: MPL-2.0
//! Bwliss shell: native Wayland bar and Configure System window.

use std::process::ExitCode;

fn main() -> ExitCode {
    match bwliss_shell::run_cli() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            atomical::log_error!("bwliss: {err}");
            ExitCode::FAILURE
        }
    }
}
