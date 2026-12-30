//! What building for Apple targets needs: a Mac, Xcode and the Rust target.

use std::time::Duration;

use pulsar_platforms::{Install, Requirement, TargetContext, std_target, tool};

const QUERY_TIMEOUT: Duration = Duration::from_secs(30);

pub fn requirements(context: &TargetContext<'_>) -> Vec<Requirement> {
    if !cfg!(target_os = "macos") {
        return vec![Requirement::missing(
            "Mac",
            "Apple targets are built with Apple's SDK, which runs only on macOS",
            "Build this configuration on a Mac",
        )];
    }
    let sdk = match context.platform.triple() {
        Some(triple) if triple.ends_with("-sim") || triple == "x86_64-apple-ios" => {
            "iphonesimulator"
        }
        Some(triple) if triple.ends_with("-ios") => "iphoneos",
        _ => "macosx",
    };
    let name = format!("Xcode {sdk} SDK");
    let query = ["--sdk", sdk, "--show-sdk-path"];
    let xcode = match smol::block_on(tool::run_ok("xcrun", &query, QUERY_TIMEOUT)) {
        Ok(path) => Requirement::met(name, path),
        Err(failure) => Requirement::missing(
            name,
            failure.to_string(),
            "Install Xcode from the App Store, then run `xcode-select --install`",
        ),
    };
    // The command line tools are enough to build for this Mac; other Apple
    // targets need all of Xcode, which only the App Store installs.
    let xcode = if xcode.is_missing() && sdk == "macosx" {
        xcode.with_install(command_line_tools())
    } else {
        xcode
    };
    vec![std_target(context.platform, context.project_root), xcode]
}

/// Apple's own installer of the command line tools: it opens a window of its
/// own and carries on there.
fn command_line_tools() -> Install {
    Install::new(
        "Xcode Command Line Tools (continue in the window Apple opens)",
        "xcode-select --install",
        0,
        "Apple's Xcode and SDK licence",
        |_| {
            smol::block_on(tool::run_ok("xcode-select", &["--install"], QUERY_TIMEOUT))
                .map(drop)
                .map_err(|error| error.to_string())
        },
    )
}
