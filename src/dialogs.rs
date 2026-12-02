//! Small modal-style windows: LiveSplit's message boxes and text prompts.

use gpui_kit::{
	component::{
		ActiveTheme as _,
		button::{Button, ButtonVariants as _},
		h_flex,
		input::{Input, InputEvent, InputState},
		v_flex,
	},
	*,
};

use crate::windows;

struct MessageBox {
	message: SharedString,
	buttons: Vec<SharedString>,
	answer: flume::Sender<usize>,
}

impl Render for MessageBox {
	fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let buttons = self.buttons.iter().enumerate().map(|(index, label)| {
			let answer = self.answer.clone();
			let mut button = Button::new(("answer", index)).label(label.clone()).min_w(px(80.));
			if index == 0 {
				button = button.primary();
			}
			button.on_click(move |_, window, _| {
				let _ = answer.send(index);
				window.remove_window();
			})
		});

		v_flex()
			.size_full()
			.p_4()
			.gap_4()
			.bg(cx.theme().background)
			.text_color(cx.theme().foreground)
			.text_sm()
			.child(div().flex_1().child(self.message.clone()))
			.child(h_flex().justify_end().gap_2().children(buttons))
	}
}

/// Shows a message box and resolves to the index of the clicked button, or
/// `None` if the window was closed.
pub fn message_box<M: Into<SharedString>>(
	title: &str,
	message: M,
	buttons: &[&str],
	cx: &mut App,
) -> impl Future<Output = Option<usize>> + 'static + use<M> {
	let (answer, receiver) = flume::bounded(1);
	let message = message.into();
	let buttons = buttons.iter().map(|label| SharedString::from(label.to_string())).collect();
	let lines = message.lines().count().max(1) as f32;
	windows::open_dialog(title, size(px(420.), px(110. + lines * 18.)), cx, |_, cx| {
		cx.new(|_| MessageBox {
			message,
			buttons,
			answer,
		})
	});
	async move { receiver.recv_async().await.ok() }
}

/// Shows an error message with a single OK button.
pub fn error(title: &str, message: impl Into<SharedString>, cx: &mut App) {
	let answer = message_box(title, message, &["OK"], cx);
	cx.spawn(async move |_| {
		answer.await;
	})
	.detach();
}

struct TextPrompt {
	message: SharedString,
	input: Entity<InputState>,
	answer: flume::Sender<String>,
	_subscription: Subscription,
}

impl TextPrompt {
	fn submit(&self, window: &mut Window, cx: &mut App) {
		let _ = self.answer.send(self.input.read(cx).value().to_string());
		window.remove_window();
	}
}

impl Render for TextPrompt {
	fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		v_flex()
			.size_full()
			.p_4()
			.gap_3()
			.bg(cx.theme().background)
			.text_color(cx.theme().foreground)
			.text_sm()
			.child(self.message.clone())
			.child(Input::new(&self.input))
			.child(
				h_flex()
					.justify_end()
					.gap_2()
					.child(
						Button::new("ok")
							.primary()
							.label("OK")
							.min_w(px(80.))
							.on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
					)
					.child(
						Button::new("cancel")
							.label("Cancel")
							.min_w(px(80.))
							.on_click(|_, window, _| window.remove_window()),
					),
			)
	}
}

/// Asks the user for a line of text. Resolves to `None` when cancelled.
pub fn prompt_text<M: Into<SharedString>, I: Into<SharedString>>(
	title: &str,
	message: M,
	initial: I,
	cx: &mut App,
) -> impl Future<Output = Option<String>> + 'static + use<M, I> {
	let (answer, receiver) = flume::bounded(1);
	let message = message.into();
	let initial = initial.into();
	windows::open_dialog(title, size(px(380.), px(150.)), cx, |window, cx| {
		cx.new(|cx| {
			let input = cx.new(|cx| InputState::new(window, cx).default_value(initial));
			input.update(cx, |input, cx| input.focus(window, cx));
			let subscription = cx.subscribe_in(&input, window, |this: &mut TextPrompt, _, event: &InputEvent, window, cx| {
				if let InputEvent::PressEnter { .. } = event {
					this.submit(window, cx);
				}
			});
			TextPrompt {
				message,
				input,
				answer,
				_subscription: subscription,
			}
		})
	});
	async move { receiver.recv_async().await.ok() }
}
