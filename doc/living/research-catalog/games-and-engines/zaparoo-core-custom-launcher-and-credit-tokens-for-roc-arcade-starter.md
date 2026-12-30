---
title: "Zaparoo Core Custom Launcher & Stateful Credit-Card Spec for ROC Arcade (Starter)"
lane: "games-and-engines"
batch: "lane1-b064"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
  - "#28437"
tags:
  - "starter"
  - "zaparoo"
  - "nfc"
  - "roc-arcade"
---

# Zaparoo Core Custom Launcher & Stateful Credit-Card Spec for ROC Arcade (Starter)

> **Status**: `r1` starter draft seeded from [Zaparoo Core `v2.10`–`v2.25.0` (Dec 2026): Stateful NFC Tokens, ZapScript, 9 Handheld OSes & Local JSON-RPC](./zaparoo-core-v225-stateful-nfc-tokens-zapscript-and-handhelds-2026.md).

## Problem Statement

Zaparoo Core `v2.25.0` adds writable NFC token memory (play counters, daily caps, 10-credit arcade cards via PN532) plus a local JSON-RPC Core API (`:7497`) across Linux, macOS, Windows, MiSTer, and 9 handheld OSes ([Zaparoo Core Releases](https://github.com/ZaparooProject/zaparoo-core/releases), [Zaparoo Core Docs](https://zaparoo.org/docs/core/)).

## Starter Integration Checklist

- Define a Zaparoo custom launcher entry for ROC Arcade `.roc`/`.wasm` cartridges and map `**control` actions (`toggle_pause`, `stop`, `screenshot`).
- Prototype a PN532 writable arcade credit token (`v2.25.0`) + attract-mode timer playlist (`v2.21.0`) for a ROC Arcade kiosk demo.
