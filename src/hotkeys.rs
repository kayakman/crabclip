//! Global shortcuts: what each one opens, lists of them ("cmd+alt+v,
//! ctrl+shift+cmd+v") and how they read in menus ("⌘⌥V").

use crate::settings::Settings;
use global_hotkey::hotkey::HotKey;

/// What a global shortcut opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    History,
    /// The snippet folders, at the top level.
    Folders,
    /// Straight into this folder ("Clients/Formosa").
    Folder(String),
    Prefs,
}

impl Action {
    /// "the history", "the folder Clients/Formosa": for messages.
    pub fn describe(&self) -> String {
        match self {
            Action::History => "the history".into(),
            Action::Folders => "the folders".into(),
            Action::Folder(path) => format!("the folder {path}"),
            Action::Prefs => "the preferences".into(),
        }
    }
}

/// The shortcuts in a list ("cmd+alt+v, ctrl+shift+cmd+v"), trimmed. A comma
/// right after a "+" is the comma key ("cmd+,"), not a separator; stray
/// commas are dropped.
pub fn split(list: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in list.chars() {
        let t = cur.trim();
        if ch == ',' && t.is_empty() {
            continue;
        } else if ch == ',' && !t.ends_with('+') {
            out.push(t.to_string());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

pub fn join(specs: &[String]) -> String {
    specs.join(", ")
}

/// Every shortcut the settings ask for, with what it opens, in order.
pub fn bindings(s: &Settings) -> Vec<(String, Action)> {
    let mut out: Vec<(String, Action)> = split(&s.hotkey).into_iter().map(|k| (k, Action::History)).collect();
    out.extend(split(&s.folder_hotkey).into_iter().map(|k| (k, Action::Folders)));
    out.extend(split(&s.prefs_hotkey).into_iter().map(|k| (k, Action::Prefs)));
    for f in &s.folder_shortcuts {
        out.extend(split(&f.hotkey).into_iter().map(|k| (k, Action::Folder(f.folder.clone()))));
    }
    out
}

pub fn parse(spec: &str) -> Result<HotKey, String> {
    spec.parse::<HotKey>().map_err(|e| format!("bad shortcut {spec:?}: {e}"))
}

/// Every shortcut parses, the history has one, and none is used twice.
pub fn check(s: &Settings) -> Result<(), String> {
    if split(&s.hotkey).is_empty() {
        return Err("The history needs a shortcut.".into());
    }
    let mut seen: Vec<(u32, Action)> = Vec::new();
    for (spec, action) in bindings(s) {
        let id = parse(&spec)?.id();
        if let Some((_, other)) = seen.iter().find(|(i, _)| *i == id) {
            let what = if *other == action {
                format!("twice for {}", action.describe())
            } else {
                format!("for {} and for {}", other.describe(), action.describe())
            };
            return Err(format!("{} is set {what}: each shortcut can open only one thing.", label(&spec)));
        }
        seen.push((id, action));
    }
    Ok(())
}

/// A shortcut in global-hotkey syntax, modifiers in menu order: "ctrl+alt+shift+cmd+f".
pub fn spec(ctrl: bool, alt: bool, shift: bool, cmd: bool, key: &str) -> String {
    let mut s = String::new();
    for (on, name) in [(ctrl, "ctrl"), (alt, "alt"), (shift, "shift"), (cmd, "cmd")] {
        if on {
            s += name;
            s.push('+');
        }
    }
    s + key
}

/// A key pressed while recording a shortcut (Carbon key code, modifiers).
#[derive(Debug, PartialEq)]
pub enum Recorded {
    Shortcut(String),
    /// Esc: stop recording, nothing changes.
    Cancel,
    /// ⌫ or ⌦ alone: remove the shortcut.
    Remove,
    /// Not usable: why.
    Rejected(String),
}

/// What a key press means to a shortcut recorder. A shortcut needs ⌘, ⌥ or
/// ⌃ (⇧ alone would take a key away from typing), except F1–F20.
pub fn record(code: u16, ctrl: bool, alt: bool, shift: bool, cmd: bool) -> Recorded {
    let plain = !(ctrl || alt || shift || cmd);
    match code {
        0x35 if plain => return Recorded::Cancel,
        0x33 | 0x75 if plain => return Recorded::Remove,
        _ => {}
    }
    let Some((.., key)) = KEYS.iter().find(|(_, c, _)| *c == code) else {
        return Recorded::Rejected("That key can't be part of a shortcut.".into());
    };
    let fkey = key.len() > 1 && key.starts_with('F') && key[1..].chars().all(|c| c.is_ascii_digit());
    if !(ctrl || alt || cmd) && !fkey {
        return Recorded::Rejected("A shortcut needs ⌘, ⌥ or ⌃ (or an F key).".into());
    }
    Recorded::Shortcut(spec(ctrl, alt, shift, cmd, key))
}

/// Every key a shortcut can use: Clipy's name for it (Sauce's `Key`), its
/// Carbon key code (what a key press and older Clipy give) and its
/// global-hotkey name.
pub const KEYS: &[(&str, u16, &str)] = &[
    ("a", 0x00, "a"), ("s", 0x01, "s"), ("d", 0x02, "d"), ("f", 0x03, "f"), ("h", 0x04, "h"), ("g", 0x05, "g"),
    ("z", 0x06, "z"), ("x", 0x07, "x"), ("c", 0x08, "c"), ("v", 0x09, "v"), ("section", 0x0a, "IntlBackslash"),
    ("b", 0x0b, "b"), ("q", 0x0c, "q"), ("w", 0x0d, "w"), ("e", 0x0e, "e"), ("r", 0x0f, "r"), ("y", 0x10, "y"),
    ("t", 0x11, "t"), ("one", 0x12, "1"), ("two", 0x13, "2"), ("three", 0x14, "3"), ("four", 0x15, "4"),
    ("six", 0x16, "6"), ("five", 0x17, "5"), ("equal", 0x18, "Equal"), ("nine", 0x19, "9"), ("seven", 0x1a, "7"),
    ("minus", 0x1b, "Minus"), ("eight", 0x1c, "8"), ("zero", 0x1d, "0"), ("rightBracket", 0x1e, "BracketRight"),
    ("o", 0x1f, "o"), ("u", 0x20, "u"), ("leftBracket", 0x21, "BracketLeft"), ("i", 0x22, "i"), ("p", 0x23, "p"),
    ("return", 0x24, "Enter"), ("l", 0x25, "l"), ("j", 0x26, "j"), ("quote", 0x27, "Quote"), ("k", 0x28, "k"),
    ("semicolon", 0x29, "Semicolon"), ("backslash", 0x2a, "Backslash"), ("comma", 0x2b, "Comma"),
    ("slash", 0x2c, "Slash"), ("n", 0x2d, "n"), ("m", 0x2e, "m"), ("period", 0x2f, "Period"), ("tab", 0x30, "Tab"),
    ("space", 0x31, "Space"), ("grave", 0x32, "Backquote"), ("delete", 0x33, "Backspace"), ("escape", 0x35, "Escape"),
    ("f17", 0x40, "F17"), ("keypadDecimal", 0x41, "NumpadDecimal"), ("keypadMultiply", 0x43, "NumpadMultiply"),
    ("keypadPlus", 0x45, "NumpadAdd"), ("keypadClear", 0x47, "NumLock"), ("keypadDivide", 0x4b, "NumpadDivide"),
    ("keypadEnter", 0x4c, "NumpadEnter"), ("keypadMinus", 0x4e, "NumpadSubtract"), ("f18", 0x4f, "F18"),
    ("f19", 0x50, "F19"), ("keypadEquals", 0x51, "NumpadEqual"), ("keypadZero", 0x52, "Numpad0"),
    ("keypadOne", 0x53, "Numpad1"), ("keypadTwo", 0x54, "Numpad2"), ("keypadThree", 0x55, "Numpad3"),
    ("keypadFour", 0x56, "Numpad4"), ("keypadFive", 0x57, "Numpad5"), ("keypadSix", 0x58, "Numpad6"),
    ("keypadSeven", 0x59, "Numpad7"), ("f20", 0x5a, "F20"), ("keypadEight", 0x5b, "Numpad8"),
    ("keypadNine", 0x5c, "Numpad9"), ("yen", 0x5d, "IntlYen"), ("underscore", 0x5e, "IntlRo"),
    ("keypadComma", 0x5f, "NumpadComma"), ("f5", 0x60, "F5"), ("f6", 0x61, "F6"), ("f7", 0x62, "F7"),
    ("f3", 0x63, "F3"), ("f8", 0x64, "F8"), ("f9", 0x65, "F9"), ("eisu", 0x66, "Lang2"), ("f11", 0x67, "F11"),
    ("kana", 0x68, "Lang1"), ("f13", 0x69, "F13"), ("f16", 0x6a, "F16"), ("f14", 0x6b, "F14"), ("f10", 0x6d, "F10"),
    ("f12", 0x6f, "F12"), ("f15", 0x71, "F15"), ("help", 0x72, "Help"), ("home", 0x73, "Home"),
    ("pageUp", 0x74, "PageUp"), ("forwardDelete", 0x75, "Delete"), ("f4", 0x76, "F4"), ("end", 0x77, "End"),
    ("f2", 0x78, "F2"), ("pageDown", 0x79, "PageDown"), ("f1", 0x7a, "F1"), ("leftArrow", 0x7b, "ArrowLeft"),
    ("rightArrow", 0x7c, "ArrowRight"), ("downArrow", 0x7d, "ArrowDown"), ("upArrow", 0x7e, "ArrowUp"),
    // Japanese layouts: these sit where ANSI has [ = '.
    ("atSign", 0x21, "BracketLeft"), ("caret", 0x18, "Equal"), ("colon", 0x27, "Quote"),
];


/// "cmd+ctrl+v" → "⌃⌘V", the way menus show shortcuts.
pub fn label(spec: &str) -> String {
    let mut mods = String::new();
    let mut key = String::new();
    for part in spec.split('+').map(|p| p.trim().to_lowercase()) {
        match part.as_str() {
            "ctrl" | "control" => mods.push('⌃'),
            "alt" | "option" | "opt" => mods.push('⌥'),
            "shift" => mods.push('⇧'),
            "cmd" | "command" | "super" | "meta" | "cmdorctrl" | "cmdorcontrol" => mods.push('⌘'),
            k => key = key_label(k),
        }
    }
    // Menus order modifiers ⌃⌥⇧⌘.
    let mut m: Vec<char> = mods.chars().collect();
    m.sort_by_key(|c| "⌃⌥⇧⌘".chars().position(|x| x == *c));
    m.into_iter().collect::<String>() + &key
}

/// "⌘⌥V, ⌃⇧⌘V" for a list.
pub fn labels(list: &str) -> String {
    split(list).iter().map(|s| label(s)).collect::<Vec<_>>().join(", ")
}

fn key_label(k: &str) -> String {
    let k = k.strip_prefix("key").or_else(|| k.strip_prefix("digit")).unwrap_or(k);
    match k {
        "space" => "Space".into(),
        "enter" | "return" => "↩".into(),
        "tab" => "⇥".into(),
        "backspace" => "⌫".into(),
        "escape" | "esc" => "⎋".into(),
        "arrowup" | "up" => "↑".into(),
        "arrowdown" | "down" => "↓".into(),
        "arrowleft" | "left" => "←".into(),
        "arrowright" | "right" => "→".into(),
        "comma" => ",".into(),
        "period" => ".".into(),
        "slash" => "/".into(),
        "backslash" => "\\".into(),
        "semicolon" => ";".into(),
        "quote" => "'".into(),
        "backquote" => "`".into(),
        "minus" => "-".into(),
        "equal" => "=".into(),
        "bracketleft" => "[".into(),
        "bracketright" => "]".into(),
        _ if k.chars().count() == 1 => k.to_uppercase(),
        _ => {
            let mut c = k.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
        }
    }
}
