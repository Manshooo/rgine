# ADR 0048: Installed rgine SDK

- Status: Proposed
- Date: 2026-12-04
- Issue: [#202](https://github.com/Manshooo/rgine/issues/202)

## Context

Phase 6 produces game distributions. Creating a project currently uses a
source checkout, and the launcher selects an editor executable independently
of the Cargo paths written when the game was generated. A release SDK needs
one version selection for authoring, Play and packaging. The daily workflow
should run from the tools without typing Cargo commands.

## Proposed decision

### Distribution

Ship a versioned, relocatable SDK archive for each supported development
host. The Windows x64 ZIP is the Phase 7 reference package. It contains
prebuilt launcher, editor and CLI binaries, the shipped templates, the
engine workspace files and sources needed to compile games, and the
documentation and notices required by the distribution. Version, source
revision and host are recorded in the SDK. Release checksums cover the
archive, and the candidate used for verification is the one published.

The launcher discovers the SDK beside its executable and offers to create
or open a project outside the installation. Users can extract versions
side by side. The launcher and editor start before the Rust toolchain is
installed. Game packages remain separate outputs of the existing
`engine-cli package` command.

### Project binding

A project created from an SDK records the full engine version in the
existing `project.ron` field. A machine-local record resolves that version
to an installation whose editor, CLI and engine sources share the same
identity. Play builds and packaging use that installation. A project moved
to another computer can locate the matching SDK while keeping its tracked
manifests and lockfile free of machine-specific SDK paths.

If the SDK moves, the launcher lets the developer locate the same version.
An incompatible selection reports the expected and discovered versions
and preserves the current project binding. Updating a project to a new
engine version is an explicit project change. The existing source-checkout
workflow stays available for engine development and older projects.

### Build and Play

The first native build checks for a supported Rust toolchain and host linker.
On Windows the quickstart covers rustup, MSVC and the Windows SDK. Build
and package actions use Cargo internally. The editor uses the project's
build command and streams diagnostics to its Console. A Play request with
a configured build command starts the game only after a successful build.
The standalone and snapshot launch modes retain their existing contracts.
[ADR 0041](0041-project-editor-contract.md) and [ADR 0047](0047-standalone-play.md)
describe those contracts.

The package action invokes the existing CLI with the project's selected
SDK. Moving Cargo behind the tools keeps the Rust plugin model from
[ADR 0045](0045-engine-extension-points.md) and the rebuild and restart cycle
from [ADR 0006](0006-no-code-hot-reloading.md). Game players launch the
packaged executable with its runtime files.

## Phase 7 verification

On a clean Windows x64 machine, install the candidate from its ZIP, start
the launcher, create a 3D Platformer project and reach first Play within
15 minutes, including documented toolchain setup. After first Play, edit
Rust gameplay, play the rebuilt game and package it from the tools. Start
the relocated game package on a clean Windows runtime with only the files
from that package. The reference workflow uses the SDK launcher and editor
for project creation, Play and packaging, with no rgine checkout or typed
Cargo commands.

Open Empty Project as a scene-authoring check. Reopen a project with two
SDK versions present and verify that moving an SDK allows the same version
to be located again. Record the candidate version, elapsed time and the
SDK and game package hashes. The work and release gates are linked from
the [Phase 7 roadmap](../ROADMAP.md#phase-7-stabilization--010).
