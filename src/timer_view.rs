//! The main LiveSplit window: the rendered layout, the right-click menu,
//! dragging and resizing, and hotkeys while the window is focused.

use std::{sync::Arc, time::Duration};

use gpui_kit::{
	component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem},
	*,
};
use image::{Frame, RgbaImage};
use livesplit_core::{TimerPhase, TimingMethod, rendering::software::BorrowedRenderer};

use crate::{
	about,
	commands::{Command, Source},
	keys, layout_editor, run_editor, settings_window,
	state::{self, app},
};

/// Width of the invisible border that resizes the borderless window.
const RESIZE_BORDER: f32 = 6.0;

pub struct TimerView {
	renderer: BorrowedRenderer,
	pixels: Vec<u8>,
	size: [u32; 2],
	image: Option<Arc<RenderImage>>,
	uploaded: Vec<u8>,
	focus: FocusHandle,
	hovered_edge: Option<ResizeEdge>,
	_ticker: Task<()>,
	_observer: Subscription,
}

impl TimerView {
	pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
		let focus = cx.focus_handle();
		window.focus(&focus, cx);

		let entity = app(cx);
		let observer = cx.observe(&entity, |_, _, cx| cx.notify());

		// LiveSplit repaints at its configured refresh rate while a run is
		// active. When idle, a slow tick is enough because every state change
		// also notifies the window directly.
		let ticker = cx.spawn(async move |this, cx| {
			loop {
				let interval = cx.update(|cx| {
					let state = app(cx).read(cx);
					match state.timer_phase() {
						TimerPhase::Running => 1.0 / state.config.refresh_rate.clamp(1, 240) as f64,
						_ => 0.1,
					}
				});
				cx.background_executor().timer(Duration::from_secs_f64(interval)).await;
				if this.update(cx, |_, cx| cx.notify()).is_err() {
					break;
				}
			}
		});

		window.on_window_should_close(cx, |window, cx| {
			let viewport = window.viewport_size();
			app(cx).update(cx, |state, _| {
				state.config.window = Some(crate::config::WindowGeometry {
					width: f32::from(viewport.width),
					height: f32::from(viewport.height),
				});
			});
			state::quit(cx);
			false
		});

		Self {
			renderer: BorrowedRenderer::new(),
			pixels: Vec::new(),
			size: [0, 0],
			image: None,
			uploaded: Vec::new(),
			focus,
			hovered_edge: None,
			_ticker: ticker,
			_observer: observer,
		}
	}

	/// Renders the layout with livesplit-core's software renderer and turns the
	/// result into a GPU image when it changed.
	fn render_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let scale = window.scale_factor();
		let viewport = window.viewport_size();
		let width = (f32::from(viewport.width) * scale).round().max(1.0) as u32;
		let height = (f32::from(viewport.height) * scale).round().max(1.0) as u32;

		let force_redraw = self.size != [width, height];
		if force_redraw {
			self.size = [width, height];
			self.pixels = vec![0; width as usize * height as usize * 4];
		}

		let entity = app(cx);
		entity.update(cx, |state, _| state.update_layout_state());
		let state = entity.read(cx);
		let new_size = self.renderer.render(
			&state.layout_state,
			&state.image_cache,
			&mut self.pixels,
			[width, height],
			width,
			force_redraw,
		);

		if force_redraw || self.uploaded != self.pixels {
			self.uploaded.clone_from(&self.pixels);
			let mut bgra = self.pixels.clone();
			for pixel in bgra.as_chunks_mut::<4>().0 {
				pixel.swap(0, 2);
			}
			if let Some(buffer) = RgbaImage::from_raw(width, height, bgra) {
				let image = Arc::new(RenderImage::new([Frame::new(buffer)]));
				if let Some(old) = self.image.replace(image) {
					let _ = window.drop_image(old);
				}
			}
		}

		// The layout asks for a different size when components grow or shrink.
		if let Some([new_width, new_height]) = new_size {
			let target = size(px(new_width / scale), px(new_height / scale));
			if (target.width - viewport.width).abs() > px(1.) || (target.height - viewport.height).abs() > px(1.) {
				window.resize(target);
			}
		}
	}

	fn resize_edge(position: Point<Pixels>, window: &Window) -> Option<ResizeEdge> {
		let viewport = window.viewport_size();
		let border = px(RESIZE_BORDER);
		let left = position.x < border;
		let right = position.x > viewport.width - border;
		let top = position.y < border;
		let bottom = position.y > viewport.height - border;
		match (left, right, top, bottom) {
			(true, _, true, _) => Some(ResizeEdge::TopLeft),
			(_, true, true, _) => Some(ResizeEdge::TopRight),
			(true, _, _, true) => Some(ResizeEdge::BottomLeft),
			(_, true, _, true) => Some(ResizeEdge::BottomRight),
			(true, _, _, _) => Some(ResizeEdge::Left),
			(_, true, _, _) => Some(ResizeEdge::Right),
			(_, _, true, _) => Some(ResizeEdge::Top),
			(_, _, _, true) => Some(ResizeEdge::Bottom),
			_ => None,
		}
	}

	fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
		if event.is_held {
			return;
		}
		let state = app(cx).read(cx);
		if !state.local_hotkeys_active() {
			return;
		}
		let hotkeys = state.config.hotkeys;
		let keystroke = &event.keystroke;
		let command = if keys::matches(keystroke, hotkeys.split) {
			Command::SplitOrStart
		} else if keys::matches(keystroke, hotkeys.reset) {
			Command::Reset
		} else if keys::matches(keystroke, hotkeys.undo) {
			Command::UndoSplit
		} else if keys::matches(keystroke, hotkeys.skip) {
			Command::SkipSplit
		} else if keys::matches(keystroke, hotkeys.pause) {
			Command::TogglePauseOrStart
		} else if keys::matches(keystroke, hotkeys.undo_all_pauses) {
			Command::UndoAllPauses
		} else if keys::matches(keystroke, hotkeys.previous_comparison) {
			Command::PreviousComparison
		} else if keys::matches(keystroke, hotkeys.next_comparison) {
			Command::NextComparison
		} else if keys::matches(keystroke, hotkeys.toggle_timing_method) {
			Command::ToggleTimingMethod
		} else {
			return;
		};
		state::handle_command(command, Source::Hotkey, cx);
		cx.stop_propagation();
	}
}

fn command_item(label: &str, command: Command, enabled: bool) -> PopupMenuItem {
	PopupMenuItem::new(label.to_string())
		.disabled(!enabled)
		.on_click(move |_, _, cx| state::handle_command(command.clone(), Source::Ui, cx))
}

fn build_menu(menu: PopupMenu, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
	let entity = app(cx);
	let state = entity.read(cx);
	let phase = state.timer_phase();
	let (comparisons, current_comparison, timing_method) = {
		let timer = state.timer.read().unwrap();
		(
			timer.run().comparisons().map(str::to_string).collect::<Vec<_>>(),
			timer.current_comparison().to_string(),
			timer.current_timing_method(),
		)
	};
	let recent_splits = state.config.recent_splits.clone();
	let recent_layouts = state.config.recent_layouts.clone();
	let editing_splits = state.run_editor_window.is_some();
	let editing_layout = state.layout_editor_window.is_some();
	let global_hotkeys = state.config.global_hotkeys;
	let server_running = state.server_running();
	let max_height = window.viewport_size().height - px(4.);

	menu.min_w(px(190.))
		.max_h(max_height)
		.scrollable(true)
		.item(
			PopupMenuItem::new("Edit Splits...")
				.disabled(phase != TimerPhase::NotRunning && !editing_splits)
				.on_click(|_, _, cx| run_editor::open(cx)),
		)
		.submenu("Open Splits", window, cx, move |mut menu, _, _| {
			for recent in &recent_splits {
				let path = recent.path.clone();
				menu = menu.item(
					PopupMenuItem::new(recent.label()).on_click(move |_, _, cx| state::open_splits_path(path.clone(), cx)),
				);
			}
			if !recent_splits.is_empty() {
				menu = menu.separator();
			}
			menu.item(PopupMenuItem::new("From File...").on_click(|_, _, cx| state::open_splits_dialog(cx)))
		})
		.item(PopupMenuItem::new("Save Splits").on_click(|_, _, cx| state::save_splits_command(false, cx)))
		.item(PopupMenuItem::new("Save Splits As...").on_click(|_, _, cx| state::save_splits_command(true, cx)))
		.item(
			PopupMenuItem::new("Close Splits")
				.disabled(editing_splits)
				.on_click(|_, _, cx| state::close_splits(cx)),
		)
		.separator()
		.submenu("Control", window, cx, move |menu, _, _| {
			let running = phase != TimerPhase::NotRunning;
			let pause_label = if phase == TimerPhase::Paused { "Resume" } else { "Pause" };
			menu.item(command_item(
				if running { "Split" } else { "Start" },
				Command::SplitOrStart,
				phase != TimerPhase::Ended,
			))
			.item(command_item("Reset", Command::Reset, running))
			.item(command_item("Undo Split", Command::UndoSplit, running))
			.item(command_item("Skip Split", Command::SkipSplit, running))
			.item(command_item(pause_label, Command::TogglePauseOrStart, running && phase != TimerPhase::Ended))
			.item(command_item("Undo All Pauses", Command::UndoAllPauses, running))
			.separator()
			.item(PopupMenuItem::new("Global Hotkeys").checked(global_hotkeys).on_click(|_, _, cx| {
				app(cx).update(cx, |state, cx| {
					state.config.global_hotkeys = !state.config.global_hotkeys;
					state.apply_hotkey_settings();
					state.save_config();
					cx.notify();
				});
			}))
			.item(PopupMenuItem::new(if server_running { "Stop TCP Server" } else { "Start TCP Server" }).on_click(
				|_, _, cx| {
					app(cx).update(cx, |state, cx| {
						state.config.start_server = !state.server_running();
						state.apply_server_settings();
						state.save_config();
						cx.notify();
					});
				},
			))
		})
		.submenu("Compare Against", window, cx, move |mut menu, _, _| {
			for comparison in &comparisons {
				let name = comparison.clone();
				menu = menu.item(
					PopupMenuItem::new(comparison.clone())
						.checked(*comparison == current_comparison)
						.on_click(move |_, _, cx| {
							state::handle_command(Command::SetComparison(name.clone()), Source::Ui, cx)
						}),
				);
			}
			menu.separator()
				.item(
					PopupMenuItem::new("Real Time")
						.checked(timing_method == TimingMethod::RealTime)
						.on_click(|_, _, cx| state::set_timing_method(TimingMethod::RealTime, cx)),
				)
				.item(
					PopupMenuItem::new("Game Time")
						.checked(timing_method == TimingMethod::GameTime)
						.on_click(|_, _, cx| state::set_timing_method(TimingMethod::GameTime, cx)),
				)
		})
		.separator()
		.item(PopupMenuItem::new("Edit Layout...").on_click(|_, _, cx| layout_editor::open(cx)))
		.submenu("Open Layout", window, cx, move |mut menu, _, _| {
			for path in &recent_layouts {
				let label = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
				let path = path.clone();
				menu = menu.item(
					PopupMenuItem::new(label)
						.disabled(editing_layout)
						.on_click(move |_, _, cx| state::open_layout_path(path.clone(), cx)),
				);
			}
			if !recent_layouts.is_empty() {
				menu = menu.separator();
			}
			menu.item(
				PopupMenuItem::new("From File...")
					.disabled(editing_layout)
					.on_click(|_, _, cx| state::open_layout_dialog(cx)),
			)
			.item(
				PopupMenuItem::new("Default")
					.disabled(editing_layout)
					.on_click(|_, _, cx| state::open_default_layout(cx)),
			)
		})
		.item(
			PopupMenuItem::new("Save Layout")
				.disabled(editing_layout)
				.on_click(|_, _, cx| state::save_layout_command(false, cx)),
		)
		.item(
			PopupMenuItem::new("Save Layout As...")
				.disabled(editing_layout)
				.on_click(|_, _, cx| state::save_layout_command(true, cx)),
		)
		.separator()
		.item(PopupMenuItem::new("Settings...").on_click(|_, _, cx| settings_window::open(cx)))
		.separator()
		.item(PopupMenuItem::new("About").on_click(|_, _, cx| about::open(cx)))
		.item(PopupMenuItem::new("Exit").on_click(|_, _, cx| state::quit(cx)))
}

impl Render for TimerView {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		self.render_layout(window, cx);
		let image = self.image.clone();

		let cursor = match self.hovered_edge {
			Some(ResizeEdge::Left | ResizeEdge::Right) => CursorStyle::ResizeLeftRight,
			Some(ResizeEdge::Top | ResizeEdge::Bottom) => CursorStyle::ResizeUpDown,
			Some(ResizeEdge::TopLeft | ResizeEdge::BottomRight) => CursorStyle::ResizeUpLeftDownRight,
			Some(ResizeEdge::TopRight | ResizeEdge::BottomLeft) => CursorStyle::ResizeUpRightDownLeft,
			None => CursorStyle::Arrow,
		};

		div()
			.id("timer")
			.size_full()
			.track_focus(&self.focus)
			.cursor(cursor)
			.on_key_down(cx.listener(Self::on_key_down))
			.on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
				let edge = Self::resize_edge(event.position, window);
				if edge != this.hovered_edge {
					this.hovered_edge = edge;
					cx.notify();
				}
			}))
			.on_mouse_down(MouseButton::Left, |event, window, _| match Self::resize_edge(event.position, window) {
				Some(edge) => window.start_window_resize(edge),
				None => window.start_window_move(),
			})
			.on_scroll(|event, window, cx| {
				let delta = event.delta.pixel_delta(window.line_height());
				if delta.y != px(0.) {
					app(cx).update(cx, |state, cx| {
						state.scroll_layout(delta.y > px(0.));
						cx.notify();
					});
				}
			})
			.child(
				canvas(
					|_, _, _| {},
					move |bounds, _, window, _| {
						if let Some(image) = image {
							let _ = window.paint_image(bounds, bounds, Corners::default(), image, 0, false);
						}
					},
				)
				.size_full(),
			)
			.context_menu(build_menu)
	}
}
