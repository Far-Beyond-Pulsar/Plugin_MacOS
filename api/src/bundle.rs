//! Making an `.app` bundle of a finished build, for macOS and iOS: the
//! program, the libraries it loads, its content and an `Info.plist`, signed.
//!
//! It runs Apple's tools (`otool`, `install_name_tool`, `codesign`), so it
//! needs the Mac the requirement checks already ask for.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use engine_fs::virtual_fs;
use pulsar_platforms::folder::{self, Naming, Program};
use pulsar_platforms::{DeviceUse, PackageRequest, device_uses, tool};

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
    let uses = device_uses(&request.project_root);
    let plist = information_list(kind, name, &request.game.version, &uses);
    let path = information.join("Info.plist");
    virtual_fs::write_file(&path, plist.as_bytes())
        .map_err(|error| format!("{}: {error}", path.display()))?;
    // The program and its libraries look for each other where they are.
    let bundled: BTreeSet<String> = libraries
        .iter()
        .filter_map(|file| file_name(file))
        .collect();
    for library in &libraries {
        let own = file_name(library);
        relink(library, own.as_deref(), &bundled).await?;
        add_search_path(library).await?;
    }
    relink(&program, None, &bundled).await?;
    add_search_path(&program).await?;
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

fn file_name(path: &Path) -> Option<String> {
    Some(path.file_name()?.to_string_lossy().into_owned())
}

/// Have `file` name the libraries of the bundle by where it looks for them.
///
/// rustc gives a library the path it was built at as its install name (unless
/// `-C rpath` is set, which a game's build does not), and a program keeps that
/// path for each library it loads: on another machine nothing is there.
/// `own` is the file's name when it is a library, which renames it too.
async fn relink(file: &Path, own: Option<&str>, bundled: &BTreeSet<String>) -> Result<(), String> {
    let file = file.to_string_lossy().into_owned();
    let listed = run("otool", &["-L", &file]).await?;
    let changes = relink_arguments(&listed, own, bundled);
    if changes.is_empty() {
        return Ok(());
    }
    let mut args: Vec<&str> = changes.iter().map(String::as_str).collect();
    args.push(&file);
    run("install_name_tool", &args).await.map(drop)
}

/// The `install_name_tool` options for a file `otool -L` listed as `listed`:
/// none when it already names everything as it should.
fn relink_arguments(listed: &str, own: Option<&str>, bundled: &BTreeSet<String>) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(own) = own {
        args.extend(["-id".to_owned(), format!("@rpath/{own}")]);
    }
    let mut seen = BTreeSet::new();
    // Each library is a line of its own, indented, with its versions after it.
    for line in listed
        .lines()
        .filter(|line| line.starts_with(char::is_whitespace))
    {
        let line = line.trim();
        let path = line
            .split_once(" (compatibility version")
            .map_or(line, |(path, _)| path);
        let name = path.rsplit('/').next().unwrap_or(path);
        let wanted = format!("@rpath/{name}");
        if Some(name) == own || !bundled.contains(name) || path == wanted || !seen.insert(path) {
            continue;
        }
        args.extend(["-change".to_owned(), path.to_owned(), wanted]);
    }
    args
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

/// A bundle's version is up to three numbers: a package's pre-release or build
/// label is dropped.
fn bundle_version(version: &str) -> String {
    let numbers: Vec<&str> = version
        .split(['-', '+'])
        .next()
        .unwrap_or_default()
        .split('.')
        .take_while(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
        .take(3)
        .collect();
    if numbers.is_empty() {
        "1.0".to_owned()
    } else {
        numbers.join(".")
    }
}

fn information_list(
    kind: &App<'_>,
    name: &str,
    version: &str,
    uses: &BTreeMap<DeviceUse, String>,
) -> String {
    let version = bundle_version(version);
    let text = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    // An app that uses one of these without saying why is ended by the system.
    let reasons = uses.iter().map(|(used, reason)| match used {
        DeviceUse::Microphone => ("NSMicrophoneUsageDescription", reason.as_str()),
    });
    let entries: String = [
        ("CFBundleExecutable", name),
        ("CFBundleIdentifier", kind.identifier),
        ("CFBundleName", name),
        ("CFBundlePackageType", "APPL"),
        ("CFBundleShortVersionString", version.as_str()),
        ("CFBundleVersion", version.as_str()),
    ]
    .into_iter()
    .chain(reasons)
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
        let list = information_list(&app, "My Game", "", &BTreeMap::new());
        assert!(
            list.contains("<string>com.pulsar.my-game</string>"),
            "{list}"
        );
    }

    #[test]
    fn a_bundle_version_is_numbers_only() {
        assert_eq!(bundle_version("1.2.3"), "1.2.3");
        assert_eq!(bundle_version("0.1.0-alpha.2+build"), "0.1.0");
        assert_eq!(bundle_version(""), "1.0");
        assert_eq!(bundle_version("next"), "1.0");
    }

    #[test]
    fn the_information_list_escapes_what_it_holds() {
        let app = App {
            layout: Layout {
                programs: "",
                content: "",
                information: "",
            },
            identifier: "a<b&c",
            information: "",
        };
        let uses = BTreeMap::from([(DeviceUse::Microphone, "You & them".to_owned())]);
        let list = information_list(&app, "game", "1", &uses);
        assert!(list.contains("<string>a&lt;b&amp;c</string>"), "{list}");
        let asks = "<key>NSMicrophoneUsageDescription</key>\n\t<string>You &amp; them</string>";
        assert!(list.contains(asks), "{list}");
    }

    #[test]
    fn libraries_named_where_they_were_built_are_named_where_they_are_bundled() {
        let bundled: BTreeSet<String> =
            ["libapi.dylib", "libstd-1.dylib"].map(str::to_owned).into();
        let listed = "/app/libapi.dylib:\n\
            \t/build of mine/deps/libapi.dylib (compatibility version 0.0.0, current version 0.0.0)\n\
            \t@rpath/libstd-1.dylib (compatibility version 0.0.0, current version 0.0.0)\n\
            \t/usr/lib/libSystem.B.dylib (compatibility version 1.0.0, current version 1.0.0)\n";
        assert_eq!(
            relink_arguments(listed, Some("libapi.dylib"), &bundled),
            ["-id", "@rpath/libapi.dylib"]
        );
        assert_eq!(
            relink_arguments(listed, None, &bundled),
            [
                "-change",
                "/build of mine/deps/libapi.dylib",
                "@rpath/libapi.dylib"
            ]
        );
    }
}
