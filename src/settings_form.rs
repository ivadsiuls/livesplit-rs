//! Renders livesplit-core's `SettingsDescription` (component settings, layout
//! settings and hotkeys) as a form, the way LiveSplit's settings tabs do.

use std::{cell::Cell, cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc};

use gpui_kit::{
	prelude::FluentBuilder as _,
	component::{
		ActiveTheme as _, Selectable as _, Sizable as _,
		button::{Button, ButtonVariants as _},
		checkbox::Checkbox,
		h_flex,
		input::{Input, InputEvent, InputState},
		menu::{DropdownMenu as _, PopupMenuItem},
		v_flex,
	},
	*,
};
use livesplit_core::{
	TimingMethod,
	component::{
		detailed_timer::IconDisplayMode,
		splits::{ColumnStartWith, ColumnUpdateTrigger, ColumnUpdateWith, SubsplitDisplayMode},
		timer::DeltaGradient,
	},
	hotkey::{Hotkey, KeyCode},
	layout::LayoutDirection,
	settings::{
		Alignment, BackgroundImage, Color, ColumnKind, Font, FontStretch, FontStyle, FontWeight, Gradient, Image,
		LayoutBackground, ListGradient, SettingsDescription, Value,
	},
	timing::formatter::{Accuracy, DigitsFormat},
};

use crate::{keys, state::app};

pub type OnChange = Rc<dyn Fn(usize, Value, &mut Window, &mut App)>;

/// Which text box of a field an input belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Slot {
	Text,
	Color1,
	Color2,
	Brightness,
	Opacity,
	Blur,
}

pub struct SettingsForm {
	id: SharedString,
	inputs: HashMap<(usize, Slot), Entity<InputState>>,
	subscriptions: Vec<Subscription>,
	values: Rc<RefCell<Vec<Value>>>,
	on_change: OnChange,
	capturing: Rc<Cell<Option<usize>>>,
	focus: FocusHandle,
}

pub fn color_to_hex(color: Color) -> String {
	let [r, g, b, a] = color.to_rgba8();
	if a == 255 {
		format!("#{r:02X}{g:02X}{b:02X}")
	} else {
		format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
	}
}

pub fn parse_hex(text: &str) -> Option<Color> {
	let hex = text.trim().trim_start_matches('#');
	let channel = |index: usize| u8::from_str_radix(hex.get(index..index + 2)?, 16).ok();
	match hex.len() {
		6 => Some(Color::rgba8(channel(0)?, channel(2)?, channel(4)?, 255)),
		8 => Some(Color::rgba8(channel(0)?, channel(2)?, channel(4)?, channel(6)?)),
		_ => None,
	}
}

pub fn to_hsla(color: Color) -> Hsla {
	Rgba {
		r: color.red,
		g: color.green,
		b: color.blue,
		a: color.alpha,
	}
	.into()
}

fn format_float(value: f32) -> String {
	format!("{}", (value * 100.0).round() / 100.0)
}

/// The text shown in a field's main text box.
fn text_of(value: &Value) -> Option<String> {
	Some(match value {
		Value::UInt(value) => value.to_string(),
		Value::Int(value) => value.to_string(),
		Value::OptionalUInt(value) => value.map(|value| value.to_string()).unwrap_or_default(),
		Value::String(value) => value.clone(),
		Value::OptionalString(value) => value.clone().unwrap_or_default(),
		Value::Font(font) => font.as_ref().map(|font| font.family.clone()).unwrap_or_default(),
		_ => return None,
	})
}

/// Builds the new value for a field after one of its text boxes changed.
fn value_from_text(current: &Value, slot: Slot, text: &str) -> Option<Value> {
	let text_trimmed = text.trim();
	let new = match (current, slot) {
		(Value::UInt(_), Slot::Text) => Value::UInt(text_trimmed.parse().ok()?),
		(Value::Int(_), Slot::Text) => Value::Int(text_trimmed.parse().ok()?),
		(Value::OptionalUInt(_), Slot::Text) => {
			Value::OptionalUInt(if text_trimmed.is_empty() { None } else { Some(text_trimmed.parse().ok()?) })
		}
		(Value::String(_), Slot::Text) => Value::String(text.to_string()),
		(Value::OptionalString(_), Slot::Text) => {
			Value::OptionalString(if text.is_empty() { None } else { Some(text.to_string()) })
		}
		(Value::Font(font), Slot::Text) => Value::Font(if text_trimmed.is_empty() {
			None
		} else {
			let mut font = font.clone().unwrap_or(Font {
				family: String::new(),
				style: FontStyle::Normal,
				weight: FontWeight::Normal,
				stretch: FontStretch::Normal,
			});
			font.family = text_trimmed.to_string();
			Some(font)
		}),
		(Value::Color(_), Slot::Color1) => Value::Color(parse_hex(text)?),
		(Value::OptionalColor(_), Slot::Color1) => Value::OptionalColor(Some(parse_hex(text)?)),
		(Value::Gradient(gradient), slot) => Value::Gradient(with_gradient_color(*gradient, slot, parse_hex(text)?)),
		(Value::ListGradient(ListGradient::Same(gradient)), slot) => {
			Value::ListGradient(ListGradient::Same(with_gradient_color(*gradient, slot, parse_hex(text)?)))
		}
		(Value::ListGradient(ListGradient::Alternating(first, second)), slot) => {
			let color = parse_hex(text)?;
			Value::ListGradient(match slot {
				Slot::Color1 => ListGradient::Alternating(color, *second),
				_ => ListGradient::Alternating(*first, color),
			})
		}
		(Value::DeltaGradient(DeltaGradient::Gradient(gradient)), slot) => {
			Value::DeltaGradient(DeltaGradient::Gradient(with_gradient_color(*gradient, slot, parse_hex(text)?)))
		}
		(Value::LayoutBackground(LayoutBackground::Gradient(gradient)), slot) => {
			Value::LayoutBackground(LayoutBackground::Gradient(with_gradient_color(*gradient, slot, parse_hex(text)?)))
		}
		(Value::LayoutBackground(LayoutBackground::Image(image)), slot) => {
			let number: f32 = text_trimmed.parse().ok()?;
			let mut image = *image;
			match slot {
				Slot::Brightness => image.brightness = number.clamp(0.0, 1.0),
				Slot::Opacity => image.opacity = number.clamp(0.0, 1.0),
				Slot::Blur => image.blur = number.clamp(0.0, 1.0),
				_ => return None,
			}
			Value::LayoutBackground(LayoutBackground::Image(image))
		}
		_ => return None,
	};
	Some(new)
}

fn with_gradient_color(gradient: Gradient, slot: Slot, color: Color) -> Gradient {
	match (gradient, slot) {
		(Gradient::Plain(_), _) => Gradient::Plain(color),
		(Gradient::Vertical(_, bottom), Slot::Color1) => Gradient::Vertical(color, bottom),
		(Gradient::Vertical(top, _), _) => Gradient::Vertical(top, color),
		(Gradient::Horizontal(_, right), Slot::Color1) => Gradient::Horizontal(color, right),
		(Gradient::Horizontal(left, _), _) => Gradient::Horizontal(left, color),
		(Gradient::Transparent, _) => Gradient::Transparent,
	}
}

fn gradient_colors(gradient: &Gradient) -> (Option<Color>, Option<Color>) {
	match gradient {
		Gradient::Transparent => (None, None),
		Gradient::Plain(color) => (Some(*color), None),
		Gradient::Vertical(first, second) | Gradient::Horizontal(first, second) => (Some(*first), Some(*second)),
	}
}

/// The colors a field shows, for its first and second color boxes.
fn colors_of(value: &Value) -> (Option<Color>, Option<Color>) {
	match value {
		Value::Color(color) => (Some(*color), None),
		Value::OptionalColor(color) => (*color, None),
		Value::Gradient(gradient) => gradient_colors(gradient),
		Value::ListGradient(ListGradient::Same(gradient)) => gradient_colors(gradient),
		Value::ListGradient(ListGradient::Alternating(first, second)) => (Some(*first), Some(*second)),
		Value::DeltaGradient(DeltaGradient::Gradient(gradient)) => gradient_colors(gradient),
		Value::LayoutBackground(LayoutBackground::Gradient(gradient)) => gradient_colors(gradient),
		_ => (None, None),
	}
}

const GRADIENT_KINDS: &[&str] = &["Transparent", "Plain", "Vertical", "Horizontal"];

fn gradient_kind(gradient: &Gradient) -> usize {
	match gradient {
		Gradient::Transparent => 0,
		Gradient::Plain(_) => 1,
		Gradient::Vertical(..) => 2,
		Gradient::Horizontal(..) => 3,
	}
}

fn gradient_with_kind(gradient: &Gradient, kind: usize) -> Gradient {
	let (first, second) = gradient_colors(gradient);
	let first = first.unwrap_or(Color::black());
	let second = second.unwrap_or(first);
	match kind {
		1 => Gradient::Plain(first),
		2 => Gradient::Vertical(first, second),
		3 => Gradient::Horizontal(first, second),
		_ => Gradient::Transparent,
	}
}

/// Choices for values picked from a list: their labels, the selected one, and
/// how to build the value for a choice.
fn choices(value: &Value) -> Option<(Vec<&'static str>, usize)> {
	let (labels, selected): (&[&str], usize) = match value {
		Value::Accuracy(accuracy) => (
			&["Seconds", "Tenths", "Hundredths", "Milliseconds"],
			match accuracy {
				Accuracy::Seconds => 0,
				Accuracy::Tenths => 1,
				Accuracy::Hundredths => 2,
				Accuracy::Milliseconds => 3,
			},
		),
		Value::DigitsFormat(format) => (
			&["1", "01", "0:01", "00:01", "0:00:01", "00:00:01"],
			match format {
				DigitsFormat::SingleDigitSeconds => 0,
				DigitsFormat::DoubleDigitSeconds => 1,
				DigitsFormat::SingleDigitMinutes => 2,
				DigitsFormat::DoubleDigitMinutes => 3,
				DigitsFormat::SingleDigitHours => 4,
				DigitsFormat::DoubleDigitHours => 5,
			},
		),
		Value::OptionalTimingMethod(method) => (
			&["Current Timing Method", "Real Time", "Game Time"],
			match method {
				None => 0,
				Some(TimingMethod::RealTime) => 1,
				Some(TimingMethod::GameTime) => 2,
			},
		),
		Value::Alignment(alignment) => (
			&["Automatic", "Left", "Center"],
			match alignment {
				Alignment::Auto => 0,
				Alignment::Left => 1,
				Alignment::Center => 2,
			},
		),
		Value::ColumnKind(kind) => (
			&["Time", "Variable"],
			match kind {
				ColumnKind::Time => 0,
				ColumnKind::Variable => 1,
			},
		),
		Value::ColumnStartWith(start) => (
			&["Empty", "Comparison Time", "Comparison Segment Time", "Possible Time Save"],
			match start {
				ColumnStartWith::Empty => 0,
				ColumnStartWith::ComparisonTime => 1,
				ColumnStartWith::ComparisonSegmentTime => 2,
				ColumnStartWith::PossibleTimeSave => 3,
			},
		),
		Value::ColumnUpdateWith(update) => (
			&[
				"Don't Update",
				"Split Time",
				"Delta",
				"Delta or Split Time",
				"Segment Time",
				"Segment Delta",
				"Segment Delta or Segment Time",
			],
			match update {
				ColumnUpdateWith::DontUpdate => 0,
				ColumnUpdateWith::SplitTime => 1,
				ColumnUpdateWith::Delta => 2,
				ColumnUpdateWith::DeltaWithFallback => 3,
				ColumnUpdateWith::SegmentTime => 4,
				ColumnUpdateWith::SegmentDelta => 5,
				ColumnUpdateWith::SegmentDeltaWithFallback => 6,
			},
		),
		Value::ColumnUpdateTrigger(trigger) => (
			&["On Starting Segment", "Contextual", "On Ending Segment"],
			match trigger {
				ColumnUpdateTrigger::OnStartingSegment => 0,
				ColumnUpdateTrigger::Contextual => 1,
				ColumnUpdateTrigger::OnEndingSegment => 2,
			},
		),
		Value::SubsplitDisplayMode(mode) => (
			&["Flat", "Current Group Expanded", "All Groups Expanded"],
			match mode {
				SubsplitDisplayMode::Flat => 0,
				SubsplitDisplayMode::CurrentGroupExpanded => 1,
				SubsplitDisplayMode::AllGroupsExpanded => 2,
			},
		),
		Value::IconDisplayMode(mode) => (
			&["Hidden", "Both Rows", "First Row"],
			match mode {
				IconDisplayMode::Hidden => 0,
				IconDisplayMode::BothRows => 1,
				IconDisplayMode::FirstRow => 2,
			},
		),
		Value::LayoutDirection(direction) => (
			&["Vertical", "Horizontal"],
			match direction {
				LayoutDirection::Vertical => 0,
				LayoutDirection::Horizontal => 1,
			},
		),
		Value::Gradient(gradient) => (GRADIENT_KINDS, gradient_kind(gradient)),
		Value::ListGradient(gradient) => (
			&["Transparent", "Plain", "Vertical", "Horizontal", "Alternating"],
			match gradient {
				ListGradient::Same(gradient) => gradient_kind(gradient),
				ListGradient::Alternating(..) => 4,
			},
		),
		Value::DeltaGradient(gradient) => (
			&[
				"Transparent",
				"Plain",
				"Vertical",
				"Horizontal",
				"Plain Delta",
				"Vertical Delta",
				"Horizontal Delta",
			],
			match gradient {
				DeltaGradient::Gradient(gradient) => gradient_kind(gradient),
				DeltaGradient::DeltaPlain => 4,
				DeltaGradient::DeltaVertical => 5,
				DeltaGradient::DeltaHorizontal => 6,
			},
		),
		Value::LayoutBackground(background) => (
			&["Transparent", "Plain", "Vertical", "Horizontal", "Image"],
			match background {
				LayoutBackground::Gradient(gradient) => gradient_kind(gradient),
				LayoutBackground::Image(_) => 4,
			},
		),
		_ => return None,
	};
	Some((labels.to_vec(), selected))
}

fn value_for_choice(value: &Value, index: usize) -> Option<Value> {
	Some(match value {
		Value::Accuracy(_) => {
			Value::Accuracy([Accuracy::Seconds, Accuracy::Tenths, Accuracy::Hundredths, Accuracy::Milliseconds][index])
		}
		Value::DigitsFormat(_) => Value::DigitsFormat(
			[
				DigitsFormat::SingleDigitSeconds,
				DigitsFormat::DoubleDigitSeconds,
				DigitsFormat::SingleDigitMinutes,
				DigitsFormat::DoubleDigitMinutes,
				DigitsFormat::SingleDigitHours,
				DigitsFormat::DoubleDigitHours,
			][index],
		),
		Value::OptionalTimingMethod(_) => {
			Value::OptionalTimingMethod([None, Some(TimingMethod::RealTime), Some(TimingMethod::GameTime)][index])
		}
		Value::Alignment(_) => Value::Alignment([Alignment::Auto, Alignment::Left, Alignment::Center][index]),
		Value::ColumnKind(_) => Value::ColumnKind([ColumnKind::Time, ColumnKind::Variable][index]),
		Value::ColumnStartWith(_) => Value::ColumnStartWith(
			[
				ColumnStartWith::Empty,
				ColumnStartWith::ComparisonTime,
				ColumnStartWith::ComparisonSegmentTime,
				ColumnStartWith::PossibleTimeSave,
			][index],
		),
		Value::ColumnUpdateWith(_) => Value::ColumnUpdateWith(
			[
				ColumnUpdateWith::DontUpdate,
				ColumnUpdateWith::SplitTime,
				ColumnUpdateWith::Delta,
				ColumnUpdateWith::DeltaWithFallback,
				ColumnUpdateWith::SegmentTime,
				ColumnUpdateWith::SegmentDelta,
				ColumnUpdateWith::SegmentDeltaWithFallback,
			][index],
		),
		Value::ColumnUpdateTrigger(_) => Value::ColumnUpdateTrigger(
			[
				ColumnUpdateTrigger::OnStartingSegment,
				ColumnUpdateTrigger::Contextual,
				ColumnUpdateTrigger::OnEndingSegment,
			][index],
		),
		Value::SubsplitDisplayMode(_) => Value::SubsplitDisplayMode(
			[
				SubsplitDisplayMode::Flat,
				SubsplitDisplayMode::CurrentGroupExpanded,
				SubsplitDisplayMode::AllGroupsExpanded,
			][index],
		),
		Value::IconDisplayMode(_) => {
			Value::IconDisplayMode([IconDisplayMode::Hidden, IconDisplayMode::BothRows, IconDisplayMode::FirstRow][index])
		}
		Value::LayoutDirection(_) => {
			Value::LayoutDirection([LayoutDirection::Vertical, LayoutDirection::Horizontal][index])
		}
		Value::Gradient(gradient) => Value::Gradient(gradient_with_kind(gradient, index)),
		Value::ListGradient(gradient) => {
			let base = match gradient {
				ListGradient::Same(gradient) => *gradient,
				ListGradient::Alternating(first, second) => Gradient::Vertical(*first, *second),
			};
			Value::ListGradient(if index == 4 {
				let (first, second) = gradient_colors(&base);
				let first = first.unwrap_or(Color::rgba(1.0, 1.0, 1.0, 0.04));
				ListGradient::Alternating(first, second.unwrap_or(Color::transparent()))
			} else {
				ListGradient::Same(gradient_with_kind(&base, index))
			})
		}
		Value::DeltaGradient(gradient) => {
			let base = match gradient {
				DeltaGradient::Gradient(gradient) => *gradient,
				_ => Gradient::Transparent,
			};
			Value::DeltaGradient(match index {
				4 => DeltaGradient::DeltaPlain,
				5 => DeltaGradient::DeltaVertical,
				6 => DeltaGradient::DeltaHorizontal,
				_ => DeltaGradient::Gradient(gradient_with_kind(&base, index)),
			})
		}
		Value::LayoutBackground(background) => {
			let base = match background {
				LayoutBackground::Gradient(gradient) => *gradient,
				LayoutBackground::Image(_) => Gradient::Plain(Color::black()),
			};
			if index == 4 {
				return None;
			}
			Value::LayoutBackground(LayoutBackground::Gradient(gradient_with_kind(&base, index)))
		}
		_ => return None,
	})
}

const FONT_WEIGHTS: &[(&str, FontWeight)] = &[
	("Thin", FontWeight::Thin),
	("Extra Light", FontWeight::ExtraLight),
	("Light", FontWeight::Light),
	("Semi Light", FontWeight::SemiLight),
	("Normal", FontWeight::Normal),
	("Medium", FontWeight::Medium),
	("Semi Bold", FontWeight::SemiBold),
	("Bold", FontWeight::Bold),
	("Extra Bold", FontWeight::ExtraBold),
	("Black", FontWeight::Black),
	("Extra Black", FontWeight::ExtraBlack),
];

const FONT_STYLES: &[(&str, FontStyle)] = &[
	("Normal", FontStyle::Normal),
	("Italic", FontStyle::Italic),
	("Oblique", FontStyle::Oblique),
];

/// A button that opens a list of choices.
pub fn choice_button(
	id: impl Into<ElementId>,
	labels: Vec<&'static str>,
	selected: usize,
	on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
	let on_pick = Rc::new(on_pick);
	let label = labels.get(selected).copied().unwrap_or("");
	Button::new(id).outline().small().label(label).dropdown_menu(move |mut menu, _, _| {
		for (index, label) in labels.iter().enumerate() {
			let on_pick = on_pick.clone();
			menu = menu.item(
				PopupMenuItem::new(*label)
					.checked(index == selected)
					.on_click(move |_, window, cx| on_pick(index, window, cx)),
			);
		}
		menu
	})
}

impl SettingsForm {
	pub fn new(id: impl Into<SharedString>, on_change: OnChange, cx: &mut App) -> Self {
		Self {
			id: id.into(),
			inputs: HashMap::new(),
			subscriptions: Vec::new(),
			values: Rc::new(RefCell::new(Vec::new())),
			on_change,
			capturing: Rc::new(Cell::new(None)),
			focus: cx.focus_handle(),
		}
	}

	/// Forgets all text boxes, for when the form starts showing other settings.
	pub fn reset(&mut self) {
		self.inputs.clear();
		self.subscriptions.clear();
		self.capturing.set(None);
	}

	fn input<P: 'static>(
		&mut self,
		index: usize,
		slot: Slot,
		text: String,
		window: &mut Window,
		cx: &mut Context<P>,
	) -> Entity<InputState> {
		if let Some(input) = self.inputs.get(&(index, slot)) {
			let input = input.clone();
			let focused = input.read(cx).focus_handle(cx).is_focused(window);
			if !focused && input.read(cx).value().as_ref() != text {
				input.update(cx, |input, cx| input.set_value(text, window, cx));
			}
			return input;
		}

		let input = cx.new(|cx| InputState::new(window, cx).default_value(text));
		let values = self.values.clone();
		let on_change = self.on_change.clone();
		let subscription = cx.subscribe_in(&input, window, move |_, input, event: &InputEvent, window, cx| {
			if let InputEvent::Change = event {
				let text = input.read(cx).value().to_string();
				let current = values.borrow().get(index).cloned();
				if let Some(value) = current.and_then(|current| value_from_text(&current, slot, &text)) {
					on_change(index, value, window, cx);
				}
			}
		});
		self.subscriptions.push(subscription);
		self.inputs.insert((index, slot), input.clone());
		input
	}

	fn color_box<P: 'static>(
		&mut self,
		index: usize,
		slot: Slot,
		color: Color,
		window: &mut Window,
		cx: &mut Context<P>,
	) -> impl IntoElement + use<P> {
		let input = self.input(index, slot, color_to_hex(color), window, cx);
		h_flex()
			.gap_1()
			.child(
				div()
					.size(px(20.))
					.rounded(px(3.))
					.border_1()
					.border_color(cx.theme().border)
					.bg(to_hsla(color)),
			)
			.child(div().w(px(100.)).child(Input::new(&input).small()))
	}

	fn widget<P: 'static>(
		&mut self,
		index: usize,
		value: &Value,
		window: &mut Window,
		cx: &mut Context<P>,
	) -> AnyElement {
		let on_change = self.on_change.clone();
		let id = self.id.clone();
		let element_id = |name: &str| ElementId::Name(SharedString::from(format!("{id}-{index}-{name}")));

		match value {
			Value::Bool(checked) => {
				let checked = *checked;
				Checkbox::new(element_id("check"))
					.checked(checked)
					.on_click(move |checked, window, cx| on_change(index, Value::Bool(*checked), window, cx))
					.into_any_element()
			}
			Value::UInt(_) | Value::Int(_) | Value::OptionalUInt(_) | Value::String(_) | Value::OptionalString(_) => {
				let text = text_of(value).unwrap_or_default();
				let input = self.input(index, Slot::Text, text, window, cx);
				div().w(px(220.)).child(Input::new(&input).small()).into_any_element()
			}
			Value::Color(color) => self.color_box(index, Slot::Color1, *color, window, cx).into_any_element(),
			Value::OptionalColor(color) => {
				let enabled = color.is_some();
				let mut row = h_flex().gap_2().child(Checkbox::new(element_id("enabled")).checked(enabled).on_click(
					move |checked, window, cx| {
						let color = checked.then(|| Color::rgba(0.0, 0.0, 0.0, 0.5));
						on_change(index, Value::OptionalColor(color), window, cx)
					},
				));
				if let Some(color) = color {
					row = row.child(self.color_box(index, Slot::Color1, *color, window, cx));
				}
				row.into_any_element()
			}
			Value::Font(font) => {
				let text = text_of(value).unwrap_or_default();
				let input = self.input(index, Slot::Text, text, window, cx);
				let mut row = h_flex().gap_2().child(div().w(px(150.)).child(Input::new(&input).small()));
				if let Some(font) = font.clone() {
					let weight = FONT_WEIGHTS.iter().position(|(_, weight)| *weight == font.weight).unwrap_or(4);
					let style = FONT_STYLES.iter().position(|(_, style)| *style == font.style).unwrap_or(0);
					let weight_font = font.clone();
					let weight_change = on_change.clone();
					row = row
						.child(choice_button(
							element_id("weight"),
							FONT_WEIGHTS.iter().map(|(label, _)| *label).collect(),
							weight,
							move |choice, window, cx| {
								let mut font = weight_font.clone();
								font.weight = FONT_WEIGHTS[choice].1;
								weight_change(index, Value::Font(Some(font)), window, cx)
							},
						))
						.child(choice_button(
							element_id("style"),
							FONT_STYLES.iter().map(|(label, _)| *label).collect(),
							style,
							move |choice, window, cx| {
								let mut font = font.clone();
								font.style = FONT_STYLES[choice].1;
								on_change(index, Value::Font(Some(font)), window, cx)
							},
						));
				}
				row.into_any_element()
			}
			Value::Hotkey(hotkey) => self.hotkey_widget(index, *hotkey, cx).into_any_element(),
			_ => {
				let Some((labels, selected)) = choices(value) else {
					return div().child("Unsupported setting").into_any_element();
				};
				let current = value.clone();
				let pick_change = on_change.clone();
				let is_background = matches!(value, Value::LayoutBackground(_));
				let picker = choice_button(element_id("choice"), labels, selected, move |choice, window, cx| {
					if is_background && choice == 4 {
						pick_background_image(index, &current, pick_change.clone(), cx);
					} else if let Some(value) = value_for_choice(&current, choice) {
						pick_change(index, value, window, cx);
					}
				});
				let mut row = h_flex().gap_2().child(picker);
				let (first, second) = colors_of(value);
				if let Some(color) = first {
					row = row.child(self.color_box(index, Slot::Color1, color, window, cx));
				}
				if let Some(color) = second {
					row = row.child(self.color_box(index, Slot::Color2, color, window, cx));
				}
				if let Value::LayoutBackground(LayoutBackground::Image(image)) = value {
					let brightness = self.input(index, Slot::Brightness, format_float(image.brightness), window, cx);
					let opacity = self.input(index, Slot::Opacity, format_float(image.opacity), window, cx);
					let blur = self.input(index, Slot::Blur, format_float(image.blur), window, cx);
					let labelled = |label: &'static str, input: &Entity<InputState>| {
						h_flex().gap_1().text_xs().child(label).child(div().w(px(48.)).child(Input::new(input).small()))
					};
					row = row
						.child(labelled("Brightness", &brightness))
						.child(labelled("Opacity", &opacity))
						.child(labelled("Blur", &blur));
					return v_flex().gap_1().child(row).into_any_element();
				}
				row.into_any_element()
			}
		}
	}

	fn hotkey_widget<P: 'static>(&mut self, index: usize, hotkey: Option<Hotkey>, cx: &mut Context<P>) -> impl IntoElement {
		let capturing = self.capturing.get() == Some(index);
		let label = if capturing {
			"Press a key...".to_string()
		} else {
			hotkey.map(|hotkey| hotkey.to_string()).unwrap_or_else(|| "None".to_string())
		};
		let id = self.id.clone();
		let capture = self.capturing.clone();
		let focus = self.focus.clone();
		let on_change = self.on_change.clone();
		let numpad = hotkey.and_then(|hotkey| toggle_numpad(hotkey.key_code).map(|code| (hotkey, code)));
		let is_numpad = hotkey.is_some_and(|hotkey| format!("{:?}", hotkey.key_code).starts_with("Numpad"));
		let numpad_change = on_change.clone();

		h_flex()
			.gap_1()
			.child(
				Button::new(ElementId::Name(format!("{id}-{index}-hotkey").into()))
					.small()
					.outline()
					.min_w(px(150.))
					.label(label)
					.selected(capturing)
					.on_click(move |_, window, cx| {
						capture.set(Some(index));
						window.focus(&focus, cx);
						window.refresh();
					}),
			)
			.when_some(numpad, |row, (hotkey, code)| {
				row.child(
					Button::new(ElementId::Name(format!("{id}-{index}-numpad").into()))
						.small()
						.ghost()
						.label("Numpad")
						.selected(is_numpad)
						.on_click(move |_, window, cx| {
							let hotkey = code.with_modifiers(hotkey.modifiers);
							numpad_change(index, Value::Hotkey(Some(hotkey)), window, cx)
						}),
				)
			})
			.child(
				Button::new(ElementId::Name(format!("{id}-{index}-clear").into()))
					.small()
					.ghost()
					.label("Clear")
					.on_click(move |_, window, cx| on_change(index, Value::Hotkey(None), window, cx)),
			)
			.text_color(cx.theme().foreground)
	}

	/// Renders all fields of a settings description.
	pub fn render<P: 'static>(
		&mut self,
		description: &SettingsDescription,
		window: &mut Window,
		cx: &mut Context<P>,
	) -> impl IntoElement + use<P> {
		*self.values.borrow_mut() = description.fields.iter().map(|field| field.value.clone()).collect();
		if self.capturing.get().is_some() && !self.focus.is_focused(window) {
			self.capturing.set(None);
		}

		let rows: Vec<AnyElement> = description
			.fields
			.iter()
			.enumerate()
			.map(|(index, field)| {
				let widget = self.widget(index, &field.value, window, cx);
				h_flex()
					.id(ElementId::Name(format!("{}-row-{index}", self.id).into()))
					.gap_3()
					.py_0p5()
					.items_center()
					.child(div().w(px(190.)).flex_shrink_0().text_sm().child(field.text.to_string()))
					.child(widget)
					.into_any_element()
			})
			.collect();

		let capture = self.capturing.clone();
		let on_change = self.on_change.clone();
		v_flex()
			.track_focus(&self.focus)
			.on_key_down(move |event: &KeyDownEvent, window, cx| {
				let Some(index) = capture.get() else {
					return;
				};
				if event.keystroke.key == "escape" {
					capture.set(None);
					window.refresh();
					return;
				}
				if let Some(hotkey) = keys::hotkey(&event.keystroke) {
					capture.set(None);
					on_change(index, Value::Hotkey(Some(hotkey)), window, cx);
					cx.stop_propagation();
				}
			})
			.gap_1()
			.children(rows)
	}
}

/// Digit keys and numpad keys look the same to GPUI, so the hotkey field
/// offers to switch between them.
fn toggle_numpad(code: KeyCode) -> Option<KeyCode> {
	use KeyCode::*;
	const PAIRS: &[(KeyCode, KeyCode)] = &[
		(Digit0, Numpad0),
		(Digit1, Numpad1),
		(Digit2, Numpad2),
		(Digit3, Numpad3),
		(Digit4, Numpad4),
		(Digit5, Numpad5),
		(Digit6, Numpad6),
		(Digit7, Numpad7),
		(Digit8, Numpad8),
		(Digit9, Numpad9),
		(Enter, NumpadEnter),
		(Period, NumpadDecimal),
		(Slash, NumpadDivide),
		(Minus, NumpadSubtract),
	];
	PAIRS.iter().find_map(|&(digit, numpad)| {
		if digit == code {
			Some(numpad)
		} else if numpad == code {
			Some(digit)
		} else {
			None
		}
	})
}

fn pick_background_image(index: usize, current: &Value, on_change: OnChange, cx: &mut App) {
	let (brightness, opacity, blur) = match current {
		Value::LayoutBackground(LayoutBackground::Image(image)) => (image.brightness, image.opacity, image.blur),
		_ => (1.0, 1.0, 0.0),
	};
	let receiver = cx.prompt_for_paths(PathPromptOptions {
		files: true,
		directories: false,
		multiple: false,
		prompt: Some("Select Background Image".into()),
	});
	cx.spawn(async move |cx| {
		let Ok(Ok(Some(mut paths))) = receiver.await else {
			return;
		};
		let Some(path): Option<PathBuf> = paths.pop() else {
			return;
		};
		let mut buffer = Vec::new();
		let Ok(image) = Image::from_file(&path, &mut buffer, Image::LARGE) else {
			return;
		};
		let image_id = *image.id();
		cx.update(|cx| {
			app(cx).update(cx, |state, _| {
				state.image_cache.cache(&image_id, || image);
			});
			let value = Value::LayoutBackground(LayoutBackground::Image(BackgroundImage {
				image: image_id,
				brightness,
				opacity,
				blur,
			}));
			if let Some(window) = cx.active_window() {
				let _ = window.update(cx, |_, window, cx| on_change(index, value, window, cx));
			}
		});
	})
	.detach();
}
