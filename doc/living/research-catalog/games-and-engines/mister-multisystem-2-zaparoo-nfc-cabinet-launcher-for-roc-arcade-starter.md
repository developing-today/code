---
title: "MiSTer Multisystem² & Zaparoo NFC Cabinet Launcher for ROC Arcade (Starter)"
lane: "games-and-engines"
batch: "lane1-b063"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
  - "#28437"
tags:
  - "starter"
  - "mister-fpga"
  - "zaparoo"
  - "nfc"
  - "roc-arcade"
---

# MiSTer Multisystem² & Zaparoo NFC Cabinet Launcher for ROC Arcade (Starter)

> **Status**: `r1` starter draft seeded from [MiSTer Multisystem² (Analogue & Digital), SNAC Cartridges & Zaparoo NFC FPGA Consoles (2026)](./mister-multisystem-2-snac-cartridges-and-zaparoo-nfc-fpga-arcade-2026.md).

## Problem Statement
ROC Arcade (`#28437`) aims to deliver tactile, zero-friction game launching on living-room consoles and arcade cabinets. The **MiSTer Multisystem²** demonstrates how an internal **Zaparoo NFC** reader bay plus keyed **SNAC cartridges** turn a multi-core FPGA box into a physical cartridge-like experience without fragile dongles ([MiSTer Multisystem² Product Page](https://multisystem.uk/products/mister-multisystem-2/)).

## Starter Design Questions
1. **NFC Token URI Schema**: Can ROC Arcade cartridges adopt a Zaparoo-compatible NFC URI/payload convention so a single physical card launches either a MiSTer core or a native ROC Arcade cartridge?
2. **Input Latency Baseline**: How does a software ROC Arcade host over USB compare against Multisystem²'s SNAC cartridges and CTRLDock ([MiSTer FPGA vs. Software Emulation Latency](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md))?
3. **Hardware Trade-Offs**: When building a dedicated cabinet, when does Multisystem²'s fanless Analogue SCART/VGA shell beat SuperStation One's composite/S-Video + NVMe dock ([SuperStation vs. Multisystem²](https://www.reddit.com/r/MiSTerFPGA/comments/1rturme/superstation_vs_multisystem_2/))?

## Next Steps for `r2` Promotion
- Prototype a small NFC-to-launcher bridge mapping NTAG215 cards to ROC Arcade cartridge IDs.
- Measure end-to-end tap-to-first-frame launch time across desktop Linux and ARM64 Linux hosts.
