//! livesplit-rs: a port of the LiveSplit speedrun timer to Linux, macOS and Windows.

// Release builds on Windows are GUI programs without a console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod about;
mod commands;
mod config;
mod dialogs;
mod keys;
mod layout_editor;
mod run_editor;
mod server;
mod settings_form;
mod settings_window;
mod state;
mod timer_view;
mod windows;

use std::path::PathBuf;

use gpui_kit::{
	component::{Theme, ThemeMode},
	*,
};

use crate::{
	config::Config,
	state::{AppState, GlobalApp},
	timer_view::TimerView,
};

const USAGE: &str = "\
Usage: livesplit-rs [SPLITS_FILE]
       livesplit-rs --send <COMMAND>

Options:
  --send <COMMAND>  Send a LiveSplit server command (for example startorsplit,
                    reset, unsplit, skipsplit, pause, resume, getcurrenttime)
                    to the running timer and print the reply, if any.
  -h, --help        Show this help.
  -V, --version     Show the version.";

fn main() {
	env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

	let mut args = std::env::args().skip(1);
	let mut splits = None;
	while let Some(arg) = args.next() {
		match arg.as_str() {
			"--send" => {
				let command: Vec<String> = args.collect();
				if command.is_empty() {
					eprintln!("{USAGE}");
					std::process::exit(2);
				}
				let port = Config::load().server_port;
				if let Err(error) = server::send_command(port, &command.join(" ")) {
					eprintln!("Could not reach livesplit-rs on port {port}: {error}");
					std::process::exit(1);
				}
				return;
			}
			"-h" | "--help" => {
				println!("{USAGE}");
				return;
			}
			"-V" | "--version" => {
				println!("livesplit-rs {}", env!("CARGO_PKG_VERSION"));
				return;
			}
			path => splits = Some(PathBuf::from(path)),
		}
	}

	let mut config = Config::load();
	if let Some(path) = splits {
		config.splits_path = Some(std::fs::canonicalize(&path).unwrap_or(path));
	}

	gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
		gpui_kit::init(cx);
		Theme::change(ThemeMode::Dark, None, cx);

		let window_size = config
			.window
			.map(|window| size(px(window.width), px(window.height)))
			.unwrap_or_else(|| size(px(260.), px(420.)));

		let (sender, receiver) = flume::unbounded();
		let app_state = cx.new(|_| AppState::new(config, sender));
		cx.set_global(GlobalApp(app_state));

		cx.spawn(async move |cx| {
			while let Ok((command, source)) = receiver.recv_async().await {
				cx.update(|cx| state::handle_command(command, source, cx));
			}
		})
		.detach();

		// The window icon is only used on X11; Wayland and the launcher use the
		// installed desktop entry's icon.
		let icon = image::load_from_memory(include_bytes!("../assets/icons/256x256.png"))
			.ok()
			.map(|icon| std::sync::Arc::new(icon.into_rgba8()));

		let options = WindowOptions {
			titlebar: None,
			window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, window_size, cx))),
			window_decorations: Some(WindowDecorations::Client),
			window_min_size: Some(size(px(60.), px(40.))),
			app_id: Some(windows::APP_ID.to_string()),
			focus: true,
			show: true,
			icon,
			..Default::default()
		};
		if let Err(error) = gpui_kit::open_window(options, cx, |window, cx| {
			window.set_window_title("LiveSplit");
			cx.new(|cx| TimerView::new(window, cx))
		}) {
			eprintln!("Could not open the timer window: {error}");
			cx.quit();
		}
		cx.activate(true);

		// Opens one of the secondary windows right away. Used for screenshots
		// and testing without having to click through the menu.
		match std::env::var("LIVESPLIT_RS_OPEN").as_deref() {
			Ok("splits-editor") => run_editor::open(cx),
			Ok("layout-editor") => layout_editor::open(cx),
			Ok("settings") => settings_window::open(cx),
			Ok("about") => about::open(cx),
			_ => {}
		}
	});
}
