//! LiveSplit's Settings dialog: hotkeys and general options.

use std::{cell::RefCell, rc::Rc};

use gpui_kit::{
	prelude::FluentBuilder as _,
	component::{
		ActiveTheme as _,
		button::{Button, ButtonVariants as _},
		h_flex, v_flex,
	},
	*,
};
use livesplit_core::settings::{Field, SettingsDescription, Value};

use crate::{
	config::Config,
	settings_form::{OnChange, SettingsForm},
	state::app,
	windows,
};

/// Number of hotkey fields that come from livesplit-core's `HotkeyConfig`.
fn hotkey_field_count(config: &Config, lang: livesplit_core::Lang) -> usize {
	config.hotkeys.settings_description(lang).fields.len()
}

pub struct SettingsView {
	draft: Rc<RefCell<Config>>,
	form: SettingsForm,
}

pub fn open(cx: &mut App) {
	let entity = app(cx);
	if windows::activate(entity.read(cx).settings_window, cx) {
		return;
	}
	let handle = windows::open_tool_window("Settings", size(px(620.), px(620.)), cx, |window, cx| {
		cx.new(|cx| SettingsView::new(window, cx))
	});
	entity.update(cx, |state, _| state.settings_window = handle);
}

fn closed(cx: &mut App) {
	app(cx).update(cx, |state, _| state.settings_window = None);
}

impl SettingsView {
	fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
		let state = app(cx).read(cx);
		let lang = state.lang;
		let draft = Rc::new(RefCell::new(state.config.clone()));

		let form_draft = draft.clone();
		let on_change: OnChange = Rc::new(move |index, value, window, _| {
			let mut config = form_draft.borrow_mut();
			let hotkeys = hotkey_field_count(&config, lang);
			if index < hotkeys {
				let _ = config.hotkeys.set_value(index, value);
			} else {
				match (index - hotkeys, value) {
					(0, Value::Bool(value)) => config.global_hotkeys = value,
					(1, Value::Bool(value)) => config.double_tap_prevention = value,
					(2, Value::String(value)) => {
						if let Ok(delay) = value.trim().parse::<f64>() {
							config.hotkey_delay = delay.max(0.0);
						}
					}
					(3, Value::Bool(value)) => config.warn_on_reset = value,
					(4, Value::UInt(value)) => config.refresh_rate = value.clamp(1, 240) as u32,
					(5, Value::Bool(value)) => config.start_server = value,
					(6, Value::UInt(value)) => {
						if let Ok(port) = u16::try_from(value) {
							config.server_port = port;
						}
					}
					_ => {}
				}
			}
			window.refresh();
		});

		window.on_window_should_close(cx, |_, cx| {
			closed(cx);
			true
		});

		Self {
			draft,
			form: SettingsForm::new("settings", on_change, cx),
		}
	}

	fn description(&self, lang: livesplit_core::Lang) -> SettingsDescription {
		let config = self.draft.borrow();
		let mut description = config.hotkeys.settings_description(lang);
		let field = |text: &'static str, tooltip: &'static str, value: Value| Field::new(text.into(), tooltip.into(), value);
		description.fields.extend([
			field(
				"Global Hotkeys",
				"Hotkeys also work while other programs are focused.",
				Value::Bool(config.global_hotkeys),
			),
			field(
				"Double Tap Prevention",
				"Ignores a second split, reset, skip or undo within 300 milliseconds.",
				Value::Bool(config.double_tap_prevention),
			),
			field(
				"Hotkey Delay (Seconds)",
				"Delays every hotkey by this many seconds.",
				Value::String(config.hotkey_delay.to_string()),
			),
			field(
				"Warn On Reset If Better Times",
				"Asks whether to keep new best times when resetting.",
				Value::Bool(config.warn_on_reset),
			),
			field(
				"Refresh Rate",
				"How many times per second the timer is redrawn.",
				Value::UInt(config.refresh_rate as u64),
			),
			field(
				"Start TCP Server",
				"Lets other programs and \"livesplit-rs --send\" control the timer.",
				Value::Bool(config.start_server),
			),
			field(
				"Server Port",
				"The port of the TCP server.",
				Value::UInt(config.server_port as u64),
			),
		]);
		description
	}

	fn finish(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
		if keep {
			let draft = self.draft.borrow().clone();
			app(cx).update(cx, |state, cx| {
				let hotkeys_changed = draft.hotkeys != state.config.hotkeys || draft.global_hotkeys != state.config.global_hotkeys;
				let server_changed =
					draft.start_server != state.config.start_server || draft.server_port != state.config.server_port;
				state.config = draft;
				if hotkeys_changed {
					state.apply_hotkey_settings();
				}
				if server_changed {
					state.apply_server_settings();
				}
				state.save_config();
				cx.notify();
			});
		}
		closed(cx);
		window.remove_window();
	}
}

impl Render for SettingsView {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme().clone();
		let state = app(cx).read(cx);
		let lang = state.lang;
		let status = state.hotkey_status();
		let server_error = state.server_error.clone();
		let description = self.description(lang);
		let form = self.form.render(&description, window, cx);

		v_flex()
			.size_full()
			.bg(theme.background)
			.text_color(theme.foreground)
			.p_3()
			.gap_3()
			.child(
				div()
					.id("settings")
					.flex_1()
					.p_2()
					.border_1()
					.border_color(theme.border)
					.rounded(px(4.))
					.overflow_y_scroll()
					.child(form),
			)
			.when_some(status, |this, status| {
				this.child(div().text_xs().text_color(theme.muted_foreground).child(status))
			})
			.when_some(server_error, |this, error| {
				this.child(div().text_xs().text_color(theme.danger).child(format!("TCP server: {error}")))
			})
			.child(
				h_flex()
					.justify_end()
					.gap_2()
					.child(
						Button::new("ok")
							.primary()
							.label("OK")
							.min_w(px(80.))
							.on_click(cx.listener(|this, _, window, cx| this.finish(true, window, cx))),
					)
					.child(
						Button::new("cancel")
							.label("Cancel")
							.min_w(px(80.))
							.on_click(cx.listener(|this, _, window, cx| this.finish(false, window, cx))),
					),
			)
	}
}
