# SSH Viewer

Multi-platform Roc SSH-2.0 viewer state machine (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- RFC 4253 `SSH-2.0-id-ssh-viewer` protocol banner and `SSH_MSG_KEXINIT` (code 20) handshake state tracking.
- Host-key fingerprint store (`host -> SHA256:...`) with loud `host_key_mismatch` refusal on mismatch.
- `ID_DISPLAY` mode management (`alternate`, `primary`, `text`; default `text`) rejecting unknown modes with `ERROR: unknown_display_mode`.
- `#5902` PTY vs OSC 133 capability separation: defaults to `osc133_command_blocks` (`raw_pty_granted: false`, `instance_bound: true`), emits structured escape-free OSC 133 JSON command blocks on `exec <cmd>`, and refuses `pty raw` without an explicit raw PTY grant (`ERROR: raw_pty_capability_required`).

## Commands

- `connect <host> <fingerprint> [raw_pty=true|false] [grant_pty=true|false]`
- `pin <host> <fingerprint>`
- `display <alternate|primary|text>`
- `exec <cmd>`
- `pty raw`
- `disconnect`
- `quit`

## Platforms and build

`app.toml` declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "impure"`, `permissions = ["net.connect"]`, and `wasm_bundle = "web/ssh-viewer-web.wasm"`.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/ssh-viewer/app.toml` (`id = "ssh-viewer"`, `version = "0.1.0"`, `route = "/ssh-viewer"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/ssh-viewer-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["net.connect"]` (note: `core/App.roc` currently emits `wants = |_model| "{}"` without issuing runtime `net.connect` capability requests)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (7 `expect` checks via `roc test pkgs/id/apps/ssh-viewer/core/main.roc`)
