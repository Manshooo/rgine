# ADR 0047: Standalone games in editor Play

- Status: Accepted
- Date: 2026-12-03
- Issue: [#103](https://github.com/Manshooo/rgine/issues/103)

The platformer compiles its level and assets in its Cargo build script. The
editor can run that development binary using the native Play process from
[ADR 0041](0041-project-editor-contract.md).

The version-one project manifest accepts an optional `standalone` boolean
inside `editor.play`. With `standalone: true`, Play starts the configured
executable with its arguments and no editor snapshot. The editor captures
the process output, and Stop ends the process. Snapshot reload is unavailable
in this mode.

The field defaults to false. Existing manifests keep the snapshot argument
and reload flow without migration. The platformer template selects standalone
Play and points to the project's debug executable.
