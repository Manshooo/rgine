# ADR 0043: GUID-indexed runtime archives

- Status: Proposed
- Date: 2026-12-03
- Issue: [#102](https://github.com/Manshooo/rgine/issues/102)

A packaged level needs the same asset identities as the development import index.
The build step maps each source sidecar GUID to its runtime payload and resolves
prefabs before serializing the compiled scene. Games can also supply the outputs
of other importers as payloads.

The v1 archive starts with four ASCII bytes `RPAK`, a little-endian u32 version
and a little-endian u32 entry count. Each entry consists of 16 UUID bytes in
canonical UUID byte order, a little-endian u64 payload length, and the payload.
The writer orders entries by GUID. Paths, timestamps and host metadata are omitted.
Given byte-identical payloads and GUIDs, separate builds produce identical archives.

Mounting validates all entry boundaries, the version and GUID uniqueness, then
indexes byte ranges in memory. Lookup borrows a slice of the mounted archive.
This keeps the implementation small for the first game. Memory consumption for
external files scales with archive size. A future streaming implementation can use
the same GUID lookup contract.
