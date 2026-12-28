#!/usr/bin/env python3
"""OpenClaw channel verification guard (#13984).

Remainder of #1029: Slack, Telegram and WhatsApp each need wired
config, vault-held tokens (or QR pairing), Drew allowlisted, and a
recorded live connect probe; heartbeat must deliver over a connected
channel. One leg landing never closes the whole acceptance, and
tokens never live in the repo. Pure core; manual setup and live
probes stay with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

CHANNELS = ("slack", "telegram", "whatsapp")


@dataclass(frozen=True)
class Channel:
    name: str
    wired: bool = True
    secret_in_vault: bool = True
    paired: bool = True
    allowlisted: bool = True
    connect_probe: bool = True
    token_in_repo: bool = False


@dataclass(frozen=True)
class Verification:
    name: str
    channels: tuple = CHANNELS
    heartbeat_delivered: bool = True
    heartbeat_channel_connected: bool = True
    manual_steps_recorded: bool = True
    single_leg_closes_all: bool = False


def validate(items, channels=()) -> list:
    f = []
    for it in items:
        p = f"{it.name}:"
        for c in CHANNELS:
            if c not in it.channels:
                f.append(f"{p} channel {c} not in verification set")
        if not it.heartbeat_delivered:
            f.append(f"{p} heartbeat delivery not proven")
        if not it.heartbeat_channel_connected:
            f.append(f"{p} heartbeat not over a connected channel")
        if not it.manual_steps_recorded:
            f.append(f"{p} manual setup steps not recorded")
        if it.single_leg_closes_all:
            f.append(f"{p} single channel leg closes whole acceptance")
    for ch in channels:
        p = f"{ch.name}:"
        if ch.name not in CHANNELS:
            f.append(f"{p} unknown channel")
        if not ch.wired:
            f.append(f"{p} channel not wired in config")
        if not ch.secret_in_vault:
            f.append(f"{p} token not filed in vault")
        if ch.name == "whatsapp" and not ch.paired:
            f.append(f"{p} QR pairing not completed")
        if not ch.allowlisted:
            f.append(f"{p} Drew not allowlisted")
        if not ch.connect_probe:
            f.append(f"{p} no recorded live connect probe")
        if ch.token_in_repo:
            f.append(f"{p} token material in repo")
    return f


def _self_check():
    assert validate([Verification("a")], [Channel(c) for c in CHANNELS]) == []
    assert validate([Verification("a", single_leg_closes_all=True)])
    assert validate([], [Channel("slack", connect_probe=False)])
    assert validate([], [Channel("whatsapp", paired=False)])
    print("openclaw_channel_verification_guard self-check OK")


if __name__ == "__main__":
    _self_check()
