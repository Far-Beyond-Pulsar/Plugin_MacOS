//! The project settings of macOS apps (`project.macos`).

use engine_state::settings::{
    ConfigManager, ConfigValue, FieldType, NamespaceSchema, SchemaEntry, global_config,
};

const NAMESPACE: &str = "project";
const OWNER: &str = "macos";
const BUNDLE_ID: &str = "bundle_id";
const IDENTITY: &str = "signing_identity";
const ENTITLEMENTS: &str = "entitlements";
const NOTARY_PROFILE: &str = "notary_profile";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MacSettings {
    /// Empty: one made from the game's name.
    pub bundle_id: String,
    /// Empty: signed for this machine only.
    pub identity: String,
    /// A path, relative to the project; empty: none.
    pub entitlements: String,
    /// A `notarytool` keychain profile; empty: not notarised.
    pub notary_profile: String,
}

impl MacSettings {
    pub(crate) fn from_project() -> Self {
        Self::from_config(global_config())
    }

    fn from_config(config: &ConfigManager) -> Self {
        let text = |key: &str| {
            config
                .get(NAMESPACE, OWNER, key)
                .ok()
                .and_then(|value| value.as_str().ok().map(|value| value.trim().to_owned()))
                .unwrap_or_default()
        };
        Self {
            bundle_id: text(BUNDLE_ID),
            identity: text(IDENTITY),
            entitlements: text(ENTITLEMENTS),
            notary_profile: text(NOTARY_PROFILE),
        }
    }
}

pub(crate) fn register(config: &'static ConfigManager) {
    let text = |description: &str, label: &str, page: &str, placeholder: &str| {
        SchemaEntry::new(description.to_owned(), ConfigValue::String(String::new()))
            .label(label)
            .page(page)
            .field_type(FieldType::TextInput {
                placeholder: Some(placeholder.to_owned()),
                multiline: false,
            })
    };
    let schema = NamespaceSchema::new("macOS", "How the game is packaged as a Mac app")
        .setting(
            BUNDLE_ID,
            text(
                "The app's bundle identifier. Empty: one made from the game's name",
                "Bundle Identifier",
                "App",
                "com.studio.game",
            ),
        )
        .setting(
            IDENTITY,
            text(
                "The certificate that signs the app for other Macs \
                 (`security find-identity -v -p codesigning`). Empty: it is signed for this \
                 machine only",
                "Signing Identity",
                "Signing",
                "Developer ID Application: name (team)",
            ),
        )
        .setting(
            ENTITLEMENTS,
            text(
                "An entitlements file the app is signed with, relative to the project. Empty: \
                 none",
                "Entitlements",
                "Signing",
                "signing/game.entitlements",
            ),
        )
        .setting(
            NOTARY_PROFILE,
            text(
                "The keychain profile Apple notarises the signed app with (made by \
                 `xcrun notarytool store-credentials`). Empty: not notarised",
                "Notarisation Profile",
                "Signing",
                "pulsar-notary",
            ),
        );
    let _ = config.register(NAMESPACE, OWNER, schema);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_that_says_nothing_signs_for_this_machine_only() {
        let config: &'static ConfigManager = Box::leak(Box::new(ConfigManager::new()));
        register(config);
        assert_eq!(MacSettings::from_config(config), MacSettings::default());
    }
}
