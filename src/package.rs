//! The `.app` of a macOS game: signed for the machine that made it, or, with
//! the developer's identity ([`crate::settings`]), for other Macs and
//! notarised by Apple.

use std::path::{Path, PathBuf};
use std::time::Duration;

use engine_fs::virtual_fs;
use platform_macos_api::bundle;
use pulsar_platforms::PackageRequest;

use crate::LAYOUT;
use crate::settings::MacSettings;

/// Apple usually answers within minutes, now and then much later.
const NOTARY_TIMEOUT: Duration = Duration::from_secs(60 * 60);

pub(crate) async fn package(request: PackageRequest) -> Result<PathBuf, String> {
    let settings = MacSettings::from_project();
    if settings.identity.is_empty() && !settings.notary_profile.is_empty() {
        return Err(
            "Only an app signed with your own identity can be notarised: set Signing Identity \
             in Project Settings, macOS, or clear Notarisation Profile"
                .to_owned(),
        );
    }
    let identifier = if settings.bundle_id.is_empty() {
        bundle::identifier(&request.game.name)
    } else {
        settings.bundle_id.clone()
    };
    let made = bundle::assemble(
        &request,
        &bundle::App {
            layout: LAYOUT,
            identifier: &identifier,
            information: "\t<key>NSHighResolutionCapable</key>\n\t<true/>\n",
        },
    )
    .await?;
    let entitlements = Some(settings.entitlements.as_str())
        .filter(|path| !path.is_empty())
        .map(|path| request.project_root.join(path));
    // Changing a program's search paths voids its signature: sign what the app
    // holds, then the app, which signs its program and seals the rest.
    if settings.identity.is_empty() {
        for library in &made.libraries {
            bundle::sign(library, bundle::AD_HOC, None).await?;
        }
        bundle::sign(&made.app, bundle::AD_HOC, entitlements.as_deref()).await?;
    } else {
        for library in &made.libraries {
            bundle::sign_for_distribution(library, &settings.identity, None).await?;
        }
        bundle::sign_for_distribution(&made.app, &settings.identity, entitlements.as_deref())
            .await?;
    }
    if !settings.notary_profile.is_empty() {
        notarise(&made.app, &request.output_dir, &settings.notary_profile).await?;
    }
    Ok(made.app)
}

/// Have Apple notarise `app`, and staple the ticket to it so that a Mac without
/// a network accepts it.
async fn notarise(app: &Path, folder: &Path, profile: &str) -> Result<(), String> {
    let archive = folder.join("notarise.zip");
    let (app, archive_path) = (
        app.to_string_lossy().into_owned(),
        archive.to_string_lossy().into_owned(),
    );
    bundle::run("ditto", &["-c", "-k", "--keepParent", &app, &archive_path]).await?;
    let args = [
        "notarytool",
        "submit",
        &archive_path,
        "--keychain-profile",
        profile,
        "--wait",
    ];
    let said = bundle::run_within("xcrun", &args, NOTARY_TIMEOUT).await?;
    if !said.contains("status: Accepted") {
        return Err(format!(
            "Apple did not accept the app (`xcrun notarytool log` says why):\n{said}"
        ));
    }
    bundle::run("xcrun", &["stapler", "staple", &app]).await?;
    virtual_fs::delete_path(&archive).map_err(|error| format!("{}: {error}", archive.display()))
}
