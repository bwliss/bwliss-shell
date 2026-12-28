// SPDX-License-Identifier: MPL-2.0
//! The shortcuts KitWM really runs, and the user's changes to them.
//!
//! KitWM reads its shortcuts from `config.py` and then adds `keybinds.json` on
//! top, where the last entry for a chord wins. Settings lists both, and only the
//! differences are written, so later edits to `config.py` still take effect.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use crate::keybinds::{
    self, canonical_mods, split_chord, split_mods, ActionPreset, KeybindCategory, UserKeybind,
    UserKeybindsFile, ACTION_PRESETS,
};

const KIT_PREFIX: &str = "kit:";
const OFF_PREFIX: &str = "off:";
const DISPATCH: &str = "$HOME/.config/kit/shell-dispatch ";
const SUPER_TAP: &str = "Super_L";

/// The `bwlissctl` equivalent of a `shell-dispatch` command, which the shared
/// presets use although no package installs that script.
fn bwlissctl_command(command: &str) -> Option<String> {
    let action = match command.strip_prefix(DISPATCH)?.trim() {
        "launcher toggle" => "launcher toggle",
        "launcher clipboard" => "launcher clipboard",
        "settings toggle" => "settings toggle",
        "moji toggle" => "emoji toggle",
        "workspaces toggle" => "overview toggle",
        "switcher next" => "switcher next",
        "switcher prev" => "switcher prev",
        "snap toggle" => "screenshot",
        "snap text" => "screenshot text",
        "snap color" => "screenshot color",
        "session toggle" => "session toggle",
        "lock lock" => "lock",
        "keybinds toggle" => "settings show keybinds",
        _ => return None,
    };
    Some(format!("bwlissctl {action}"))
}

/// The shared presets that work here, running `bwlissctl` directly.
static PRESETS: LazyLock<Vec<ActionPreset>> = LazyLock::new(|| {
    ACTION_PRESETS
        .iter()
        .filter_map(|preset| {
            let mut preset = *preset;
            if let [command] = preset.args {
                if command.starts_with(DISPATCH) {
                    let command: &'static str = bwlissctl_command(command)?.leak();
                    preset.args = Vec::leak(vec![command]);
                }
            }
            Some(preset)
        })
        .collect()
});

pub fn presets_for(category: KeybindCategory) -> Vec<&'static ActionPreset> {
    PRESETS
        .iter()
        .filter(|preset| preset.category == category)
        .collect()
}

fn preset_for(action: &str, args: &[String]) -> Option<&'static ActionPreset> {
    // The packaged config spells the media keys out as commands.
    let (action, args) = match args.join(" ").as_str() {
        "wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle" => ("volume_mute", String::new()),
        "wpctl set-mute @DEFAULT_AUDIO_SOURCE@ toggle" => ("mic_mute", String::new()),
        "wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%-" => ("volume_down", "5".to_owned()),
        "wpctl set-volume -l 1 @DEFAULT_AUDIO_SINK@ 5%+" => ("volume_up", "5".to_owned()),
        "brightnessctl -e4 -n2 set 5%-" => ("brightness_down", "5".to_owned()),
        "brightnessctl -e4 -n2 set 5%+" => ("brightness_up", "5".to_owned()),
        joined => (action, joined.to_owned()),
    };
    PRESETS
        .iter()
        .find(|preset| preset.action == action && preset.args.join(" ") == args)
}

pub fn summary(bind: &UserKeybind) -> String {
    preset_for(&bind.action, &bind.args)
        .map_or_else(|| bind.summary(), |preset| preset.detail.to_owned())
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

fn describe(action: &str, args: &[String]) -> (String, KeybindCategory) {
    if let Some(preset) = preset_for(action, args) {
        return (preset.label.to_owned(), preset.category);
    }
    let joined = args.join(" ");
    if !matches!(action, "spawn" | "spawn_shell") {
        let label = format!("{} {joined}", action.replace('_', " "));
        return (capitalised(label.trim()), KeybindCategory::Window);
    }
    if let Some(command) = joined.strip_prefix("bwlissctl ") {
        return (capitalised(command), KeybindCategory::Shell);
    }
    let program = joined.split_whitespace().next().unwrap_or("Command");
    let name = program.rsplit('/').next().unwrap_or(program);
    (capitalised(name), KeybindCategory::Command)
}

/// Splits the literal arguments of a Python call. `None` if any is computed.
fn literal_args(source: &str) -> Option<Vec<String>> {
    let mut args = Vec::new();
    let mut rest = source.trim_start();
    loop {
        if let Some(after) = rest.strip_prefix(')') {
            let after = after.trim_start();
            return (after.is_empty() || after.starts_with('#')).then_some(args);
        }
        if let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) {
            let mut value = String::new();
            let mut chars = rest.char_indices().skip(1);
            let end = loop {
                match chars.next()? {
                    (_, '\\') => value.push(chars.next()?.1),
                    (at, c) if c == quote => break at + 1,
                    (_, c) => value.push(c),
                }
            };
            args.push(value);
            rest = &rest[end..];
        } else {
            let end = rest.find([',', ')'])?;
            let number = rest[..end].trim();
            number.parse::<f64>().ok()?;
            args.push(number.to_owned());
            rest = &rest[end..];
        }
        rest = rest.trim_start();
        rest = rest.strip_prefix(',').unwrap_or(rest).trim_start();
    }
}

fn chord_id(mods: &[String], key: &str, release: bool) -> String {
    let mut chord = canonical_mods(mods);
    chord.push(key.to_lowercase());
    let suffix = if release { ":release" } else { "" };
    format!("{KIT_PREFIX}{}{suffix}", chord.join("+"))
}

fn same_chord(a: &UserKeybind, b: &UserKeybind) -> bool {
    a.release == b.release
        && a.key.eq_ignore_ascii_case(&b.key)
        && canonical_mods(&a.mods) == canonical_mods(&b.mods)
}

fn config_bind(mods: Vec<String>, key: String, args: &[String], release: bool) -> UserKeybind {
    let (action, args) = (args[0].clone(), args[1..].to_vec());
    let (label, category) = describe(&action, &args);
    UserKeybind {
        id: chord_id(&mods, &key, release),
        label,
        category: category.as_str().to_owned(),
        mods: canonical_mods(&mods),
        key,
        action,
        args,
        enabled: true,
        release,
    }
}

/// Reads the `kit.bind` and `kit.bindr` calls that use plain values.
fn parse_config(text: &str) -> Vec<UserKeybind> {
    let mut binds: Vec<UserKeybind> = Vec::new();
    for line in text.lines().map(str::trim) {
        let (source, release) = if let Some(source) = line.strip_prefix("kit.bind(") {
            (source, false)
        } else if let Some(source) = line.strip_prefix("kit.bindr(") {
            (source, true)
        } else {
            continue;
        };
        let bind = match literal_args(source).as_deref() {
            Some([mods, key, rest @ ..]) if release && !rest.is_empty() => {
                config_bind(split_mods(mods), key.clone(), rest, true)
            }
            Some([chord, rest @ ..]) if !release && !rest.is_empty() => {
                let (mods, key) = split_chord(chord);
                config_bind(mods, key, rest, false)
            }
            _ => continue,
        };
        // KitWM uses the last one.
        binds.retain(|other| !same_chord(other, &bind));
        binds.push(bind);
    }
    binds
}

/// Puts the user's file over the config. Entries only in the file come first.
fn merge(base: &[UserKeybind], file: &[UserKeybind]) -> Vec<UserKeybind> {
    let is_off = |bind: &&UserKeybind| bind.id.starts_with(OFF_PREFIX);
    let position = |id: &str| base.iter().position(|bind| bind.id == id);
    let mut binds: Vec<UserKeybind> = file.iter().filter(|bind| !is_off(bind)).cloned().collect();
    let kept = base.iter().filter(|bind| {
        !binds
            .iter()
            .any(|own| own.id == bind.id || same_chord(own, bind))
            && !file
                .iter()
                .any(|own| own.id.strip_prefix(OFF_PREFIX) == Some(bind.id.as_str()))
    });
    let kept: Vec<UserKeybind> = kept.cloned().collect();
    binds.extend(kept);
    binds.sort_by_key(|bind| position(&bind.id));
    binds
}

/// What the file must hold for KitWM to run `binds` on top of `base`.
fn changes(base: &[UserKeybind], binds: &[UserKeybind]) -> Vec<UserKeybind> {
    let mut out: Vec<UserKeybind> = base
        .iter()
        .filter(|old| {
            !binds
                .iter()
                .any(|bind| same_chord(bind, old) && (bind.enabled || bind.id == old.id))
        })
        .map(|old| UserKeybind {
            id: format!("{OFF_PREFIX}{}", old.id),
            enabled: false,
            ..old.clone()
        })
        .collect();
    let changed = binds
        .iter()
        .filter(|bind| base.iter().all(|old| old != *bind));
    // The last entry wins, so a switched-off shortcut must not follow an
    // active one on the same chord.
    let (on, off): (Vec<&UserKeybind>, Vec<&UserKeybind>) = changed.partition(|bind| bind.enabled);
    out.extend(off.into_iter().chain(on).cloned());
    // An unchanged shortcut still needs restating if something above turned
    // its chord off.
    let restate: Vec<UserKeybind> = binds
        .iter()
        .filter(|bind| {
            bind.enabled
                && out.iter().any(|own| same_chord(own, bind))
                && !out.iter().any(|own| own.id == bind.id)
        })
        .cloned()
        .collect();
    out.extend(restate);
    out
}

fn kit_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join(".config/kit"))
}

/// The shortcuts KitWM has before `keybinds.json`. Settings adds the Super key
/// after `config.py`, so `super_launcher` replaces what that file says.
fn kit_binds(dir: &Path, super_launcher: Option<bool>) -> Vec<UserKeybind> {
    let text = std::fs::read_to_string(dir.join("config.py")).unwrap_or_default();
    let mut binds = parse_config(&text);
    if let Some(enabled) = super_launcher {
        let command = format!("{DISPATCH}launcher toggle");
        let mut bind = config_bind(
            vec!["SUPER".to_owned()],
            SUPER_TAP.to_owned(),
            &["spawn".to_owned(), command],
            true,
        );
        bind.enabled = enabled;
        binds.retain(|other| !same_chord(other, &bind));
        binds.push(bind);
    }
    binds
}

/// Swaps commands that call the missing script for ones that work.
fn working(binds: &[UserKeybind]) -> Vec<UserKeybind> {
    let fix = |bind: &UserKeybind| {
        let command = bwlissctl_command(&bind.args.join(" "))?;
        let (label, category) = describe(&bind.action, std::slice::from_ref(&command));
        Some(UserKeybind {
            label,
            category: category.as_str().to_owned(),
            args: vec![command],
            ..bind.clone()
        })
    };
    binds
        .iter()
        .map(|bind| fix(bind).unwrap_or_else(|| bind.clone()))
        .collect()
}

fn base_binds(super_launcher: Option<bool>) -> (Vec<UserKeybind>, Vec<UserKeybind>) {
    let Some(dir) = kit_dir() else {
        return (Vec::new(), Vec::new());
    };
    let raw = kit_binds(&dir, super_launcher);
    let shown = if dir.join("shell-dispatch").exists() {
        raw.clone()
    } else {
        working(&raw)
    };
    (raw, shown)
}

fn read_file() -> Vec<UserKeybind> {
    keybinds::user_keybinds_path()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice::<UserKeybindsFile>(&bytes).ok())
        .map(|file| file.binds)
        .unwrap_or_default()
}

/// Every shortcut, with the user's changes applied.
pub fn load(super_launcher: Option<bool>) -> Vec<UserKeybind> {
    merge(&base_binds(super_launcher).1, &read_file())
}

/// The shortcuts without any of the user's changes.
pub fn defaults(super_launcher: Option<bool>) -> Vec<UserKeybind> {
    base_binds(super_launcher).1
}

pub fn save(binds: &[UserKeybind], super_launcher: Option<bool>) -> Result<(), String> {
    let file = UserKeybindsFile {
        version: 1,
        binds: changes(&base_binds(super_launcher).0, binds),
    };
    keybinds::save_user_keybinds(&file).map(|_| ())
}

/// Replaces shortcuts that call the missing script, such as the Super key.
/// Returns whether anything was written.
pub fn repair(super_launcher: Option<bool>) -> Result<bool, String> {
    let (raw, shown) = base_binds(super_launcher);
    let file = read_file();
    let binds = working(&merge(&shown, &file));
    let broken = |bind: &UserKeybind| {
        bind.enabled && bwlissctl_command(&bind.args.join(" ")).is_some()
    };
    let shadowed = |bind: &UserKeybind| file.iter().any(|own| same_chord(own, bind));
    let needed = raw != shown
        && raw.iter().any(|bind| broken(bind) && !shadowed(bind))
        || !kit_dir().is_some_and(|dir| dir.join("shell-dispatch").exists())
            && file.iter().any(broken);
    if needed {
        save(&binds, super_launcher)?;
    }
    Ok(needed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = r#"
kit.bind("SUPER+r", "reload_config")
kit.bind("SUPER+Q", "spawn", "xdg-terminal-exec")
kit.bind("SUPER+1", "view", 1)  # first
kit.bind("SUPER+W", "spawn", "bwlissctl overview toggle")
kit.bind("SUPER+E", "spawn", FILES)
for i in range(3): kit.bind(f"SUPER+{i}", "view", i)
kit.bind('SUPER+Q', "spawn", 'kitty -e "top"')
kit.bindr("SUPER", "Super_L", "spawn", "bwlissctl launcher toggle")
"#;

    /// What KitWM runs for a chord: the last matching entry, file after config.
    fn kit_runs(base: &[UserKeybind], file: &[UserKeybind], chord: &UserKeybind) -> Option<String> {
        base.iter()
            .chain(file)
            .rev()
            .find(|bind| same_chord(bind, chord))
            .filter(|bind| bind.enabled)
            .map(|bind| format!("{} {}", bind.action, bind.args.join(" ")))
    }

    fn find<'a>(binds: &'a mut [UserKeybind], key: &str) -> &'a mut UserKeybind {
        binds.iter_mut().find(|bind| bind.key == key).unwrap()
    }

    #[test]
    fn config_shortcuts_are_read_with_names() {
        let binds = parse_config(CONFIG);
        let keys: Vec<_> = binds.iter().map(|bind| bind.key.as_str()).collect();
        assert_eq!(keys, ["r", "1", "W", "Q", "Super_L"]);
        assert_eq!(binds[1].args, ["1"]);
        assert_eq!(binds[1].label, "Workspace 1");
        assert_eq!(binds[2].label, "Workspaces overview");
        assert_eq!(binds[3].args, ["kitty -e \"top\""], "the later one wins");
        assert_eq!(binds[4].label, "App launcher");
        assert_eq!(binds[4].chord_parts(), ["Super"]);
        assert!(binds[4].release);
    }

    #[test]
    fn unchanged_shortcuts_write_nothing() {
        let base = parse_config(CONFIG);
        assert!(changes(&base, &merge(&base, &[])).is_empty());
    }

    #[test]
    fn a_moved_shortcut_frees_its_old_chord() {
        let base = parse_config(CONFIG);
        let mut binds = merge(&base, &[]);
        let old = find(&mut binds, "W").clone();
        find(&mut binds, "W").key = "O".into();
        let file = changes(&base, &binds);
        assert_eq!(kit_runs(&base, &file, &old), None);
        assert_eq!(
            kit_runs(&base, &file, find(&mut binds, "O")).as_deref(),
            Some("spawn bwlissctl overview toggle")
        );
        assert_eq!(merge(&base, &file), binds);
    }

    #[test]
    fn a_deleted_shortcut_stays_deleted() {
        let base = parse_config(CONFIG);
        let mut binds = merge(&base, &[]);
        let old = find(&mut binds, "Q").clone();
        binds.retain(|bind| bind.key != "Q");
        let file = changes(&base, &binds);
        assert_eq!(kit_runs(&base, &file, &old), None);
        assert_eq!(merge(&base, &file), binds);
    }

    #[test]
    fn taking_over_a_chord_beats_the_switched_off_shortcut() {
        let base = parse_config(CONFIG);
        let mut binds = merge(&base, &[]);
        // As Settings does it: the clashing shortcut is switched off.
        find(&mut binds, "Q").enabled = false;
        find(&mut binds, "W").key = "Q".into();
        let taken = binds.iter().find(|b| b.key == "Q" && b.enabled).unwrap().clone();
        let file = changes(&base, &binds);
        assert_eq!(
            kit_runs(&base, &file, &taken).as_deref(),
            Some("spawn bwlissctl overview toggle")
        );
    }

    #[test]
    fn swapping_two_chords_works() {
        let base = parse_config(CONFIG);
        let mut binds = merge(&base, &[]);
        let (q, w) = (find(&mut binds, "Q").clone(), find(&mut binds, "W").clone());
        for bind in &mut binds {
            match bind.key.as_str() {
                "Q" => bind.key = "W".into(),
                "W" => bind.key = "Q".into(),
                _ => {}
            }
        }
        let file = changes(&base, &binds);
        assert_eq!(kit_runs(&base, &file, &w), kit_runs(&base, &[], &q));
        assert_eq!(kit_runs(&base, &file, &q), kit_runs(&base, &[], &w));
    }

    #[test]
    fn commands_for_the_missing_script_are_replaced() {
        let raw = [config_bind(
            vec!["SUPER".into()],
            SUPER_TAP.into(),
            &["spawn".into(), format!("{DISPATCH}launcher toggle")],
            true,
        )];
        let shown = working(&raw);
        assert_eq!(shown[0].args, ["bwlissctl launcher toggle"]);
        let file = changes(&raw, &merge(&shown, &[]));
        assert_eq!(
            kit_runs(&raw, &file, &raw[0]).as_deref(),
            Some("spawn bwlissctl launcher toggle")
        );
    }

    #[test]
    fn presets_never_call_the_missing_script() {
        assert!(PRESETS.len() > 40);
        for preset in PRESETS.iter() {
            assert!(!preset.args.concat().contains("shell-dispatch"), "{}", preset.label);
        }
        let shell = presets_for(KeybindCategory::Shell);
        assert!(shell.iter().any(|preset| preset.label == "App launcher"));
    }
}
