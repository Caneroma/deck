//! How the host's key names read on screen (the Buttons editor's chord list,
//! the sentence of a button, the search): every key reads as on a keyboard.

/// How a host key name reads on screen. `meta` reads "Windows" on Windows and
/// "Meta" elsewhere, as KDE and the other desktops call it.
pub fn key_label(name: &str) -> String {
    key_label_on(name, cfg!(windows))
}

/// `key_label` for a PC that is Windows (`windows`) or not.
pub fn key_label_on(name: &str, windows: bool) -> String {
    let words = match name {
        "ctrl" => "Ctrl",
        "alt" => "Alt",
        "shift" => "Shift",
        "meta" if windows => "Windows",
        "meta" => "Meta",
        "enter" => "Enter",
        "escape" => "Esc",
        "tab" => "Tab",
        "backspace" => "Backspace",
        "delete" => "Delete",
        "insert" => "Insert",
        "home" => "Home",
        "end" => "End",
        "page_up" => "Page up",
        "page_down" => "Page down",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        "space" => "Space",
        "print_screen" => "Print screen",
        "volume_up" => "Volume up",
        "volume_down" => "Volume down",
        "mute" => "Mute",
        "play_pause" => "Play / Pause",
        "next_track" => "Next track",
        "prev_track" => "Previous track",
        "stop_media" => "Stop",
        "equal" => "=",
        "minus" => "-",
        "bracket_right" => "]",
        "slash" => "/",
        other => {
            return numpad_key(other)
                .or_else(|| function_key(other))
                .unwrap_or_else(|| capitalized(other));
        }
    };
    words.to_string()
}

/// The numpad's names as the keypad prints them: "Numpad 5", "Numpad /", "Numpad Enter".
fn numpad_key(name: &str) -> Option<String> {
    let words = match name {
        "kp_dot" => ".".to_string(),
        "kp_divide" => "/".to_string(),
        "kp_multiply" => "*".to_string(),
        "kp_minus" => "-".to_string(),
        "kp_plus" => "+".to_string(),
        "kp_enter" => "Enter".to_string(),
        other => {
            let [digit] = other.strip_prefix("kp")?.as_bytes() else {
                return None;
            };
            digit
                .is_ascii_digit()
                .then(|| char::from(*digit).to_string())?
        }
    };
    Some(format!("Numpad {words}"))
}

/// "f1" to "f12" as "F1" to "F12"; anything else is not a function key.
fn function_key(name: &str) -> Option<String> {
    let number: u8 = name.strip_prefix('f')?.parse().ok()?;
    (1..=12).contains(&number).then(|| format!("F{number}"))
}

/// The name with its first letter in capitals. Single letters and digits are
/// the keys a keyboard prints, so "a" reads "A".
fn capitalized(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_keys_read_as_on_a_keyboard() {
        let cases = [
            ("enter", "Enter"),
            ("escape", "Esc"),
            ("tab", "Tab"),
            ("space", "Space"),
            ("backspace", "Backspace"),
            ("delete", "Delete"),
            ("insert", "Insert"),
            ("home", "Home"),
            ("end", "End"),
            ("page_up", "Page up"),
            ("page_down", "Page down"),
            ("up", "Up"),
            ("down", "Down"),
            ("left", "Left"),
            ("right", "Right"),
            ("print_screen", "Print screen"),
            ("f4", "F4"),
            ("f12", "F12"),
        ];
        for (name, label) in cases {
            assert_eq!(key_label_on(name, false), label, "{name}");
        }
    }

    #[test]
    fn modifiers_read_as_on_a_keyboard() {
        assert_eq!(key_label_on("ctrl", false), "Ctrl");
        assert_eq!(key_label_on("alt", false), "Alt");
        assert_eq!(key_label_on("shift", false), "Shift");
    }

    #[test]
    fn meta_reads_windows_on_windows_and_meta_elsewhere() {
        assert_eq!(key_label_on("meta", true), "Windows");
        assert_eq!(key_label_on("meta", false), "Meta");
    }

    #[test]
    fn media_keys_read_with_their_words() {
        let cases = [
            ("play_pause", "Play / Pause"),
            ("next_track", "Next track"),
            ("prev_track", "Previous track"),
            ("volume_up", "Volume up"),
            ("volume_down", "Volume down"),
            ("mute", "Mute"),
            ("stop_media", "Stop"),
        ];
        for (name, label) in cases {
            assert_eq!(key_label_on(name, false), label, "{name}");
        }
    }

    #[test]
    fn letters_and_digits_are_capitals() {
        assert_eq!(key_label_on("a", false), "A");
        assert_eq!(key_label_on("7", false), "7");
    }

    #[test]
    fn every_key_the_host_accepts_reads_with_a_capital() {
        for name in deck_host::input::accepted_key_names() {
            let label = key_label_on(&name, false);
            assert!(!label.is_empty(), "{name} has no label");
            let first = label.chars().next().expect("a first letter");
            assert!(
                !first.is_lowercase(),
                "{name} reads as {label:?}, in small letters"
            );
        }
    }

    #[test]
    fn the_numpad_keys_read_as_on_the_keypad() {
        assert_eq!(key_label_on("kp5", false), "Numpad 5");
        assert_eq!(key_label_on("kp_dot", false), "Numpad .");
        assert_eq!(key_label_on("kp_divide", false), "Numpad /");
        assert_eq!(key_label_on("kp_enter", true), "Numpad Enter");
        assert_eq!(key_label_on("kp10", false), "Kp10");
    }

    #[test]
    fn a_key_the_host_does_not_know_still_reads_with_a_capital() {
        assert_eq!(key_label_on("f13", false), "F13");
        assert_eq!(key_label_on("weird_key", false), "Weird_key");
    }
}
