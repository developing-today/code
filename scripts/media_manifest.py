#!/usr/bin/env python3
"""media.manifest/1 chunked ABR manifest validation core (#22032).

Pure validation for signed ``media.manifest/1`` graph objects that
reference deduplicated CMAF/fMP4 segments (streamed over bao-tree
BLAKE3 verified ranges) plus capability-scoped WebVTT caption tracks,
ahead of the HLS/DASH emitters and swarm offload wiring:

* the 256 MiB single-blob ceiling applies per segment -- anything
  larger must be chunked, never referenced whole;
* renditions form an ascending bitrate ladder with consistent total
  duration; segment byte ranges are contiguous and non-overlapping;
* identical segment hashes across renditions are stored once
  (deduplicated storage estimate);
* caption tracks name a language and a capability scope;
* the manifest is signed (signer + signature present) and segment
  durations are uniform enough for HLS/DASH compatibility.
"""

from __future__ import annotations

import re

SINGLE_BLOB_CEILING = 256 * 1024 * 1024
_HASH_RE = re.compile(r"^[0-9a-f]{64}$")
_LANG_RE = re.compile(r"^[a-z]{2,3}(-[A-Za-z0-9]{2,8})*$")


class ManifestRefusal(ValueError):
    """A named refusal; the manifest must not be published as-is."""


def _check_segment(segment: dict, where: str) -> None:
    if not _HASH_RE.match(str(segment.get("bao_root", ""))):
        raise ManifestRefusal(f"{where}: bao_root must be 64 lowercase hex")
    start, end = segment.get("byte_start"), segment.get("byte_end")
    if (
        not isinstance(start, int)
        or not isinstance(end, int)
        or start < 0
        or end <= start
    ):
        raise ManifestRefusal(f"{where}: invalid byte range {start}..{end}")
    if end - start > SINGLE_BLOB_CEILING:
        raise ManifestRefusal(
            f"{where}: segment {end - start} bytes exceeds the "
            f"256 MiB single-blob ceiling; chunk it"
        )
    duration = segment.get("duration_s")
    if not isinstance(duration, (int, float)) or duration <= 0:
        raise ManifestRefusal(f"{where}: duration_s must be > 0")


def validate_manifest(manifest: dict, *, duration_tolerance_s: float = 1.0) -> dict:
    """Validate a media.manifest/1 object; returns a summary dict."""
    if manifest.get("type") != "media.manifest/1":
        raise ManifestRefusal("type must be media.manifest/1")
    if not manifest.get("signer") or not manifest.get("signature"):
        raise ManifestRefusal("manifest must be signed (signer + signature)")
    renditions = manifest.get("renditions") or []
    if not renditions:
        raise ManifestRefusal("manifest needs at least one rendition")
    bitrates = [r.get("bitrate_bps") for r in renditions]
    if any(not isinstance(b, int) or b <= 0 for b in bitrates):
        raise ManifestRefusal("every rendition needs bitrate_bps > 0")
    if bitrates != sorted(bitrates) or len(set(bitrates)) != len(bitrates):
        raise ManifestRefusal(
            "renditions must form a strictly ascending bitrate ladder"
        )
    totals: list[float] = []
    stored: dict[str, int] = {}
    findings: list[str] = []
    for rendition in renditions:
        name = rendition.get("name", "?")
        segments = rendition.get("segments") or []
        if not segments:
            raise ManifestRefusal(f"rendition {name}: no segments")
        cursor = 0
        durations = []
        for index, segment in enumerate(segments):
            _check_segment(segment, f"rendition {name} segment {index}")
            if segment["byte_start"] != cursor:
                raise ManifestRefusal(
                    f"rendition {name} segment {index}: byte ranges must "
                    f"be contiguous (expected start {cursor}, got "
                    f"{segment['byte_start']})"
                )
            cursor = segment["byte_end"]
            durations.append(segment["duration_s"])
            stored.setdefault(
                segment["bao_root"], segment["byte_end"] - segment["byte_start"]
            )
        totals.append(sum(durations))
        if max(durations) - min(durations) > duration_tolerance_s:
            findings.append(
                f"rendition {name}: segment durations vary by "
                f"{max(durations) - min(durations):.2f}s "
                f"(HLS/DASH prefer uniform segments)"
            )
    if max(totals) - min(totals) > duration_tolerance_s:
        raise ManifestRefusal(
            f"rendition durations disagree: {totals} "
            f"(tolerance {duration_tolerance_s}s)"
        )
    for track in manifest.get("captions") or []:
        if not _LANG_RE.match(str(track.get("language", ""))):
            raise ManifestRefusal(
                f"caption track language {track.get('language')!r} "
                f"is not a language tag"
            )
        if not track.get("cap_scope"):
            raise ManifestRefusal("caption tracks must name a capability scope")
        if not _HASH_RE.match(str(track.get("bao_root", ""))):
            raise ManifestRefusal("caption track bao_root must be 64 hex")
    return {
        "renditions": len(renditions),
        "duration_s": totals[0],
        "unique_segments": len(stored),
        "stored_bytes": sum(stored.values()),
        "findings": findings,
    }


def _segment(root_char: str, start: int, size: int, duration: float) -> dict:
    return {
        "bao_root": root_char * 64,
        "byte_start": start,
        "byte_end": start + size,
        "duration_s": duration,
    }


def _self_check() -> None:
    manifest = {
        "type": "media.manifest/1",
        "signer": "did:key:zExample",
        "signature": "sig",
        "renditions": [
            {
                "name": "360p",
                "bitrate_bps": 800_000,
                "segments": [
                    _segment("a", 0, 1_000_000, 4.0),
                    _segment("b", 1_000_000, 1_000_000, 4.0),
                ],
            },
            {
                "name": "720p",
                "bitrate_bps": 2_500_000,
                "segments": [
                    _segment("c", 0, 3_000_000, 4.0),
                    _segment("b", 3_000_000, 1_000_000, 4.0),
                ],
            },
        ],
        "captions": [
            {"language": "en", "cap_scope": "world.read", "bao_root": "d" * 64}
        ],
    }
    summary = validate_manifest(manifest)
    assert summary["unique_segments"] == 3  # shared segment stored once
    assert summary["stored_bytes"] == 5_000_000
    print("media_manifest self-check ok")


if __name__ == "__main__":
    _self_check()
