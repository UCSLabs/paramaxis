# Release workflow: implementation plan

Status: approved by Martin Ball, 22 December 2026. Requirement numbers are from
`docs/release-workflow-spec.md`.

## 1. Workflow and packaging (one pull request)

| Change | Covers |
|---|---|
| `packaging/windows/build.ps1`: add a way to run only the build, or only the signing and installer; with neither, it works as now | R7 |
| `packaging/windows/sign.ps1`: sign with Azure as MailCraft's does, with its pinned client, and stop if signing is not set up. It replaces the `.pfx` option | R8 |
| The three packaging scripts: use the file names in the specification | R6 |
| `.github/workflows/build.yml`: match the new names | R6 |
| `.github/workflows/release.yml`: the jobs below, with actions pinned by commit | R1-R12 |
| `docs/releasing.md` and `README.md`: describe the new way and remove the old steps | - |

Jobs in `release.yml`:

1. `check`: branch, green build, version, notes section, no existing release or tag.
2. `mac`, `linux`, `windows-build`: build with no secrets and keep the results for later jobs.
3. `windows-installer` (dry run) makes the installer unsigned. `windows-sign` (release run) signs
   the programs, makes the installer and signs it, in the `release` environment.
4. `draft` (release run): checksums, provenance, notes and the draft, in the `release` environment.

**Check:** `actionlint` passes, and the pull request's builds are green on all three systems.
GitHub offers a hand-started workflow only once it is on `main`, so the first real test is step 3.

## 2. Setup outside the code (each needs Martin's approval)

1. GitHub: the `release` environment, `main` only, `benandez` as reviewer, self-approval allowed. (R9)
2. Azure: the app registration, its federated credential and the signing role on the certificate
   profile only. The credential's subject uses the names and permanent IDs, as MailCraft's does:
   `repo:UCSLabs@278048116/paramaxis@1494127467:environment:release`. (R8)
3. GitHub: `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_SIGNING_ENDPOINT`,
   `AZURE_SIGNING_ACCOUNT` and `AZURE_CERT_PROFILE` as secrets of that environment. (R7, R9)
4. GitHub: the rule protecting `main`, requiring the three `build` checks. (R13)

The environment must exist before the first release run: GitHub creates a missing one with no
protection.

## 3. Dry run

Start a dry run on `main`. Check that it makes the three files with the right names, asks for no
approval and creates no release. (R1-R3, R6)

## 4. Version 0.1.1 (one pull request)

Change `Cargo.toml`, `Cargo.lock` and `CHANGES.md`, and follow "Before" in `docs/releasing.md`. (R4)

## 5. Release run

1. Start the release run, approve signing, then approve the draft. (R5, R7-R11)
2. Do the checks before publishing in the specification, on a fresh Windows and a fresh Linux
   virtual machine and on a Mac.
3. Check one file with `gh attestation verify FILE -R UCSLabs/paramaxis`. (R10)
4. Martin publishes. Check that the tag points at the commit that was built. (R12)

## 6. Afterwards

Update the Paramaxis card on ucslabs.co.uk, which says that only macOS is available.

## Undoing it

Before publishing, delete the draft. To stop releases, remove the Azure federated credential.
Reverting the pull request in step 1 leaves `build.yml` working as it does today.
