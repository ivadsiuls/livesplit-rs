//! LiveSplit's Splits Editor: game and category, offset, attempts, segments,
//! times and comparisons.

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use gpui_kit::{
	prelude::FluentBuilder as _,
	component::{
		ActiveTheme as _, Disableable as _, Sizable as _,
		button::{Button, ButtonVariants as _},
		h_flex,
		input::{Input, InputEvent, InputState},
		menu::{DropdownMenu as _, PopupMenuItem},
		v_flex,
	},
	*,
};
use livesplit_core::{
	Lang, TimingMethod,
	run::{
		self,
		editor::{RowState as Row, State as EditorState},
	},
	settings::{Image as LsImage, ImageId},
};

use crate::{dialogs, state::app, windows};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Column {
	Name,
	SplitTime,
	SegmentTime,
	BestSegment,
	Comparison(usize),
}

const ICON_WIDTH: f32 = 28.;
const NAME_WIDTH: f32 = 200.;
const TIME_WIDTH: f32 = 110.;

pub struct RunEditorView {
	editor: Option<run::Editor>,
	lang: Lang,
	game: Entity<InputState>,
	category: Entity<InputState>,
	offset: Entity<InputState>,
	attempts: Entity<InputState>,
	cell: Entity<InputState>,
	editing: Option<(usize, Column)>,
	icons: HashMap<ImageId, Option<Arc<Image>>>,
	_subscriptions: Vec<Subscription>,
}

/// Opens the splits editor, or focuses it if it is already open.
pub fn open(cx: &mut App) {
	let entity = app(cx);
	if windows::activate(entity.read(cx).run_editor_window, cx) {
		return;
	}
	let run = entity.read(cx).timer.read().unwrap().run().clone();
	let Ok(editor) = run::Editor::new(run) else {
		dialogs::error("Error", "The splits could not be edited.", cx);
		return;
	};
	let handle = windows::open_tool_window("Splits Editor", size(px(860.), px(600.)), cx, |window, cx| {
		cx.new(|cx| RunEditorView::new(editor, window, cx))
	});
	entity.update(cx, |state, cx| {
		state.run_editor_window = handle;
		cx.notify();
	});
}

fn closed(cx: &mut App) {
	app(cx).update(cx, |state, cx| {
		state.run_editor_window = None;
		cx.notify();
	});
}

fn image_format(data: &[u8]) -> Option<ImageFormat> {
	Some(if data.starts_with(b"\x89PNG") {
		ImageFormat::Png
	} else if data.starts_with(&[0xFF, 0xD8]) {
		ImageFormat::Jpeg
	} else if data.starts_with(b"GIF8") {
		ImageFormat::Gif
	} else if data.starts_with(b"BM") {
		ImageFormat::Bmp
	} else if data.len() > 12 && &data[8..12] == b"WEBP" {
		ImageFormat::Webp
	} else if data.starts_with(b"<") {
		ImageFormat::Svg
	} else {
		return None;
	})
}

async fn pick_image(cx: &mut AsyncApp) -> Option<LsImage> {
	let receiver = cx.update(|cx| {
		cx.prompt_for_paths(PathPromptOptions {
			files: true,
			directories: false,
			multiple: false,
			prompt: Some("Select Icon".into()),
		})
	});
	let Ok(Ok(Some(mut paths))) = receiver.await else {
		return None;
	};
	let path: PathBuf = paths.pop()?;
	let mut buffer = Vec::new();
	LsImage::from_file(&path, &mut buffer, LsImage::ICON).ok()
}

impl RunEditorView {
	fn new(editor: run::Editor, window: &mut Window, cx: &mut Context<Self>) -> Self {
		let lang = app(cx).read(cx).lang;
		let run = editor.run();
		let game_name = run.game_name().to_string();
		let category_name = run.category_name().to_string();
		let attempt_count = run.attempt_count().to_string();
		let offset_text = app(cx).update(cx, |state, _| editor.state(&mut state.image_cache, lang).offset);

		let game = cx.new(|cx| InputState::new(window, cx).default_value(game_name));
		let category = cx.new(|cx| InputState::new(window, cx).default_value(category_name));
		let offset = cx.new(|cx| InputState::new(window, cx).default_value(offset_text));
		let attempts = cx.new(|cx| InputState::new(window, cx).default_value(attempt_count));
		let cell = cx.new(|cx| InputState::new(window, cx));

		let subscriptions = vec![
			cx.subscribe_in(&game, window, |this, input, event: &InputEvent, _, cx| {
				if let InputEvent::Change = event {
					let text = input.read(cx).value().to_string();
					this.with_editor(cx, |editor, _| editor.set_game_name(text));
				}
			}),
			cx.subscribe_in(&category, window, |this, input, event: &InputEvent, _, cx| {
				if let InputEvent::Change = event {
					let text = input.read(cx).value().to_string();
					this.with_editor(cx, |editor, _| editor.set_category_name(text));
				}
			}),
			cx.subscribe_in(&offset, window, |this, input, event: &InputEvent, _, cx| {
				if let InputEvent::Change = event {
					let text = input.read(cx).value().to_string();
					this.with_editor(cx, |editor, lang| {
						let _ = editor.parse_and_set_offset(&text, lang);
					});
				}
			}),
			cx.subscribe_in(&attempts, window, |this, input, event: &InputEvent, _, cx| {
				if let InputEvent::Change = event {
					let text = input.read(cx).value().to_string();
					this.with_editor(cx, |editor, _| {
						let _ = editor.parse_and_set_attempt_count(text.trim());
					});
				}
			}),
			cx.subscribe_in(&cell, window, |this, _, event: &InputEvent, window, cx| match event {
				InputEvent::PressEnter { .. } | InputEvent::Blur => this.commit_edit(window, cx),
				_ => {}
			}),
		];

		window.on_window_should_close(cx, |_, cx| {
			closed(cx);
			true
		});

		Self {
			editor: Some(editor),
			lang,
			game,
			category,
			offset,
			attempts,
			cell,
			editing: None,
			icons: HashMap::new(),
			_subscriptions: subscriptions,
		}
	}

	fn with_editor(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut run::Editor, Lang)) {
		if let Some(editor) = &mut self.editor {
			f(editor, self.lang);
		}
		cx.notify();
	}

	fn select_row(&mut self, segment_index: usize, modifiers: Modifiers, cx: &mut Context<Self>) {
		self.with_editor(cx, |editor, _| {
			if modifiers.shift {
				editor.select_range(segment_index);
			} else if modifiers.control || modifiers.platform {
				editor.select_additionally(segment_index);
			} else {
				editor.select_only(segment_index);
			}
		});
	}

	fn start_edit(&mut self, segment_index: usize, column: Column, text: String, window: &mut Window, cx: &mut Context<Self>) {
		self.editing = Some((segment_index, column));
		self.cell.update(cx, |input, cx| {
			input.set_value(text, window, cx);
			input.focus(window, cx);
		});
		cx.notify();
	}

	fn commit_edit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
		let Some((segment_index, column)) = self.editing.take() else {
			return;
		};
		let text = self.cell.read(cx).value().to_string();
		self.with_editor(cx, |editor, lang| {
			editor.select_only(segment_index);
			let comparison_name = match column {
				Column::Comparison(index) => editor.run().custom_comparisons().get(index).cloned(),
				_ => None,
			};
			let mut segment = editor.active_segment();
			let _ = match column {
				Column::Name => {
					segment.set_name(text);
					Ok(())
				}
				Column::SplitTime => segment.parse_and_set_split_time(&text, lang),
				Column::SegmentTime => segment.parse_and_set_segment_time(&text, lang),
				Column::BestSegment => segment.parse_and_set_best_segment_time(&text, lang),
				Column::Comparison(_) => match comparison_name {
					Some(name) => segment.parse_and_set_comparison_time(&name, &text, lang),
					None => Ok(()),
				},
			};
		});
	}

	fn icon(&mut self, image_id: ImageId, cx: &App) -> Option<Arc<Image>> {
		self.icons
			.entry(image_id)
			.or_insert_with(|| {
				let state = app(cx).read(cx);
				let image = state.image_cache.lookup(&image_id)?;
				let data = image.data();
				if data.is_empty() {
					return None;
				}
				Some(Arc::new(Image::from_bytes(image_format(data)?, data.to_vec())))
			})
			.clone()
	}

	fn finish(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
		self.commit_edit(window, cx);
		if keep && let Some(editor) = self.editor.take() {
			let run = editor.close();
			let result = app(cx).update(cx, |state, cx| {
				cx.notify();
				state.timer.write().unwrap().set_run(run).map_err(drop)
			});
			if result.is_err() {
				dialogs::error("Error", "The splits need at least one segment.", cx);
			}
		}
		closed(cx);
		window.remove_window();
	}

	fn time_cell(
		&self,
		id: (&'static str, usize),
		segment_index: usize,
		column: Column,
		text: String,
		active: bool,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let width = if column == Column::Name { NAME_WIDTH } else { TIME_WIDTH };
		if self.editing == Some((segment_index, column)) {
			return div().w(px(width)).px_1().child(Input::new(&self.cell).small()).into_any_element();
		}
		let theme = cx.theme();
		div()
			.id(id)
			.w(px(width))
			.px_2()
			.py_1()
			.overflow_hidden()
			.whitespace_nowrap()
			.text_ellipsis()
			.when(column != Column::Name, |cell| cell.font_family(theme.mono_font_family.clone()))
			.child(text.clone())
			.on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
				let modifiers = event.modifiers();
				if active && !modifiers.shift && !modifiers.control {
					this.start_edit(segment_index, column, text.clone(), window, cx);
				} else {
					this.commit_edit(window, cx);
					this.select_row(segment_index, modifiers, cx);
				}
			}))
			.into_any_element()
	}

	fn header(&self, state: &EditorState, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme().clone();
		let fixed = |label: &'static str, width: f32| {
			div().w(px(width)).px_2().py_1().text_xs().font_weight(FontWeight::SEMIBOLD).child(label)
		};
		let comparisons = state.comparison_names.iter().enumerate().map(|(index, name)| {
			let rename_name = name.clone();
			let remove_name = name.clone();
			div().w(px(TIME_WIDTH)).child(
				Button::new(("comparison", index))
					.ghost()
					.xsmall()
					.label(name.clone())
					.dropdown_menu(move |menu, _, _| {
						let rename_name = rename_name.clone();
						let remove_name = remove_name.clone();
						menu.item(PopupMenuItem::new("Rename...").on_click(move |_, window, cx| {
							rename_comparison(rename_name.clone(), window, cx);
						}))
						.item(PopupMenuItem::new("Remove").on_click(move |_, window, cx| {
							with_view(window, cx, |this, cx| {
								let name = remove_name.clone();
								this.with_editor(cx, |editor, _| editor.remove_comparison(&name));
							});
						}))
					}),
			)
		});
		h_flex()
			.border_b_1()
			.border_color(theme.border)
			.bg(theme.secondary)
			.child(div().w(px(ICON_WIDTH)))
			.child(fixed("Segment Name", NAME_WIDTH))
			.child(fixed("Split Time", TIME_WIDTH))
			.child(fixed("Segment Time", TIME_WIDTH))
			.child(fixed("Best Segment", TIME_WIDTH))
			.children(comparisons)
	}
}

/// Runs `f` on the splits editor view shown in `window`.
fn with_view(window: &mut Window, cx: &mut App, f: impl FnOnce(&mut RunEditorView, &mut Context<RunEditorView>)) {
	let Some(root) = window.root::<gpui_kit::base::Root>().flatten() else {
		return;
	};
	let Ok(view) = root.read(cx).view().clone().downcast::<RunEditorView>() else {
		return;
	};
	view.update(cx, f);
}

fn rename_comparison(old: String, window: &mut Window, cx: &mut App) {
	let handle = window.window_handle();
	let answer = dialogs::prompt_text("Rename Comparison", "Comparison name:", old.clone(), cx);
	cx.spawn(async move |cx| {
		let Some(new) = answer.await else {
			return;
		};
		cx.update(|cx| {
			let _ = handle.update(cx, |_, window, cx| {
				with_view(window, cx, |this, cx| {
					let mut error = None;
					this.with_editor(cx, |editor, _| {
						error = editor.rename_comparison(&old, &new).err().map(|error| error.to_string());
					});
					if let Some(error) = error {
						dialogs::error("Error", format!("The comparison could not be renamed: {error}"), cx);
					}
				});
			});
		});
	})
	.detach();
}

fn add_comparison(window: &mut Window, cx: &mut App) {
	let handle = window.window_handle();
	let answer = dialogs::prompt_text("Add Comparison", "Comparison name:", "", cx);
	cx.spawn(async move |cx| {
		let Some(name) = answer.await else {
			return;
		};
		cx.update(|cx| {
			let _ = handle.update(cx, |_, window, cx| {
				with_view(window, cx, |this, cx| {
					let mut error = None;
					this.with_editor(cx, |editor, _| {
						error = editor.add_comparison(name).err().map(|error| error.to_string());
					});
					if let Some(error) = error {
						dialogs::error("Error", format!("The comparison could not be added: {error}"), cx);
					}
				});
			});
		});
	})
	.detach();
}

fn generate_goal(window: &mut Window, cx: &mut App) {
	let handle = window.window_handle();
	let answer = dialogs::prompt_text("Generate Goal Comparison", "Goal time:", "", cx);
	cx.spawn(async move |cx| {
		let Some(time) = answer.await else {
			return;
		};
		cx.update(|cx| {
			let _ = handle.update(cx, |_, window, cx| {
				with_view(window, cx, |this, cx| {
					let mut failed = false;
					this.with_editor(cx, |editor, lang| {
						failed = editor.parse_and_generate_goal_comparison(&time, lang).is_err();
					});
					if failed {
						dialogs::error("Error", "The goal time could not be parsed.", cx);
					}
				});
			});
		});
	})
	.detach();
}

fn set_icon(game: bool, window: &mut Window, cx: &mut App) {
	let handle = window.window_handle();
	cx.spawn(async move |cx| {
		let Some(image) = pick_image(cx).await else {
			return;
		};
		cx.update(|cx| {
			let _ = handle.update(cx, |_, window, cx| {
				with_view(window, cx, |this, cx| {
					this.with_editor(cx, |editor, _| {
						if game {
							editor.set_game_icon(image);
						} else {
							editor.active_segment().set_icon(image);
						}
					});
				});
			});
		});
	})
	.detach();
}

impl Render for RunEditorView {
	fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme().clone();
		let Some(editor) = &self.editor else {
			return div().size_full().bg(theme.background);
		};
		let state = {
			let entity = app(cx);
			let lang = self.lang;
			entity.update(cx, |app_state, _| editor.state(&mut app_state.image_cache, lang))
		};
		let timing_method = editor.selected_timing_method();
		let game_icon = self.icon(state.icon, cx);

		let labelled = |label: &'static str, input: &Entity<InputState>, width: f32| {
			v_flex()
				.gap_1()
				.child(div().text_xs().text_color(theme.muted_foreground).child(label))
				.child(div().w(px(width)).child(Input::new(input).small()))
		};

		let top = h_flex()
			.gap_3()
			.items_end()
			.child(
				div()
					.id("game-icon")
					.size(px(56.))
					.flex_shrink_0()
					.rounded(px(4.))
					.border_1()
					.border_color(theme.border)
					.flex()
					.items_center()
					.justify_center()
					.text_xs()
					.text_color(theme.muted_foreground)
					.cursor_pointer()
					.map(|this| match &game_icon {
						Some(icon) => this.child(img(icon.clone()).size_full()),
						None => this.child("Icon"),
					})
					.on_click(|_, window, cx| set_icon(true, window, cx)),
			)
			.child(
				v_flex()
					.flex_1()
					.gap_2()
					.child(h_flex().gap_3().child(labelled("Game Name", &self.game, 260.)).child(labelled(
						"Run Category",
						&self.category,
						260.,
					)))
					.child(
						h_flex()
							.gap_3()
							.items_end()
							.child(labelled("Start Timer At", &self.offset, 120.))
							.child(labelled("Attempts", &self.attempts, 80.))
							.child(
								h_flex()
									.gap_1()
									.child(
										Button::new("real-time")
											.small()
											.label("Real Time")
											.when(timing_method == TimingMethod::RealTime, |button| button.primary())
											.on_click(cx.listener(|this, _, _, cx| {
												this.with_editor(cx, |editor, _| {
													editor.select_timing_method(TimingMethod::RealTime)
												})
											})),
									)
									.child(
										Button::new("game-time")
											.small()
											.label("Game Time")
											.when(timing_method == TimingMethod::GameTime, |button| button.primary())
											.on_click(cx.listener(|this, _, _, cx| {
												this.with_editor(cx, |editor, _| {
													editor.select_timing_method(TimingMethod::GameTime)
												})
											})),
									),
							),
					),
			);

		let mut rows = Vec::new();
		for (row_index, row) in state.rows.iter().enumerate() {
			match row {
				Row::Segment(segment) => {
					let index = segment.segment_index;
					let selected = segment.selected.is_selected_or_active();
					let active = matches!(segment.selected, run::editor::SelectionState::Active);
					let icon = self.icon(segment.icon, cx);
					let mut cells = vec![
						div()
							.id(("icon", index))
							.w(px(ICON_WIDTH))
							.h(px(24.))
							.flex()
							.items_center()
							.justify_center()
							.cursor_pointer()
							.map(|this| match &icon {
								Some(icon) => this.child(img(icon.clone()).size(px(20.))),
								None => this,
							})
							.on_click(cx.listener(move |this, _, window, cx| {
								this.with_editor(cx, |editor, _| editor.select_only(index));
								set_icon(false, window, cx);
							}))
							.into_any_element(),
						self.time_cell(
							("name", index),
							index,
							Column::Name,
							segment.name.clone(),
							active,
							cx,
						),
						self.time_cell(
							("split", index),
							index,
							Column::SplitTime,
							segment.split_time.clone(),
							active,
							cx,
						),
						self.time_cell(
							("segment", index),
							index,
							Column::SegmentTime,
							segment.segment_time.clone(),
							active,
							cx,
						),
						self.time_cell(
							("best", index),
							index,
							Column::BestSegment,
							segment.best_segment_time.clone(),
							active,
							cx,
						),
					];
					for (comparison_index, time) in segment.comparison_times.iter().enumerate() {
						cells.push(self.time_cell(
							("comparison-cell", index * 1000 + comparison_index),
							index,
							Column::Comparison(comparison_index),
							time.clone(),
							active,
							cx,
						));
					}
					rows.push(
						h_flex()
							.id(("row", row_index))
							.text_sm()
							.border_b_1()
							.border_color(theme.border.opacity(0.4))
							.when(segment.is_indented, |row| row.pl_4())
							.when(selected, |row| row.bg(theme.list_active))
							.children(cells)
							.into_any_element(),
					);
				}
				Row::SegmentGroup(group) => {
					rows.push(
						h_flex()
							.id(("group", row_index))
							.px_2()
							.py_1()
							.text_sm()
							.font_weight(FontWeight::SEMIBOLD)
							.bg(theme.secondary)
							.child(group.name.clone())
							.into_any_element(),
					);
				}
			}
		}

		let buttons = &state.buttons;
		let side = v_flex()
			.w(px(150.))
			.gap_1()
			.child(
				Button::new("insert-above")
					.small()
					.label("Insert Above")
					.on_click(cx.listener(|this, _, _, cx| this.with_editor(cx, |editor, _| editor.insert_segment_above()))),
			)
			.child(
				Button::new("insert-below")
					.small()
					.label("Insert Below")
					.on_click(cx.listener(|this, _, _, cx| this.with_editor(cx, |editor, _| editor.insert_segment_below()))),
			)
			.child(
				Button::new("remove")
					.small()
					.label("Remove Segment")
					.disabled(!buttons.can_remove)
					.on_click(cx.listener(|this, _, _, cx| this.with_editor(cx, |editor, _| editor.remove_segments()))),
			)
			.child(
				Button::new("move-up")
					.small()
					.label("Move Up")
					.disabled(!buttons.can_move_up)
					.on_click(cx.listener(|this, _, _, cx| this.with_editor(cx, |editor, _| editor.move_segments_up()))),
			)
			.child(
				Button::new("move-down")
					.small()
					.label("Move Down")
					.disabled(!buttons.can_move_down)
					.on_click(cx.listener(|this, _, _, cx| this.with_editor(cx, |editor, _| editor.move_segments_down()))),
			)
			.child(div().h_2())
			.child(
				Button::new("add-comparison")
					.small()
					.label("Add Comparison")
					.on_click(|_, window, cx| add_comparison(window, cx)),
			)
			.child(Button::new("more").small().label("Other...").dropdown_menu(|menu, _, _| {
				menu.item(PopupMenuItem::new("Clear History").on_click(|_, window, cx| {
					with_view(window, cx, |this, cx| this.with_editor(cx, |editor, _| editor.clear_history()))
				}))
				.item(PopupMenuItem::new("Clear Times").on_click(|_, window, cx| {
					with_view(window, cx, |this, cx| this.with_editor(cx, |editor, _| editor.clear_times()))
				}))
				.item(PopupMenuItem::new("Generate Goal Comparison...").on_click(|_, window, cx| generate_goal(window, cx)))
				.separator()
				.item(PopupMenuItem::new("Set Game Icon...").on_click(|_, window, cx| set_icon(true, window, cx)))
				.item(PopupMenuItem::new("Remove Game Icon").on_click(|_, window, cx| {
					with_view(window, cx, |this, cx| this.with_editor(cx, |editor, _| editor.remove_game_icon()))
				}))
				.item(PopupMenuItem::new("Set Segment Icon...").on_click(|_, window, cx| set_icon(false, window, cx)))
				.item(PopupMenuItem::new("Remove Segment Icon").on_click(|_, window, cx| {
					with_view(window, cx, |this, cx| this.with_editor(cx, |editor, _| editor.active_segment().remove_icon()))
				}))
			}));

		let header = self.header(&state, cx);

		v_flex()
			.size_full()
			.bg(theme.background)
			.text_color(theme.foreground)
			.p_3()
			.gap_3()
			.child(top)
			.child(
				h_flex()
					.flex_1()
					.min_h_0()
					.gap_3()
					.items_start()
					.child(
						v_flex()
							.flex_1()
							.h_full()
							.border_1()
							.border_color(theme.border)
							.rounded(px(4.))
							.overflow_hidden()
							.child(
								div()
									.id("table")
									.size_full()
									.overflow_scroll()
									.child(v_flex().child(header).children(rows)),
							),
					)
					.child(side),
			)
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
