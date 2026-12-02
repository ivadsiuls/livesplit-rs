//! Helpers for opening the application's secondary windows.

use gpui_kit::*;

pub const APP_ID: &str = "livesplit-rs";

fn options(title: &str, window_size: Size<Pixels>, kind: WindowKind, cx: &App) -> WindowOptions {
	WindowOptions {
		titlebar: Some(TitlebarOptions {
			title: Some(SharedString::from(title.to_string())),
			..Default::default()
		}),
		window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, window_size, cx))),
		app_id: Some(APP_ID.to_string()),
		is_resizable: kind != WindowKind::Dialog,
		kind,
		window_min_size: Some(size(px(200.), px(80.))),
		..Default::default()
	}
}

/// Opens a small fixed-size dialog window.
pub fn open_dialog<V: Render>(
	title: &str,
	window_size: Size<Pixels>,
	cx: &mut App,
	build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> Option<AnyWindowHandle> {
	match open_window(options(title, window_size, WindowKind::Dialog, cx), cx, build) {
		Ok((handle, _)) => Some(handle),
		Err(error) => {
			log::error!("Failed to open the {title} window: {error}");
			None
		}
	}
}

/// Opens a resizable tool window, such as the splits or layout editor.
pub fn open_tool_window<V: Render>(
	title: &str,
	window_size: Size<Pixels>,
	cx: &mut App,
	build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> Option<AnyWindowHandle> {
	match open_window(options(title, window_size, WindowKind::Floating, cx), cx, build) {
		Ok((handle, _)) => Some(handle),
		Err(error) => {
			log::error!("Failed to open the {title} window: {error}");
			None
		}
	}
}

/// Brings an already open window to the front. Returns `false` if it was closed.
pub fn activate(handle: Option<AnyWindowHandle>, cx: &mut App) -> bool {
	let Some(handle) = handle else {
		return false;
	};
	handle.update(cx, |_, window, _| window.activate_window()).is_ok()
}
