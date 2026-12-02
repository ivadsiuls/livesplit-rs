//! LiveSplit's Layout Editor: add, remove and reorder components and change
//! their settings, with a live preview in the timer window.

use std::rc::Rc;

use gpui_kit::{
	prelude::FluentBuilder as _,
	component::{
		ActiveTheme as _, Disableable as _, Sizable as _,
		button::{Button, ButtonVariants as _},
		h_flex,
		menu::{DropdownMenu as _, PopupMenuItem},
		v_flex,
	},
	*,
};
use livesplit_core::{
	component,
	layout::{Component, editor::State as EditorState},
};

use crate::{
	settings_form::{OnChange, SettingsForm},
	state::app,
	windows,
};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
	Component,
	Layout,
}

pub struct LayoutEditorView {
	tab: Tab,
	component_form: SettingsForm,
	general_form: SettingsForm,
	shown_component: Option<usize>,
}

fn new_component(name: &str, lang: livesplit_core::Lang) -> Component {
	match name {
		"Blank Space" => component::BlankSpace::new().into(),
		"Current Comparison" => component::CurrentComparison::new().into(),
		"Current Pace" => component::CurrentPace::new().into(),
		"Delta" => component::Delta::new().into(),
		"Detailed Timer" => Box::new(component::DetailedTimer::new()).into(),
		"Graph" => component::Graph::new().into(),
		"PB Chance" => component::PbChance::new().into(),
		"Possible Time Save" => component::PossibleTimeSave::new().into(),
		"Previous Segment" => component::PreviousSegment::new().into(),
		"Segment Time" => component::SegmentTime::new().into(),
		"Separator" => component::Separator::new().into(),
		"Splits" => component::Splits::new(lang).into(),
		"Sum of Best" => component::SumOfBest::new().into(),
		"Text" => component::Text::new().into(),
		"Timer" => component::Timer::new().into(),
		"Title" => component::Title::new().into(),
		"Total Playtime" => component::TotalPlaytime::new().into(),
		"Group" => component::Group::new().into(),
		_ => component::Carousel::new().into(),
	}
}

const COMPONENTS: &[&str] = &[
	"Blank Space",
	"Current Comparison",
	"Current Pace",
	"Delta",
	"Detailed Timer",
	"Graph",
	"PB Chance",
	"Possible Time Save",
	"Previous Segment",
	"Segment Time",
	"Separator",
	"Splits",
	"Sum of Best",
	"Text",
	"Timer",
	"Title",
	"Total Playtime",
	"Group",
	"Carousel",
];

/// Opens the layout editor, or focuses it if it is already open.
pub fn open(cx: &mut App) {
	let entity = app(cx);
	if windows::activate(entity.read(cx).layout_editor_window, cx) {
		return;
	}
	if !entity.update(cx, |state, cx| {
		cx.notify();
		state.begin_layout_edit()
	}) {
		return;
	}
	let handle = windows::open_tool_window("Layout Editor", size(px(760.), px(560.)), cx, |window, cx| {
		cx.new(|cx| LayoutEditorView::new(window, cx))
	});
	entity.update(cx, |state, _| state.layout_editor_window = handle);
	if handle.is_none() {
		finish(false, cx);
	}
}

fn finish(keep: bool, cx: &mut App) {
	app(cx).update(cx, |state, cx| {
		state.end_layout_edit(keep);
		state.layout_editor_window = None;
		cx.notify();
	});
}

impl LayoutEditorView {
	fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
		let component_change: OnChange = Rc::new(|index, value, _, cx| {
			app(cx).update(cx, |state, cx| {
				if let Some(editor) = &mut state.layout_editor {
					editor.set_component_settings_value(index, value);
				}
				cx.notify();
			});
		});
		let general_change: OnChange = Rc::new(|index, value, _, cx| {
			app(cx).update(cx, |state, cx| {
				let image_cache = &state.image_cache;
				if let Some(editor) = &mut state.layout_editor {
					editor.set_general_settings_value(index, value, image_cache);
				}
				cx.notify();
			});
		});

		cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();

		window.on_window_should_close(cx, |_, cx| {
			finish(false, cx);
			true
		});

		Self {
			tab: Tab::Component,
			component_form: SettingsForm::new("component", component_change, cx),
			general_form: SettingsForm::new("general", general_change, cx),
			shown_component: None,
		}
	}

	fn close(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
		finish(keep, cx);
		window.remove_window();
	}

	fn edit(cx: &mut App, f: impl FnOnce(&mut livesplit_core::layout::Editor)) {
		app(cx).update(cx, |state, cx| {
			if let Some(editor) = &mut state.layout_editor {
				f(editor);
			}
			cx.notify();
		});
	}

	fn editor_state(cx: &mut App) -> Option<EditorState> {
		app(cx).update(cx, |state, _| {
			let lang = state.lang;
			let image_cache = &mut state.image_cache;
			state.layout_editor.as_ref().map(|editor| editor.state(image_cache, lang))
		})
	}
}

impl Render for LayoutEditorView {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme().clone();
		let Some(state) = Self::editor_state(cx) else {
			return div().size_full().bg(theme.background);
		};
		let selected = state.selected_component as usize;
		if self.shown_component != Some(selected) {
			self.shown_component = Some(selected);
			self.component_form.reset();
		}

		let rows = state.components.iter().enumerate().map(|(index, name)| {
			let indent = state.indent_levels.get(index).copied().unwrap_or(0) as f32;
			let placeholder = state.is_placeholder.get(index).copied().unwrap_or(false);
			let is_selected = index == selected;
			div()
				.id(("component", index))
				.px_2()
				.py_1()
				.pl(px(8. + indent * 16.))
				.text_sm()
				.when(placeholder, |row| row.text_color(theme.muted_foreground).italic())
				.when(is_selected, |row| row.bg(theme.list_active).text_color(theme.foreground))
				.hover(|row| row.bg(theme.list_hover))
				.child(name.clone())
				.on_click(move |_, _, cx| Self::edit(cx, |editor| editor.select(index)))
		});

		let lang = app(cx).read(cx).lang;
		let buttons = &state.buttons;
		let toolbar = h_flex()
			.gap_1()
			.flex_wrap()
			.child(Button::new("add").small().label("Add").dropdown_menu(move |mut menu, _, _| {
				for name in COMPONENTS {
					menu = menu.item(PopupMenuItem::new(*name).on_click(move |_, _, cx| {
						Self::edit(cx, |editor| editor.add_component(new_component(name, lang)))
					}));
				}
				menu.max_h(px(360.)).scrollable(true)
			}))
			.child(
				Button::new("remove")
					.small()
					.label("Remove")
					.disabled(!buttons.can_remove)
					.on_click(|_, _, cx| Self::edit(cx, |editor| editor.remove_component())),
			)
			.child(
				Button::new("up")
					.small()
					.label("Move Up")
					.disabled(!buttons.can_move_up)
					.on_click(|_, _, cx| Self::edit(cx, |editor| editor.move_component_up())),
			)
			.child(
				Button::new("down")
					.small()
					.label("Move Down")
					.disabled(!buttons.can_move_down)
					.on_click(|_, _, cx| Self::edit(cx, |editor| editor.move_component_down())),
			)
			.child(
				Button::new("duplicate")
					.small()
					.label("Duplicate")
					.disabled(!buttons.can_duplicate)
					.on_click(|_, _, cx| Self::edit(cx, |editor| editor.duplicate_component())),
			);

		let tab_button = |id: &'static str, label: &'static str, tab: Tab, current: Tab| {
			Button::new(id)
				.small()
				.label(label)
				.when(tab == current, |button| button.primary())
				.when(tab != current, |button| button.ghost())
		};
		let current_tab = self.tab;
		let settings = match self.tab {
			Tab::Component => self.component_form.render(&state.component_settings, window, cx).into_any_element(),
			Tab::Layout => self.general_form.render(&state.general_settings, window, cx).into_any_element(),
		};

		v_flex()
			.size_full()
			.bg(theme.background)
			.text_color(theme.foreground)
			.p_3()
			.gap_3()
			.child(
				h_flex()
					.flex_1()
					.min_h_0()
					.gap_3()
					.items_start()
					.child(
						v_flex()
							.w(px(220.))
							.h_full()
							.gap_2()
							.child(toolbar)
							.child(
								div()
									.id("components")
									.flex_1()
									.border_1()
									.border_color(theme.border)
									.rounded(px(4.))
									.overflow_y_scroll()
									.children(rows),
							),
					)
					.child(
						v_flex()
							.flex_1()
							.h_full()
							.gap_2()
							.child(
								h_flex()
									.gap_1()
									.child(tab_button("tab-component", "Component Settings", Tab::Component, current_tab).on_click(
										cx.listener(|this, _, _, cx| {
											this.tab = Tab::Component;
											cx.notify();
										}),
									))
									.child(tab_button("tab-layout", "Layout Settings", Tab::Layout, current_tab).on_click(
										cx.listener(|this, _, _, cx| {
											this.tab = Tab::Layout;
											cx.notify();
										}),
									)),
							)
							.child(
								div()
									.id("settings")
									.flex_1()
									.p_2()
									.border_1()
									.border_color(theme.border)
									.rounded(px(4.))
									.overflow_y_scroll()
									.child(settings),
							),
					),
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
							.on_click(cx.listener(|this, _, window, cx| this.close(true, window, cx))),
					)
					.child(
						Button::new("cancel")
							.label("Cancel")
							.min_w(px(80.))
							.on_click(cx.listener(|this, _, window, cx| this.close(false, window, cx))),
					),
			)
	}
}
