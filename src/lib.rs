//! The `pulsar.platform_macos` plugin: macOS as a build target.
//!
//! `platform_macos_api` checks that Xcode and the Rust target are there (Apple
//! targets build only on a Mac). macOS builds run on the machine that makes
//! them: there is no device to find. [`package`] makes a build an `.app`, and a
//! Run starts the program inside it.

// The settings' text, in the Interface Language (`locales/`).
rust_i18n::i18n!("locales", fallback = "en");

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
///
/// The made package is edition 2021: no `let` chains here.
const CONTENT: &str = r#"    if std::env::var_os("PULSAR_CONTENT_DIR").is_none() {
        let content = std::env::current_exe().ok().and_then(|program| {
            Some(program.parent()?.parent()?.join("Resources/Content"))
        });
        if let Some(content) = content.filter(|content| content.is_dir()) {
            // Nothing else runs yet.
            #[allow(unused_unsafe)]
            unsafe {
                std::env::set_var("PULSAR_CONTENT_DIR", content)
            };
        }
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

/// What a game's program and libraries are built with: rustc names a library by the folder it was built in, which only the
/// machine that built it has. With `rpath` they are named `@rpath/<file>`, and each file looks for them in its own folder.
const FLAGS: [&str; 2] = ["-Crpath", "-Clink-arg=-Wl,-rpath,@loader_path"];

/// Run the program inside the packaged app.
fn ship(mut shipment: Shipment) -> pulsar_platforms::Shipping {
    shipment.artifact = shipment.artifact.map(|app| {
        let name = app.file_stem().unwrap_or_default().to_os_string();
        app.join(LAYOUT.programs).join(name)
    });
    pulsar_platforms::ship_here(shipment)
}

pub fn build(p: &mut pulsar_plugins::PluginBuilder) {
    // Text registered in English, translated where shown (`locales/`).
    pulsar_plugins::translations!(p);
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
        build_settings: |context| BuildSettings::with_rust_flags(context.platform, &FLAGS),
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

    #[test]
    fn what_the_entry_runs_first_compiles_in_the_made_packages_edition() {
        let folder = tempfile::tempdir().unwrap();
        let source = folder.path().join("main.rs");
        let text = format!("fn main() {{\n{CONTENT}}}\n");
        engine_fs::virtual_fs::write_file(&source, text.as_bytes()).unwrap();
        let args = [
            "--edition",
            "2021",
            "--crate-name",
            "content",
            "--emit=metadata",
            "-Dwarnings",
            "main.rs",
        ];
        let built = smol::block_on(pulsar_platforms::tool::run_in(
            folder.path(),
            "rustc",
            &args,
            std::time::Duration::from_secs(120),
        ))
        .unwrap();
        assert!(built.success, "{}", built.stderr);
    }
}

#[cfg(feature = "dll")]
plugin_editor_api::export_library_plugin!();
