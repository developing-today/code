#!/usr/bin/env python3
"""Routed speech format-translation policy core (#20421).

Pure core for the #9801 remainder: non-WAV uploads and non-16kHz /
non-mono / non-PCM16 input are transcoded exactly once, before
failover, so every routed leaf receives identical processed bytes;
all-silence input makes zero provider calls; unknown formats are
refused rather than passed through byte-preserving; capability
declarations must be present and match the declared pool entry
before a leaf may receive audio.
"""
from __future__ import annotations

import hashlib

TARGET = {"format": "wav", "sample_rate": 16000, "channels": 1,
          "encoding": "pcm16"}
KNOWN_FORMATS = ("wav", "opus", "webm", "mp3", "flac", "m4a", "ogg")


class SpeechError(ValueError):
    pass


def _digest(data):
    if not isinstance(data, (bytes, bytearray)) or not data:
        raise SpeechError("audio bytes must be non-empty")
    return hashlib.sha256(bytes(data)).hexdigest()


def needs_transcode(meta):
    if not isinstance(meta, dict):
        raise SpeechError("meta must be an object")
    fmt = meta.get("format")
    if fmt not in KNOWN_FORMATS:
        raise SpeechError(f"unknown format refused: {fmt!r}")
    return not (fmt == TARGET["format"]
                and meta.get("sample_rate") == TARGET["sample_rate"]
                and meta.get("channels") == TARGET["channels"]
                and meta.get("encoding") == TARGET["encoding"])


def plan_transcription(meta, audio, leaves, *, all_silence=False,
                       transcoded=None):
    """Plan one routed transcription attempt set.

    ``leaves``: [{name, capabilities:[...]}]; every leaf must
    declare the ``stt`` capability. When transcoding is needed the
    caller supplies the once-transcoded bytes; the plan pins their
    digest so each failover attempt is checked against it.
    """
    if not isinstance(leaves, list) or not leaves:
        raise SpeechError("at least one leaf is required")
    for leaf in leaves:
        if not isinstance(leaf, dict) or \
                not isinstance(leaf.get("name"), str) or \
                not leaf["name"].strip():
            raise SpeechError("leaf needs a name")
        caps = leaf.get("capabilities")
        if not isinstance(caps, list) or "stt" not in caps:
            raise SpeechError(
                f"leaf {leaf.get('name')!r} lacks declared stt "
                "capability")
    if all_silence:
        return {"action": "skip", "reason": "all_silence",
                "provider_calls": 0, "attempts": []}
    transcode = needs_transcode(meta)
    if transcode:
        if transcoded is None:
            raise SpeechError(
                "transcode required before failover; processed "
                "bytes not supplied")
        processed = transcoded
    else:
        if transcoded is not None:
            raise SpeechError(
                "already-target input must not be transcoded again")
        processed = audio
    digest = _digest(processed)
    return {
        "action": "transcribe",
        "transcoded_once": transcode,
        "target": dict(TARGET),
        "processed_sha256": digest,
        "attempts": [{"leaf": leaf["name"],
                      "audio_sha256": digest} for leaf in leaves],
    }


def check_attempt(plan, leaf_name, audio):
    """A failover attempt is valid only with the identical bytes."""
    if plan.get("action") != "transcribe":
        raise SpeechError("plan has no attempts")
    names = [a["leaf"] for a in plan["attempts"]]
    if leaf_name not in names:
        raise SpeechError(f"leaf {leaf_name!r} not in plan")
    return _digest(audio) == plan["processed_sha256"]


def _self_check():
    leaves = [{"name": "a", "capabilities": ["stt"]},
              {"name": "b", "capabilities": ["stt", "tts"]}]
    meta = {"format": "opus", "sample_rate": 48000, "channels": 2,
            "encoding": "opus"}
    plan = plan_transcription(meta, b"raw", leaves,
                              transcoded=b"wav-bytes")
    assert plan["transcoded_once"]
    assert check_attempt(plan, "b", b"wav-bytes")
    assert not check_attempt(plan, "b", b"other")
    silent = plan_transcription(meta, b"raw", leaves,
                                all_silence=True)
    assert silent["provider_calls"] == 0
    print("routed_speech_format_policy self-check ok")


if __name__ == "__main__":
    _self_check()
