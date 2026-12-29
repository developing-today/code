# Routed transcription silence preprocessing (#9801)

`POST /v1/audio/transcriptions` preprocesses one multipart `file` before
provider selection/attempts. Supported input is RIFF/WAVE PCM16LE, mono,
16 kHz, with one standard 16-byte `fmt ` chunk and one `data` chunk.
Chunk ordering, ancillary chunks, and odd-sized ancillary padding survive.
Only the audio body and each provider's native model field change.

The amplitude VAD uses 20 ms frames, RMS threshold `max(300, peak * .08)`,
100 ms leading/trailing padding, and replaces internal pauses longer than
600 ms with 200 ms of zeros. Voiced samples are copied unchanged; partial
frames are not extended. This follows the direct voice-line defaults,
without copying its trailing-padding loss or partial-frame zero extension.
It is amplitude gating, not a speech/noise classifier.

All-silence supported audio returns HTTP 400 `no speech detected`, without
calling providers or creating provider-attempt rows. Multiple `file` fields
are rejected as ambiguous. One processed buffer is shared across failover.

**Not trimmed:** MP3, Opus, FLAC, stereo, other sample rates, float/extensible
WAV, nonstandard `fmt ` chunks, and malformed/ambiguous WAV containers.
These retain existing byte-preserving passthrough behavior; no silence-saving
claim is made for them. Transcoding and Cloudflare translation are later
slices. This does not change capability declarations or seat providers.

Checks: `node --test bin/opencode-route-proxy-wav.test.mjs` and
`node --test --test-name-pattern='WAV preprocessing|audio leaf model' bin/opencode-route-proxy.test.mjs`.
The `.github/workflows/bin-tests.yml` `bin/*.test.mjs` glob includes both
suites (`17 7 * * *` daily 07:17 UTC plus `workflow_dispatch`, 10-minute
timeout; see [doc/fleet-schedule-registry.md](../doc/fleet-schedule-registry.md)).
