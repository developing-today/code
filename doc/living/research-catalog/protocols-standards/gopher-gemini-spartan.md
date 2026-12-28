---
created: 2026-12-23
last-modified: 2026-12-28
revision: 3
---

# Gopher, Gemini & Spartan (Minimal Hypertext Trio)

- **Status:** `r3 — Promoted Deep Research Article`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#29321`, `#28659`, `#28318`, `#20785`
- **Related Entries:** [`bbs-doorsys-fossil.md`](bbs-doorsys-fossil.md), [`multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md), [`id-wants-protocol.md`](id-wants-protocol.md)
- **Last Updated:** `2026-12-28`

## 1. Overview & Historical Evolution

Gopher (1991, RFC 1436), Gemini (2019, Project Gemini), and Spartan (2022) form the minimal hypertext protocol trio—often grouped under the "Small Internet" or "smolnet" movement. Rather than competing with the modern HTML/CSS/JS web stack, each protocol deliberately constrains framing, document structure, and state to keep clients tiny, keyboard-navigable, and deterministic across low-bandwidth or text-only links.

- **Gopher (1991, RFC 1436):** Originated at the University of Minnesota as a campus-wide hierarchical menu protocol over TCP port 70. It separates navigation (typed directory menus) from leaf payloads (plain text, binary downloads, search queries) and relies on zero-header request/response exchanges.
- **Gemini (2019):** Designed as a deliberately non-extensible middle ground between Gopher and HTTPS over TCP port 1965. It adds mandatory TLS 1.2+ with Trust-On-First-Use (TOFU) certificate pinning, MIME media types, single-line status headers, and `text/gemini` ("gemtext") line-oriented markup while banning cookies, scripts, stylesheets, and inline images.
- **Spartan (2022):** Created as a plaintext sibling to Gemini over TCP port 300 that keeps `text/gemini` rendering and minimal status codes while dropping TLS (eliminating TOFU certificate overhead on LANs or encrypted overlays) and adding a simple inline upload/form mechanism (`host port path length\r\n<body>`).

## 2. Wire Mechanics, Framing & State Models

All three protocols follow a stateless, one-request-per-TCP-connection model with line-delimited framing and no HTTP-style header negotiation, persistent keep-alive pipelining, or built-in compression.

| Dimension                     | Gopher (RFC 1436)                                                                                     | Gemini                                                                                     | Spartan                                                                 |
| :---------------------------- | :---------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------- | :---------------------------------------------------------------------- |
| **Default Port & Transport**  | TCP 70, plaintext                                                                                     | TCP 1965, mandatory TLS 1.2+ (SNI required)                                                | TCP 300, plaintext                                                      |
| **Request Format**            | `<selector>\r\n` (or `<selector>\t<query>\r\n` for type `7`)                                          | `<URL>\r\n` (`<= 1024` UTF-8 bytes)                                                        | `<host> <path> <content-length>\r\n[body]`                              |
| **Response Header**           | None (type inferred from referring menu item)                                                         | `<STATUS> <META>\r\n` (2-digit status, `<= 1024` bytes)                                    | `<CODE> <META>\r\n` (1-digit code: `2`, `3`, `4`, `5`)                  |
| **Document / Menu Format**    | Tab-delimited menu lines (`<type><display>\t<selector>\t<host>\t<port>\r\n`), `.\r\n` text terminator | `text/gemini` (`#`, `=>`, `*`, `>`, triple-backtick preformatted blocks) or arbitrary MIME | `text/gemini` (plus `=:` input prompt link extension) or arbitrary MIME |
| **Interactive Input**         | Type `7` index-search query string                                                                    | Status `10` (input) / `11` (sensitive input) re-issued as URL query                        | Inline upload body with explicit byte length (`=:` prompt links)        |
| **Authentication / Identity** | None in core RFC 1436                                                                                 | Self-signed TLS client certificates (`60`/`61`/`62` status codes)                          | None in core spec (relies on transport layer)                           |

### Key Protocol Semantics

1. **Gopher Item Typing:** Because RFC 1436 carries no response headers or MIME types, the _client_ must know the expected content type before issuing the request based on the single-character prefix (`0` plain text, `1` directory menu, `7` full-text search, `9` binary, `i` informational line, `h` HTML/URL redirect) in the parent menu.
2. **Gemini Connection Lifecycle:** Every request opens a fresh TLS handshake (or TLS session resumption), sends a single absolute URL (`gemini://...`), receives a two-digit status (`1x` input, `2x` success, `3x` redirect, `4x` temporary failure, `5x` permanent failure, `6x` client certificate required), reads the response body until TLS `close_notify`, and closes the socket.
3. **Spartan Upload Framing:** Spartan replaces Gemini's URL-encoded `1x` input round-trip with an ASCII request line carrying an explicit byte count followed immediately by raw upload bytes, allowing multi-line text or small binary submissions without percent-encoding limits or TLS certificate ceremonies.

## 3. Architectural Trade-Offs & Failure Modes

### Strengths

- **Minimal Parser Surface:** A compliant Gopher, Gemini, or Spartan client fits in a few hundred lines of Rust, Roc, or C with zero DOM, CSS layout, or JavaScript VM attack surface.
- **Deterministic Semantic Rendering:** Because gemtext and Gopher menus disallow inline styling and nested layouts, clients own typography, wrapping, color themes, and screen-reader tree generation.
- **Low Bandwidth & Predictable Memory:** Single-pass line streaming allows bounded-memory rendering on microcontrollers, terminals, and constrained mobile networks.

### Failure Modes & Operational Pitfalls

- **Gopher Ambiguity & Termination Drift:** Clients must handle servers that omit the trailing `.\r\n` terminator on text files, use bare `\n` instead of `\r\n`, or emit non-standard item types (`h` with `URL:` selectors, `i` info lines with dummy host/port fields).
- **Gemini TOFU Churn & Certificate Expiry:** Mandatory TLS with self-signed certificates forces clients to persist host-fingerprint databases; legitimate key rotations trigger TOFU warnings that non-technical users frequently click through or misinterpret as MitM attacks.
- **Gemini `close_notify` Truncation:** Because Gemini responses lack a `Content-Length` header, an abrupt TCP RST without TLS `close_notify` is indistinguishable from a clean EOF unless the client explicitly checks for a clean TLS shutdown alert.
- **Spartan Plaintext Exposure:** Running Spartan over the public internet exposes both reads and inline uploads in cleartext; it is only confidentiality-safe when wrapped in an authenticated encrypted tunnel (WireGuard, Iroh, SSH, or Tailscale).
- **No Native Streaming or Multiplexing:** None of the three protocols supports bidirectional push, server-sent events, or multiplexed sub-resources; interactive apps must poll, reload documents, or upgrade to another carrier.

## 4. Performance, Footprint & Cross-Platform / Wasm / Android Implications

- **Latency Profile:** Gopher and Spartan complete in 1 TCP RTT plus 1 request/response RTT (2 RTTs total). Gemini adds a TLS 1.3 handshake (1 RTT, or 0-RTT with resumption where permitted), making repeated link navigation noticeably slower on high-latency mobile links unless TLS session tickets are cached.
- **Wasm & Browser Sandbox Constraints:** Browsers cannot open raw TCP sockets (ports 70, 300, or 1965) from WebAssembly. Running Gopher/Gemini/Spartan viewers in Wasm requires either a WebSocket/WebTransport gateway proxy or compiling the parser/renderer as a pure Wasm module fed frames by a native host (`id` desktop/Android or a gateway daemon).
- **Android & Mobile Lifecycle:** On Android, Gemini TOFU stores and client-certificate keypairs should reside in app-private storage (backed by Android Keystore where appropriate) rather than plaintext dotfiles, and short-lived one-shot connections map cleanly to mobile radio sleep cycles since there are no idle persistent sockets to keep alive across Doze mode.

## 5. Epistemic Classification

### Verified Facts

- Gopher is specified by RFC 1436 on TCP port 70 with single-line CRLF selectors and tab-delimited menu entries (`0`/`1`/`7`/`9`/`i`/`h`).
- Gemini runs on TCP port 1965 over mandatory TLS 1.2+ with URL requests capped at 1024 bytes, `<STATUS> <META>\r\n` responses (`1x`–`6x`), and `text/gemini` line-prefix markup.
- Spartan runs on TCP port 300 in plaintext with `<host> <path> <length>\r\n` requests supporting inline upload payloads and `<CODE> <META>\r\n` responses rendering `text/gemini`.
- In `developing-today/code`, minimal-protocol viewers live under `pkgs/id/apps/gopher-viewer/` and `pkgs/id/apps/gemini-viewer/`, and `319/379` apps in `pkgs/id/apps/*/app.toml` declare `roc-gopher` / `roc-gemini` targets (verified in `r2`).

### Vendor / Author Claims

- Small Internet protocol authors and client maintainers (Lagrange, Amfora, Bombadillo, `vf-1`, and the smolnet roundup) position these protocols as privacy-preserving, distraction-free alternatives to the modern web with minimal implementation complexity.
- `gopher-mcp` authors frame Gopher's strict menu/text structure as naturally suited for low-token LLM/agent browsing without HTML scraping overhead.

### Open Questions & Speculation

- Whether Spartan's inline upload syntax (`=:`) will see broad enough server adoption to justify a dedicated `roc-spartan` target alongside `roc-gopher` and `roc-gemini`, or whether Spartan is better treated as a local/LAN carrier profile over Iroh.
- How much TLS session-resumption caching reduces perceived Gemini navigation latency when `id` tunnels Gemini streams over Iroh QUIC rather than raw TCP.

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`id`:** Provides the native viewers (`pkgs/id/apps/gopher-viewer/`, `pkgs/id/apps/gemini-viewer/`) and semantic text rendering pipeline. Standardizing a shared gemtext/menu AST in `id` avoids duplicate parsers across Gopher, Gemini, Spartan, and `roc-stdio` surfaces, while tunneling plaintext Gopher/Spartan over `id`'s Iroh transport eliminates TOFU friction without sacrificing encryption.
- **`Roc`:** With `319/379` apps in `pkgs/id/apps/*/app.toml` already declaring `roc-gopher` and `roc-gemini` targets, the Roc platform layer benefits directly from a canonical request/response state machine that maps Roc app views cleanly to Gopher menus, gemtext documents, and Gemini `1x` input prompts (or Spartan inline forms) without per-app protocol boilerplate.
- **`Launchpad`:** Minimal hypertext menus offer a zero-JavaScript, ultra-lightweight fallback catalog and discovery index for `Launchpad` app listings—enabling CLI, terminal, and low-bandwidth clients to browse and inspect packages over Gopher/Gemini or an Iroh-tunneled Spartan endpoint.
- **`Super` & `Fleet`:** Read-only diagnostic status pages, cluster health indices, and operator runbooks exposed by `Super` or `Fleet` nodes over an authenticated overlay (WireGuard/Iroh) fit Spartan or Gopher's zero-dependency model well, avoiding full HTTP/TLS reverse-proxy stacks for internal telemetry inspection.

## 7. Primary Citations

- [Small Internet ("smolnet") Protocol Roundup — Gopher, Gemini & Spartan](http://dbohdan.sdf.org/smolnet/)
- [GitHub — `cameronrye/gopher-mcp` (RFC 1436 Gopher Client & MCP Bridge)](https://github.com/cameronrye/gopher-mcp)
- Internal Repository Cross-Links: [`bbs-doorsys-fossil.md`](bbs-doorsys-fossil.md), [`multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md), [`id-wants-protocol.md`](id-wants-protocol.md)

## Change log

- r1 (2026-12-23): Starter draft created during Pass 3 recursive exploration under `#29321` / `#28659` (pending dedicated research run).
- r2 (2026-12-26): Removed nonexistent `pkgs/id/apps/bbs-doorsys/` path reference and recorded verified `319/379` `roc-gopher`/`roc-gemini` `app.toml` target count.
- r3 (2026-12-28): Promoted to full deep research article covering wire mechanics, failure modes, Wasm/Android implications, epistemic separation, and platform relevance across `id`, `Roc`, `Launchpad`, `Super`, and `Fleet` (`Refs #20785`, `#29321`, `#28659`, `#28318`).
