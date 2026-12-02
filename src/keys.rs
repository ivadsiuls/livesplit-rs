//! Converts GPUI keystrokes into livesplit-core hotkeys, for hotkeys handled
//! by the focused timer window and for recording hotkeys in the settings.

use gpui_kit::Keystroke;
use livesplit_core::hotkey::{Hotkey, KeyCode, Modifiers};

fn key_code(key: &str) -> Option<KeyCode> {
	use KeyCode::*;
	let code = match key {
		"a" => KeyA,
		"b" => KeyB,
		"c" => KeyC,
		"d" => KeyD,
		"e" => KeyE,
		"f" => KeyF,
		"g" => KeyG,
		"h" => KeyH,
		"i" => KeyI,
		"j" => KeyJ,
		"k" => KeyK,
		"l" => KeyL,
		"m" => KeyM,
		"n" => KeyN,
		"o" => KeyO,
		"p" => KeyP,
		"q" => KeyQ,
		"r" => KeyR,
		"s" => KeyS,
		"t" => KeyT,
		"u" => KeyU,
		"v" => KeyV,
		"w" => KeyW,
		"x" => KeyX,
		"y" => KeyY,
		"z" => KeyZ,
		"0" => Digit0,
		"1" => Digit1,
		"2" => Digit2,
		"3" => Digit3,
		"4" => Digit4,
		"5" => Digit5,
		"6" => Digit6,
		"7" => Digit7,
		"8" => Digit8,
		"9" => Digit9,
		"f1" => F1,
		"f2" => F2,
		"f3" => F3,
		"f4" => F4,
		"f5" => F5,
		"f6" => F6,
		"f7" => F7,
		"f8" => F8,
		"f9" => F9,
		"f10" => F10,
		"f11" => F11,
		"f12" => F12,
		"f13" => F13,
		"f14" => F14,
		"f15" => F15,
		"f16" => F16,
		"f17" => F17,
		"f18" => F18,
		"f19" => F19,
		"f20" => F20,
		"f21" => F21,
		"f22" => F22,
		"f23" => F23,
		"f24" => F24,
		"space" => Space,
		"enter" => Enter,
		"tab" => Tab,
		"backspace" => Backspace,
		"escape" => Escape,
		"delete" => Delete,
		"insert" => Insert,
		"home" => Home,
		"end" => End,
		"pageup" => PageUp,
		"pagedown" => PageDown,
		"up" => ArrowUp,
		"down" => ArrowDown,
		"left" => ArrowLeft,
		"right" => ArrowRight,
		"-" | "_" => Minus,
		"=" | "+" => Equal,
		"[" | "{" => BracketLeft,
		"]" | "}" => BracketRight,
		"\\" | "|" => Backslash,
		";" | ":" => Semicolon,
		"'" | "\"" => Quote,
		"," | "<" => Comma,
		"." | ">" => Period,
		"/" | "?" => Slash,
		"`" | "~" => Backquote,
		"multiply" => NumpadMultiply,
		"add" => NumpadAdd,
		"subtract" => NumpadSubtract,
		"divide" => NumpadDivide,
		"decimal" => NumpadDecimal,
		_ => return None,
	};
	Some(code)
}

/// GPUI reports keypad digits as plain digits, so a configured numpad hotkey
/// also matches the corresponding digit key.
fn numpad_equivalent(code: KeyCode) -> Option<KeyCode> {
	use KeyCode::*;
	Some(match code {
		Digit0 => Numpad0,
		Digit1 => Numpad1,
		Digit2 => Numpad2,
		Digit3 => Numpad3,
		Digit4 => Numpad4,
		Digit5 => Numpad5,
		Digit6 => Numpad6,
		Digit7 => Numpad7,
		Digit8 => Numpad8,
		Digit9 => Numpad9,
		Enter => NumpadEnter,
		Period => NumpadDecimal,
		Slash => NumpadDivide,
		Minus => NumpadSubtract,
		_ => return None,
	})
}

pub fn modifiers(keystroke: &Keystroke) -> Modifiers {
	let mut modifiers = Modifiers::empty();
	if keystroke.modifiers.shift {
		modifiers |= Modifiers::SHIFT;
	}
	if keystroke.modifiers.control {
		modifiers |= Modifiers::CONTROL;
	}
	if keystroke.modifiers.alt {
		modifiers |= Modifiers::ALT;
	}
	if keystroke.modifiers.platform {
		modifiers |= Modifiers::META;
	}
	modifiers
}

/// The hotkey for a keystroke, if the key is one livesplit-core knows.
pub fn hotkey(keystroke: &Keystroke) -> Option<Hotkey> {
	let key = keystroke.key.to_ascii_lowercase();
	key_code(&key).map(|code| code.with_modifiers(modifiers(keystroke)))
}

/// Whether a keystroke triggers a configured hotkey.
pub fn matches(keystroke: &Keystroke, configured: Option<Hotkey>) -> bool {
	let (Some(configured), Some(pressed)) = (configured, hotkey(keystroke)) else {
		return false;
	};
	if configured.modifiers != pressed.modifiers {
		return false;
	}
	configured.key_code == pressed.key_code || numpad_equivalent(pressed.key_code) == Some(configured.key_code)
}
