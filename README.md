# macOS

Build your Pulsar game for macOS. The plugin checks Xcode, makes the build an `.app` bundle, and handles signing and notarisation.

## Getting started

1. Open your project in the Pulsar editor.
2. Open the arrow beside the build button, choose **Edit Configurations...** and select the macOS platform.
3. Set signing in Project Settings, **macOS**, if you need it, then build and run.

## What you need

- [Pulsar-Native](https://github.com/Far-Beyond-Pulsar/Pulsar-Native). The plugin comes with its source (`plugins/vendor/platform_macos`), so there is nothing else to download. It is on by default. To turn it off for a project, add `"pulsar.platform_macos" = false` under `[plugins]` in the project's `Pulsar.toml`.
- A Mac. Apple targets build only there.
- Xcode or, for macOS builds, the Xcode Command Line Tools (`xcode-select --install`).
- The Rust target for your Mac.

macOS on Apple Silicon support is a **preview**: it is written, but has not been verified from end to end.

## For developers

`pulsar.platform_macos` is a target platform plugin. Pulsar-Native vendors this repository as a git submodule at `plugins/vendor/platform_macos`. It builds only inside a Pulsar-Native checkout.
