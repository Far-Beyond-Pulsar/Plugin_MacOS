//! The `.app` of a macOS game: signed for the machine that made it, or, with
//! the developer's identity ([`crate::settings`]), for other Macs and
//! notarised by Apple.

use std::path::{Path, PathBuf};
use std::time::Duration;

use engine_fs::virtual_fs;
use platform_macos_api::bundle;
use pulsar_platforms::{DeviceUse, PackageRequest, device_uses};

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
    let entitlements = entitlements(&request, &settings)?;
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

/// The file the app is signed with: the project's own, with what the hardened
/// runtime keeps from the game otherwise.
fn entitlements(
    request: &PackageRequest,
    settings: &MacSettings,
) -> Result<Option<PathBuf>, String> {
    let own = Some(settings.entitlements.as_str())
        .filter(|path| !path.is_empty())
        .map(|path| request.project_root.join(path));
    let keys: Vec<&str> = device_uses(&request.project_root)
        .into_keys()
        .map(|used| match used {
            DeviceUse::Microphone => "com.apple.security.device.audio-input",
        })
        .collect();
    if keys.is_empty() {
        return Ok(own);
    }
    let theirs = own.as_ref().map(|path| {
        virtual_fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
    });
    let file = request.output_dir.join("entitlements.plist");
    let text = with_entitlements(theirs.transpose()?.as_deref().unwrap_or(NONE), &keys)
        .ok_or("The Entitlements file of Project Settings, macOS is not an XML property list")?;
    virtual_fs::write_file(&file, text.as_bytes())
        .map_err(|error| format!("{}: {error}", file.display()))?;
    Ok(Some(file))
}

const NONE: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \
     \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
     <plist version=\"1.0\">\n<dict>\n</dict>\n</plist>\n";

/// `list` with each of `keys` it says nothing of. `None`: it is no list.
fn with_entitlements(list: &str, keys: &[&str]) -> Option<String> {
    let end = list.rfind("</dict>")?;
    let missing = keys
        .iter()
        .map(|key| format!("<key>{key}</key>"))
        .filter(|key| !list.contains(key))
        .map(|key| format!("\t{key}\n\t<true/>\n"));
    let missing: String = missing.collect();
    Some([&list[..end], &missing, &list[end..]].concat())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_microphone_is_added_to_what_the_project_asks_for() {
        let keys = ["com.apple.security.device.audio-input"];
        let made = with_entitlements(NONE, &keys).unwrap();
        let asked =
            "<dict>\n\t<key>com.apple.security.device.audio-input</key>\n\t<true/>\n</dict>";
        assert!(made.contains(asked), "{made}");
        assert_eq!(
            with_entitlements(&made, &keys).as_deref(),
            Some(made.as_str())
        );
        let own = "<plist><dict><key>a</key><dict/><true/></dict></plist>";
        let made = with_entitlements(own, &keys).unwrap();
        assert!(made.starts_with("<plist><dict><key>a</key>"), "{made}");
        assert!(made.ends_with("<true/>\n</dict></plist>"), "{made}");
        assert_eq!(with_entitlements("bplist00", &keys), None);
    }
}
