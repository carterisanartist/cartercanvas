//! Android `KeyEvent` key codes and meta state as egui keys and modifiers.

use egui::{Key, Modifiers};

/// `KeyEvent.META_SHIFT_ON`.
pub const META_SHIFT_ON: i32 = 0x1;
/// `KeyEvent.META_ALT_ON`.
pub const META_ALT_ON: i32 = 0x2;
/// `KeyEvent.META_CTRL_ON`.
pub const META_CTRL_ON: i32 = 0x1000;
/// `KeyEvent.META_META_ON` (the Windows / Search / Command key).
pub const META_META_ON: i32 = 0x10000;

/// The held modifiers in a `KeyEvent.getMetaState()`. Ctrl or Meta is egui's Command, so the
/// desktop shortcuts (Ctrl+Z, Ctrl+S) work from a hardware keyboard.
pub fn modifiers(meta: i32) -> Modifiers {
    let ctrl = meta & META_CTRL_ON != 0;
    let meta_key = meta & META_META_ON != 0;
    Modifiers { alt: meta & META_ALT_ON != 0, ctrl, shift: meta & META_SHIFT_ON != 0, mac_cmd: false, command: ctrl || meta_key }
}

/// The egui key for an Android key code, or `None` for keys the app doesn't handle (volume,
/// media, Back), which the host passes on to the system.
pub fn key(code: i32) -> Option<Key> {
    const LETTERS: [Key; 26] = [
        Key::A,
        Key::B,
        Key::C,
        Key::D,
        Key::E,
        Key::F,
        Key::G,
        Key::H,
        Key::I,
        Key::J,
        Key::K,
        Key::L,
        Key::M,
        Key::N,
        Key::O,
        Key::P,
        Key::Q,
        Key::R,
        Key::S,
        Key::T,
        Key::U,
        Key::V,
        Key::W,
        Key::X,
        Key::Y,
        Key::Z,
    ];
    const DIGITS: [Key; 10] = [Key::Num0, Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
    const FUNCTION: [Key; 12] = [Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7, Key::F8, Key::F9, Key::F10, Key::F11, Key::F12];
    let index = |base: i32| usize::try_from(code - base).ok();
    Some(match code {
        29..=54 => *LETTERS.get(index(29)?)?,
        7..=16 => *DIGITS.get(index(7)?)?,
        144..=153 => *DIGITS.get(index(144)?)?,
        131..=142 => *FUNCTION.get(index(131)?)?,
        19 => Key::ArrowUp,
        20 => Key::ArrowDown,
        21 => Key::ArrowLeft,
        22 => Key::ArrowRight,
        66 | 160 => Key::Enter,
        67 => Key::Backspace,
        112 => Key::Delete,
        61 => Key::Tab,
        62 => Key::Space,
        111 => Key::Escape,
        122 => Key::Home,
        123 => Key::End,
        92 => Key::PageUp,
        93 => Key::PageDown,
        124 => Key::Insert,
        69 | 156 => Key::Minus,
        70 => Key::Equals,
        81 | 157 => Key::Plus,
        71 => Key::OpenBracket,
        72 => Key::CloseBracket,
        73 => Key::Backslash,
        74 => Key::Semicolon,
        75 => Key::Quote,
        76 | 154 => Key::Slash,
        55 => Key::Comma,
        56 | 158 => Key::Period,
        68 => Key::Backtick,
        _ => return None,
    })
}

/// Whether a key press that produced `text` should also type it: not while Ctrl or Meta is held
/// (those are shortcuts) and never control characters (Enter, Tab and Backspace are keys).
pub fn types_text(meta: i32, text: &str) -> bool {
    meta & (META_CTRL_ON | META_META_ON) == 0 && !text.is_empty() && !text.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_digits_and_function_keys_map() {
        assert_eq!(key(29), Some(Key::A));
        assert_eq!(key(54), Some(Key::Z));
        assert_eq!(key(7), Some(Key::Num0));
        assert_eq!(key(16), Some(Key::Num9));
        assert_eq!(key(149), Some(Key::Num5));
        assert_eq!(key(131), Some(Key::F1));
        assert_eq!(key(142), Some(Key::F12));
        assert_eq!(key(66), Some(Key::Enter));
        assert_eq!(key(67), Some(Key::Backspace));
        assert_eq!(key(112), Some(Key::Delete));
    }

    #[test]
    fn system_keys_and_hostile_codes_are_left_alone() {
        for code in [4, 24, 25, 85, -1, i32::MIN, i32::MAX, 1000] {
            assert_eq!(key(code), None, "{code}");
        }
    }

    #[test]
    fn ctrl_and_meta_are_command() {
        let m = modifiers(META_CTRL_ON | META_SHIFT_ON);
        assert!(m.ctrl && m.command && m.shift && !m.alt && !m.mac_cmd);
        let m = modifiers(META_META_ON);
        assert!(m.command && !m.ctrl);
        assert_eq!(modifiers(0), Modifiers::NONE);
    }

    #[test]
    fn shortcuts_and_control_characters_do_not_type() {
        assert!(types_text(META_SHIFT_ON, "A"));
        assert!(!types_text(META_CTRL_ON, "z"));
        assert!(!types_text(META_META_ON, "s"));
        assert!(!types_text(0, "\n"));
        assert!(!types_text(0, "\t"));
        assert!(!types_text(0, ""));
        assert!(types_text(META_ALT_ON, "é"));
    }
}
