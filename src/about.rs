//! The About box.

use gpui_kit::{
	component::{
		ActiveTheme as _,
		button::{Button, ButtonVariants as _},
		h_flex, v_flex,
	},
	*,
};

use crate::windows;

struct AboutView;

impl Render for AboutView {
	fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		v_flex()
			.size_full()
			.p_4()
			.gap_2()
			.bg(theme.background)
			.text_color(theme.foreground)
			.text_sm()
			.child(
				div()
					.text_xl()
					.font_weight(FontWeight::BOLD)
					.child(format!("livesplit-rs {}", env!("CARGO_PKG_VERSION"))),
			)
			.child("A port of LiveSplit to Linux and macOS, written in Rust with GPUI.")
			.child(
				div()
					.text_color(theme.muted_foreground)
					.child("Timing, splits, comparisons and layout rendering come from livesplit-core, the engine behind LiveSplit One."),
			)
			.child(
				div()
					.text_color(theme.muted_foreground)
					.child("LiveSplit is made by the LiveSplit team and contributors. Both projects are MIT licensed."),
			)
			.child(div().flex_1())
			.child(
				h_flex().justify_end().child(
					Button::new("ok")
						.primary()
						.label("OK")
						.min_w(px(80.))
						.on_click(|_, window, _| window.remove_window()),
				),
			)
	}
}

pub fn open(cx: &mut App) {
	windows::open_dialog("About livesplit-rs", size(px(440.), px(230.)), cx, |_, cx| cx.new(|_| AboutView));
}
