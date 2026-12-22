# Release workflow: specification

Status: approved by Martin Ball, 22 December 2026. Terms are in `GLOSSARY.md`.

## Problem

`build.yml` builds Paramaxis for three systems but publishes nothing. Version 0.1.0 was uploaded by
hand and has only a Mac build. Windows and Linux users have nothing to install.

## Outcome

A maintainer can turn a green commit on `main` into a draft release with Mac, Windows and Linux
builds, then publish it after checking it. The first version made this way is 0.1.1. Version 0.1.0
stays as it is.

## Requirements

| ID | Requirement |
|---|---|
| R1 | `release.yml` is started by hand, with a `kind` of `dry-run` (the default) or `release`. |
| R2 | Either kind runs only on `main`, at a commit whose `Build` run for the push to `main` passed. |
| R3 | A dry run uses no secrets, names no environment, signs nothing and publishes nothing. |
| R4 | Either kind stops if `CHANGES.md` has no section for the version in `Cargo.toml`. |
| R5 | A release run stops if that version has a published release, a draft release or a tag. |
| R6 | A run makes exactly the three files listed below. |
| R7 | Jobs that build hold no secrets. The job that signs never runs `cargo` or a program it was given. |
| R8 | A release run signs `paramaxis.exe`, `paramaxis-cli.exe` and the installer, and stops if any signature is missing or does not verify. |
| R9 | Signing and making the draft each wait for approval in the `release` environment. |
| R10 | The draft holds the three files and `SHA256SUMS.txt`, and all four have GitHub build provenance. |
| R11 | The notes are the version's section of `CHANGES.md` followed by fixed installing instructions, which say that the Mac build is not notarised. |
| R12 | The workflow never publishes. A maintainer does, and publishing makes the tag `vX.Y.Z` at the commit that was built. |
| R13 | `main` accepts changes only through a pull request with a green build. Admins can bypass this in an emergency. |

## Files

| File | System | Signing |
|---|---|---|
| `paramaxis-X.Y.Z-macos-arm64.dmg` | Mac, Apple silicon | For this Mac only (ad hoc); no Developer ID |
| `paramaxis-X.Y.Z-windows-x64.exe` | Windows, x64 | UCS Care Group Limited, Azure Artifact Signing |
| `paramaxis-X.Y.Z-linux-x86_64.tar.gz` | Linux, x86_64, glibc 2.35 or later | None |

## Access

- **GitHub:** `benandez` starts and approves releases. The `release` environment accepts only
  `main`, and whoever started a run may approve it.
- **Azure:** the app registration `paramaxis-release-signing` can sign with the existing
  certificate profile and nothing else. It accepts sign-ins only from this repository's `release`
  environment, and there is no client secret.

## When something fails

- **Before the draft:** nothing is public. Fix it and start another run.
- **While making the draft:** the job removes its own incomplete draft.
- **A bad draft:** a maintainer deletes it and starts another run.
- **After publishing:** never replace files under the same version. Publish a new version.

## Checks before publishing

Install each build from the draft on a computer, or a fresh virtual machine, that has never had
Paramaxis. Open the starter house, save it, and double-click the saved file. Check the Windows
publisher and the checksums. Record the results, who checked and the date in the version's release
issue, as evidence for the Quality Management System.

## Not included

Intel Mac, Windows on ARM, `.msi`, `.deb`, Flatpak, notarising, an updater and its signing key.
Each can be added when someone needs it.
