# Paramaxis

The words used for making and publishing a version of Paramaxis.

## Releases

**Dry run**:
A run of the release workflow that makes unsigned builds for checking and publishes nothing.
_Avoid_: Test release, preview

**Release run**:
A run of the release workflow that signs the builds and ends in a draft release.
_Avoid_: Publish run, deploy

**Draft release**:
The files and notes of one version, visible only to maintainers and not yet tagged.
_Avoid_: Pre-release, release candidate

**Published release**:
A version that anyone can download, with a tag that marks its source.
_Avoid_: Live release, final release
