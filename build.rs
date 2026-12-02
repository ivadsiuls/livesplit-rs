//! Embeds the application icon into the Windows executable.

fn main() {
	println!("cargo:rerun-if-changed=assets/icons/icon.ico");
	#[cfg(windows)]
	if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
		let mut resource = winresource::WindowsResource::new();
		resource.set_icon("assets/icons/icon.ico");
		resource.set("ProductName", "livesplit-rs");
		resource.set("FileDescription", "livesplit-rs speedrun timer");
		if let Err(error) = resource.compile() {
			println!("cargo:warning=Could not embed the icon: {error}");
		}
	}
}
