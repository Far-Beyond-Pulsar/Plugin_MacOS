//! Making an `.app` bundle of a finished build, for macOS and iOS: the
//! program, the libraries it loads, its content and an `Info.plist`, signed.
//!
//! It runs Apple's tools (`install_name_tool`, `codesign`), so it needs the Mac
//! the requirement checks already ask for.

use std::path::{Path, PathBuf};
use std::time::Duration;

use engine_fs::virtual_fs;
use pulsar_platforms::folder::{self, Naming, Program};
use pulsar_platforms::{PackageRequest, tool};

const TOOL_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// The identity that signs a program for the machine or simulator only.
pub const AD_HOC: &str = "-";

/// How Apple's systems name the files of a build.
pub const NAMING: Naming = Naming {
    program_suffix: "",
    library_prefix: "lib",
    library_suffix: ".dylib",
    any_case: false,
};

/// Where a kind of app keeps its files, inside the bundle.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    /// The folder of the program and its libraries; empty: the bundle itself.
    pub programs: &'static str,
    /// The folder the packed content goes in; empty: the bundle itself.
    pub content: &'static str,
    /// The folder of `Info.plist`; empty: the bundle itself.
    pub information: &'static str,
}

/// A bundle to make.
pub struct App<'a> {
    pub layout: Layout,
    pub identifier: &'a str,
    /// `Info.plist` entries besides the ones every app has, as XML.
    pub information: &'a str,
}

/// A made bundle.
pub struct Made {
    pub app: PathBuf,
    pub program: PathBuf,
    pub libraries: Vec<PathBuf>,
}

/// Make `<output>/<game>.app` of `request`'s build, ready to sign.
pub async fn assemble(request: &PackageRequest, kind: &App<'_>) -> Result<Made, String> {
    let found: Program = folder::program(request, NAMING).await?;
    let name = &request.game.name;
    let app = request.output_dir.join(format!("{name}.app"));
    folder::fresh(&app)?;
    let programs = app.join(kind.layout.programs);
    let information = app.join(kind.layout.information);
    let content = app.join(kind.layout.content);
    create(&programs)?;
    create(&information)?;
    create(&content)?;
    let program = folder::assemble(request, &found, name, &programs, &content)?;
    let libraries: Vec<PathBuf> = found
        .libraries
        .iter()
        .filter_map(|library| Some(programs.join(library.file_name()?)))
        .collect();
    let plist = information_list(kind, name, &request.game.version);
    let path = information.join("Info.plist");
    virtual_fs::write_file(&path, plist.as_bytes())
        .map_err(|error| format!("{}: {error}", path.display()))?;
    // The program and its libraries look for each other where they are.
    for file in libraries.iter().chain([&program]) {
        add_search_path(file).await?;
    }
    Ok(Made {
        app,
        program,
        libraries,
    })
}

/// Sign `target` as `identity`, with `entitlements` when it needs any.
pub async fn sign(
    target: &Path,
    identity: &str,
    entitlements: Option<&Path>,
) -> Result<(), String> {
    let target = target.to_string_lossy().into_owned();
    let entitlements = entitlements.map(|path| path.to_string_lossy().into_owned());
    let mut args = vec!["--force", "--sign", identity];
    if let Some(entitlements) = &entitlements {
        args.extend(["--entitlements", entitlements]);
    }
    args.push(&target);
    run("codesign", &args).await.map(drop)
}

/// Sign `target` as the developer identity `identity` the way notarisation
/// asks: with the hardened runtime and a secure timestamp.
pub async fn sign_for_distribution(
    target: &Path,
    identity: &str,
    entitlements: Option<&Path>,
) -> Result<(), String> {
    let target = target.to_string_lossy().into_owned();
    let entitlements = entitlements.map(|path| path.to_string_lossy().into_owned());
    let mut args = vec![
        "--force",
        "--options",
        "runtime",
        "--timestamp",
        "--sign",
        identity,
    ];
    if let Some(entitlements) = &entitlements {
        args.extend(["--entitlements", entitlements]);
    }
    args.push(&target);
    run("codesign", &args).await.map(drop)
}

/// Run one of Apple's tools.
pub async fn run(program: &str, args: &[&str]) -> Result<String, String> {
    run_within(program, args, TOOL_TIMEOUT).await
}

/// [`run`], for a tool that waits on someone else.
pub async fn run_within(program: &str, args: &[&str], limit: Duration) -> Result<String, String> {
    tool::run_ok(program, args, limit)
        .await
        .map_err(|failure| failure.to_string())
}

async fn add_search_path(file: &Path) -> Result<(), String> {
    let file = file.to_string_lossy().into_owned();
    match run("install_name_tool", &["-add_rpath", "@loader_path", &file]).await {
        Err(why) if !why.contains("would duplicate") => Err(why),
        _ => Ok(()),
    }
}

/// An app id made from the game's name.
pub fn identifier(name: &str) -> String {
    let part: String = name
        .chars()
        .map(|c| match c {
            c if c.is_ascii_alphanumeric() => c.to_ascii_lowercase(),
            _ => '-',
        })
        .collect();
    format!("com.pulsar.{part}")
}

fn information_list(kind: &App<'_>, name: &str, version: &str) -> String {
    let version = if version.is_empty() { "1.0" } else { version };
    let text = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let entries: String = [
        ("CFBundleExecutable", name),
        ("CFBundleIdentifier", kind.identifier),
        ("CFBundleName", name),
        ("CFBundlePackageType", "APPL"),
        ("CFBundleShortVersionString", version),
        ("CFBundleVersion", version),
    ]
    .iter()
    .map(|(key, value)| format!("\t<key>{key}</key>\n\t<string>{}</string>\n", text(value)))
    .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \
         \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n\
         <dict>\n{entries}{}</dict>\n</plist>\n",
        kind.information
    )
}

fn create(folder: &Path) -> Result<(), String> {
    virtual_fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_information_list_names_the_app() {
        let app = App {
            layout: Layout {
                programs: "",
                content: "",
                information: "",
            },
            identifier: &identifier("My Game"),
            information: "",
        };
        let list = information_list(&app, "My Game", "");
        assert!(
            list.contains("<string>com.pulsar.my-game</string>"),
            "{list}"
        );
    }
}
