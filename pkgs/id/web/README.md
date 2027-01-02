# Web Collaborative Editor

Real-time collaborative text editor for `id serve`, built with DaisyUI/Tailwind, ProseMirror, and WebSockets.

## Architecture

```
+----------------+       WebSocket       +----------------+
|   Browser(s)   | <-------------------> |   id serve     |
|  ProseMirror   |   Binary MessagePack  |   Axum/Tokio   |
+----------------+                       +----------------+
```

- **Frontend**: ProseMirror editor with `prosemirror-collab` plugin
- **Backend**: Axum WebSocket handler with in-memory document state
- **Protocol**: Binary MessagePack arrays over WebSocket

## Wire Protocol

All messages are encoded as MessagePack arrays with a type tag as the first element.

### Message Types

| Tag | Name         | Direction      | Format                                          |
| --- | ------------ | -------------- | ----------------------------------------------- |
| 0   | Init         | Server->Client | `[0, version, doc, mode]`                       |
| 1   | Steps        | Client->Server | `[1, version, steps, clientID]`                 |
| 2   | Update       | Server->Client | `[2, steps, clientIDs]`                         |
| 3   | Ack          | Server->Client | `[3, version]`                                  |
| 4   | Cursor       | Bidirectional  | `[4, clientID, head, anchor, name?, idleSecs?]` |
| 5   | Error        | Server->Client | `[5, errorMessage]`                             |
| 6   | CursorRemove | Server->Client | `[6, clientID]`                                 |
| 7   | NewVersion   | Server->Client | `[7, hash, name]`                               |
| 8   | Auth         | Client->Server | `[8, token]` (first message after connect)      |
| 9   | AuthOk       | Server->Client | `[9, client_id, name, token?]`                  |
| 10  | Checkpoint   | Client->Server | `[10, text]` (note sessions only)               |
| 11  | Checkpointed | Server->Client | `[11, head]` (hex of the new note head)         |
| -   | Empty        | Bidirectional  | `""` (empty text, see below)                    |

A legacy Init frame without the `mode` field still decodes; `mode`
defaults to `raw`.

### Field Types

- `version`: u64 - Document version number
- `doc`: JSON object - ProseMirror document JSON
- `mode`: String - Document editing mode (`rich`, `markdown`, `plain`, `raw`, `media`, or `binary`)
- `steps`: Array of JSON objects - ProseMirror steps (at most `MAX_STEPS_PER_MESSAGE = 1,000` per message)
- `clientID`: u64 - Unique numeric client identifier for Steps/Update/Cursor/CursorRemove (`AuthOk.client_id` is a `String`)
- `clientIDs`: Array of u64 - Client IDs corresponding to steps
- `head`: u32 - Cursor head position in `Cursor` (`Checkpointed.head` is a hex `String` of the new note head)
- `anchor`: u32 - Selection anchor position (equals head for cursor, differs for selection)
- `name`: String (optional) - Display name for cursor tooltip or authenticated session
- `idleSecs`: u64 (optional) - Seconds cursor has been idle, only sent on initial load
- `token`: String - Authentication bearer token (`Auth` required; `AuthOk` optional refreshed token)
- `text`: String - Explicit note body text sent in `Checkpoint` (note sessions only)

### Connection Flow

1. Client connects to `/ws/collab/{doc_id}`
2. Server sends `Init` with current version and document
3. Client initializes ProseMirror with received version
4. Client sends `Steps` when user edits
5. Server broadcasts `Update` to all other clients
6. Server sends `Ack` to confirm steps applied
7. Clients exchange `Cursor` messages for selection sharing

### Empty Text Messages

WebSocket Ping control frames are handled silently by browsers and don't trigger JavaScript's `onmessage`. To allow cursor decoration refresh in inactive tabs (where `setInterval` is throttled), the server sends a Ping frame on each 30-second idle cycle, and every 2nd cycle's Ping is replaced by an empty text message (`""`). Clients must therefore handle both Ping frames and empty text frames on the same socket.

When the client receives an empty text message, it:

1. Responds with an empty text message (as pong)
2. Refreshes cursor decorations (recalculates opacity based on `lastUpdate`)

### Cursor Opacity

Cursors fade based on inactivity to indicate staleness:

- **0-30s**: Full opacity (1.0), fast strobing (1s cycle)
- **30-60s**: Fades linearly to 0.3, strobing slows to 3s cycle
- **60s-5m**: Stays at 0.3 opacity, no strobing
- **5m+**: Hidden completely

The `idleSecs` field in Cursor messages is only sent when the server sends existing cursors to a newly connected client. The client backdates `lastUpdate` by `idleSecs * 1000ms` so the cursor displays at the correct opacity immediately.

### Cursor Hover Behavior

When a user hovers over a cursor (label or cursor line):

- Cursor immediately becomes fully visible (100% opacity)
- Strobing animation stops
- The entire cursor group at that position is brought to the top (highest z-index)
- After 1 second of not hovering, cursor returns to its previous opacity/strobing state

Hovering on the cursor line (not just the label) also triggers full visibility. This allows bringing a covered cursor group to the top by hovering on its visible line.

### Tooltip Stacking

When multiple cursors are at the same document position:

- Labels stack horizontally (not vertically)
- Order is by activity: most recently active on left, longest inactive on right
- Labels grow to the right, anchored at the cursor position
- Hovering any label in the group highlights all cursors in that group

### Cursor Line Color Cycling

When multiple cursors share the same position, the cursor line (vertical bar) cycles through all cursor colors:

- Colors cycle left-to-right through the tooltip order (most recent to oldest)
- Cycle interval: 1.5 seconds per color
- On new cursor activity: immediately shows that cursor's color, then resumes cycling
- On cursor removal: if currently showing that color, jumps to next; otherwise continues unchanged
- Cycling stops when disconnected (keeps current color)

### User Cursor Interaction

If the user's cursor (caret) is at the same position as remote cursors:

- Those remote cursors become fully visible (100% opacity, no strobing)
- This helps users see who else is editing at the same location

This allows users to inspect faded cursors without permanently changing their state.

### Connection State and Cursors

Cursor behavior changes based on WebSocket connection state:

**When disconnected:**

- All cursors keep their current opacity
- All strobing animations stop (cursors appear static)
- Reconnect cleanup is cancelled if in progress

**When reconnecting (on Init message):**

1. Client starts a 1-second cleanup timer
2. As cursor updates arrive from server, those cursors are marked "fresh"
3. After 1 second (if still connected), cursors not marked fresh are removed
4. If disconnected during this window, cleanup is cancelled and cursors remain

### Timeouts

- **Ping/Pong**: Server sends a Ping after 30s of inactivity (every 2nd cycle's Ping is replaced by an empty text message); any message resets timer
- **WebSocket**: Server closes connection after 30m without a pong or message
- **Cursor**: Server removes cursor 5m after WebSocket closes
- **Document**: Server cleans up document 1h after no connections

## Themes

Three terminal-inspired themes with `#000000` black backgrounds:

- **sneak** (blue) - `#00aaff` accent
- **arch** (green) - `#00ff00` accent
- **mech** (orange) - `#ff6600` accent

## Development

```bash
# Install dependencies
bun install

# Build (outputs to dist/)
bun run build

# Watch mode
bun run dev

# Type-check and unit tests (see package.json)
bun run typecheck
bun run test
```

Built assets are embedded in the Rust binary via `rust-embed`.

## File Structure

```
web/
├── src/
│   ├── main.ts                  # Entry point, SPA navigation, file operations (rename, copy)
│   ├── input.css                # TailwindCSS v4 + DaisyUI entry point (themes, CRT effects, all styles)
│   ├── editor-compat.css        # Editor compatibility stylesheet
│   ├── editor.ts                # ProseMirror setup, schema, menu (with editor-chrome.ts, editor-tag-load.ts)
│   ├── collab.ts                # WebSocket client, MessagePack protocol (with collab-step-budget.ts, collab-graph*.ts)
│   ├── cursors.ts               # Cursor/selection plugin with fade (with cursor-utils.ts)
│   ├── theme.ts                 # Theme switching (with mark-color.ts)
│   ├── search-panel.ts          # Find & replace panel (Ctrl+F / Ctrl+H)
│   ├── highlight.ts             # Syntax highlighting via Shiki
│   ├── goto-line.ts             # Go-to-line dialog (Ctrl+G)
│   ├── indent.ts                # Tab indentation (2-space)
│   ├── active-line.ts           # Active line highlight plugin
│   ├── wrap.ts                  # Word wrap toggle (Alt+Z)
│   ├── auto-save.ts             # Auto-save, save-filename.ts, save-shortcut.ts, draft-store.ts
│   ├── documents.ts             # Document list, file-browser.ts, file-batch.ts, file-op-responses.ts, download-menu.ts
│   ├── image-browser.ts         # Image browser, image-node-view.ts, image-upload.ts
│   ├── identity-session.ts      # Identity session, identity-refresh.ts, settings-identity.ts, capability-grants.ts
│   ├── home.ts                  # Home page (world list, tagged documents, global chat, header-subtitle.ts)
│   ├── navigation.ts            # SPA navigation, asset-reload.ts, server-opener.ts, server-switch.ts, tags-response.ts
│   ├── sw.ts                    # Service worker, sw-policy.ts, offline-working-set.ts
│   ├── world.ts                 # World surface (bridge client, shell-contract.ts, screen-codec.ts, phaser-scene-adapter.ts)
│   ├── world-*.ts               # World helpers (documents-list, form, http, keyboard, seed, snapshot-store, surface, test-connect, ticket, ticket-preflight, viewport)
│   ├── repl-panel.ts            # In-browser shell-contract REPL panel (lazy-loaded on #shell-repl)
│   ├── input/                   # Input handling helpers
│   ├── test-fixtures/           # ProseMirror step corpus generator and fixtures
│   └── *.test.ts                # Unit tests alongside the modules they cover
├── scripts/                     # Build and verification scripts (build-manifest.ts, build-assets.mjs, generate-mark-assets.py, {admit,review}-document-fork.ts, collab-graph-*.mjs, layout/thumbnail checks)
├── dist/                        # Built output (contents git-ignored; the directory itself is tracked with a .gitkeep)
├── bun.nix                      # Offline npm dependency fetching for nix sandbox
└── package.json
```

## Client Implementation Notes

### MessagePack

Use `msgpackr` with `useRecords: false` for array format:

```typescript
import { Packr, Unpackr } from "msgpackr";

const packr = new Packr({ useRecords: false });
const unpackr = new Unpackr({ useRecords: false });

// Send
ws.send(packr.pack([1, version, steps, clientID]));

// Receive
ws.onmessage = (e) => {
  const data = unpackr.unpack(new Uint8Array(e.data));
  const [tag, ...fields] = data;
};
```

### Version Synchronization

The client must initialize with the server's version:

1. Connect WebSocket, wait for `Init` message
2. Create ProseMirror editor with `collab({ version: serverVersion })`
3. Send steps with current `getVersion(state)` value

### Handling Updates

Pass ALL steps to `receiveTransaction`, including your own:

```typescript
// Server sends Update with steps and clientIDs
const tr = receiveTransaction(view.state, steps, clientIDs);
view.dispatch(tr);
```

The collab plugin automatically:

- Confirms your pending steps when they come back
- Applies remote steps from other clients
- Rebases any unconfirmed local steps

### Cursor Colors

Cursor colors are deterministically generated from clientID:

```typescript
function clientColor(id: number): string {
  const hue = (id * 137.508) % 360; // Golden angle
  return `hsl(${hue}, 70%, 50%)`;
}
```

## File Management API

The web UI provides rename and copy operations via HTTP POST endpoints. Both operations are available on all file viewer pages (editor, media viewer, binary viewer) via buttons in the page header.

### Rename (`POST /api/rename`)

```json
// Request
{ "name": "old-file.txt", "new_name": "new-file.txt", "archive": true }

// Response
{
  "name": "new-file.txt",
  "hash": "abc123...",
  "archived_original": "old-file.txt.archive.1711234567",
  "archived_replaced": "target.archive.1711234567"
}
```

- If `archive` is true, the original name is archived as `{name}.archive.{timestamp}`
- If the target name already exists, the existing file is archived as `{new_name}.archive.{timestamp}`
- All metadata tags are transferred from old name to new name

### Copy (`POST /api/copy`)

```json
// Request
{ "name": "source.txt", "new_name": "copy-of-source.txt" }

// Response
{ "name": "copy-of-source.txt", "hash": "abc123..." }
```

- Creates a new tag pointing to the same content hash
- If the target name already exists, the existing file is archived
- All metadata tags are copied from source to destination

## Tags WebSocket

The `/ws/tags` endpoint provides real-time tag change notifications. Clients receive JSON messages when tags are modified anywhere in the system.

### Event Types

```json
{"type": "set", "ns": "global", "subject": "readme.md", "key": "author", "value": "Jane"}
{"type": "del", "ns": "global", "subject": "readme.md", "key": "author"}
{"type": "del_all", "ns": "global", "subject": "readme.md"}
{"type": "transfer", "ns": "global", "from": "old.md", "to": "new.md", "count": 3}
```

| Event      | Description                                 |
| ---------- | ------------------------------------------- |
| `set`      | A tag was added or updated                  |
| `del`      | A specific tag was removed                  |
| `del_all`  | All tags were removed from a subject        |
| `transfer` | Tags were moved from one subject to another |

The `value` field is omitted from `set` and `del` events when the tag has no value (key-only tags). The `ns` field indicates the namespace (`global` for the default namespace).

### Tags REST API

In addition to the WebSocket stream, tags can be queried and modified via REST:

| Method   | Endpoint           | Description                           |
| -------- | ------------------ | ------------------------------------- |
| `GET`    | `/api/tags`        | List/filter tags (query params below) |
| `GET`    | `/api/tags/search` | Search tags with structured syntax    |
| `POST`   | `/api/tags`        | Set a tag                             |
| `DELETE` | `/api/tags`        | Delete a tag or all tags for subject  |

#### GET /api/tags Query Parameters

| Parameter | Description                      |
| --------- | -------------------------------- |
| `subject` | Filter by subject (filename)     |
| `key`     | Filter by tag key                |
| `value`   | Filter by value (requires `key`) |
| `ns`      | Namespace (default: `global`)    |

#### GET /api/tags/search

| Parameter | Description                    |
| --------- | ------------------------------ |
| `q`       | Search query string (required) |
| `ns`      | Namespace (default: `global`)  |

Query syntax: `key:` (key only), `:value` (value only), `key:value` (pair), `"literal"` (quoted), bare word (search all). Multiple terms are space-separated and ANDed.

#### POST /api/tags

```json
{ "subject": "readme.md", "key": "author", "value": "Jane" }
```

Optional fields: `value_b64` (standard base64 for binary values; mutually exclusive with `value`) and `ns` (namespace, default `global`).

#### DELETE /api/tags

```json
{ "subject": "readme.md", "key": "author", "all": false }
```

Set `"all": true` to delete all tags for the subject, or `"all_values": true` to delete every tag with this `subject` and `key` regardless of value. Optional fields: `value` or `value_b64` (mutually exclusive, to match a specific tag value) and `ns` (namespace, default `global`).

## Scheduled CI coverage

Scheduled GitHub Actions workflows covering `pkgs/id/web` and repository contract guards are tracked in `doc/fleet-schedule-registry.md` (Surface 4):

- `.github/workflows/id-docs.yml` runs nightly at `17 7 * * *` (07:17 UTC), on `workflow_dispatch`, on `pull_request` (for watched app/roster paths), and on `push` (`main`) when watched files change (including `pkgs/id/web/src/world.ts`, `pkgs/id/contract/shell-contract.v1.json`, `pkgs/id/book/**`, and `pkgs/id/docs.nix`). It builds `.#id-docs` without deploying GitHub Pages (site deployment is handled by `mcpx-docs`).
- `.github/workflows/scripts-test.yml` runs nightly at `17 7 * * *` (07:17 UTC) and on `workflow_dispatch` (no `push` or `pull_request` trigger; `timeout-minutes: 15`, Python `3.12` and `3.14` matrix) to execute repository guard suites under `scripts/tests/`.

Update `doc/fleet-schedule-registry.md` (Surface 4) in the same pass whenever these scheduled workflow triggers or watched paths change.

### Continue a private document fork after an earlier merge

For an existing catalog, the trusted local host calls
`graphDocumentBranches(load, "private", history)` in
`src/collab-graph-fork.ts`. Both callbacks must authenticate the current
reader on every call. Return the verified native divergence from `load`
and the corresponding signed `id graph document-history` projection from
`history`. Never accept either from a guest or an imported decision.

Each revision is checked against its signed head, byte count, snapshot
digest and checkpoint descriptor. For a prior merge the bridge rebuilds
the published descriptor with the recorded catalog pins and ordered
native parents. The owner admission command obtains just those three
history rows from the local log. It can also replay a decision that used
the same signed checkpoint explicitly registered as a new object.
An unrelated selection or missing history blocks admission. Rebuild and
independently pin the admission bundle when updating the private host.

## Host ABI & Capability Boundary

Browser-hosted and world-hosted Roc modules embedded alongside `id serve` target three living Roc host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../examples/roc-world/ABI.md), [`host.zig`](../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../examples/roc-web-wasm/ABI.md) and [`host.zig`](../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../examples/roc-world/ABI.md#capability-protocol).
