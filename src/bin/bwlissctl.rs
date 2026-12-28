// SPDX-License-Identifier: MPL-2.0
//! `bwlissctl`: send one canonical command to the running Bwliss.

use std::env;
use std::ffi::OsString;
use std::process::ExitCode;

use bwliss_shell::ipc::{self, Command};

const USAGE: &str = "usage: bwlissctl settings toggle|open|close|show <page> | bwlissctl launcher toggle|open|close|clipboard | bwlissctl emoji toggle|open [emoji|kaomoji|gifs]|close | bwlissctl wallpaper next|prev | bwlissctl screenshot | bwlissctl files open|close | bwlissctl overview toggle|close | bwlissctl session toggle|open|close | bwlissctl switcher next|prev | bwlissctl lock|unlock | bwlissctl clock [today|calendar|timer|stopwatch|world] | bwlissctl notifications toggle|open|close";

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Help,
    Send(Command),
}

fn main() -> ExitCode {
    match parse_args(env::args_os().skip(1)) {
        Ok(Action::Help) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Action::Send(command)) => match send(&command) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                atomical::log_error!("bwlissctl: {err}");
                ExitCode::from(1)
            }
        },
        Err(message) => {
            atomical::log_error!("bwlissctl: {message}");
            atomical::log_prod!("bwlissctl: {USAGE}");
            ExitCode::from(2)
        }
    }
}

fn send(command: &Command) -> std::io::Result<()> {
    match command {
        Command::FilesClose => ipc::send_files(command),
        Command::FilesOpen => ipc::send_files(command).or_else(|_| {
            let sibling = env::current_exe()?.with_file_name("bwliss-files");
            let bin = if sibling.is_file() {
                sibling
            } else {
                "bwliss-files".into()
            };
            std::process::Command::new(bin).spawn().map(|_| ())
        }),
        _ => ipc::send(command),
    }
}

fn parse_args<I>(args: I) -> Result<Action, String>
where
    I: IntoIterator<Item = OsString>,
{
    let args: Vec<OsString> = args.into_iter().collect();

    if args.len() == 1 {
        if let Some(arg) = args[0].to_str() {
            if matches!(arg, "-h" | "--help" | "help") {
                return Ok(Action::Help);
            }
        }
    }

    match args.first().and_then(|arg| arg.to_str()) {
        Some("launcher") => {
            if args.len() != 2 {
                return Err(
                    "`launcher` takes one action: toggle, open, close or clipboard".to_owned(),
                );
            }
            let command = match args[1].to_str() {
                Some("toggle") => Command::LauncherToggle,
                Some("open") => Command::LauncherOpen,
                Some("close") => Command::LauncherClose,
                Some("clipboard") => Command::LauncherClipboard,
                Some(action) => {
                    return Err(format!(
                        "unknown launcher action `{}`",
                        action.escape_debug()
                    ))
                }
                None => return Err("action must be valid UTF-8".to_owned()),
            };
            return Ok(Action::Send(command));
        }
        Some("emoji") => {
            if args.len() == 3 && args[1].to_str() == Some("open") {
                let tab = args[2]
                    .to_str()
                    .ok_or_else(|| "emoji tab must be valid UTF-8".to_owned())?;
                if !matches!(tab, "emoji" | "kaomoji" | "gifs") {
                    return Err(format!(
                        "unknown emoji tab `{}` (expected emoji, kaomoji or gifs)",
                        tab.escape_debug()
                    ));
                }
                let command = Command::EmojiOpenTab(tab.to_owned());
                command
                    .encode()
                    .map_err(|_| "invalid emoji tab name".to_owned())?;
                return Ok(Action::Send(command));
            }
            if args.len() != 2 {
                return Err(
                    "`emoji` takes toggle, close, or open [emoji|kaomoji|gifs]".to_owned(),
                );
            }
            let command = match args[1].to_str() {
                Some("toggle") => Command::EmojiToggle,
                Some("open") => Command::EmojiOpen,
                Some("close") => Command::EmojiClose,
                Some(action) => {
                    return Err(format!("unknown emoji action `{}`", action.escape_debug()))
                }
                None => return Err("action must be valid UTF-8".to_owned()),
            };
            return Ok(Action::Send(command));
        }
        Some("wallpaper") => {
            if args.len() != 2 {
                return Err("`wallpaper` takes one action: next or prev".to_owned());
            }
            let command = match args[1].to_str() {
                Some("next") => Command::WallpaperNext,
                Some("prev") => Command::WallpaperPrev,
                Some(action) => {
                    return Err(format!(
                        "unknown wallpaper action `{}`",
                        action.escape_debug()
                    ))
                }
                None => return Err("action must be valid UTF-8".to_owned()),
            };
            return Ok(Action::Send(command));
        }
        Some("files") => {
            return match (args.len(), args.get(1).and_then(|s| s.to_str())) {
                (2, Some("open")) => Ok(Action::Send(Command::FilesOpen)),
                (2, Some("close")) => Ok(Action::Send(Command::FilesClose)),
                _ => Err("`files` takes one action: open or close".to_owned()),
            }
        }
        Some("screenshot") => {
            return match (args.len(), args.get(1).and_then(|s| s.to_str())) {
                (1, None) | (2, Some("region")) => Ok(Action::Send(Command::Screenshot)),
                (2, Some("text")) => Ok(Action::Send(Command::ScreenshotText)),
                (2, Some("color") | Some("colour")) => Ok(Action::Send(Command::ScreenshotColor)),
                (2, Some("record") | Some("video")) => Ok(Action::Send(Command::ScreenshotRecord)),
                _ => Err("`screenshot` takes no arguments, or one of: region, text, color, record".to_owned()),
            };
        }
        Some("overview") => {
            return match (args.len(), args.get(1).and_then(|s| s.to_str())) {
                (2, Some("toggle")) => Ok(Action::Send(Command::OverviewToggle)),
                (2, Some("close")) => Ok(Action::Send(Command::OverviewClose)),
                _ => Err("`overview` takes one action: toggle or close".to_owned()),
            };
        }
        Some("session") => {
            return match (args.len(), args.get(1).and_then(|s| s.to_str())) {
                (2, Some("toggle")) => Ok(Action::Send(Command::SessionToggle)),
                (2, Some("open")) => Ok(Action::Send(Command::SessionOpen)),
                (2, Some("close")) => Ok(Action::Send(Command::SessionClose)),
                _ => Err("`session` takes one action: toggle, open or close".to_owned()),
            };
        }
        Some("switcher") => {
            return match (args.len(), args.get(1).and_then(|s| s.to_str())) {
                (2, Some("next")) => Ok(Action::Send(Command::SwitcherNext)),
                (2, Some("prev")) => Ok(Action::Send(Command::SwitcherPrev)),
                _ => Err("`switcher` takes one action: next or prev".to_owned()),
            };
        }
        Some("clock") => {
            if args.len() == 2 && args[1].to_str() == Some("close") {
                return Ok(Action::Send(Command::ClockClose));
            }
            if args.len() == 2 && args[1].to_str() == Some("toggle") {
                return Ok(Action::Send(Command::ClockToggle));
            }
            let tab =
                match (args.len(), args.get(1).and_then(|s| s.to_str())) {
                    (1, _) => "today",
                    (2, Some(tab)) => tab,
                    _ => return Err(
                        "`clock` takes zero or one tab: today, calendar, timer, stopwatch or world"
                            .to_owned(),
                    ),
                };
            let command = Command::ClockOpen(tab.to_owned());
            command
                .encode()
                .map_err(|_| "clock tab must be a lowercase slug (a-z, 0-9, - or _)".to_owned())?;
            return Ok(Action::Send(command));
        }
        Some("notifications") => {
            return match (args.len(), args.get(1).and_then(|s| s.to_str())) {
                (2, Some("toggle")) => Ok(Action::Send(Command::NotificationsToggle)),
                (2, Some("open")) => Ok(Action::Send(Command::NotificationsOpen)),
                (2, Some("close")) => Ok(Action::Send(Command::NotificationsClose)),
                _ => Err("`notifications` takes one action: toggle, open or close".to_owned()),
            }
        }
        Some("lock") => {
            if args.len() != 1 {
                return Err("`lock` takes no arguments".to_owned());
            }
            return Ok(Action::Send(Command::Lock));
        }
        Some("unlock") => {
            if args.len() != 1 {
                return Err("`unlock` takes no arguments".to_owned());
            }
            return Ok(Action::Send(Command::Unlock));
        }
        _ => {}
    }

    if args.is_empty() || args[0].to_str() != Some("settings") {
        return Err(
            "expected `settings <action>`, `files <action>`, `launcher <action>`, `wallpaper <action>` or `screenshot`"
                .to_owned(),
        );
    }

    let action = if args.len() == 1 {
        "open"
    } else {
        args[1]
            .to_str()
            .ok_or_else(|| "action must be valid UTF-8".to_owned())?
    };
    let command = match action {
        "toggle" => {
            if args.len() != 2 {
                return Err("`settings toggle` takes no arguments".to_owned());
            }
            Command::SettingsToggle
        }
        "open" => {
            if args.len() > 2 {
                return Err("`settings open` takes no arguments".to_owned());
            }
            Command::SettingsOpen
        }
        "close" => {
            if args.len() != 2 {
                return Err("`settings close` takes no arguments".to_owned());
            }
            Command::SettingsClose
        }
        "show" => {
            if args.len() != 3 {
                return Err("`settings show` takes exactly one page name".to_owned());
            }
            let page = args[2]
                .to_str()
                .ok_or_else(|| "page name must be valid UTF-8".to_owned())?;
            let command = Command::SettingsShow(page.to_owned());
            command
                .encode()
                .map_err(|_| "page name must be a lowercase slug (a-z, 0-9, - or _)".to_owned())?;
            command
        }
        _ => {
            return Err(format!(
                "unknown settings action `{}`",
                action.escape_debug()
            ))
        }
    };

    Ok(Action::Send(command))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    #[test]
    fn parses_all_settings_commands() {
        assert_eq!(
            parse_args(args(&["settings", "toggle"])),
            Ok(Action::Send(Command::SettingsToggle))
        );
        assert_eq!(
            parse_args(args(&["settings", "open"])),
            Ok(Action::Send(Command::SettingsOpen))
        );
        assert_eq!(
            parse_args(args(&["settings", "close"])),
            Ok(Action::Send(Command::SettingsClose))
        );
        assert_eq!(
            parse_args(args(&["settings", "show", "bar"])),
            Ok(Action::Send(Command::SettingsShow("bar".to_owned())))
        );
        assert_eq!(
            parse_args(args(&["settings", "show", "context-menus"])),
            Ok(Action::Send(Command::SettingsShow(
                "context-menus".to_owned()
            )))
        );
    }

    #[test]
    fn parses_launcher_commands() {
        for (action, command) in [
            ("toggle", Command::LauncherToggle),
            ("open", Command::LauncherOpen),
            ("close", Command::LauncherClose),
            ("clipboard", Command::LauncherClipboard),
        ] {
            assert_eq!(
                parse_args(args(&["launcher", action])),
                Ok(Action::Send(command))
            );
        }
        for bad in [
            vec!["launcher"],
            vec!["launcher", "open", "extra"],
            vec!["launcher", "unknown"],
            vec!["launcher", "bad\nline"],
        ] {
            assert!(parse_args(args(&bad)).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn parses_emoji_commands() {
        for (action, command) in [
            ("toggle", Command::EmojiToggle),
            ("open", Command::EmojiOpen),
            ("close", Command::EmojiClose),
        ] {
            assert_eq!(
                parse_args(args(&["emoji", action])),
                Ok(Action::Send(command))
            );
        }
        for tab in ["emoji", "kaomoji", "gifs"] {
            assert_eq!(
                parse_args(args(&["emoji", "open", tab])),
                Ok(Action::Send(Command::EmojiOpenTab(tab.to_owned())))
            );
        }
        for bad in [
            vec!["emoji"],
            vec!["emoji", "open", "extra"],
            vec!["emoji", "open", "gifs", "extra"],
            vec!["emoji", "unknown"],
            vec!["emoji", "bad\nline"],
        ] {
            assert!(parse_args(args(&bad)).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn parses_notifications_commands() {
        assert_eq!(
            parse_args(args(&["notifications", "toggle"])),
            Ok(Action::Send(Command::NotificationsToggle))
        );
        assert_eq!(
            parse_args(args(&["notifications", "open"])),
            Ok(Action::Send(Command::NotificationsOpen))
        );
        assert_eq!(
            parse_args(args(&["notifications", "close"])),
            Ok(Action::Send(Command::NotificationsClose))
        );
        for bad in [
            vec!["notifications"],
            vec!["notifications", "open", "extra"],
            vec!["notifications", "clear"],
            vec!["notification", "toggle"],
        ] {
            assert!(parse_args(args(&bad)).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn parses_wallpaper_commands() {
        assert_eq!(
            parse_args(args(&["wallpaper", "next"])),
            Ok(Action::Send(Command::WallpaperNext))
        );
        assert_eq!(
            parse_args(args(&["wallpaper", "prev"])),
            Ok(Action::Send(Command::WallpaperPrev))
        );
        for bad in [
            vec!["wallpaper"],
            vec!["wallpaper", "next", "extra"],
            vec!["wallpaper", "previous"],
            vec!["wallpaper", "Next"],
            vec!["wallpaper", "bad\nline"],
        ] {
            assert!(parse_args(args(&bad)).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn parses_files_commands() {
        assert_eq!(
            parse_args(args(&["files", "open"])),
            Ok(Action::Send(Command::FilesOpen))
        );
        assert_eq!(
            parse_args(args(&["files", "close"])),
            Ok(Action::Send(Command::FilesClose))
        );
        assert!(parse_args(args(&["files", "open", "/"])).is_err());
    }

    #[test]
    fn parses_screenshot_command() {
        assert_eq!(
            parse_args(args(&["screenshot"])),
            Ok(Action::Send(Command::Screenshot))
        );
        for bad in [
            vec!["screenshot", "extra"],
            vec!["screenshot", "open"],
            vec!["Screenshot"],
            vec!["screenshots"],
        ] {
            assert!(parse_args(args(&bad)).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn help_is_recognised() {
        for flag in ["-h", "--help", "help"] {
            assert_eq!(parse_args(args(&[flag])), Ok(Action::Help));
        }
    }

    #[test]
    fn malformed_invocations_are_rejected() {
        for bad in [
            vec![],
            vec!["settings"],
            vec!["settings", "toggle", "extra"],
            vec!["settings", "open", "bar"],
            vec!["settings", "close", "bar"],
            vec!["settings", "show"],
            vec!["settings", "show", "bar", "extra"],
            vec!["settings", "unknown"],
            vec!["other", "toggle"],
            vec!["settings", "show", "../bad"],
            vec!["settings", "show", "Bar"],
            vec!["settings", "show", ""],
        ] {
            assert!(parse_args(args(&bad)).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn diagnostics_escape_control_characters() {
        let err = parse_args(args(&["settings", "bad\n\x1b[31m"])).unwrap_err();
        assert!(!err.contains('\n'));
        assert!(!err.contains('\x1b'));
        assert!(err.contains("bad\\n\\u{1b}[31m"));

        let err = parse_args(args(&["wallpaper", "bad\n\x1b[31m"])).unwrap_err();
        assert!(!err.contains('\n'));
        assert!(!err.contains('\x1b'));
        assert!(err.contains("bad\\n\\u{1b}[31m"));
    }

    #[test]
    fn non_utf8_arguments_are_rejected() {
        use std::os::unix::ffi::OsStringExt;
        let bad_page = vec![
            OsString::from("settings"),
            OsString::from("show"),
            OsString::from_vec(vec![0xff, 0xfe]),
        ];
        assert!(parse_args(bad_page).is_err());

        let bad_wallpaper = vec![
            OsString::from("wallpaper"),
            OsString::from_vec(vec![0xff, 0xfe]),
        ];
        assert!(parse_args(bad_wallpaper).is_err());
    }
}
