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

## Release

The `Release` workflow (`.github/workflows/release.yml`) is started by hand on `main`, at a commit
whose `Build` run passed: Actions, Release, Run workflow, or

    gh workflow run release.yml -f kind=dry-run

1. Run a `dry-run`, the default. It may run on a branch too (`--ref BRANCH`), to try out a change
   to the workflow or the packaging. It makes every file but FreeBSD's, unsigned, checks that each
   build gave just its own, installs and starts the `.deb` and the x64 `.msi`, keeps them for a
   week and publishes nothing. Add `-f freebsd=true` to build FreeBSD as well, in a FreeBSD VM;
   it takes an hour or more.
2. Run a `release` (`-f kind=release`). Approve signing, then approve the draft, both in the
   `release` environment. Windows is signed by UCS Care Group Limited through Azure Artifact
   Signing. The run ends with a draft release holding the files below, with the version's section
   of `CHANGES.md` and `packaging/release-notes-install.md` as its notes.

| Files | Made by |
|---|---|
| `paramaxis-X.Y.Z-macos-universal.dmg`, `paramaxis-cli-X.Y.Z-macos-universal.zip` | `mac`, one build for Apple silicon and Intel |
| `paramaxis-X.Y.Z-windows-{x64,x86,arm64}.msi` and `-portable.zip` | `windows-build`, then `windows-package` with WiX 5, which signs |
| `paramaxis-X.Y.Z-linux-{x86_64,aarch64}.{tar.gz,deb,rpm,AppImage,AppImage.zsync}` | `linux`, on Ubuntu 22.04 for glibc 2.35, with nfpm and appimagetool |
| `paramaxis-X.Y.Z-linux-{x86_64,aarch64}.flatpak` | `flatpak`, from the `.tar.gz` |
| `paramaxis-X.Y.Z-freebsd-x86_64.tar.gz` | `freebsd`, in a FreeBSD 15.1 VM |
| `SHA256SUMS.txt`, `SHA256SUMS.txt.sig`, `SHA256SUMS.txt.asc` | `draft`: the checksums of all the others, and their signatures |
| `paramaxis-X.Y.Z.intoto.jsonl` | `draft`: the build provenance of all the others |

A release run always builds FreeBSD, but a FreeBSD build that fails holds back nothing else: the
draft is then without its file and the run shows a warning. Publish it without FreeBSD, after
taking FreeBSD out of the notes, or fix the build and run again. The `FreeBSD` workflow builds
and tests it every night, so a problem there usually shows before a release.

## The signing keys

The checksums are signed twice, each only once its key is a secret of the `release`
environment; until then the draft has no such file and the run says so in a warning.

- `PARAMAXIS_RELEASE_KEY`: Paramaxis's own ed25519 key, for `SHA256SUMS.txt.sig`. Its public half
  is `packaging/release-key.pem`. To make one, on a computer you trust:

      openssl genpkey -algorithm ed25519 -outform DER | base64 > release-key.txt
      base64 -d < release-key.txt | openssl pkey -inform DER -pubout > packaging/release-key.pem

  Put the contents of `release-key.txt` in the secret, commit `packaging/release-key.pem`, and
  keep `release-key.txt` somewhere safe and offline, or delete it.
- `PARAMAXIS_GPG_KEY`: a GPG key without a passphrase, armoured, for `SHA256SUMS.txt.asc` and the
  signature in each `.deb`. Its public half is `packaging/release-gpg.asc`:

      gpg --batch --passphrase '' --quick-gen-key "Paramaxis releases" ed25519 sign never
      gpg --armor --export "Paramaxis releases" > packaging/release-gpg.asc
      gpg --armor --export-secret-keys "Paramaxis releases"

  The last prints what goes in the secret.

Signing fails, rather than signing with the wrong key, if a secret is not the key whose public
half is in the repository.

The Mac build from the workflow is signed for one Mac only and is not notarised. If a release run
fails, fix the cause and start another; it removes a draft that it could not fill. Delete a bad
draft, or one that a failed run left, and run again. Approve within a week: the builds are deleted
after that. To stop a run, cancel it on GitHub and delete any draft it made. It does not run while the version has a release, a draft or a tag.

## Mac with a Developer ID

This is how the Mac build will be signed once there is an Apple Developer account; the workflow
does not do it yet. It needs a Developer ID Application certificate in the keychain,
and an app-specific password for notarising saved once with

    xcrun notarytool store-credentials paramaxis --apple-id NAME --team-id TEAMID

Then

    cargo build --release -p paramaxis -p paramaxis-mcp
    SIGN_AS="Developer ID Application: UCS Labs (TEAMID)" NOTARY_PROFILE=paramaxis packaging/mac/build.sh

signs the app with the hardened runtime, signs the disk image, sends it to Apple, waits, and
staples the result to both. It ends by checking the image as Gatekeeper would. The bundle
identifier is `com.ucslabs.paramaxis`, in `packaging/mac/Info.plist`: it cannot change once a
version has gone out.

## Before publishing

1. Install each file from the draft on a computer, or a fresh virtual machine, that has never had
   Paramaxis. Open the starter house, save it, and double-click the saved file.
2. Check the Windows publisher and the checksums, and one file's provenance:
   `gh attestation verify FILE -R UCSLabs/paramaxis`.
3. If the draft has no FreeBSD file, take FreeBSD out of the notes: the opening line, the
   FreeBSD bullet and row of the table, and its checksum command; and "all four" becomes
   "all three".
4. Record the results, who checked and the date in the version's release issue.

## Publish

Publish the draft on GitHub. That makes the tag `vX.Y.Z` at the commit that was built. Never
replace the files of a published version: make a new one.
