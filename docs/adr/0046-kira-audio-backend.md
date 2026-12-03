# ADR 0046: Kira audio backend for Phase 6

- Status: Accepted
- Date: 2026-12-03
- Issue: [#103](https://github.com/Manshooo/rgine/issues/103)

## Decision

Use Kira with CPAL for the standard `engine-audio` backend. The engine exposes
its own clip and playback APIs, following [ADR 0045](0045-engine-extension-points.md).
Projects can supply their own audio implementation, such as a byProd plugin.

For Phase 6, clips use mono or stereo WAV and can be loaded from the runtime
archive. Enable Kira's `cpal` feature and decode WAV with `hound`. Kira is
licensed under MIT or Apache-2.0. `hound` and CPAL use Apache-2.0. This
configuration excludes Kira's default Symphonia codecs, which use MPL-2.0.
Kira 0.12 depends on `triple_buffer` under MPL-2.0. The license exception
applies to `triple_buffer`. Platformer distributions include a notice that
directs recipients to the source for the version in the build's Cargo lockfile.
The crates.io archive is the source for the unmodified registry dependency.
Games that patch that dependency must make their corresponding source
available to recipients. See
[MPL 2.0 sections 3.1 and 3.2](https://www.mozilla.org/en-US/MPL/2.0/#distribution).

CPAL uses AAudio on Android, so the minimum is Android 8.0 (API 26). Linux
builds need the ALSA development package. See the
[CPAL platform requirements](https://github.com/RustAudio/cpal#minimum-supported-versions).
