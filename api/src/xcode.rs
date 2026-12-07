//! What building for Apple targets needs: a Mac, Xcode and the Rust target.

use std::time::Duration;

use pulsar_platforms::{Requirement, TargetContext, rust_target, tool};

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
    vec![rust_target(context.platform, context.project_root), xcode]
}
