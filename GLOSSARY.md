# Paramaxis

The words used for exchanging models with other programs, and for making and publishing a version of
Paramaxis.

## Exchange

**Round trip**:
Opening another program's IFC file, editing it here and sending it back, with what was not edited
still recognised there as the same.
_Avoid_: Sync, import and export

**Native element**:
An element that Paramaxis has a tool for, such as a wall or a beam, and edits by its own measurements.
_Avoid_: Real element, editable element

**Block**:
An imported element that is only a shape in a category, because no native element matches it.
_Avoid_: Generic, proxy, dumb solid

**GlobalId**:
The identifier that an element has in IFC files, the same in every program that handles it.
_Avoid_: GUID, IFC id, element number

**Received property set**:
A named group of properties that came with an imported element, kept as it was sent and not edited here.
_Avoid_: Project parameters, custom properties, metadata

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
