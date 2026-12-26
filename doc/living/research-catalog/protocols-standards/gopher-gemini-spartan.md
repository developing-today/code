---
created: 2026-12-23
last-modified: 2026-12-26
revision: 2
---

# Gopher, Gemini & Spartan (Minimal Hypertext Trio)

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#29321`, `#28659`, `#28318`
- **Related Entries:** [`bbs-doorsys-fossil.md`](bbs-doorsys-fossil.md), [`multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md), [`id-wants-protocol.md`](id-wants-protocol.md)
- **Last Updated:** `2026-12-26`

## 1. Overview

Gopher (RFC 1436), Gemini (gemtext over TLS), and Spartan (minimal plaintext + gemtext with small POST-like input uploads) form the minimal hypertext protocol family: line-oriented directory menus and documents designed to render cleanly on constrained, keyboard-driven, and low-bandwidth clients without browser engines.

## 2. Architecture / Mechanics / Specification

- **Gopher (TCP 70):** Request is a single CRLF-terminated selector line; responses return tab-delimited directory menus (single-char item types `0`/`1`/`7`/`9`/`i`/`h`) or raw payloads terminated by `.\r\n` for text. No TLS or headers in core RFC 1436.
- **Gemini (TCP 1965, TLS 1.2+):** Single-line URL request (`<= 1024` bytes) followed by `<STATUS> <META>\r\n` (`1x` input, `2x` success, `3x` redirect, `4x`/`5x` temp/perm failure, `6x` client cert). `text/gemini` uses line-prefix markup (`#`, `=>`, `*`, `>`, `` ``` ``) with no inline styling or scripts.
- **Spartan (TCP 300, plaintext):** Single-line `host port path [length]\r\n` request with optional inline body for uploads/forms; single-line `<CODE> <META>\r\n` response (`2` OK, `3` redirect, `4`/`5` errors). Omits TLS to avoid TOFU cert management in LAN/tunneled deployments.

## 3. State of the Art & Prior Art

- **Security Model:** Gemini mandates TLS + TOFU/client certificates; Gopher and Spartan rely on outer transport encryption (e.g., WireGuard/Iroh/SSH) when confidentiality is required.
- **Trade-offs:** Predictable parsing, tiny client footprint, and natural fit for `roc-stdio` / semantic text apps, but no streaming interactivity or binary framing without side channels or HTTP/WebSocket upgrades.
- **Prior Art:** Lagrange, Amfora, Bombadillo, and `vf-1` demonstrate unified multi-protocol viewers over Gopher/Gemini/Spartan.

## 4. Related Entities for Recursive Discovery

- `finger-nex-scroll` — companion ultra-minimal text protocols (Finger RFC 1288, Nex, Scroll) that share directory/menu semantics.
- `semantic-text-accessibility` — mapping gemtext/Gopher menus cleanly onto screen readers and `id` semantic surfaces.

## Supplemental: Relevance to `developing-today/code`

Connects directly to the repository's minimal-protocol viewers (`pkgs/id/apps/gopher-viewer/`, `pkgs/id/apps/gemini-viewer/`), multi-platform `app.toml` targets (`roc-gopher` and `roc-gemini`, currently declared by `319/379` apps in `pkgs/id/apps/*/app.toml`), and the multi-transport carrier exploration (`#13926`, `#28318`).

## Change log

- r1 (2026-12-23): Starter draft created during Pass 3 recursive exploration under `#29321` / `#28659` (pending dedicated research run).
- r2 (2026-12-26): Removed nonexistent `pkgs/id/apps/bbs-doorsys/` path reference and recorded verified `319/379` `roc-gopher`/`roc-gemini` `app.toml` target count.
