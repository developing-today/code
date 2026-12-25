# Web Interface for `id`

A browser-based UI for the `id` P2P file sharing CLI, featuring collaborative text editing, file management, and metadata tags with a terminal-inspired aesthetic.

## Quick Start

```bash
# Enter the Nix dev shell (includes Bun)
nix develop

# Build web assets
just web
# or:
just web-assets
just web-build

# Build and run with web interface on port 3000
just serve
# or explicitly:
cargo run --features web -- serve --web
```

Open http://localhost:3000 in your browser (default port).

## Features

- **File Browser**: Server-rendered listing with client-side navigation (Datastar SDK + TypeScript), search, filtering, bulk operations
- **Collaborative Editor**: Real-time text editing using ProseMirror + prosemirror-collab
- **Syntax Highlighting**: Language-aware code coloring via Shiki (50+ languages)
- **Line Numbers**: Toggleable line numbers for code files (Alt+L)
- **Word Wrap**: Toggleable word wrap for long lines (Alt+Z)
- **Find & Replace**: In-editor search with regex, match navigation (Ctrl+F / Ctrl+H)
- **Go-to-Line**: Jump to specific line numbers (Ctrl+G)
- **Active Line Highlight**: Visual indicator of current cursor line
- **Tab Indentation**: Smart tab/shift-tab with 2-space indent
- **Metadata Tags**: Attach, view, search key-value tags on files via inline UI and WebSocket
- **File Management**: Rename, copy, delete, restore with archive tracking
- **Content Viewers**: Smart rendering for text, markdown, images, video, audio, PDF, and binary files
- **Themes**: Switchable DaisyUI terminal themes (sneak, arch, mech)
- **Single Binary**: All JS/CSS embedded via rust-embed

## Architecture

```
┌─────────────────────────────────────────────────────────────┐
│                      Web Interface                          │
├─────────────────────────────────────────────────────────────┤
│  ┌─────────────┐    ┌─────────────┐    ┌─────────────┐      │
│  │   Axum      │    │  Datastar   │    │ ProseMirror │      │
│  │   Router    │───►│   Views     │───►│   Editor    │      │
│  └─────────────┘    └─────────────┘    └─────────────┘      │
│         │                  │                  │             │
│         │           ┌──────┴──────┐    ┌─────┴─────┐        │
│         │           │             │    │           │        │
│         │     ┌─────▼─────┐ ┌─────▼────▼┐                   │
│         │     │   HTML    │ │ WebSocket │                   │
│         │     │ Templates │ │  Collab   │                   │
│         │     └───────────┘ └───────────┘                   │
│         ▼                                                    │
│  Embedded Assets (rust-embed)                                │
│  - CSS: styles.<hash>.css (DaisyUI + Tailwind v4)            │
│  - JS: main.<hash>.js (bundled with Bun)                      │
└─────────────────────────────────────────────────────────────┘
```

## Development

### Prerequisites

The Nix dev shell provides all required tools:

- Rust 1.99.1
- Bun (for TypeScript bundling)
- TypeScript
- Chromium and Firefox (for E2E tests)

### Building Assets

```bash
# Build for production (minified)
# or: just web-assets
just web-build

# Watch mode for development
just web-assets-dev
just web-dev
```

### Project Structure

```
web/
├── package.json          # Bun/npm dependencies
├── bun.nix               # Offline npm deps for nix sandbox
├── tsconfig.json         # TypeScript config
├── src/
│   ├── main.ts           # Entry point, SPA navigation, file operations
│   ├── input.css         # TailwindCSS v4 + DaisyUI entry (themes, CRT effects, all styles)
│   ├── editor.ts         # ProseMirror editor setup, schema, menu
│   ├── collab.ts         # WebSocket collaboration client, MessagePack protocol
│   ├── cursors.ts        # Cursor/selection plugin with opacity fading
│   ├── theme.ts          # Theme switching (sneak/arch/mech)
│   ├── search-panel.ts   # Find & replace panel (Ctrl+F / Ctrl+H)
│   ├── highlight.ts      # Syntax highlighting via Shiki
│   ├── cursor-utils.ts   # Cursor opacity, color, tooltip clustering
│   ├── goto-line.ts      # Go-to-line dialog (Ctrl+G)
│   ├── indent.ts         # Tab indentation (2-space)
│   ├── active-line.ts    # Active line highlight plugin
│   ├── wrap.ts           # Word wrap toggle (Alt+Z)
│   ├── home.ts           # Home page (world list, tagged documents, global chat)
│   ├── navigation.ts     # SPA navigation
│   ├── world.ts          # World surface (bridge client, forms, records)
│   ├── world-*.ts        # World helpers (http, keyboard, seed, surface)
│   └── *.test.ts         # Unit tests alongside the modules they cover
└── dist/                 # Built assets (embedded in binary; contents git-ignored,
                          # the directory itself is tracked with a .gitkeep)

crates/id-web/src/
├── lib.rs                # Crate root and public module exports
├── routes.rs, routes/    # Router construction (Explorer, per-app, program-only) and file CRUD handlers
├── lib.rs                # Router construction (Explorer, per-app, program-only)
├── routes.rs, routes/    # Axum route handlers (file CRUD, tags, rename, copy)
├── security.rs           # Host allow-list, Origin check, token gate (every route)
├── collab.rs, collab_steps.rs # WebSocket collaboration server and Rust step validator
├── collab.rs, collab/    # WebSocket collaboration server
├── collab_steps.rs       # Rust ProseMirror step validator
├── collab.rs             # WebSocket collaboration server
├── tags_ws.rs            # WebSocket tag change broadcast
├── world_ws.rs           # World session bridge WebSocket and HTTPS session fallback
├── world_locks.rs        # World lock and tag HTTP routes (/api/world/{world}/locks*, /tags*)
├── world_ws.rs           # World session bridge WebSocket + HTTPS fallback
├── world_locks.rs        # World lock and subject tag HTTP routes
├── world_ws.rs           # World session bridge WebSocket & HTTP routes
├── world_locks.rs        # World admission locks & tag routes (#21488)
├── world_ws.rs           # World session bridge WebSocket
├── templates.rs          # HTML template rendering
├── assets.rs             # rust-embed static serving
├── content_mode.rs       # Content type detection
├── markdown.rs, markdown/ # Markdown rendering with syntax highlighting
├── home.rs               # Home page and feed
├── default_home/, default_home_routes/ # Default home, hosting console, and app surface routes
├── default_home/, default_home_routes/ # Default-home app, stream, viewer, and compat routes
├── default_home/, default_home_routes/ # Default home & app surface routers
├── explore.rs            # Script-free directory explorer (/explore)
├── registry.rs           # Signed registry read routes (/api/registry/*)
├── gallery.rs            # Program gallery routes (/api/gallery/*)
├── registry.rs           # Public registry list routes (/api/registry/*)
├── login_http.rs         # Optional keyless-custody CBOR login router (not in default router)
├── gallery.rs            # Program gallery routes
├── registry.rs           # Public registry endpoint routes (#18467)
├── runs.rs               # POST /v1/runs: argv parity, SSE output, app loader
├── sessions.rs           # /v1/sessions: event log, input frames, replay, socket
├── presentation.rs       # App assets, offline bundles, single-file HTML
├── groups.rs             # Groups page
├── identity.rs           # Web client identity routes
├── login_http.rs         # Browser login HTTP surface
├── login_http.rs         # HTTP login helpers
├── admission.rs          # Admission checks
├── idempotency.rs        # Idempotency key handling
├── problem.rs            # RFC 9457 Problem Details responses
├── remote_access.rs      # Remote access helpers
├── sender_constrained.rs # Sender-constrained token helpers
├── wss_https.rs          # WSS/HTTPS carrier helpers
├── seitan.rs             # Seitan admission (invite / admit)
├── transport_ad.rs       # Transport advertisement document
└── app_interface.rs      # Per-app interface surface

e2e/
├── playwright.config.ts        # 3-mode config: local / nix sandbox / VM test
└── tests/
    ├── explorer-small-screen.spec.ts  # 1 small-screen explorer layout test
    ├── file-batch.spec.ts             # 2 bulk file operation tests
    ├── offline-drafts.spec.ts         # 2 offline draft persistence tests
    ├── offline-service-worker.spec.ts # 3 service worker offline-shell tests
    ├── autosave.spec.ts               # 7 autosave tests
    ├── basic.spec.ts                  # 20 UI fundamental tests
    ├── editor-features.spec.ts        # 49 editor feature tests (syntax, lines, wrap, search, etc.)
    ├── explorer-small-screen.spec.ts  # 1 small-screen file explorer test
    ├── file-batch.spec.ts             # 2 batch file operation tests
    ├── file-create-ready.spec.ts      # 2 file creation readiness tests
    ├── file-operations.spec.ts        # 20 tag CRUD, rename, copy, delete, search, theme tests
    ├── hosting-persistence.spec.ts    # 1 hosting persistence test
    ├── navigation.spec.ts             # 17 settings, peers, SPA nav, browser history tests
    ├── offline-drafts.spec.ts         # 2 offline draft tests
    ├── offline-service-worker.spec.ts # 3 offline service worker tests
    ├── route-helpers.ts               # Shared Playwright route helpers
    └── websocket.spec.ts              # 22 WS + collaboration tests
```

### Justfile Commands

```bash
just web-build           # Build web assets with Bun
just web-dev             # Watch mode for development
just build               # Build Rust with embedded web UI
just serve               # Build and run with web on port 3000
just test-e2e            # Run Playwright tests (chromium + firefox)
just test-e2e-chromium   # Run Playwright tests (chromium only)
just test-e2e-firefox    # Run Playwright tests (firefox only)
just test-e2e-report     # Show Playwright HTML report
```

## Security Layer

Every router is wrapped by the security layer (`crates/id-web/src/security.rs`),
which applies to every route below, in this order:

1. **Bind**: loopback by default (`--bind` defaults to `127.0.0.1`).
2. **Host allow-list**: on loopback binds, the request `Host` must be
   `localhost`, `127.0.0.1` or `::1`, plus any operator-configured extras.
3. **Origin check**: any request carrying an `Origin` header must be
   same-origin (scheme, host and port must match).
4. **Token gate**: when a token is configured (`--web-token` or the
   `ID_WEB_TOKEN` environment variable), it is accepted as the `id_token`
   cookie, an `Authorization: Bearer` header, or a `?token=` query parameter
   (the query form sets the cookie and redirects to the clean path). When no
   token is configured this gate is open, and `id serve` prints a warning at
   startup when a web listener is bound without `--web-token`.

## Pages

### File List (Home)

The home page displays all stored files with:

- **New file form**: Create files with a name input
- **Search/filter**: Real-time filtering by name
- **Visibility toggles**: Show/hide auto-generated and archived files, show deleted files
- **Bulk operations**: Select multiple files for bulk tag operations
- **File items**: Name, classification badge, tag pills, date, short hash

### Editor

The editor page renders text/markdown files with ProseMirror:

- **Collaborative editing**: Real-time multi-user editing via WebSocket
- **Syntax highlighting**: Language-aware coloring for 50+ languages via Shiki
- **Line numbers**: Toggleable gutter line numbers (Alt+L)
- **Word wrap**: Toggleable soft wrap for long lines (Alt+Z)
- **Find & replace**: Search panel with match highlighting, navigation (Ctrl+F), replace (Ctrl+H)
- **Go-to-line**: Jump to line number dialog (Ctrl+G)
- **Active line**: Visual highlight of the current cursor line
- **Tab indentation**: Tab inserts 2 spaces, Shift+Tab dedents
- **Save**: Manual save (Ctrl+S) writes content back to blob store
- **Download**: Raw text, ProseMirror JSON, or original format
- **Rename/Copy**: Inline rename and copy with archive support
- **Tag panel**: View, add, and remove metadata tags inline

### Media Viewer

Images, video, audio, and PDF files render with native browser elements:

- **Inline display**: `<img>`, `<video>`, `<audio>`, or `<iframe>` embed
- **Download**: Direct download link
- **Rename/Copy**: Same rename and copy buttons as editor

### Binary Viewer

Unknown binary files show a download-only view:

- **Download link**: Direct download
- **Rename/Copy**: Same rename and copy buttons as editor

## Collaboration Protocol

The editor uses prosemirror-collab for real-time collaboration via WebSocket:

1. **Connect**: Client connects to `/ws/collab/{doc_id}`
2. **Init**: Server sends current document state and version
3. **Steps**: Client sends local changes as ProseMirror steps
4. **Broadcast**: Server validates, applies, and broadcasts to other clients
5. **Ack**: Server acknowledges applied steps with new version

### Wire Protocol

Messages are binary MessagePack arrays. See [web/README.md](web/README.md) for the complete wire protocol specification including message types, cursor position sharing, and timeout behavior.

## Metadata Tags

Tags are key-value pairs attached to files. The web UI provides:

- **Tag panel** (editor page): Inline display of current tags with add/remove
- **Tag pills** (file list): Visual tag indicators on each file
- **WebSocket updates**: Tag changes broadcast to all connected clients via `/ws/tags`
- **Bulk tagging**: Select multiple files and add tags in bulk

### Tag WebSocket

The `/ws/tags` endpoint broadcasts `TagEvent` messages (JSON) when tags change:

```json
{"type": "set", "ns": "global", "subject": "readme.md", "key": "author", "value": "Jane"}
{"type": "del", "ns": "global", "subject": "readme.md", "key": "author"}
{"type": "del_all", "ns": "global", "subject": "readme.md"}
{"type": "transfer", "ns": "global", "from": "old.md", "to": "new.md", "count": 3}
```

## Themes

Three DaisyUI terminal-inspired themes with `#000000` black backgrounds. Switch via the footer toggle or keyboard shortcut `Alt+T`.

### sneak (default, blue)

- Accent: `#00aaff`
- Monospace font, scanline effect

### arch (green)

- Accent: `#00ff00`
- Text glow effects

### mech (orange)

- Accent: `#ff6600`
- Angular UI elements

## API Routes

The main router registers 54 paths with 58 method bindings; a second,
program-only router (one listener pinned to one world) registers 10 more.

### Pages

| Route                                     | Method    | Description                                             |
| ----------------------------------------- | --------- | ------------------------------------------------------- |
| `/`                                       | GET       | Index / home: world list, tagged documents, global chat |
| `/.well-known/id-transport-advertisement` | GET       | Transport advertisement document                        |
| `/sw.js`                                  | GET       | Service worker script for offline support               |
| `/files`                                  | GET       | File browser page                                       |
| `/world`                                  | GET       | World page (the hosted world's adapter surface)         |
| `/settings`                               | GET       | Settings page                                           |
| `/peers`                                  | GET       | Discovered peers (auto-refreshes)                       |
| `/blocks`                                 | GET       | Operator block-list page                                |
| `/talk/threads`                           | GET, POST | A group's thread view page; sends a step (#7849)        |
| `/talk/threads/accept`                    | POST      | Accept a proposal from the threads page (#7849)         |
| `/groups`                                 | GET       | Groups page                                             |
| `/edit/{*name}`                           | GET       | Editor/viewer for a file by name (wildcard)             |
| `/hash/{hash}`                            | GET       | Redirect from a content hash to its named file          |
| `/view/{*name}`                           | GET       | Read-only view of a file by name                        |
| `/blob/{hash}`                            | GET       | Raw blob content with Content-Type                      |

### HTTP API and partials

| Route                      | Method    | Description                                               |
| -------------------------- | --------- | --------------------------------------------------------- |
| `/api/files`               | GET       | File list (HTML partial)                                  |
| `/api/home/feed`           | GET       | Home feed partial                                         |
| `/api/peers`               | GET       | Peers partial                                             |
| `/api/blocks`              | GET, POST | List blocks / create a block                              |
| `/api/blocks/remove`       | POST      | Remove a block                                            |
| `/api/talk/threads`        | GET, POST | A group's thread lines / sign a step (#7849)              |
| `/api/talk/threads/accept` | POST      | Accept a proposal (#7849)                                 |
| `/api/talk/object`         | GET       | Fetch a talk object                                       |
| `/api/talk/discussions`    | GET, POST | List / create linked discussions (16 KiB body limit)      |
| `/api/talk/object`         | GET       | Talk-conversation lookup for `?object=<64-hex>` (#7849)   |
| `/api/talk/discussions`    | GET, POST | Signed group discussions JSON API (16 KiB body limit)     |
| `/api/talk/object`         | GET       | Fetch a talk object payload                               |
| `/api/talk/discussions`    | GET, POST | List or create group discussions (16 KiB body limit)      |
| `/api/save`                | POST      | Save file content                                         |
| `/api/new`                 | POST      | Create new file                                           |
| `/api/rename`              | POST      | Rename file (with optional archive)                       |
| `/api/copy`                | POST      | Copy file to new name                                     |
| `/api/files/send`          | POST      | Send file to another server (server-side transfer, #5346) |
| `/api/download`            | POST      | Download file content                                     |
| `/api/delete`              | POST      | Soft-delete file                                          |
| `/api/restore`             | POST      | Restore deleted file (404 if missing, 409 if not deleted) |
| `/api/hard-delete`         | POST      | Permanently delete file                                   |
| `/api/upload`              | POST      | Image upload (multipart, route-scoped body limit)         |
| `/api/blobs/upload`        | POST      | Streaming blob upload (body limit disabled, O(1) RAM)     |
| `/api/blobs/upload`        | POST      | Streaming blob upload (`DefaultBodyLimit::disable()`)     |
| `/api/blobs/upload`        | POST      | Streaming blob upload (body limit disabled)               |
| `/api/images`              | GET       | Image listing, paged                                      |
| `/api/tags`                | GET       | Get tags for a file                                       |
| `/api/tags`                | POST      | Set a tag                                                 |
| `/api/tags`                | DELETE    | Delete a tag                                              |
| `/api/tags/search`         | GET       | Search tags                                               |
| `/api/identity/register`   | POST      | Register a web client identity                            |
| `/api/identity/me`         | GET       | The current identity                                      |
| `/api/identity/name`       | POST      | Update the identity display name                          |
| `/api/seitan/invite`       | POST      | Seitan admission: create an invite                        |
| `/api/seitan/admit`        | POST      | Seitan admission: admit with an invite                    |
| `/sw.js`                   | GET       | Offline-shell service worker (#13918)                     |
| `/sw.js`                   | GET       | Offline-shell service worker (#13918), root scope         |
| `/assets/{*path}`          | GET       | Static assets                                             |

### World bridge

| Route                  | Method    | Description                                              |
| ---------------------- | --------- | -------------------------------------------------------- |
| `/api/world/grant-page`                        | POST        | Map client baseline store to fixed-text grant page       |
| `/api/world/invite`                            | POST        | Mint a world guest invite                                |
| `/api/world/current-release`                   | GET         | Current world release metadata                           |
| `/api/world/current-release/module`            | GET         | Current world release module bytes                       |
| `/api/world/host-view`                         | GET         | Host view: snapshot, surface, and paged records          |
| `/api/world/metrics`                           | GET         | World host metrics                                       |
| `/api/world/directory`                         | GET, POST   | Directory read / signed directory write action           |
| `/api/world/{world}/locks`                     | GET         | List world locks                                         |
| `/api/world/{world}/locks/{verb}`              | PUT, DELETE | Set or clear a world lock for a verb                     |
| `/api/world/{world}/locks/{verb}/test/{subject}` | GET       | Test whether a subject passes a world lock               |
| `/api/world/{world}/tags/{subject}/{tag}`      | PUT, DELETE | Add or remove a world subject tag                        |
| `/explore`                                     | GET         | Script-free HTML directory explorer (forms only)         |
| `/explore/login`                               | POST        | Explorer login (admin token for the `id_explore` cookie) |
| `/explore/act`                                 | POST        | Explorer directory action                                |
| `/invite`                                      | GET         | Invite landing page                                      |
| `/id/session/{id}`                             | POST, DELETE | HTTPS fallback carrier: batch client frames / close     |
| `/id/session/{id}/stream`                      | GET         | HTTPS fallback carrier: SSE server-to-client frame stream |
| `/ws/world`                                    | WS          | World session bridge (default socket path)               |
| `/api/world/invite`    | POST      | Mint a world guest invite                                |
| `/api/world/host-view` | GET       | Host view: snapshot, surface, and paged records          |
| `/api/world/metrics`   | GET       | World host metrics                                       |
| `/api/world/directory` | GET, POST | Directory read / signed directory write action           |
| `/explore`             | GET       | Script-free HTML directory explorer (forms only)         |
| `/explore/login`       | POST      | Explorer login (admin token for the `id_explore` cookie) |
| `/explore/act`         | POST      | Explorer directory action                                |
| `/invite`              | GET       | Invite landing page                                      |
| `/ws/world`            | WS        | World session bridge (default socket path)               |

### Program gallery

Every gallery route answers 404 unless a gallery was wired in with
`--gallery-dir` or `ID_GALLERY_DIR`.

| Route                                        | Method | Description                                                                                                      |
| -------------------------------------------- | ------ | ---------------------------------------------------------------------------------------------------------------- |
| `/api/gallery/records`                       | GET    | Signed bundle records list                                                                                       |
| `/api/gallery/bundles/{content_hash}`        | GET    | Bundle bytes as an attachment (`nosniff`), immutable cache; safe ASCII filename is derived from the content hash |
| `/api/gallery/search`                        | GET    | Search bundles                                                                                                   |
| `/api/gallery/authors/{author}`              | GET    | Author page by key                                                                                               |
| `/api/gallery/collections`                   | GET    | Operator-signed featured collections                                                                             |
| `/api/gallery/collections/{operator}/{name}` | GET    | One collection                                                                                                   |
| `/api/gallery/transparency`                  | GET    | Removals, refusals and reinstatements                                                                            |
| `/api/gallery/tombstones`                    | GET    | Signed gallery tombstones                                                                                        |
Every registry route answers 404 unless the serving process wired signed
registry lists in with `--registry-list`.
| Route                          | Method | Description                            |
| ------------------------------ | ------ | -------------------------------------- |
| `/api/registry/worlds`         | GET    | Browse/search worlds from signed lists |
| `/api/registry/worlds/{world}` | GET    | Detail view for one world              |
| `/api/registry/lists`          | GET    | Loaded signed registry lists           |
| `/api/registry/counters`       | GET    | Registry verification counters         |
| `/api/gallery/tombstones`                    | GET    | Author-signed unpublish tombstones                                                                               |
### Program registry
`--registry-list` (optionally filtered with `--registry-key`).
| Route                           | Method | Description                                            |
| ------------------------------- | ------ | ------------------------------------------------------ |
| `/api/registry/worlds`          | GET    | Browse and search worlds across loaded registry lists  |
| `/api/registry/worlds/{world}`  | GET    | World detail with every loaded list's standing         |
| `/api/registry/lists`           | GET    | Loaded signed registry lists and attribution order     |
| `/api/registry/counters`        | GET    | Aggregate registry request counters                    |

### Runs

`POST /v1/runs` runs one subcommand of the serving binary with the request's
argv, allowlisted env and stdin (`none`, or `body` with `data` or
`data_base64`), and answers with its exit code, stdout and stderr: the same
result as the CLI with that argv (#10392 §6.1). Loopback clients only; a
request forwarded by a proxy is refused.

With `Accept: text/event-stream` the run answers as server-sent events while
it runs (§6.2): `id: <seq>` from 1, `event: app | out | err | exit`, and a
JSON `data:` object. `out` and `err` carry `{encoding, data}` chunks; `exit`
comes last with the exit code, signal, timeout and truncation flags. The
events of a run with `stdin.mode = none` add up to the plain JSON answer.

App runs name an `app` from the served `app.toml` manifests, announce a
`client` (`kind`, `features`) and list the `capabilities` they grant (§6.4).
A run missing a required capability is refused with 403 naming it, and never
starts.

Sessions (§6.3) hold a run's numbered event log. `POST /v1/sessions` answers
`{id}` at once; a run joins one by naming `session`, and a streamed run with
input gets one (its first event is `app` with `{session}`). With
`stdin.mode = session`, input arrives as frames `{seq, bytes, close}` (`bytes`
base64, `seq` from 1): in order, a gap or a conflicting repeat refused with
`kind` `gap` or `conflict`, an identical repeat answered `repeated`. Readers
attach with `since`, `after`, `before` + `after` or `all=1`; when retention
(16 MiB per session, one hour idle) dropped events below the cursor, an `app`
event `{truncated, first_retained_seq}` comes first. The socket carries the
same event and input objects.

Presentation (§6.5): an app lists its client-side files in
`[interfaces.web] assets` and picks `pages = "multi"` (default) or `"single"`.
The manifest answer adds `assets`, each with a content-hashed URL; a request
with the current `?v=` is cached as immutable, a stale one is 404. Only
declared files inside the app folder are served. `bundle?format=tar.zst` (or
`zip`) packs every asset and `manifest.json` for offline use, and
`bundle.html` inlines scripts, styles and images into one file, each page in
a `<template data-page>`.

| Route                           | Method | Description                                  |
| ------------------------------- | ------ | -------------------------------------------- |
| `/v1/runs`                      | POST   | Run one subcommand; JSON when done, or SSE   |
| `/v1/apps/{app}/manifest`       | GET    | An app's run manifest (capabilities, assets) |
| `/v1/sessions`                  | POST   | Create a session; answers `{id}`             |
| `/v1/sessions/{id}/input`       | POST   | One numbered input frame                     |
| `/v1/sessions/{id}/events`      | GET    | Attach or replay as SSE                      |
| `/v1/sessions/{id}/socket`      | GET    | Attach over a WebSocket (events and input)   |
| `/v1/apps/{app}/assets/{*path}` | GET    | One declared asset, by content hash          |
| `/v1/apps/{app}/bundle`         | GET    | Offline bundle (`format=tar.zst` or `zip`)   |
| `/v1/apps/{app}/bundle.html`    | GET    | The web version as one HTML file             |

### WebSocket

| Route                 | Method | Description             |
| --------------------- | ------ | ----------------------- |
| `/ws/collab/{doc_id}` | WS     | Collaboration WebSocket |
| `/ws/tags`            | WS     | Tag change broadcast    |

## Configuration

```bash
# Start with web UI (default port 3000)
id serve --web

# Custom port
id serve --web --port 8080

# Ephemeral mode (no persistence between restarts)
id serve --web --ephemeral

# Custom data directory
id serve --web --data-dir /path/to/data

# Fresh node (new identity, ignores existing data)
id serve --web --new
```

## Testing

### Unit Tests

Rust unit tests cover routes, templates, and content mode logic:

```bash
just test-unit
```

### E2E Tests

Playwright tests run against both Chromium and Firefox (138 tests × 2 browsers = 276 total):

```bash
just test-e2e          # Both browsers (276 tests)
just test-e2e-chromium # Chromium only (138 tests)
just test-e2e-firefox  # Firefox only (138 tests)
```

Tests cover: home page elements, file creation, editor features (syntax highlighting, line numbers, word wrap, find/replace, go-to-line, active line, tab indentation), navigation, themes, WebSocket connection/disconnect/reconnect, collaborative editing, multi-user scenarios, tag CRUD, file rename/copy/delete, search filtering.

Browser paths are configured via environment variables for nix compatibility:

- `PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH`
- `PLAYWRIGHT_FIREFOX_EXECUTABLE_PATH`

## Troubleshooting

### Assets not found (404)

Ensure web assets are built before compiling Rust:

```bash
just web-build && cargo build --features web
```

### WebSocket connection failed

Check that the server is running and the port is accessible. WebSocket endpoints:

- Collaboration: `ws://localhost:PORT/ws/collab/{doc_id}`
- Tags: `ws://localhost:PORT/ws/tags`

### Theme not applying

Clear browser cache or hard refresh (Ctrl+Shift+R). Theme preference is stored in localStorage.

### E2E tests fail with browser not found

Ensure you're in the nix dev shell (`nix develop`), which sets browser paths automatically. Outside nix, install Playwright browsers:

The main router (`create_router` / `create_router_for_app` in `crates/id-web/src/routes.rs`)
composes the core file/editor/tag/identity routes with `world_routes_at` (18 paths, 22 method
bindings), `gallery_routes` (8 paths), `registry_routes` (4 paths), `runs_routes` (9 paths
across `/v1/runs`, `/v1/sessions/*`, and `/v1/apps/*` when `current_exe()` resolves), and
`default_home_routes`. The second, program-only router (`create_program_router`, one listener
pinned to one world) registers 21 paths with 25 method bindings: `/`, `/sw.js`,
`/assets/{*path}`, and `world_routes_at`.
Playwright tests run against both Chromium and Firefox (146 tests × 2 browsers = 292 total):
| Route                                           | Method      | Description                                              |
| ----------------------------------------------- | ----------- | -------------------------------------------------------- |
| `/api/world/grant-page`                         | POST        | Map client-side grant-page state to the listing model    |
| `/api/world/invite`                             | POST        | Mint a world guest invite                                |
| `/api/world/current-release`                    | GET         | Current world release metadata                           |
| `/api/world/current-release/module`             | GET         | Current world release Wasm module bytes                  |
| `/api/world/host-view`                          | GET         | Host view: snapshot, surface, and paged records          |
| `/api/world/metrics`                            | GET         | World host metrics                                       |
| `/api/world/directory`                          | GET, POST   | Directory read / signed directory write action           |
| `/api/world/{world}/locks`                      | GET         | List active locks for a world                            |
| `/api/world/{world}/locks/{verb}`               | PUT, DELETE | Set or clear a world lock for a verb                     |
| `/api/world/{world}/locks/{verb}/test/{subject}` | GET         | Test whether a subject passes a world verb lock          |
| `/api/world/{world}/tags/{subject}/{tag}`       | PUT, DELETE | Add or remove a world subject tag                        |
| `/id/session/{id}`                              | POST, DELETE | HTTPS fallback world session batch input / close         |
| `/id/session/{id}/stream`                       | GET         | HTTPS fallback world session SSE stream                  |
| `/explore`                                      | GET         | Script-free HTML directory explorer (forms only)         |
| `/explore/login`                                | POST        | Explorer login (admin token for the `id_explore` cookie) |
| `/explore/act`                                  | POST        | Explorer directory action                                |
| `/invite`                                       | GET         | Invite landing page                                      |
| `/ws/world`                                     | WS          | World session bridge (default socket path)               |
Playwright tests run against both Chromium and Firefox (145 tests across 11 spec files × 2 browsers = 290 total):
| Route                                         | Method      | Description                                              |
| --------------------------------------------- | ----------- | -------------------------------------------------------- |
| `/api/world/grant-page`                       | POST        | Render fixed-text grant-page listing from baseline store |
| `/api/world/invite`                           | POST        | Mint a world guest invite                                |
| `/api/world/current-release`                  | GET         | Current world release metadata                           |
| `/api/world/current-release/module`           | GET         | Current world release module bytes                       |
| `/api/world/host-view`                        | GET         | Host view: snapshot, surface, and paged records          |
| `/api/world/metrics`                          | GET         | World host metrics                                       |
| `/api/world/directory`                        | GET, POST   | Directory read / signed directory write action           |
| `/api/world/{world}/locks`                    | GET         | List world admission locks (#21488)                      |
| `/api/world/{world}/locks/{verb}`             | PUT, DELETE | Set or clear an admission lock (#21488)                  |
| `/api/world/{world}/locks/{verb}/test/{subject}` | GET      | Test an admission lock against a subject (#21488)        |
| `/api/world/{world}/tags/{subject}/{tag}`     | PUT, DELETE | Add or remove a world subject tag (#21488)               |
| `/explore`                                    | GET         | Script-free HTML directory explorer (forms only)         |
| `/explore/login`                              | POST        | Explorer login (admin token for the `id_explore` cookie) |
| `/explore/act`                                | POST        | Explorer directory action                                |
| `/invite`                                     | GET         | Invite landing page                                      |
| `/id/session/{id}`                            | POST, DELETE | Held HTTPS world session input / close                  |
| `/id/session/{id}/stream`                     | GET         | Held HTTPS world session SSE stream                      |
| `/ws/world`                                   | WS          | World session bridge (default socket path)               |
The main router registers 85 paths with 95 method bindings (when the world
socket and `/v1/runs` sub-router are mounted); the program-only router (one
listener pinned to one world) registers 21 paths with 25 method bindings.
| Route                                            | Method      | Description                                                                   |
| ------------------------------------------------ | ----------- | ----------------------------------------------------------------------------- |
| `/api/world/grant-page`                          | POST        | Stateless `BaselineStore` to grant-page listing projection                    |
| `/api/world/invite`                              | POST        | Mint a world guest invite                                                     |
| `/api/world/current-release`                     | GET         | Active module hash and release provenance (join capability bearer)            |
| `/api/world/current-release/module`              | GET         | Active Wasm bytes for `?module_hash=` (`409` on hash mismatch)                |
| `/api/world/host-view`                           | GET         | Host view: snapshot, surface, and paged records                               |
| `/api/world/metrics`                             | GET         | World host metrics                                                            |
| `/api/world/directory`                           | GET, POST   | Directory read / signed directory write action                                |
| `/api/world/{world}/locks`                       | GET         | List the world's admission locks (#21488)                                     |
| `/api/world/{world}/locks/{verb}`                | PUT, DELETE | Set or clear the admission lock for one verb (#21488)                         |
| `/api/world/{world}/locks/{verb}/test/{subject}` | GET         | Dry-run a verb lock against an account (#21488)                               |
| `/api/world/{world}/tags/{subject}/{tag}`        | PUT, DELETE | Add or remove a world tag on an account (#21488)                              |
| `/explore`                                       | GET         | Script-free HTML directory explorer (forms only)                              |
| `/explore/login`                                 | POST        | Explorer login (admin token for the `id_explore` cookie)                      |
| `/explore/act`                                   | POST        | Explorer directory action                                                     |
| `/invite`                                        | GET         | Invite landing page                                                           |
| `/id/session/{id}`                               | POST, DELETE | HTTPS fallback carrier: batch client frames / end held session (#18618)      |
| `/id/session/{id}/stream`                        | GET         | HTTPS fallback carrier: server-to-client frames as SSE (#18618)               |
| `/ws/world`                                      | WS          | World session bridge (default socket path)                                    |
```bash
just test-e2e          # Both browsers (292 tests)
just test-e2e-chromium # Chromium only (146 tests)
just test-e2e-firefox  # Firefox only (146 tests)
just web && cargo build --features web
just test-e2e          # Both browsers (290 tests)
just test-e2e-chromium # Chromium only (145 tests)
just test-e2e-firefox  # Firefox only (145 tests)
just web                 # Build web assets (alias for web-assets)
just web-assets          # Build web assets via scripts/build.sh assets
just web-assets-dev      # Watch mode for development
cd e2e && bunx playwright install chromium firefox
```
| `/api/gallery/tombstones`                    | GET    | Verified signed program tombstones (`?offset=`, `?limit=`, `Cache-Control: no-store`) |
### Public registry
Every registry route answers 404 unless registry lists were wired in with
`--registry-list` (#18467).
| Route                          | Method | Description                                      |
| ------------------------------ | ------ | ------------------------------------------------ |
| `/api/registry/worlds`         | GET    | List worlds from configured signed registry lists |
| `/api/registry/worlds/{world}` | GET    | Detail view for one world in the registry        |
| `/api/registry/lists`          | GET    | Configured signed registry lists metadata        |
| `/api/registry/counters`       | GET    | Registry request and cache counters              |
| `/api/gallery/tombstones`                    | GET    | Signed gallery tombstones             |
Every registry route answers 404 unless registry lists were wired into the serving process (#18467).
| Route                           | Method | Description                     |
| ------------------------------- | ------ | ------------------------------- |
| `/api/registry/worlds`          | GET    | Listed worlds                   |
| `/api/registry/worlds/{world}`  | GET    | Single world detail             |
| `/api/registry/lists`           | GET    | Curated registry lists          |
| `/api/registry/counters`        | GET    | Registry summary counters       |
