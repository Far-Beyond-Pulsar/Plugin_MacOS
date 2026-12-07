//! The `pulsar.platform_macos` plugin: macOS as a build target.
//!
//! `platform_macos_api` checks that Xcode and the Rust target are there (Apple
//! targets build only on a Mac). macOS builds run on the machine that makes
//! them: there is no device to find. [`package`] makes a build an `.app`, and a
//! Run starts the program inside it.

mod package;
mod settings;

use platform_macos_api::bundle;
use pulsar_platforms::{BuildSettings, PlatformFamily, PlatformSupport, Shipment, TargetPlatform};

pulsar_plugins::installed!("pulsar-plugin.toml", build);

/// A game here is a program of its own.
const ENTRY: pulsar_platforms::entry::Entry = pulsar_platforms::entry::Entry {
    platform: "macos",
    kind: pulsar_platforms::entry::EntryKind::Program,
    attributes: "",
    main,
};

/// An app keeps its content among its resources: a signature takes everything
/// beside the program for code. The game is told where, before it looks.
const CONTENT: &str = r#"    if std::env::var_os("PULSAR_CONTENT_DIR").is_none()
        && let Ok(program) = std::env::current_exe()
        && let Some(contents) = program.parent().and_then(std::path::Path::parent)
        && contents.join("Resources/Content").is_dir()
    {
        // Nothing else runs yet.
        unsafe { std::env::set_var("PULSAR_CONTENT_DIR", contents.join("Resources/Content")) };
    }
"#;

fn main(key: &str) -> String {
    pulsar_platforms::entry::standalone_main_after(key, CONTENT)
}

/// Where a macOS app keeps its files.
const LAYOUT: bundle::Layout = bundle::Layout {
    programs: "Contents/MacOS",
    content: "Contents/Resources",
    information: "Contents",
};

/// Run the program inside the packaged app.
fn ship(mut shipment: Shipment) -> pulsar_platforms::Shipping {
    shipment.artifact = shipment.artifact.map(|app| {
        let name = app.file_stem().unwrap_or_default().to_os_string();
        app.join(LAYOUT.programs).join(name)
    });
    pulsar_platforms::ship_here(shipment)
}

pub fn build(p: &mut pulsar_plugins::PluginBuilder) {
    p.add(pulsar_plugins::PluginIcon {
        origin: p.origin(),
        format: pulsar_plugins::IconFormat::Svg,
        bytes: include_bytes!("../icon.svg"),
    });
    p.add(pulsar_settings::project::ProjectSettingsRegistration {
        origin: p.origin(),
        name: "macos.settings",
        register: settings::register,
    });
    p.add(PlatformSupport {
        origin: p.origin(),
        id: "macos",
        label: "macOS",
        handles,
        requirements: platform_macos_api::xcode::requirements,
        build_settings: |_| Ok(BuildSettings::default()),
        devices: None,
        prepare: Some(|context| pulsar_platforms::entry::prepare(context, &ENTRY)),
        package: Some(|request| Box::pin(package::package(request))),
        ship: Some(ship),
    });
}

fn handles(platform: TargetPlatform) -> bool {
    platform.family() == PlatformFamily::MacOs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_handles_macos_and_nothing_else() {
        assert!(handles(TargetPlatform::MacOsAarch64));
        assert!(!handles(TargetPlatform::IosAarch64));
    }
}

#[cfg(feature = "dll")]
plugin_editor_api::export_library_plugin!();
