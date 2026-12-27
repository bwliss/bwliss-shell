// SPDX-License-Identifier: MPL-2.0
//! Shell entry points for the standalone Files application.

use super::*;

pub(super) const APP_ID: &str = "net.buwryy.BwlissFiles";
pub(super) const DESKTOP_ID: &str = "net.buwryy.BwlissFiles.desktop";

pub(super) fn add_launcher_entry(index: &mut AppIndex) {
    index.entries.retain(|entry| {
        entry.id != DESKTOP_ID && !entry.id.eq_ignore_ascii_case("lucid.lumen.desktop")
    });
    index.entries.push(bwliss_shell::apps::DesktopEntry {
        id: DESKTOP_ID.into(),
        name: "Files".into(),
        comment: "Browse folders and open files".into(),
        icon: "net.buwryy.BwlissFiles".into(),
        exec: vec!["bwliss-files".into()],
        terminal: false,
        path: PathBuf::new(),
        try_exec: None,
        categories: vec!["FileManager".into()],
        keywords: vec!["Folders".into()],
    });
    *index = AppIndex::from_entries(std::mem::take(&mut index.entries));
}

impl App {
    #[allow(dead_code)]
    pub(super) fn preload_files(&mut self) {
        let sibling = std::env::current_exe()
            .ok()
            .map(|p| p.with_file_name("bwliss-files"));
        let binary = sibling
            .as_deref()
            .filter(|p| p.is_file())
            .unwrap_or(Path::new("bwliss-files"));
        if let Ok(child) = ProcessCommand::new(binary)
            .arg("--preload")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            self.launched_children.push(child);
        }
    }

    pub(super) fn open_files(&mut self) -> Result<(), String> {
        if bwliss_shell::ipc::send_files(&Command::FilesOpen).is_ok() {
            return Ok(());
        }
        let sibling = std::env::current_exe()
            .ok()
            .map(|p| p.with_file_name("bwliss-files"));
        let binary = sibling
            .as_deref()
            .filter(|p| p.is_file())
            .unwrap_or(Path::new("bwliss-files"));
        let child = ProcessCommand::new(binary)
            .stdin(Stdio::null())
            .spawn()
            .map_err(|err| format!("could not start bwliss-files: {err}"))?;
        self.launched_children.push(child);
        Ok(())
    }
}
