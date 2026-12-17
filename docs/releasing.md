# Releasing a version

What to do for each version that goes to anyone else, in order.

## Before

1. Put the new number in `Cargo.toml`, under `[workspace.package]`, and a section headed with it
   at the top of `CHANGES.md`. About Paramaxis shows that section.
2. Make the pictures in Help again, in case the window has changed, and look at them in
   `docs/help`:

       ICED_TEST_BACKEND=wgpu cargo test --release -p paramaxis help_pictures -- --ignored

3. Check that everything passes: `cargo fmt --all --check`, `cargo clippy --workspace
   --all-targets -- -D warnings` and `cargo test --workspace`, and that the build on GitHub is
   green on all three systems.
4. Run the long run on large projects, which takes about ten seconds in release, and compare its
   times with the last version's:

       cargo test --release -p paramaxis soak -- --ignored --nocapture

## Mac

Needs an Apple Developer account, with a Developer ID Application certificate in the keychain,
and an app-specific password for notarising saved once with

    xcrun notarytool store-credentials paramaxis --apple-id NAME --team-id TEAMID

Then

    cargo build --release -p paramaxis -p paramaxis-mcp
    SIGN_AS="Developer ID Application: UCS Labs (TEAMID)" NOTARY_PROFILE=paramaxis packaging/mac/build.sh

signs the app with the hardened runtime, signs the disk image, sends it to Apple, waits, and
staples the result to both. It ends by checking the image as Gatekeeper would. The bundle
identifier is `com.ucslabs.paramaxis`, in `packaging/mac/Info.plist`: it cannot change once a
version has gone out.

## Windows

Needs a code signing certificate as a `.pfx` file, and `signtool` from the Windows SDK. Then

    $env:SIGN_WITH = "C:\path\to\certificate.pfx"; $env:SIGN_PASSWORD = "..."
    powershell -ExecutionPolicy Bypass -File packaging\windows\build.ps1

signs both programs and the installer, with a timestamp. Without a certificate it still builds,
and Windows warns that the publisher is unknown.

## Linux

    packaging/linux/build.sh

Nothing is signed. Give the checksum of the `.tar.gz` beside it:
`sha256sum target/linux/*.tar.gz`.

## After

1. Install each one on a computer that has never had Paramaxis, open the starter house, save it,
   and double-click the saved file.
2. Tag the commit with the version, such as `v0.1.0`.
