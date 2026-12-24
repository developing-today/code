#!/usr/bin/env python3
"""Speech pool routing policy core (#9801).

Whisper (speech-to-text) and MeloTTS-family (text-to-speech)
models become first-class routable models behind direction
pools: an STT pool and a TTS pool, kept separate so direction
gating stays clean — a text-only request never routes to a
speech pool, and a speech request only lands on a leg that
declares the matching audio capability.  Failover follows the
standing routing rules: a 100%-walled leg is never attempted,
and a failed leg skips to the next door inside the same
request.  Silence is trimmed before transcription so it is
neither billed nor transcribed; TTS bills generated duration
only, so nothing extra is synthesized.  Pure decision core;
config wiring stays with the umbrella.
"""
from __future__ import annotations

from dataclasses import dataclass

DIRECTIONS = ("stt", "tts")
CAPABILITY = {"stt": "audio-in", "tts": "audio-out"}


@dataclass(frozen=True)
class Leg:
    provider: str
    model: str
    capabilities: frozenset
    walled: bool = False        # 100%-walled: never attempted
    healthy: bool = True


@dataclass(frozen=True)
class Pool:
    direction: str              # "stt" | "tts"
    legs: tuple                 # ordered doors, first preferred


def validate_pool(pool: Pool) -> list:
    findings = []
    if pool.direction not in DIRECTIONS:
        return [f"unknown speech direction: {pool.direction}"]
    if not pool.legs:
        findings.append(f"{pool.direction} pool has no legs")
    need = CAPABILITY[pool.direction]
    for leg in pool.legs:
        if need not in leg.capabilities:
            findings.append(
                f"{leg.provider}/{leg.model} lacks {need}; "
                f"cannot serve {pool.direction}")
        other = CAPABILITY["tts" if pool.direction == "stt" else "stt"]
        if other in leg.capabilities and need not in leg.capabilities:
            findings.append(
                f"{leg.provider}/{leg.model} is a {other} leg "
                f"seated in the {pool.direction} pool")
    return findings


def route(pool: Pool, *, request_kind: str) -> tuple:
    """(leg or None, reason).  Direction gate first, then the
    first attemptable door: walled legs are skipped without an
    attempt, unhealthy legs fail over inside the request."""
    if pool.direction not in DIRECTIONS:
        return None, f"unknown speech direction: {pool.direction}"
    if request_kind != pool.direction:
        return None, (f"{request_kind} request refused by "
                      f"{pool.direction} pool (direction gate)")
    need = CAPABILITY[pool.direction]
    for leg in pool.legs:
        if leg.walled:
            continue            # never attempted
        if need not in leg.capabilities:
            continue
        if not leg.healthy:
            continue            # fail over to next door
        return leg, f"routed to {leg.provider}/{leg.model}"
    return None, f"no attemptable {pool.direction} leg"


def billable_seconds(direction: str, *, audio_seconds: float,
                     silence_seconds: float) -> tuple:
    """(seconds, reason).  STT trims silence before billing;
    TTS bills generated duration, silence included as spoken
    pauses are part of the synthesis."""
    if direction not in DIRECTIONS:
        return 0.0, f"unknown speech direction: {direction}"
    if audio_seconds < 0 or silence_seconds < 0:
        return 0.0, "negative duration refused"
    if silence_seconds > audio_seconds:
        return 0.0, "silence exceeds audio; measurement refused"
    if direction == "stt":
        return audio_seconds - silence_seconds, "silence trimmed"
    return audio_seconds, "generated duration billed"


def _self_check() -> None:
    stt = Pool("stt", (
        Leg("cloudflare", "whisper", frozenset({"audio-in"}), walled=True),
        Leg("other", "whisper", frozenset({"audio-in"})),
    ))
    assert validate_pool(stt) == []
    leg, _ = route(stt, request_kind="stt")
    assert leg.provider == "other"          # walled door skipped
    assert route(stt, request_kind="text")[0] is None
    assert route(stt, request_kind="tts")[0] is None
    assert billable_seconds("stt", audio_seconds=10.0,
                            silence_seconds=4.0)[0] == 6.0
    assert billable_seconds("tts", audio_seconds=10.0,
                            silence_seconds=4.0)[0] == 10.0
    print("speech_pool_routing_policy self-check ok")


if __name__ == "__main__":
    _self_check()
