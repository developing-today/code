// Full hosted ID MCP adapter for the unified MCPX front door (#32388, #32882, P1-8).
//
// Exposes 23 hosted `id.*` tools across 4 security tiers:
//   1. `id.nav` (`id:nav:read` + owner grant on OAuth): off-AMD graph navigation
//      via `ID_NAV` Service Binding (preferred) or `ID_NAV_BASE` HTTP fallback,
//      always sending `Authorization: Bearer <ID_NAV_SERVICE_TOKEN>`.
//   2. `id:read` (13 tools): `id.whoami`, `id.graph.discovery`, `id.graph.search`,
//      `id.graph.get`, `id.graph.node`, `id.graph.feed`, `id.graph.actions`,
//      `id.graph.walk` (auto/nav/launchpad), `id.blob.get`,
//      `id.publications.list`, `id.apps.catalog`, `id.replays.inventory`,
//      `id.identity.verify`.
//   3. `id:write` (8 tools, using caller's auto-provisioned per-client Ed25519
//      key in `id-key-vault.ts`, NEVER exporting private keys):
//      `id.identity.sign`, `id.graph.publish`, `id.graph.link`, `id.blob.put`,
//      `id.publications.publish`, `id.circles.create`, `id.circles.post`,
//      `id.circles.membership`.
//   4. `id.host.exec` (`id:write` AND `hosts:exec`): routes local
//      Iroh-QUIC/SQLite-only `id` binary subcommands through `fleet-hosted`
//      `host.exec` with allowlisted subcommands and POSIX single-quoted args.
//
// Security invariants:
//   - `id.nav` (and `id.graph.walk`'s `nav` backend) requires verified owner
//     grant (`id_owner_grant` on OAuth) + exact `id:nav:read` scope + exact
//     `"id.nav"` capability (never wildcards like `id.*`), threaded via
//     `context.idNavAuthorized === true` (fail closed when omitted/false).
//   - Fail closed on missing scope, unconfigured upstream/vault, 3xx redirects
//     (`redirect: "manual"`), invalid args, and oversized responses.
//   - Launchpad write endpoints always receive required `Origin`, `Cookie`,
//     `X-ID-Viewer`, exact `Content-Length`, and `viewer` body fields.
//   - Private keys, KEK, Launchpad cookies, and all env service tokens are
//     never returned or echoed in errors.

import {
  getLaunchpadSessionCookie,
  getOrCreateClientIdentity,
  IdKeyVaultError,
  resolveLaunchpadOrigin,
  scrubVaultSecrets,
  signLaunchpadChallenge,
  verifyEd25519Signature,
  type IdKeyVaultEnv,
} from "./id-key-vault";
import { buildCanonicalLinkPack, graphDigest, isCanonicalId, unpackGraphMetadata } from "./id-graph-pack";
import { resolveFleetUpstream, type FleetHostedEnv } from "./fleet-mcp";
import {
  scrubSecrets,
  type AdapterCallContext,
  type AdapterCallResult,
  type AdapterToolDefinition,
} from "./upstream-registry";

export type { AdapterCallContext, AdapterCallResult, AdapterToolDefinition };

export const ID_NAV_TOOL = "id.nav";
export const ID_NAV_SCOPE = "id:nav:read";
export const ID_WHOAMI_TOOL = "id.whoami";
export const ID_HOST_EXEC_TOOL = "id.host.exec";
export const ID_NAV_OPS = ["neighbors", "backlinks", "threads-for-object", "history-for-object", "path"] as const;
export const ID_WALK_NAV_OPS = ["neighbors", "backlinks", "threads-for-object", "history-for-object"] as const;
export const ID_HOST_EXEC_SUBCOMMANDS = [
  "serve",
  "repl",
  "compact",
  "backup",
  "restore",
  "world",
  "nav-export",
  "status",
  "inspect",
  "verify",
  "export",
  "import",
  "keys",
  "peer",
  "sync",
] as const;

export const ID_SCOPES = {
  NAV_READ: ID_NAV_SCOPE,
  READ: "id:read",
  WRITE: "id:write",
} as const;

export type IdScope = (typeof ID_SCOPES)[keyof typeof ID_SCOPES];
export type IdNavOp = (typeof ID_NAV_OPS)[number];
export type IdHostExecSubcommand = (typeof ID_HOST_EXEC_SUBCOMMANDS)[number];

export interface IdNavEnv {
  ID_NAV?: Fetcher;
  ID_NAV_BASE?: string;
  ID_NAV_SERVICE_TOKEN?: string;
}

export interface IdAdapterEnv extends IdNavEnv, IdKeyVaultEnv, FleetHostedEnv {}

export interface IdNavPrivateGrant {
  ownerVerified: boolean;
  scopes: readonly string[];
  capabilities: readonly string[];
}

export type IdNavResult =
  | { ok: true; data: unknown }
  | { ok: false; error: "forbidden_capability" | "invalid_args" | "id_nav_unconfigured" | "id_nav_unavailable" };

export const ID_TOOL_REQUIRED_SCOPES: Readonly<Record<string, IdScope>> = {
  [ID_NAV_TOOL]: ID_SCOPES.NAV_READ,
  [ID_WHOAMI_TOOL]: ID_SCOPES.READ,
  "id.graph.discovery": ID_SCOPES.READ,
  "id.graph.search": ID_SCOPES.READ,
  "id.graph.get": ID_SCOPES.READ,
  "id.graph.node": ID_SCOPES.READ,
  "id.graph.feed": ID_SCOPES.READ,
  "id.graph.actions": ID_SCOPES.READ,
  "id.graph.walk": ID_SCOPES.READ,
  "id.blob.get": ID_SCOPES.READ,
  "id.publications.list": ID_SCOPES.READ,
  "id.apps.catalog": ID_SCOPES.READ,
  "id.replays.inventory": ID_SCOPES.READ,
  "id.identity.verify": ID_SCOPES.READ,
  "id.identity.sign": ID_SCOPES.WRITE,
  "id.graph.publish": ID_SCOPES.WRITE,
  "id.graph.link": ID_SCOPES.WRITE,
  "id.blob.put": ID_SCOPES.WRITE,
  "id.publications.publish": ID_SCOPES.WRITE,
  "id.circles.create": ID_SCOPES.WRITE,
  "id.circles.post": ID_SCOPES.WRITE,
  "id.circles.membership": ID_SCOPES.WRITE,
  [ID_HOST_EXEC_TOOL]: ID_SCOPES.WRITE,
};

/** Extra required scopes enforced in addition to ID_TOOL_REQUIRED_SCOPES. */
export const ID_TOOL_EXTRA_REQUIRED_SCOPES: Readonly<Record<string, readonly string[]>> = {
  [ID_HOST_EXEC_TOOL]: ["hosts:exec"],
};

export const ID_WHOAMI_SCHEMA = {
  name: ID_WHOAMI_TOOL,
  description:
    "Return the caller's auto-provisioned Ed25519 ID identity (u-<64hex> public_id, public_hex, key_version, created_at). Never exposes private keys or session cookies.",
  inputSchema: {
    type: "object",
    properties: {},
    additionalProperties: false,
  },
};

export const ID_NAV_SCHEMA = {
  name: ID_NAV_TOOL,
  description:
    "Read-only ID graph navigation: neighbors, backlinks, threads, history, and short paths between objects.",
  inputSchema: {
    type: "object",
    properties: {
      op: { type: "string", enum: [...ID_NAV_OPS] },
      id: { type: "string", minLength: 1, maxLength: 128 },
      target: { type: "string", minLength: 1, maxLength: 128 },
      limit: { type: "integer", minimum: 1, maximum: 50 },
      max_depth: { type: "integer", minimum: 1, maximum: 6 },
    },
    required: ["op", "id"],
    additionalProperties: false,
  },
};

export const ID_TOOL_DEFINITIONS: ReadonlyArray<AdapterToolDefinition> = [
  {
    name: ID_NAV_TOOL,
    description: ID_NAV_SCHEMA.description,
    inputSchema: ID_NAV_SCHEMA.inputSchema,
    readOnly: true,
  },
  {
    name: ID_WHOAMI_TOOL,
    description: ID_WHOAMI_SCHEMA.description,
    inputSchema: ID_WHOAMI_SCHEMA.inputSchema,
    readOnly: true,
  },
  {
    name: "id.graph.discovery",
    description:
      "Fetch ID graph discovery metadata (rooms, feeds, replays, formats, endpoints) from /.well-known/id-graph.",
    inputSchema: {
      type: "object",
      properties: {},
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "id.graph.search",
    description:
      "Search the hosted ID graph (/try/graph/api?q=...) with optional room, limit, cursor, sort, scope, and excludeKinds filters.",
    inputSchema: {
      type: "object",
      properties: {
        q: { type: "string", minLength: 1, maxLength: 512 },
        room: { type: "string", minLength: 1, maxLength: 64 },
        limit: { type: "integer", minimum: 1, maximum: 50 },
        cursor: { type: "string", minLength: 1, maxLength: 512 },
        sort: { type: "string", enum: ["auto", "recent", "relevant"] },
        scope: { type: "string", enum: ["all", "posts", "files"] },
        excludeKinds: {
          oneOf: [
            { type: "string", maxLength: 256 },
            { type: "array", items: { type: "string", maxLength: 32 }, maxItems: 16 },
          ],
        },
      },
      required: ["q"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "id.graph.get",
    description:
      "Fetch a single ID graph object by canonical descriptor id (?id=...&details=1) or list objects referencing a content hash (?hash=...&limit=...&before=...).",
    inputSchema: {
      type: "object",
      properties: {
        id: { type: "string", minLength: 87, maxLength: 87 },
        hash: { type: "string", minLength: 87, maxLength: 87 },
        details: { type: "boolean" },
        limit: { type: "integer", minimum: 1, maximum: 50 },
        before: { type: "integer", minimum: 1 },
      },
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "id.graph.node",
    description:
      "Query adjacency (1-hop or 2-hop) for an ID graph node (/try/graph/api?node=...) with optional direction, hops, activity, limit, before, and cursor.",
    inputSchema: {
      type: "object",
      properties: {
        id: { type: "string", minLength: 87, maxLength: 87 },
        direction: { type: "string", enum: ["in", "out", "both"] },
        hops: { type: "integer", enum: [1, 2] },
        activity: { type: "boolean" },
        limit: { type: "integer", minimum: 1, maximum: 50 },
        before: { type: "integer", minimum: 1 },
        cursor: { type: "string", minLength: 1, maxLength: 512 },
      },
      required: ["id"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "id.graph.feed",
    description: "Read a public or authenticated personal ('mine') ID graph feed (/try/graph/api?feed=...).",
    inputSchema: {
      type: "object",
      properties: {
        feed: { type: "string", enum: ["recent", "forum", "chat", "links", "connections", "room", "mine", "target"] },
        room: { type: "string", minLength: 1, maxLength: 64 },
        target: { type: "string", minLength: 1, maxLength: 256 },
        limit: { type: "integer", minimum: 1, maximum: 50 },
        before: { type: "integer", minimum: 1 },
        after: { type: "integer", minimum: 0 },
      },
      required: ["feed"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "id.graph.actions",
    description: "List publication actions referencing a canonical ID graph object (/try/graph/api?actionsFor=...).",
    inputSchema: {
      type: "object",
      properties: {
        id: { type: "string", minLength: 87, maxLength: 87 },
        verb: { type: "string", minLength: 1, maxLength: 64 },
        limit: { type: "integer", minimum: 1, maximum: 50 },
        before: { type: "integer", minimum: 1 },
        after: { type: "integer", minimum: 0 },
      },
      required: ["id"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "id.graph.walk",
    description:
      "Bounded multi-hop graph walk. Supports backend='auto' (uses id-nav when id:nav:read is granted and id-nav is configured, else Launchpad BFS), backend='nav' (strictly requires id:nav:read + id-nav), or backend='launchpad' (BFS over /try/graph/api?node=...).",
    inputSchema: {
      type: "object",
      properties: {
        id: { type: "string", minLength: 1, maxLength: 128 },
        backend: { type: "string", enum: ["auto", "nav", "launchpad"] },
        direction: { type: "string", enum: ["in", "out", "both"] },
        max_depth: { type: "integer", minimum: 1, maximum: 4 },
        limit: { type: "integer", minimum: 1, maximum: 50 },
        max_requests: { type: "integer", minimum: 1, maximum: 12 },
        ops: {
          type: "array",
          items: { type: "string", enum: [...ID_WALK_NAV_OPS] },
          minItems: 1,
          maxItems: 4,
        },
      },
      required: ["id"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "id.blob.get",
    description:
      "Safely fetch binary or text blob content from /try/graph/api?blob=<id> with optional byte range or offset/length (bounded <= 512 KiB; never parses raw binary as JSON).",
    inputSchema: {
      type: "object",
      properties: {
        id: { type: "string", minLength: 87, maxLength: 87 },
        range: { type: "string", minLength: 1, maxLength: 64 },
        offset: { type: "integer", minimum: 0 },
        length: { type: "integer", minimum: 1, maximum: 524288 },
        max_bytes: { type: "integer", minimum: 1, maximum: 524288 },
        encoding: { type: "string", enum: ["auto", "utf-8", "base64"] },
      },
      required: ["id"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "id.publications.list",
    description: "List ID Store publications from /try/store/api with validated query filters.",
    inputSchema: {
      type: "object",
      properties: {
        q: { type: "string", maxLength: 256 },
        category: { type: "string", maxLength: 64 },
        genre: { type: "string", maxLength: 64 },
        kind: { type: "string", maxLength: 64 },
        systemId: { type: "string", maxLength: 64 },
        cursor: { type: "string", maxLength: 8192 },
        mode: { type: "string", maxLength: 32 },
        publisher: { type: "string", maxLength: 80 },
        id: { type: "string", maxLength: 128 },
        alias: { type: "string", maxLength: 128 },
        name: { type: "string", maxLength: 128 },
        namespace: { type: "string", maxLength: 128 },
      },
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "id.apps.catalog",
    description: "List ID apps discovery catalog via /try/store/api?discovery=1 with optional filters.",
    inputSchema: {
      type: "object",
      properties: {
        host: { type: "string", maxLength: 128 },
        q: { type: "string", maxLength: 256 },
        category: { type: "string", maxLength: 64 },
        genre: { type: "string", maxLength: 64 },
        kind: { type: "string", maxLength: 64 },
        systemId: { type: "string", maxLength: 64 },
        cursor: { type: "string", maxLength: 8192 },
      },
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "id.replays.inventory",
    description: "List ID replay objects from /try/replay-objects/v1/ with optional cursor and includeUntrusted flag.",
    inputSchema: {
      type: "object",
      properties: {
        cursor: { type: "string", minLength: 1, maxLength: 512 },
        includeUntrusted: { type: "boolean" },
      },
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "id.identity.verify",
    description:
      "Verify an Ed25519 signature locally via WebCrypto against an explicit public_hex/public_id or the caller's own vaulted Ed25519 public key.",
    inputSchema: {
      type: "object",
      properties: {
        message: { type: "string", minLength: 1, maxLength: 65536 },
        signature_hex: { type: "string", minLength: 128, maxLength: 128 },
        signature_b64url: { type: "string", minLength: 80, maxLength: 96 },
        public_hex: { type: "string", minLength: 64, maxLength: 64 },
        public_id: { type: "string", minLength: 66, maxLength: 66 },
      },
      required: ["message"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "id.identity.sign",
    description:
      "Sign a UTF-8 message using the caller's auto-provisioned per-client Ed25519 key in the encrypted vault. Never exports private key material.",
    inputSchema: {
      type: "object",
      properties: {
        message: { type: "string", minLength: 1, maxLength: 65536 },
      },
      required: ["message"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "id.graph.publish",
    description:
      "Publish a signed JSON post/action or a canonical binary id.graph-pack/v1|v2 envelope to POST /try/graph/api using the caller's Ed25519 session.",
    inputSchema: {
      type: "object",
      properties: {
        room: { type: "string", minLength: 1, maxLength: 64 },
        text: { type: "string", minLength: 1, maxLength: 32768 },
        nonce: { type: "string", minLength: 12, maxLength: 80 },
        replyTo: { type: "string", minLength: 87, maxLength: 87 },
        target: { type: "string", minLength: 1, maxLength: 256 },
        category: { type: "string", minLength: 1, maxLength: 64 },
        quote: { type: "string", minLength: 87, maxLength: 87 },
        verb: { type: "string", minLength: 1, maxLength: 64 },
        refs: { type: "array", items: { type: "string", minLength: 87, maxLength: 87 }, maxItems: 8 },
        details: { type: "boolean" },
        pack_base64: { type: "string", minLength: 28, maxLength: 1400000 },
      },
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "id.graph.link",
    description:
      "Create a canonical directed (id.graph-pack/v1) or undirected (id.graph-pack/v2, enforcing from <= to) link edge between two ID graph objects via POST /try/graph/api?room=connections.",
    inputSchema: {
      type: "object",
      properties: {
        from: { type: "string", minLength: 87, maxLength: 87 },
        to: { type: "string", minLength: 87, maxLength: 87 },
        relation: { type: "string", minLength: 1, maxLength: 128 },
        note: { type: "string", maxLength: 4096 },
        undirected: { type: "boolean" },
      },
      required: ["from", "to", "relation"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "id.blob.put",
    description:
      "Upload a content-addressed blob (<= 1 MiB) via the 3-step Launchpad chunked upload protocol (upload=init -> upload=part -> upload=complete).",
    inputSchema: {
      type: "object",
      properties: {
        content_base64: { type: "string", maxLength: 1400000 },
        text: { type: "string", maxLength: 1048576 },
        media_type: { type: "string", minLength: 1, maxLength: 128 },
        label: { type: "string", minLength: 1, maxLength: 256 },
        room: { type: "string", minLength: 1, maxLength: 64 },
        chunk_bytes: { type: "integer", minimum: 1024, maximum: 1048576 },
      },
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "id.publications.publish",
    description:
      "Publish a package or source-compiled listing to the ID Store via POST /try/store/api (op='publish') using the caller's Ed25519 session.",
    inputSchema: {
      type: "object",
      properties: {
        listing: { type: "object" },
        filename: { type: "string", minLength: 1, maxLength: 180 },
        base64: { type: "string", maxLength: 1400000 },
        sourceFiles: { type: "array", maxItems: 128 },
        sourceEntry: { type: "string", maxLength: 180 },
        licenseFiles: { type: "array", maxItems: 32 },
        spdx: { type: "string", maxLength: 128 },
        spdxIds: { type: "array", items: { type: "string", maxLength: 64 }, maxItems: 32 },
        repo: { type: "string", maxLength: 256 },
        githubRepo: { type: "string", maxLength: 256 },
        dtRepo: { type: "string", maxLength: 256 },
        commit: { type: "string", maxLength: 64 },
      },
      required: ["listing", "filename"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "id.circles.create",
    description: "Create a private ID community circle via POST /try/community/circles (op='create').",
    inputSchema: {
      type: "object",
      properties: {
        name: { type: "string", minLength: 1, maxLength: 80 },
      },
      required: ["name"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "id.circles.post",
    description: "Post a message into a private ID community circle via POST /try/community/circles (op='post').",
    inputSchema: {
      type: "object",
      properties: {
        circle: { type: "string", minLength: 36, maxLength: 36, description: "Circle lowercase UUIDv4." },
        text: { type: "string", minLength: 1, maxLength: 8192 },
        nonce: {
          type: "string",
          minLength: 36,
          maxLength: 36,
          description: "Optional lowercase UUIDv4 idempotency nonce (defaults to crypto.randomUUID()).",
        },
        target: { type: "string", minLength: 1, maxLength: 256 },
        category: { type: "string", minLength: 1, maxLength: 64 },
        replyTo: {
          type: "string",
          minLength: 36,
          maxLength: 36,
          description: "Parent circle message lowercase UUIDv4.",
        },
        quote: { type: "string", minLength: 36, maxLength: 36, description: "Quoted circle message lowercase UUIDv4." },
        image: { type: "string", minLength: 36, maxLength: 36, description: "Attached circle media lowercase UUIDv4." },
      },
      required: ["circle", "text"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "id.circles.membership",
    description: "Add or remove a member (u-<64hex>) in an ID community circle via POST /try/community/circles.",
    inputSchema: {
      type: "object",
      properties: {
        op: { type: "string", enum: ["add", "remove"] },
        circle: { type: "string", minLength: 36, maxLength: 36, description: "Circle lowercase UUIDv4." },
        member: { type: "string", minLength: 66, maxLength: 66 },
      },
      required: ["op", "circle", "member"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: ID_HOST_EXEC_TOOL,
    description:
      "Run allowlisted 'id' binary subcommands (serve, backup, restore, status, verify, sync, keys, peer, and similar) on an enrolled host or pool. Needs both id:write and hosts:exec. Arguments are checked and quoted, never raw shell. Other id.* tools run hosted and work with the laptop offline.",
    inputSchema: {
      type: "object",
      properties: {
        subcommand: { type: "string", enum: [...ID_HOST_EXEC_SUBCOMMANDS] },
        args: { type: "array", items: { type: "string", maxLength: 1024 }, maxItems: 64 },
        host: { type: "string", minLength: 1, maxLength: 128 },
        pool: { type: "string", minLength: 1, maxLength: 128 },
        session_id: { type: "string", minLength: 1, maxLength: 128 },
        cwd: { type: "string", minLength: 1, maxLength: 512 },
        timeout_sec: { type: "integer", minimum: 1, maximum: 600 },
        idempotency_key: { type: "string", minLength: 1, maxLength: 128 },
      },
      required: ["subcommand"],
      additionalProperties: false,
    },
    readOnly: false,
  },
];

const MAX_NAV_BYTES = 256 * 1024;
const MAX_API_BYTES = 512 * 1024;
const DEFAULT_BLOB_GET_BYTES = 256 * 1024;
const MAX_BLOB_GET_BYTES = 512 * 1024;
const MAX_BLOB_PUT_BYTES = 1024 * 1024;
const DEFAULT_UPLOAD_CHUNK_BYTES = 256 * 1024;
const MAX_SIGN_MESSAGE_BYTES = 65_536;
const MAX_ID_LENGTH = 128;
const MAX_LIMIT = 50;
const MAX_DEPTH = 6;
const NAV_FETCH_TIMEOUT_MS = 5000;
const LAUNCHPAD_FETCH_TIMEOUT_MS = 8000;
const HOST_EXEC_FETCH_TIMEOUT_MS = 30_000;

const ALLOWED_NAV_ARG_KEYS = new Set(["op", "id", "target", "limit", "max_depth"]);
const OP_SET = new Set<string>(ID_NAV_OPS);
const WALK_NAV_OP_SET = new Set<string>(ID_WALK_NAV_OPS);
const HOST_EXEC_SUBCOMMAND_SET = new Set<string>(ID_HOST_EXEC_SUBCOMMANDS);
const FEED_ENUM = new Set(["recent", "forum", "chat", "links", "connections", "room", "mine", "target"]);
const SEARCH_SORT_ENUM = new Set(["auto", "recent", "relevant"]);
const SEARCH_SCOPE_ENUM = new Set(["all", "posts", "files"]);
const DIRECTION_ENUM = new Set(["in", "out", "both"]);
const ACTION_VERB_RE = /^(?:post|reply|quote|comment|collection|app\.[a-z0-9][a-z0-9._-]{0,58})$/u;
const ROOM_RE = /^[a-z0-9][a-z0-9_-]{0,63}$/u;
const NONCE_RE = /^[a-zA-Z0-9_-]{12,80}$/u;
const UUID_V4_RE = /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/u;
const PUBLIC_HEX_RE = /^[0-9a-f]{64}$/iu;
const PUBLIC_ID_RE = /^u-[0-9a-f]{64}$/u;
const SIG_HEX_RE = /^[0-9a-f]{128}$/iu;
const CONTROL_CHAR_RE = /[\u0000-\u001f\u007f]/u;
const PUBLICATIONS_LIST_KEYS = [
  "q",
  "category",
  "genre",
  "kind",
  "systemId",
  "cursor",
  "mode",
  "publisher",
  "id",
  "alias",
  "name",
  "namespace",
] as const;
const APPS_CATALOG_KEYS = ["host", "q", "category", "genre", "kind", "systemId", "cursor"] as const;

type FetchFn = (url: string, init: RequestInit) => Promise<Response>;

const UTF8_ENC = new TextEncoder();

function record(x: unknown): x is Record<string, unknown> {
  return typeof x === "object" && x !== null && !Array.isArray(x);
}

function hasUnknownKeys(obj: Record<string, unknown>, allowed: ReadonlySet<string>): boolean {
  return Object.keys(obj).some((k) => !allowed.has(k));
}

function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  for (let i = 0; i < bytes.byteLength; i += 1) {
    binary += String.fromCharCode(bytes[i]!);
  }
  return btoa(binary);
}

function decodeBase64Strict(raw: string, maxDecodedBytes: number): Uint8Array | null {
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length % 4 !== 0 || !/^[A-Za-z0-9+/]+={0,2}$/u.test(trimmed)) return null;
  const estBytes = Math.floor((trimmed.length * 3) / 4);
  if (estBytes > maxDecodedBytes + 2) return null;
  try {
    const binary = atob(trimmed);
    if (binary.length > maxDecodedBytes) return null;
    const out = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i += 1) out[i] = binary.charCodeAt(i);
    return out;
  } catch {
    return null;
  }
}

function decodeBase64UrlToHex64Bytes(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed || !/^[A-Za-z0-9_-]+={0,2}$/u.test(trimmed)) return null;
  const padded = trimmed
    .replaceAll("-", "+")
    .replaceAll("_", "/")
    .padEnd(Math.ceil(trimmed.length / 4) * 4, "=");
  const bytes = decodeBase64Strict(padded, 64);
  if (!bytes || bytes.byteLength !== 64) return null;
  let hex = "";
  for (let i = 0; i < 64; i += 1) hex += bytes[i]!.toString(16).padStart(2, "0");
  return hex;
}

function generateNonce(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(18));
  return bytesToBase64(bytes).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
}

function shellSingleQuote(arg: string): string {
  return `'${arg.replaceAll("'", "'\\''")}'`;
}

interface ResolvedIdNavTarget {
  endpoint: string;
  serviceToken: string;
  transport: "service_binding" | "http";
  executeFetch: FetchFn;
}

function resolveIdNavTarget(env: IdNavEnv, fallbackFetch: FetchFn): ResolvedIdNavTarget | null {
  const serviceToken = typeof env.ID_NAV_SERVICE_TOKEN === "string" ? env.ID_NAV_SERVICE_TOKEN.trim() : "";
  if (!serviceToken) return null;

  if (env.ID_NAV && typeof env.ID_NAV.fetch === "function") {
    return {
      endpoint: "https://id-nav.internal/v1/nav",
      serviceToken,
      transport: "service_binding",
      executeFetch: (url, init) => env.ID_NAV!.fetch(url, init),
    };
  }

  const rawBase = typeof env.ID_NAV_BASE === "string" ? env.ID_NAV_BASE.trim() : "";
  if (!rawBase) return null;
  try {
    const parsed = new URL(rawBase);
    if (parsed.protocol !== "https:" && parsed.protocol !== "http:") return null;
    const base = parsed.href.endsWith("/") ? parsed.href.slice(0, -1) : parsed.href;
    return {
      endpoint: `${base}/v1/nav`,
      serviceToken,
      transport: "http",
      executeFetch: fallbackFetch,
    };
  } catch {
    return null;
  }
}

export function isIdNavConfigured(env: IdNavEnv): boolean {
  return resolveIdNavTarget(env, (url, init) => fetch(url, init)) !== null;
}

async function boundedJson(response: Response, maxBytes = MAX_NAV_BYTES): Promise<unknown> {
  if (
    (response.status >= 300 && response.status < 400) ||
    !response.ok ||
    response.redirected ||
    response.headers.get("content-type")?.split(";")[0]?.trim().toLowerCase() !== "application/json" ||
    !response.body
  ) {
    throw new Error("unavailable");
  }
  const length = response.headers.get("content-length");
  if (length !== null && (!/^[0-9]+$/u.test(length) || Number(length) > maxBytes)) {
    await response.body.cancel();
    throw new Error("response too large");
  }
  const reader = response.body.getReader();
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let size = 0;
  let json = "";
  try {
    for (;;) {
      const chunk = await reader.read();
      if (chunk.done) break;
      size += chunk.value.byteLength;
      if (size > maxBytes) throw new Error("response too large");
      json += decoder.decode(chunk.value, { stream: true });
    }
    json += decoder.decode();
    return JSON.parse(json) as unknown;
  } catch (err) {
    void reader.cancel().catch(() => {});
    throw err;
  } finally {
    reader.releaseLock();
  }
}

async function boundedBytes(response: Response, maxBytes: number): Promise<Uint8Array> {
  if (response.status >= 300 && response.status < 400) {
    throw new Error("unexpected redirect");
  }
  if (!response.ok || response.redirected) {
    throw new Error(`HTTP ${response.status}`);
  }
  const length = response.headers.get("content-length");
  if (length !== null && (!/^[0-9]+$/u.test(length) || Number(length) > maxBytes)) {
    if (response.body) await response.body.cancel();
    throw new Error("response too large");
  }
  if (!response.body) {
    return new Uint8Array(0);
  }
  const reader = response.body.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  try {
    for (;;) {
      const chunk = await reader.read();
      if (chunk.done) break;
      total += chunk.value.byteLength;
      if (total > maxBytes) throw new Error("response too large");
      chunks.push(chunk.value);
    }
    const merged = new Uint8Array(total);
    let offset = 0;
    for (const c of chunks) {
      merged.set(c, offset);
      offset += c.byteLength;
    }
    return merged;
  } catch (err) {
    void reader.cancel().catch(() => {});
    throw err;
  } finally {
    reader.releaseLock();
  }
}

export async function callIdNav(
  caller: IdNavPrivateGrant | undefined,
  args: unknown,
  env: IdNavEnv,
  fetchNav: FetchFn = (url, init) => fetch(url, init),
): Promise<IdNavResult> {
  if (
    caller?.ownerVerified !== true ||
    !caller.scopes.includes(ID_NAV_SCOPE) ||
    !caller.capabilities.includes(ID_NAV_TOOL)
  ) {
    return { ok: false, error: "forbidden_capability" };
  }
  if (!record(args) || Object.keys(args).some((key) => !ALLOWED_NAV_ARG_KEYS.has(key))) {
    return { ok: false, error: "invalid_args" };
  }
  const op = args.op;
  const id = args.id;
  if (typeof op !== "string" || !OP_SET.has(op) || typeof id !== "string" || !id.trim() || id.length > MAX_ID_LENGTH) {
    return { ok: false, error: "invalid_args" };
  }
  const payload: Record<string, unknown> = { op, id: id.trim() };
  if (op === "path") {
    if (typeof args.target !== "string" || !args.target.trim() || args.target.length > MAX_ID_LENGTH) {
      return { ok: false, error: "invalid_args" };
    }
    payload.target = args.target.trim();
  } else if (args.target !== undefined) {
    return { ok: false, error: "invalid_args" };
  }
  if (args.limit !== undefined) {
    if (typeof args.limit !== "number" || !Number.isInteger(args.limit) || args.limit < 1 || args.limit > MAX_LIMIT) {
      return { ok: false, error: "invalid_args" };
    }
    payload.limit = args.limit;
  }
  if (args.max_depth !== undefined) {
    if (
      typeof args.max_depth !== "number" ||
      !Number.isInteger(args.max_depth) ||
      args.max_depth < 1 ||
      args.max_depth > MAX_DEPTH
    ) {
      return { ok: false, error: "invalid_args" };
    }
    payload.max_depth = args.max_depth;
  }

  const upstreamTarget = resolveIdNavTarget(env, fetchNav);
  if (!upstreamTarget) {
    return { ok: false, error: "id_nav_unconfigured" };
  }

  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), NAV_FETCH_TIMEOUT_MS);
  try {
    const upstream = await upstreamTarget.executeFetch(upstreamTarget.endpoint, {
      method: "POST",
      // workerd at compatibility_date 2025-09-15 throws TypeError on redirect: "error".
      redirect: "manual",
      headers: {
        accept: "application/json",
        "content-type": "application/json",
        authorization: `Bearer ${upstreamTarget.serviceToken}`,
      },
      body: JSON.stringify(payload),
      signal: controller.signal,
    });
    if (upstream.status >= 300 && upstream.status < 400) {
      return { ok: false, error: "id_nav_unavailable" };
    }
    const data = await boundedJson(upstream, MAX_NAV_BYTES);
    return { ok: true, data };
  } catch {
    return { ok: false, error: "id_nav_unavailable" };
  } finally {
    clearTimeout(timeout);
  }
}

function scrubIdSecrets(text: string, env: IdAdapterEnv, extraSecrets: readonly (string | undefined)[] = []): string {
  const combinedExtras = [
    env.ID_KEY_VAULT_KEK,
    env.ID_NAV_SERVICE_TOKEN,
    env.FLEET_HOSTED_SERVICE_TOKEN,
    ...extraSecrets,
  ];
  return scrubVaultSecrets(scrubSecrets(text, env as Record<string, unknown>, combinedExtras), combinedExtras);
}

async function launchpadJsonRequest(
  url: string,
  init: RequestInit,
  env: IdAdapterEnv,
  extraSecrets: readonly (string | undefined)[],
  fetchFn: FetchFn,
  timeoutMs = LAUNCHPAD_FETCH_TIMEOUT_MS,
): Promise<AdapterCallResult> {
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const headers = new Headers(init.headers);
    if (!headers.has("accept")) headers.set("accept", "application/json");
    const response = await fetchFn(url, {
      ...init,
      headers,
      redirect: "manual",
      signal: controller.signal,
    });
    if (response.status >= 300 && response.status < 400) {
      return {
        ok: false,
        status: 502,
        error: "id_unavailable",
        message: "ID upstream returned an unexpected redirect.",
      };
    }
    if (!response.ok) {
      let detail = `ID upstream returned HTTP ${response.status}.`;
      try {
        const ct = response.headers.get("content-type")?.split(";")[0]?.trim().toLowerCase();
        if (ct === "application/json") {
          const errJson = (await response.json()) as Record<string, unknown>;
          const msg =
            typeof errJson["error"] === "string"
              ? errJson["error"]
              : typeof errJson["message"] === "string"
                ? errJson["message"]
                : "";
          if (msg) detail = `ID upstream returned HTTP ${response.status}: ${msg}`;
        }
      } catch {
        // ignore unparseable error body
      }
      return {
        ok: false,
        status: response.status >= 400 && response.status < 500 ? response.status : 502,
        error: response.status === 401 || response.status === 403 ? "id_auth_failed" : "id_unavailable",
        message: scrubIdSecrets(detail, env, extraSecrets),
      };
    }
    const data = await boundedJson(response, MAX_API_BYTES);
    return { ok: true, data };
  } catch (err) {
    const msg = err instanceof Error ? err.message : "request failed";
    return {
      ok: false,
      status: 502,
      error: "id_unavailable",
      message: scrubIdSecrets(`ID upstream request failed: ${msg}`, env, extraSecrets),
    };
  } finally {
    clearTimeout(timeout);
  }
}

async function requireLaunchpadSession(
  clientId: string,
  env: IdAdapterEnv,
  fetchFn: FetchFn,
): Promise<
  | { ok: true; session: { cookie: string; public_id: string; origin: string } }
  | { ok: false; result: AdapterCallResult }
> {
  if (!env.OAUTH_KV || !env.ID_KEY_VAULT_KEK) {
    return {
      ok: false,
      result: {
        ok: false,
        status: 503,
        error: "id_vault_unconfigured",
        message: "Authenticated ID operations require OAUTH_KV and ID_KEY_VAULT_KEK.",
      },
    };
  }
  try {
    const session = await getLaunchpadSessionCookie(clientId, env, fetchFn);
    return { ok: true, session };
  } catch (err) {
    if (err instanceof IdKeyVaultError) {
      return {
        ok: false,
        result: { ok: false, status: err.status, error: err.code, message: scrubIdSecrets(err.message, env) },
      };
    }
    return {
      ok: false,
      result: { ok: false, status: 502, error: "id_auth_failed", message: "ID Launchpad authentication failed." },
    };
  }
}

function resolveOriginSafe(env: IdAdapterEnv): { ok: true; origin: string } | { ok: false; result: AdapterCallResult } {
  try {
    return { ok: true, origin: resolveLaunchpadOrigin(env) };
  } catch (err) {
    if (err instanceof IdKeyVaultError) {
      return { ok: false, result: { ok: false, status: err.status, error: err.code, message: err.message } };
    }
    return {
      ok: false,
      result: { ok: false, status: 503, error: "id_unconfigured", message: "Invalid LAUNCHPAD_ORIGIN." },
    };
  }
}

function extractNavTargets(
  data: unknown,
  outNodes: Set<string>,
  outEdges: Map<string, unknown>,
  currentId: string,
  op: string,
): string[] {
  const discovered: string[] = [];
  const pushNode = (candidate: unknown) => {
    if (typeof candidate === "string" && candidate.trim() && candidate.length <= MAX_ID_LENGTH) {
      const id = candidate.trim();
      if (!outNodes.has(id)) discovered.push(id);
      outNodes.add(id);
    }
  };
  const visitList = (list: unknown) => {
    if (!Array.isArray(list)) return;
    for (const entry of list) {
      if (typeof entry === "string") {
        pushNode(entry);
        const edgeKey = `${op}:${currentId}:${entry}`;
        if (!outEdges.has(edgeKey)) outEdges.set(edgeKey, { op, from: currentId, to: entry });
      } else if (record(entry)) {
        const idField = entry["id"] ?? entry["node"] ?? entry["target"] ?? entry["object"] ?? entry["peer"];
        const fromField = entry["from"] ?? entry["src"];
        const toField = entry["to"] ?? entry["dst"];
        pushNode(idField);
        pushNode(fromField);
        pushNode(toField);
        const edgeKind = String(entry["edge"] ?? entry["relation"] ?? "");
        const edgeKey =
          typeof entry["id"] === "string"
            ? `${op}:${entry["id"]}`
            : `${op}:${String(fromField ?? currentId)}:${String(toField ?? idField ?? "")}:${edgeKind}`;
        if (!outEdges.has(edgeKey)) outEdges.set(edgeKey, entry);
      }
    }
  };

  if (record(data)) {
    visitList(data["neighbors"]);
    visitList(data["backlinks"]);
    visitList(data["items"]);
    visitList(data["nodes"]);
    visitList(data["edges"]);
    visitList(data["threads"]);
    visitList(data["history"]);
  } else if (Array.isArray(data)) {
    visitList(data);
  }
  return discovered;
}

function isTextMediaType(contentType: string): boolean {
  const base = contentType.split(";")[0]?.trim().toLowerCase() ?? "";
  return (
    base.startsWith("text/") ||
    base === "application/json" ||
    base === "application/javascript" ||
    base === "application/xml" ||
    base.endsWith("+json") ||
    base.endsWith("+xml")
  );
}

export async function handleIdToolCall(
  toolName: string,
  args: Record<string, unknown>,
  env: unknown,
  context: AdapterCallContext,
  fetchFn: FetchFn = (url, init) => fetch(url, init),
): Promise<AdapterCallResult> {
  const requiredScope = ID_TOOL_REQUIRED_SCOPES[toolName];
  if (!requiredScope) {
    return { ok: false, status: 404, error: "unknown_tool", message: `Unknown ID tool: ${toolName}` };
  }
  if (!context?.ownerVerified || !context.grantedScopes.has(requiredScope)) {
    return {
      ok: false,
      status: 403,
      error: "forbidden_capability",
      message: `Tool ${toolName} requires verified owner and scope ${requiredScope}.`,
    };
  }
  const extraScopes = ID_TOOL_EXTRA_REQUIRED_SCOPES[toolName];
  if (extraScopes) {
    for (const extra of extraScopes) {
      if (!context.grantedScopes.has(extra)) {
        return {
          ok: false,
          status: 403,
          error: "insufficient_scope",
          message: `Tool ${toolName} requires both ${requiredScope} and ${extra} scopes.`,
        };
      }
    }
  }
  if (!record(args)) {
    return { ok: false, status: 400, error: "invalid_args", message: "Arguments must be a JSON object." };
  }

  const adapterEnv = (record(env) ? env : {}) as IdAdapterEnv;

  // 1. id.nav
  if (toolName === ID_NAV_TOOL) {
    if (context.idNavAuthorized !== true || !context.grantedScopes.has(ID_SCOPES.NAV_READ)) {
      return {
        ok: false,
        status: 403,
        error: "forbidden_capability",
        message: "id.nav requires verified owner grant, scope id:nav:read, and exact id.nav capability.",
      };
    }
    const result = await callIdNav(
      {
        ownerVerified: context.ownerVerified,
        scopes: [...context.grantedScopes],
        capabilities: [ID_NAV_TOOL],
      },
      args,
      adapterEnv,
      fetchFn,
    );
    if (result.ok) return { ok: true, data: result.data };
    const status =
      result.error === "invalid_args"
        ? 400
        : result.error === "forbidden_capability"
          ? 403
          : result.error === "id_nav_unconfigured"
            ? 503
            : 502;
    return { ok: false, status, error: result.error, message: `id.nav failed: ${result.error}` };
  }

  // 2. id.whoami
  if (toolName === ID_WHOAMI_TOOL) {
    if (Object.keys(args).length > 0) {
      return { ok: false, status: 400, error: "invalid_args", message: "id.whoami takes no arguments." };
    }
    if (!adapterEnv.OAUTH_KV || !adapterEnv.ID_KEY_VAULT_KEK) {
      return {
        ok: false,
        status: 503,
        error: "id_unconfigured",
        message: "id.whoami requires OAUTH_KV and ID_KEY_VAULT_KEK.",
      };
    }
    try {
      const identity = await getOrCreateClientIdentity(context.clientId, adapterEnv);
      return { ok: true, data: identity };
    } catch (err) {
      if (err instanceof IdKeyVaultError) {
        return { ok: false, status: err.status, error: err.code, message: err.message };
      }
      return { ok: false, status: 502, error: "id_unavailable", message: "Failed to resolve caller identity." };
    }
  }

  // 3. id.graph.discovery
  if (toolName === "id.graph.discovery") {
    if (Object.keys(args).length > 0) {
      return { ok: false, status: 400, error: "invalid_args", message: "id.graph.discovery takes no arguments." };
    }
    const orig = resolveOriginSafe(adapterEnv);
    if (!orig.ok) return orig.result;
    return launchpadJsonRequest(`${orig.origin}/.well-known/id-graph`, { method: "GET" }, adapterEnv, [], fetchFn);
  }

  // 4. id.graph.search
  if (toolName === "id.graph.search") {
    const allowed = new Set(["q", "room", "limit", "cursor", "sort", "scope", "excludeKinds"]);
    if (hasUnknownKeys(args, allowed)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Unexpected argument for id.graph.search." };
    }
    const q = args["q"];
    if (typeof q !== "string" || !q.trim() || q.length > 512) {
      return { ok: false, status: 400, error: "invalid_args", message: "q must be a non-empty string (<= 512 chars)." };
    }
    const orig = resolveOriginSafe(adapterEnv);
    if (!orig.ok) return orig.result;
    const url = new URL(`${orig.origin}/try/graph/api`);
    url.searchParams.set("q", q.trim());

    if (args["room"] !== undefined) {
      if (typeof args["room"] !== "string" || !ROOM_RE.test(args["room"]) || args["room"] === "sprites") {
        return { ok: false, status: 400, error: "invalid_args", message: "Invalid room filter for id.graph.search." };
      }
      url.searchParams.set("room", args["room"]);
    }
    if (args["limit"] !== undefined) {
      if (
        typeof args["limit"] !== "number" ||
        !Number.isInteger(args["limit"]) ||
        args["limit"] < 1 ||
        args["limit"] > MAX_LIMIT
      ) {
        return { ok: false, status: 400, error: "invalid_args", message: "limit must be an integer between 1 and 50." };
      }
      url.searchParams.set("limit", String(args["limit"]));
    }
    if (args["cursor"] !== undefined) {
      if (typeof args["cursor"] !== "string" || !args["cursor"].trim() || args["cursor"].length > 512) {
        return { ok: false, status: 400, error: "invalid_args", message: "cursor must be a non-empty string." };
      }
      url.searchParams.set("cursor", args["cursor"].trim());
    }
    if (args["sort"] !== undefined) {
      if (typeof args["sort"] !== "string" || !SEARCH_SORT_ENUM.has(args["sort"])) {
        return { ok: false, status: 400, error: "invalid_args", message: "sort must be auto, recent, or relevant." };
      }
      url.searchParams.set("sort", args["sort"]);
    }
    if (args["scope"] !== undefined) {
      if (typeof args["scope"] !== "string" || !SEARCH_SCOPE_ENUM.has(args["scope"])) {
        return { ok: false, status: 400, error: "invalid_args", message: "scope must be all, posts, or files." };
      }
      url.searchParams.set("scope", args["scope"]);
    }
    if (args["excludeKinds"] !== undefined) {
      let csv = "";
      if (typeof args["excludeKinds"] === "string") {
        csv = args["excludeKinds"].trim();
      } else if (
        Array.isArray(args["excludeKinds"]) &&
        args["excludeKinds"].every((k) => typeof k === "string" && k.trim().length > 0 && k.length <= 32)
      ) {
        csv = (args["excludeKinds"] as string[]).map((k) => k.trim()).join(",");
      } else {
        return {
          ok: false,
          status: 400,
          error: "invalid_args",
          message: "excludeKinds must be a CSV string or string array.",
        };
      }
      if (csv.length > 256 || CONTROL_CHAR_RE.test(csv)) {
        return { ok: false, status: 400, error: "invalid_args", message: "excludeKinds is invalid or too long." };
      }
      if (csv) url.searchParams.set("excludeKinds", csv);
    }
    return launchpadJsonRequest(url.href, { method: "GET" }, adapterEnv, [], fetchFn);
  }

  // 5. id.graph.get
  if (toolName === "id.graph.get") {
    const allowed = new Set(["id", "hash", "details", "limit", "before"]);
    if (hasUnknownKeys(args, allowed)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Unexpected argument for id.graph.get." };
    }
    const hasId = args["id"] !== undefined;
    const hasHash = args["hash"] !== undefined;
    if (hasId === hasHash) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "Provide exactly one of id or hash (mutually exclusive).",
      };
    }
    const orig = resolveOriginSafe(adapterEnv);
    if (!orig.ok) return orig.result;
    const url = new URL(`${orig.origin}/try/graph/api`);
    if (hasId) {
      if (!isCanonicalId(args["id"])) {
        return { ok: false, status: 400, error: "invalid_args", message: "id must be a canonical BLAKE3 ID." };
      }
      if (args["limit"] !== undefined || args["before"] !== undefined) {
        return { ok: false, status: 400, error: "invalid_args", message: "limit/before are only valid with hash." };
      }
      url.searchParams.set("id", args["id"]);
      if (args["details"] !== undefined) {
        if (typeof args["details"] !== "boolean") {
          return { ok: false, status: 400, error: "invalid_args", message: "details must be a boolean." };
        }
        if (args["details"]) url.searchParams.set("details", "1");
      }
    } else {
      if (!isCanonicalId(args["hash"])) {
        return { ok: false, status: 400, error: "invalid_args", message: "hash must be a canonical BLAKE3 ID." };
      }
      if (args["details"] !== undefined) {
        return { ok: false, status: 400, error: "invalid_args", message: "details is only valid with id." };
      }
      url.searchParams.set("hash", args["hash"]);
      if (args["limit"] !== undefined) {
        if (
          typeof args["limit"] !== "number" ||
          !Number.isInteger(args["limit"]) ||
          args["limit"] < 1 ||
          args["limit"] > MAX_LIMIT
        ) {
          return {
            ok: false,
            status: 400,
            error: "invalid_args",
            message: "limit must be an integer between 1 and 50.",
          };
        }
        url.searchParams.set("limit", String(args["limit"]));
      }
      if (args["before"] !== undefined) {
        if (typeof args["before"] !== "number" || !Number.isSafeInteger(args["before"]) || args["before"] < 1) {
          return { ok: false, status: 400, error: "invalid_args", message: "before must be a positive integer." };
        }
        url.searchParams.set("before", String(args["before"]));
      }
    }
    return launchpadJsonRequest(url.href, { method: "GET" }, adapterEnv, [], fetchFn);
  }

  // 6. id.graph.node
  if (toolName === "id.graph.node") {
    const allowed = new Set(["id", "direction", "hops", "activity", "limit", "before", "cursor"]);
    if (hasUnknownKeys(args, allowed)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Unexpected argument for id.graph.node." };
    }
    if (!isCanonicalId(args["id"])) {
      return { ok: false, status: 400, error: "invalid_args", message: "id must be a canonical BLAKE3 ID." };
    }
    const orig = resolveOriginSafe(adapterEnv);
    if (!orig.ok) return orig.result;
    const url = new URL(`${orig.origin}/try/graph/api`);
    url.searchParams.set("node", args["id"]);
    if (args["direction"] !== undefined) {
      if (typeof args["direction"] !== "string" || !DIRECTION_ENUM.has(args["direction"])) {
        return { ok: false, status: 400, error: "invalid_args", message: "direction must be in, out, or both." };
      }
      url.searchParams.set("direction", args["direction"]);
    }
    let hops = 1;
    if (args["hops"] !== undefined) {
      if (args["hops"] !== 1 && args["hops"] !== 2) {
        return { ok: false, status: 400, error: "invalid_args", message: "hops must be 1 or 2." };
      }
      hops = args["hops"];
      url.searchParams.set("hops", String(hops));
    }
    if (args["activity"] !== undefined) {
      if (typeof args["activity"] !== "boolean") {
        return { ok: false, status: 400, error: "invalid_args", message: "activity must be a boolean." };
      }
      if (args["activity"]) url.searchParams.set("activity", "1");
    }
    if (args["limit"] !== undefined) {
      if (
        typeof args["limit"] !== "number" ||
        !Number.isInteger(args["limit"]) ||
        args["limit"] < 1 ||
        args["limit"] > MAX_LIMIT
      ) {
        return { ok: false, status: 400, error: "invalid_args", message: "limit must be an integer between 1 and 50." };
      }
      url.searchParams.set("limit", String(args["limit"]));
    }
    if (args["before"] !== undefined) {
      if (typeof args["before"] !== "number" || !Number.isSafeInteger(args["before"]) || args["before"] < 1) {
        return { ok: false, status: 400, error: "invalid_args", message: "before must be a positive integer." };
      }
      url.searchParams.set("before", String(args["before"]));
    }
    if (args["cursor"] !== undefined) {
      if (hops !== 2) {
        return { ok: false, status: 400, error: "invalid_args", message: "cursor is only supported when hops=2." };
      }
      if (typeof args["cursor"] !== "string" || !args["cursor"].trim() || args["cursor"].length > 512) {
        return { ok: false, status: 400, error: "invalid_args", message: "cursor must be a non-empty string." };
      }
      url.searchParams.set("cursor", args["cursor"].trim());
    }
    return launchpadJsonRequest(url.href, { method: "GET" }, adapterEnv, [], fetchFn);
  }

  // 7. id.graph.feed
  if (toolName === "id.graph.feed") {
    const allowed = new Set(["feed", "room", "target", "limit", "before", "after"]);
    if (hasUnknownKeys(args, allowed)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Unexpected argument for id.graph.feed." };
    }
    const feed = args["feed"];
    if (typeof feed !== "string" || !FEED_ENUM.has(feed)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Invalid feed value." };
    }
    if (args["before"] !== undefined && args["after"] !== undefined) {
      return { ok: false, status: 400, error: "invalid_args", message: "before and after are mutually exclusive." };
    }
    if (args["room"] !== undefined && feed !== "room") {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: 'room parameter is only valid when feed="room".',
      };
    }
    if (feed === "room") {
      if (typeof args["room"] !== "string" || !ROOM_RE.test(args["room"])) {
        return { ok: false, status: 400, error: "invalid_args", message: 'Valid room is required when feed="room".' };
      }
    }
    if (args["target"] !== undefined && feed !== "target" && feed !== "mine") {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: 'target parameter is only valid when feed="target" or feed="mine".',
      };
    }
    if (
      feed === "target" &&
      (typeof args["target"] !== "string" || !args["target"].trim() || args["target"].length > 256)
    ) {
      return { ok: false, status: 400, error: "invalid_args", message: 'target is required when feed="target".' };
    }

    let origin: string;
    let headers: Record<string, string> = {};
    const secrets: (string | undefined)[] = [adapterEnv.ID_KEY_VAULT_KEK];
    if (feed === "mine") {
      const sess = await requireLaunchpadSession(context.clientId, adapterEnv, fetchFn);
      if (!sess.ok) return sess.result;
      origin = sess.session.origin;
      headers = { cookie: sess.session.cookie, "x-id-viewer": sess.session.public_id };
      secrets.push(sess.session.cookie);
    } else {
      const orig = resolveOriginSafe(adapterEnv);
      if (!orig.ok) return orig.result;
      origin = orig.origin;
    }

    const url = new URL(`${origin}/try/graph/api`);
    url.searchParams.set("feed", feed);
    if (feed === "room") url.searchParams.set("room", String(args["room"]));
    if (typeof args["target"] === "string" && args["target"].trim()) {
      url.searchParams.set("target", args["target"].trim());
    }
    if (args["limit"] !== undefined) {
      if (
        typeof args["limit"] !== "number" ||
        !Number.isInteger(args["limit"]) ||
        args["limit"] < 1 ||
        args["limit"] > MAX_LIMIT
      ) {
        return { ok: false, status: 400, error: "invalid_args", message: "limit must be an integer between 1 and 50." };
      }
      url.searchParams.set("limit", String(args["limit"]));
    }
    if (args["before"] !== undefined) {
      if (typeof args["before"] !== "number" || !Number.isSafeInteger(args["before"]) || args["before"] < 1) {
        return { ok: false, status: 400, error: "invalid_args", message: "before must be a positive integer." };
      }
      url.searchParams.set("before", String(args["before"]));
    }
    if (args["after"] !== undefined) {
      if (typeof args["after"] !== "number" || !Number.isSafeInteger(args["after"]) || args["after"] < 0) {
        return { ok: false, status: 400, error: "invalid_args", message: "after must be a non-negative integer." };
      }
      url.searchParams.set("after", String(args["after"]));
    }
    return launchpadJsonRequest(url.href, { method: "GET", headers }, adapterEnv, secrets, fetchFn);
  }

  // 8. id.graph.actions
  if (toolName === "id.graph.actions") {
    const allowed = new Set(["id", "verb", "limit", "before", "after"]);
    if (hasUnknownKeys(args, allowed)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Unexpected argument for id.graph.actions." };
    }
    if (!isCanonicalId(args["id"])) {
      return { ok: false, status: 400, error: "invalid_args", message: "id must be a canonical BLAKE3 ID." };
    }
    if (args["before"] !== undefined && args["after"] !== undefined) {
      return { ok: false, status: 400, error: "invalid_args", message: "before and after are mutually exclusive." };
    }
    const orig = resolveOriginSafe(adapterEnv);
    if (!orig.ok) return orig.result;
    const url = new URL(`${orig.origin}/try/graph/api`);
    url.searchParams.set("actionsFor", args["id"]);
    if (args["verb"] !== undefined) {
      if (typeof args["verb"] !== "string" || !ACTION_VERB_RE.test(args["verb"])) {
        return { ok: false, status: 400, error: "invalid_args", message: "Invalid action verb." };
      }
      url.searchParams.set("verb", args["verb"]);
    }
    if (args["limit"] !== undefined) {
      if (
        typeof args["limit"] !== "number" ||
        !Number.isInteger(args["limit"]) ||
        args["limit"] < 1 ||
        args["limit"] > MAX_LIMIT
      ) {
        return { ok: false, status: 400, error: "invalid_args", message: "limit must be an integer between 1 and 50." };
      }
      url.searchParams.set("limit", String(args["limit"]));
    }
    if (args["before"] !== undefined) {
      if (typeof args["before"] !== "number" || !Number.isSafeInteger(args["before"]) || args["before"] < 1) {
        return { ok: false, status: 400, error: "invalid_args", message: "before must be a positive integer." };
      }
      url.searchParams.set("before", String(args["before"]));
    }
    if (args["after"] !== undefined) {
      if (typeof args["after"] !== "number" || !Number.isSafeInteger(args["after"]) || args["after"] < 0) {
        return { ok: false, status: 400, error: "invalid_args", message: "after must be a non-negative integer." };
      }
      url.searchParams.set("after", String(args["after"]));
    }
    return launchpadJsonRequest(url.href, { method: "GET" }, adapterEnv, [], fetchFn);
  }

  // 9. id.graph.walk (supports auto, nav, and launchpad backends)
  if (toolName === "id.graph.walk") {
    const allowed = new Set(["id", "backend", "direction", "max_depth", "limit", "max_requests", "ops"]);
    if (hasUnknownKeys(args, allowed)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Unexpected argument for id.graph.walk." };
    }
    const rawId = args["id"];
    if (typeof rawId !== "string" || !rawId.trim() || rawId.length > MAX_ID_LENGTH) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "id must be a non-empty string (<= 128 chars).",
      };
    }
    const rootId = rawId.trim();
    const backendReq = args["backend"] === undefined ? "auto" : args["backend"];
    if (backendReq !== "auto" && backendReq !== "nav" && backendReq !== "launchpad") {
      return { ok: false, status: 400, error: "invalid_args", message: "backend must be auto, nav, or launchpad." };
    }
    const direction = args["direction"] === undefined ? "both" : args["direction"];
    if (typeof direction !== "string" || !DIRECTION_ENUM.has(direction)) {
      return { ok: false, status: 400, error: "invalid_args", message: "direction must be in, out, or both." };
    }
    const maxDepth = args["max_depth"] === undefined ? 2 : args["max_depth"];
    if (typeof maxDepth !== "number" || !Number.isInteger(maxDepth) || maxDepth < 1 || maxDepth > 4) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "max_depth must be an integer between 1 and 4.",
      };
    }
    const limit = args["limit"] === undefined ? 20 : args["limit"];
    if (typeof limit !== "number" || !Number.isInteger(limit) || limit < 1 || limit > MAX_LIMIT) {
      return { ok: false, status: 400, error: "invalid_args", message: "limit must be an integer between 1 and 50." };
    }
    const maxRequests = args["max_requests"] === undefined ? 8 : args["max_requests"];
    if (typeof maxRequests !== "number" || !Number.isInteger(maxRequests) || maxRequests < 1 || maxRequests > 12) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "max_requests must be an integer between 1 and 12.",
      };
    }

    let requestedOps: string[] | undefined;
    if (args["ops"] !== undefined) {
      if (
        !Array.isArray(args["ops"]) ||
        args["ops"].length === 0 ||
        args["ops"].length > 4 ||
        !args["ops"].every((op) => typeof op === "string" && WALK_NAV_OP_SET.has(op))
      ) {
        return {
          ok: false,
          status: 400,
          error: "invalid_args",
          message: "ops must be a non-empty array of valid id.nav read ops.",
        };
      }
      requestedOps = [...new Set(args["ops"] as string[])];
    }

    const hasNavAuth = context.idNavAuthorized === true && context.grantedScopes.has(ID_SCOPES.NAV_READ);
    const navConfigured = isIdNavConfigured(adapterEnv);

    let chosenBackend: "nav" | "launchpad";
    if (backendReq === "nav") {
      if (!hasNavAuth) {
        return {
          ok: false,
          status: 403,
          error: "forbidden_capability",
          message:
            'id.graph.walk with backend="nav" requires verified id.nav owner grant, scope id:nav:read, and exact id.nav capability.',
        };
      }
      if (!navConfigured) {
        return {
          ok: false,
          status: 503,
          error: "id_nav_unconfigured",
          message: "id-nav executor is not configured.",
        };
      }
      chosenBackend = "nav";
    } else if (backendReq === "launchpad") {
      if (requestedOps) {
        return {
          ok: false,
          status: 400,
          error: "invalid_args",
          message: 'ops is only supported when using the "nav" backend.',
        };
      }
      chosenBackend = "launchpad";
    } else {
      // backend === "auto"
      if (hasNavAuth && navConfigured) {
        chosenBackend = "nav";
      } else {
        if (requestedOps) {
          return {
            ok: false,
            status: hasNavAuth ? 503 : 403,
            error: hasNavAuth ? "id_nav_unconfigured" : "forbidden_capability",
            message: hasNavAuth
              ? "id.graph.walk with explicit nav ops requires id-nav to be configured."
              : "id.graph.walk with explicit nav ops requires verified id.nav owner grant, scope id:nav:read, and exact id.nav capability.",
          };
        }
        chosenBackend = "launchpad";
      }
    }

    if (chosenBackend === "nav") {
      if (!hasNavAuth) {
        return {
          ok: false,
          status: 403,
          error: "forbidden_capability",
          message: "id.graph.walk (nav) requires verified id.nav authorization.",
        };
      }
      const navGrant: IdNavPrivateGrant = {
        ownerVerified: context.ownerVerified,
        scopes: [...context.grantedScopes],
        capabilities: [ID_NAV_TOOL],
      };
      const defaultOps =
        direction === "out" ? ["neighbors"] : direction === "in" ? ["backlinks"] : ["neighbors", "backlinks"];
      const rootOps = requestedOps ?? defaultOps;
      const expandOps = rootOps.filter((op) => op === "neighbors" || op === "backlinks");
      const visited = new Set<string>([rootId]);
      const nodes = new Set<string>([rootId]);
      const edges = new Map<string, unknown>();
      const opsResults: Array<{ id: string; op: string; depth: number; data: unknown }> = [];
      const queue: Array<{ id: string; depth: number }> = [{ id: rootId, depth: 0 }];
      let requestsMade = 0;
      let truncated = false;

      while (queue.length > 0) {
        const current = queue.shift()!;
        const opsToRun = current.depth === 0 ? rootOps : expandOps;
        for (const op of opsToRun) {
          if (requestsMade >= maxRequests) {
            truncated = true;
            break;
          }
          requestsMade += 1;
          const res = await callIdNav(navGrant, { op, id: current.id, limit }, adapterEnv, fetchFn);
          if (!res.ok) {
            const status = res.error === "id_nav_unconfigured" ? 503 : res.error === "forbidden_capability" ? 403 : 502;
            return { ok: false, status, error: res.error, message: `id.graph.walk (nav) failed: ${res.error}` };
          }
          opsResults.push({ id: current.id, op, depth: current.depth, data: res.data });
          const discovered = extractNavTargets(res.data, nodes, edges, current.id, op);
          if (current.depth + 1 < maxDepth && (op === "neighbors" || op === "backlinks")) {
            for (const nextId of discovered) {
              if (!visited.has(nextId)) {
                visited.add(nextId);
                queue.push({ id: nextId, depth: current.depth + 1 });
              }
            }
          }
        }
        if (truncated) break;
      }
      if (queue.length > 0) truncated = true;

      return {
        ok: true,
        data: {
          backend: "nav",
          root: rootId,
          direction,
          max_depth: maxDepth,
          nodes: [...nodes],
          edges: [...edges.values()],
          ops_results: opsResults,
          requests_made: requestsMade,
          truncated,
        },
      };
    }

    // Launchpad BFS backend
    if (!isCanonicalId(rootId)) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "Launchpad graph walk requires a canonical BLAKE3 ID.",
      };
    }
    const orig = resolveOriginSafe(adapterEnv);
    if (!orig.ok) return orig.result;

    const visited = new Set<string>([rootId]);
    const nodes = new Set<string>([rootId]);
    const edges = new Map<string, unknown>();
    const queue: Array<{ id: string; depth: number }> = [{ id: rootId, depth: 0 }];
    let requestsMade = 0;
    let truncated = false;

    while (queue.length > 0) {
      if (requestsMade >= maxRequests) {
        truncated = true;
        break;
      }
      const current = queue.shift()!;
      requestsMade += 1;
      const url = new URL(`${orig.origin}/try/graph/api`);
      url.searchParams.set("node", current.id);
      url.searchParams.set("direction", direction);
      url.searchParams.set("limit", String(limit));
      const res = await launchpadJsonRequest(url.href, { method: "GET" }, adapterEnv, [], fetchFn);
      if (!res.ok) return res;

      const items = record(res.data) && Array.isArray(res.data["items"]) ? res.data["items"] : [];
      for (const item of items) {
        if (!record(item)) continue;
        const itemId = typeof item["id"] === "string" ? item["id"] : undefined;
        const obj = record(item["object"]) ? item["object"] : item;
        const fromId = typeof obj["from"] === "string" ? obj["from"] : undefined;
        const toId = typeof obj["to"] === "string" ? obj["to"] : undefined;
        const subjId = typeof obj["subject"] === "string" ? obj["subject"] : undefined;

        const edgeKey = itemId ?? `${fromId ?? ""}:${toId ?? ""}:${String(obj["relation"] ?? "")}`;
        if (edgeKey && !edges.has(edgeKey)) {
          edges.set(edgeKey, item);
        }

        const adjacent = [fromId, toId, subjId].filter((x): x is string => isCanonicalId(x));
        for (const adj of adjacent) {
          nodes.add(adj);
          if (current.depth + 1 < maxDepth && !visited.has(adj)) {
            visited.add(adj);
            queue.push({ id: adj, depth: current.depth + 1 });
          }
        }
      }
    }
    if (queue.length > 0) truncated = true;

    return {
      ok: true,
      data: {
        backend: "launchpad",
        root: rootId,
        direction,
        max_depth: maxDepth,
        nodes: [...nodes],
        edges: [...edges.values()],
        requests_made: requestsMade,
        truncated,
      },
    };
  }

  // 10. id.blob.get (binary-safe, never JSON.parse on raw bytes)
  if (toolName === "id.blob.get") {
    const allowed = new Set(["id", "range", "offset", "length", "max_bytes", "encoding"]);
    if (hasUnknownKeys(args, allowed)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Unexpected argument for id.blob.get." };
    }
    if (!isCanonicalId(args["id"])) {
      return { ok: false, status: 400, error: "invalid_args", message: "id must be a canonical BLAKE3 ID." };
    }
    const hasRange = args["range"] !== undefined;
    const hasOffset = args["offset"] !== undefined;
    const hasLength = args["length"] !== undefined;
    if (hasRange && (hasOffset || hasLength)) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "Choose either range or offset/length (mutually exclusive).",
      };
    }
    if (hasLength && !hasOffset) {
      return { ok: false, status: 400, error: "invalid_args", message: "offset is required when length is specified." };
    }
    const maxBytes = args["max_bytes"] === undefined ? DEFAULT_BLOB_GET_BYTES : args["max_bytes"];
    if (typeof maxBytes !== "number" || !Number.isInteger(maxBytes) || maxBytes < 1 || maxBytes > MAX_BLOB_GET_BYTES) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: `max_bytes must be an integer between 1 and ${MAX_BLOB_GET_BYTES}.`,
      };
    }
    const encoding = args["encoding"] === undefined ? "auto" : args["encoding"];
    if (encoding !== "auto" && encoding !== "utf-8" && encoding !== "base64") {
      return { ok: false, status: 400, error: "invalid_args", message: "encoding must be auto, utf-8, or base64." };
    }

    const orig = resolveOriginSafe(adapterEnv);
    if (!orig.ok) return orig.result;
    const url = new URL(`${orig.origin}/try/graph/api`);
    url.searchParams.set("blob", args["id"]);
    if (hasRange) {
      if (
        typeof args["range"] !== "string" ||
        !args["range"].trim() ||
        args["range"].length > 64 ||
        CONTROL_CHAR_RE.test(args["range"])
      ) {
        return { ok: false, status: 400, error: "invalid_args", message: "range must be a valid byte range string." };
      }
      url.searchParams.set("range", args["range"].trim());
    }
    if (hasOffset) {
      if (typeof args["offset"] !== "number" || !Number.isSafeInteger(args["offset"]) || args["offset"] < 0) {
        return { ok: false, status: 400, error: "invalid_args", message: "offset must be a non-negative integer." };
      }
      url.searchParams.set("offset", String(args["offset"]));
    }
    if (hasLength) {
      if (
        typeof args["length"] !== "number" ||
        !Number.isInteger(args["length"]) ||
        args["length"] < 1 ||
        args["length"] > MAX_BLOB_GET_BYTES
      ) {
        return {
          ok: false,
          status: 400,
          error: "invalid_args",
          message: `length must be an integer between 1 and ${MAX_BLOB_GET_BYTES}.`,
        };
      }
      url.searchParams.set("length", String(args["length"]));
    }

    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), LAUNCHPAD_FETCH_TIMEOUT_MS);
    try {
      const response = await fetchFn(url.href, {
        method: "GET",
        redirect: "manual",
        headers: { accept: "*/*" },
        signal: controller.signal,
      });
      if (response.status >= 300 && response.status < 400) {
        return { ok: false, status: 502, error: "id_unavailable", message: "Unexpected redirect reading blob." };
      }
      if (!response.ok) {
        return {
          ok: false,
          status: response.status >= 400 && response.status < 500 ? response.status : 502,
          error: response.status === 404 ? "not_found" : "id_unavailable",
          message: `Blob fetch returned HTTP ${response.status}.`,
        };
      }
      const bytes = await boundedBytes(response, maxBytes);
      const contentType = response.headers.get("content-type") ?? "application/octet-stream";
      const etag = response.headers.get("etag") ?? undefined;
      const contentRange = response.headers.get("content-range") ?? undefined;

      let outEncoding: "utf-8" | "base64" = "base64";
      let text: string | undefined;
      if (encoding === "utf-8") {
        try {
          text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
          outEncoding = "utf-8";
        } catch {
          return {
            ok: false,
            status: 400,
            error: "invalid_encoding",
            message: "Blob is not valid UTF-8; request encoding='base64' or 'auto'.",
          };
        }
      } else if (encoding === "auto" && isTextMediaType(contentType)) {
        try {
          const decoded = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
          if (!decoded.includes("\u0000")) {
            text = decoded;
            outEncoding = "utf-8";
          }
        } catch {
          outEncoding = "base64";
        }
      }

      return {
        ok: true,
        data: {
          id: args["id"],
          status: response.status,
          content_type: contentType,
          byte_length: bytes.byteLength,
          ...(etag ? { etag } : {}),
          ...(contentRange ? { content_range: contentRange } : {}),
          encoding: outEncoding,
          ...(outEncoding === "utf-8" ? { text } : { base64: bytesToBase64(bytes) }),
        },
      };
    } catch (err) {
      const msg = err instanceof Error ? err.message : "blob read failed";
      return {
        ok: false,
        status: msg === "response too large" ? 413 : 502,
        error: msg === "response too large" ? "payload_too_large" : "id_unavailable",
        message: scrubIdSecrets(`id.blob.get failed: ${msg}`, adapterEnv),
      };
    } finally {
      clearTimeout(timeout);
    }
  }

  // 11. id.publications.list
  if (toolName === "id.publications.list") {
    const allowed = new Set<string>(PUBLICATIONS_LIST_KEYS);
    if (hasUnknownKeys(args, allowed)) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "Unexpected argument for id.publications.list.",
      };
    }
    const orig = resolveOriginSafe(adapterEnv);
    if (!orig.ok) return orig.result;
    const url = new URL(`${orig.origin}/try/store/api`);
    for (const key of PUBLICATIONS_LIST_KEYS) {
      const val = args[key];
      if (val === undefined) continue;
      const maxLen = key === "cursor" ? 8192 : 256;
      if (typeof val !== "string" || val.length > maxLen || CONTROL_CHAR_RE.test(val)) {
        return { ok: false, status: 400, error: "invalid_args", message: `Invalid parameter ${key}.` };
      }
      if (val) url.searchParams.set(key, val);
    }
    return launchpadJsonRequest(url.href, { method: "GET" }, adapterEnv, [], fetchFn);
  }

  // 12. id.apps.catalog
  if (toolName === "id.apps.catalog") {
    const allowed = new Set<string>(APPS_CATALOG_KEYS);
    if (hasUnknownKeys(args, allowed)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Unexpected argument for id.apps.catalog." };
    }
    const orig = resolveOriginSafe(adapterEnv);
    if (!orig.ok) return orig.result;
    const url = new URL(`${orig.origin}/try/store/api`);
    url.searchParams.set("discovery", "1");
    for (const key of APPS_CATALOG_KEYS) {
      const val = args[key];
      if (val === undefined) continue;
      const maxLen = key === "cursor" ? 8192 : 256;
      if (typeof val !== "string" || val.length > maxLen || CONTROL_CHAR_RE.test(val)) {
        return { ok: false, status: 400, error: "invalid_args", message: `Invalid parameter ${key}.` };
      }
      if (val) url.searchParams.set(key, val);
    }
    return launchpadJsonRequest(url.href, { method: "GET" }, adapterEnv, [], fetchFn);
  }

  // 13. id.replays.inventory
  if (toolName === "id.replays.inventory") {
    const allowed = new Set(["cursor", "includeUntrusted"]);
    if (hasUnknownKeys(args, allowed)) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "Unexpected argument for id.replays.inventory.",
      };
    }
    const orig = resolveOriginSafe(adapterEnv);
    if (!orig.ok) return orig.result;
    const url = new URL(`${orig.origin}/try/replay-objects/v1/`);
    if (args["cursor"] !== undefined) {
      if (typeof args["cursor"] !== "string" || !args["cursor"].trim() || args["cursor"].length > 512) {
        return { ok: false, status: 400, error: "invalid_args", message: "cursor must be a non-empty string." };
      }
      url.searchParams.set("cursor", args["cursor"].trim());
    }
    if (args["includeUntrusted"] !== undefined) {
      if (typeof args["includeUntrusted"] !== "boolean") {
        return { ok: false, status: 400, error: "invalid_args", message: "includeUntrusted must be a boolean." };
      }
      if (args["includeUntrusted"]) url.searchParams.set("includeUntrusted", "1");
    }
    return launchpadJsonRequest(url.href, { method: "GET" }, adapterEnv, [], fetchFn);
  }

  // 14. id.identity.verify
  if (toolName === "id.identity.verify") {
    const allowed = new Set(["message", "signature_hex", "signature_b64url", "public_hex", "public_id"]);
    if (hasUnknownKeys(args, allowed)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Unexpected argument for id.identity.verify." };
    }
    const message = args["message"];
    if (typeof message !== "string" || !message || UTF8_ENC.encode(message).byteLength > MAX_SIGN_MESSAGE_BYTES) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "message must be a non-empty UTF-8 string (<= 64 KiB).",
      };
    }
    const hasHex = args["signature_hex"] !== undefined;
    const hasB64 = args["signature_b64url"] !== undefined;
    if (hasHex === hasB64) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "Provide exactly one of signature_hex or signature_b64url.",
      };
    }
    let sigHex: string;
    if (hasHex) {
      if (typeof args["signature_hex"] !== "string" || !SIG_HEX_RE.test(args["signature_hex"])) {
        return { ok: false, status: 400, error: "invalid_args", message: "signature_hex must be 128 hex characters." };
      }
      sigHex = args["signature_hex"].toLowerCase();
    } else {
      if (typeof args["signature_b64url"] !== "string") {
        return { ok: false, status: 400, error: "invalid_args", message: "signature_b64url must be a string." };
      }
      const decoded = decodeBase64UrlToHex64Bytes(args["signature_b64url"]);
      if (!decoded) {
        return {
          ok: false,
          status: 400,
          error: "invalid_args",
          message: "signature_b64url must decode to exactly 64 bytes.",
        };
      }
      sigHex = decoded;
    }

    let publicHex: string | undefined;
    if (args["public_hex"] !== undefined) {
      if (typeof args["public_hex"] !== "string" || !PUBLIC_HEX_RE.test(args["public_hex"])) {
        return { ok: false, status: 400, error: "invalid_args", message: "public_hex must be 64 hex characters." };
      }
      publicHex = args["public_hex"].toLowerCase();
    }
    if (args["public_id"] !== undefined) {
      if (typeof args["public_id"] !== "string" || !PUBLIC_ID_RE.test(args["public_id"])) {
        return { ok: false, status: 400, error: "invalid_args", message: "public_id must match u-<64 lowercase hex>." };
      }
      const fromId = args["public_id"].slice(2);
      if (publicHex && publicHex !== fromId) {
        return { ok: false, status: 400, error: "invalid_args", message: "public_id does not match public_hex." };
      }
      publicHex = fromId;
    }
    if (!publicHex) {
      if (!adapterEnv.OAUTH_KV || !adapterEnv.ID_KEY_VAULT_KEK) {
        return {
          ok: false,
          status: 503,
          error: "id_vault_unconfigured",
          message:
            "Verifying against caller identity requires OAUTH_KV and ID_KEY_VAULT_KEK (or supply public_hex/public_id).",
        };
      }
      try {
        const identity = await getOrCreateClientIdentity(context.clientId, adapterEnv);
        publicHex = identity.public_hex;
      } catch (err) {
        if (err instanceof IdKeyVaultError) {
          return { ok: false, status: err.status, error: err.code, message: err.message };
        }
        return { ok: false, status: 502, error: "id_unavailable", message: "Failed to resolve caller public key." };
      }
    }

    const valid = await verifyEd25519Signature(publicHex, message, sigHex);
    return {
      ok: true,
      data: {
        valid,
        public_id: `u-${publicHex}`,
        public_hex: publicHex,
        algorithm: "Ed25519",
      },
    };
  }

  // 15. id.identity.sign (id:write)
  if (toolName === "id.identity.sign") {
    const allowed = new Set(["message"]);
    if (hasUnknownKeys(args, allowed)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Unexpected argument for id.identity.sign." };
    }
    const message = args["message"];
    if (typeof message !== "string" || !message || UTF8_ENC.encode(message).byteLength > MAX_SIGN_MESSAGE_BYTES) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "message must be a non-empty UTF-8 string (<= 64 KiB).",
      };
    }
    if (!adapterEnv.OAUTH_KV || !adapterEnv.ID_KEY_VAULT_KEK) {
      return {
        ok: false,
        status: 503,
        error: "id_vault_unconfigured",
        message: "id.identity.sign requires OAUTH_KV and ID_KEY_VAULT_KEK.",
      };
    }
    try {
      await getOrCreateClientIdentity(context.clientId, adapterEnv);
      const signed = await signLaunchpadChallenge(context.clientId, message, adapterEnv);
      return {
        ok: true,
        data: {
          public_id: signed.public_id,
          public_hex: signed.public_hex,
          signature_hex: signed.signature_hex,
          signature_b64url: signed.signature_b64url,
          algorithm: "Ed25519",
        },
      };
    } catch (err) {
      if (err instanceof IdKeyVaultError) {
        return { ok: false, status: err.status, error: err.code, message: err.message };
      }
      return { ok: false, status: 502, error: "id_unavailable", message: "Failed to sign message." };
    }
  }

  // 16. id.graph.publish (id:write)
  if (toolName === "id.graph.publish") {
    const allowed = new Set([
      "room",
      "text",
      "nonce",
      "replyTo",
      "target",
      "category",
      "quote",
      "verb",
      "refs",
      "details",
      "pack_base64",
    ]);
    if (hasUnknownKeys(args, allowed)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Unexpected argument for id.graph.publish." };
    }
    const isPack = args["pack_base64"] !== undefined;
    if (isPack) {
      if (args["text"] !== undefined || args["verb"] !== undefined || args["refs"] !== undefined) {
        return {
          ok: false,
          status: 400,
          error: "invalid_args",
          message: "pack_base64 cannot be combined with JSON post fields.",
        };
      }
      if (args["room"] !== undefined && args["room"] !== "connections") {
        return {
          ok: false,
          status: 400,
          error: "invalid_args",
          message: 'Binary graph packs must use room="connections".',
        };
      }
      if (typeof args["pack_base64"] !== "string") {
        return { ok: false, status: 400, error: "invalid_args", message: "pack_base64 must be a base64 string." };
      }
      const packBytes = decodeBase64Strict(args["pack_base64"], MAX_BLOB_PUT_BYTES);
      if (!packBytes) {
        return {
          ok: false,
          status: 400,
          error: "invalid_args",
          message: "pack_base64 must be valid base64 (<= 1 MiB).",
        };
      }
      try {
        unpackGraphMetadata(packBytes);
      } catch (err) {
        return {
          ok: false,
          status: 400,
          error: "invalid_args",
          message: `Invalid canonical graph pack: ${err instanceof Error ? err.message : "malformed"}`,
        };
      }
      const sess = await requireLaunchpadSession(context.clientId, adapterEnv, fetchFn);
      if (!sess.ok) return sess.result;
      return launchpadJsonRequest(
        `${sess.session.origin}/try/graph/api?room=connections`,
        {
          method: "POST",
          headers: {
            origin: sess.session.origin,
            cookie: sess.session.cookie,
            "x-id-viewer": sess.session.public_id,
            "content-type": "application/octet-stream",
            "content-length": String(packBytes.byteLength),
          },
          body: packBytes,
        },
        adapterEnv,
        [sess.session.cookie],
        fetchFn,
      );
    }

    // JSON post/action mode
    const room = args["room"];
    const text = args["text"];
    if (typeof room !== "string" || !ROOM_RE.test(room) || room === "connections" || room === "sprites") {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "room must be a valid discussion room name (not connections or sprites).",
      };
    }
    if (typeof text !== "string" || !text.trim() || UTF8_ENC.encode(text).byteLength > 32_768) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "text must be non-empty UTF-8 (<= 32 KiB).",
      };
    }
    let nonce: string;
    if (args["nonce"] !== undefined) {
      if (typeof args["nonce"] !== "string" || !NONCE_RE.test(args["nonce"])) {
        return { ok: false, status: 400, error: "invalid_args", message: "nonce must match [a-zA-Z0-9_-]{12,80}." };
      }
      nonce = args["nonce"];
    } else {
      nonce = generateNonce();
    }
    if (args["replyTo"] !== undefined && !isCanonicalId(args["replyTo"])) {
      return { ok: false, status: 400, error: "invalid_args", message: "replyTo must be a canonical BLAKE3 ID." };
    }
    if (args["quote"] !== undefined && !isCanonicalId(args["quote"])) {
      return { ok: false, status: 400, error: "invalid_args", message: "quote must be a canonical BLAKE3 ID." };
    }
    if (args["refs"] !== undefined) {
      if (
        !Array.isArray(args["refs"]) ||
        args["refs"].length > 8 ||
        !args["refs"].every((r) => isCanonicalId(r)) ||
        new Set(args["refs"]).size !== args["refs"].length
      ) {
        return {
          ok: false,
          status: 400,
          error: "invalid_args",
          message: "refs must be up to 8 distinct canonical BLAKE3 IDs.",
        };
      }
    }
    if (args["verb"] !== undefined) {
      if (typeof args["verb"] !== "string" || !ACTION_VERB_RE.test(args["verb"])) {
        return { ok: false, status: 400, error: "invalid_args", message: "Invalid action verb." };
      }
    }
    if (args["target"] !== undefined) {
      if (
        typeof args["target"] !== "string" ||
        !args["target"].trim() ||
        args["target"].length > 256 ||
        CONTROL_CHAR_RE.test(args["target"])
      ) {
        return {
          ok: false,
          status: 400,
          error: "invalid_args",
          message: "target must be a non-empty printable string (<= 256 chars).",
        };
      }
    }
    if (args["category"] !== undefined) {
      if (
        typeof args["category"] !== "string" ||
        !args["category"].trim() ||
        args["category"].length > 64 ||
        CONTROL_CHAR_RE.test(args["category"])
      ) {
        return {
          ok: false,
          status: 400,
          error: "invalid_args",
          message: "category must be a non-empty printable string (<= 64 chars).",
        };
      }
    }
    if (args["details"] !== undefined && typeof args["details"] !== "boolean") {
      return { ok: false, status: 400, error: "invalid_args", message: "details must be a boolean." };
    }

    const sess = await requireLaunchpadSession(context.clientId, adapterEnv, fetchFn);
    if (!sess.ok) return sess.result;

    const payload: Record<string, unknown> = {
      room,
      text,
      nonce,
      viewer: sess.session.public_id,
      ...(args["replyTo"] !== undefined ? { replyTo: args["replyTo"] } : {}),
      ...(args["target"] !== undefined ? { target: args["target"] } : {}),
      ...(args["category"] !== undefined ? { category: args["category"] } : {}),
      ...(args["quote"] !== undefined ? { quote: args["quote"] } : {}),
      ...(typeof args["verb"] === "string" ? { verb: args["verb"] } : {}),
      ...(Array.isArray(args["refs"]) ? { refs: args["refs"] } : {}),
    };
    const bodyStr = JSON.stringify(payload);
    const bodyBytes = UTF8_ENC.encode(bodyStr);
    const postUrl = new URL(`${sess.session.origin}/try/graph/api`);
    if (args["details"] === true) postUrl.searchParams.set("details", "1");

    return launchpadJsonRequest(
      postUrl.href,
      {
        method: "POST",
        headers: {
          origin: sess.session.origin,
          cookie: sess.session.cookie,
          "x-id-viewer": sess.session.public_id,
          "content-type": "application/json",
          "content-length": String(bodyBytes.byteLength),
        },
        body: bodyBytes,
      },
      adapterEnv,
      [sess.session.cookie],
      fetchFn,
    );
  }

  // 17. id.graph.link (id:write) — fetches descriptors, builds canonical id.graph-pack/v1|v2, POSTs binary
  if (toolName === "id.graph.link") {
    const allowed = new Set(["from", "to", "relation", "note", "undirected"]);
    if (hasUnknownKeys(args, allowed)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Unexpected argument for id.graph.link." };
    }
    const fromId = args["from"];
    const toId = args["to"];
    const relation = args["relation"];
    const note = args["note"] === undefined ? "" : args["note"];
    const undirected = args["undirected"] === undefined ? false : args["undirected"];
    if (!isCanonicalId(fromId) || !isCanonicalId(toId)) {
      return { ok: false, status: 400, error: "invalid_args", message: "from and to must be canonical BLAKE3 IDs." };
    }
    if (typeof relation !== "string" || !relation.trim() || relation.length > 128) {
      return { ok: false, status: 400, error: "invalid_args", message: "relation must be 1..128 characters." };
    }
    if (typeof note !== "string" || note.length > 4096) {
      return { ok: false, status: 400, error: "invalid_args", message: "note must be a string up to 4096 characters." };
    }
    if (typeof undirected !== "boolean") {
      return { ok: false, status: 400, error: "invalid_args", message: "undirected must be a boolean." };
    }

    const sess = await requireLaunchpadSession(context.clientId, adapterEnv, fetchFn);
    if (!sess.ok) return sess.result;
    const secrets = [sess.session.cookie, adapterEnv.ID_KEY_VAULT_KEK];

    const fetchDescriptor = async (
      targetId: string,
    ): Promise<{ ok: true; obj: unknown } | { ok: false; result: AdapterCallResult }> => {
      const url = new URL(`${sess.session.origin}/try/graph/api`);
      url.searchParams.set("id", targetId);
      const res = await launchpadJsonRequest(
        url.href,
        { method: "GET", headers: { cookie: sess.session.cookie, "x-id-viewer": sess.session.public_id } },
        adapterEnv,
        secrets,
        fetchFn,
      );
      if (!res.ok) return { ok: false, result: res };
      const descriptorObj = record(res.data) ? res.data["object"] : undefined;
      if (!record(descriptorObj)) {
        return {
          ok: false,
          result: {
            ok: false,
            status: 502,
            error: "id_unavailable",
            message: `Upstream object ${targetId} did not include a canonical descriptor.`,
          },
        };
      }
      return { ok: true, obj: descriptorObj };
    };

    const fromRes = await fetchDescriptor(fromId);
    if (!fromRes.ok) return fromRes.result;
    const toRes = fromId === toId ? fromRes : await fetchDescriptor(toId);
    if (!toRes.ok) return toRes.result;

    let packed;
    try {
      packed = buildCanonicalLinkPack({
        fromId,
        fromObj: fromRes.obj,
        toId,
        toObj: toRes.obj,
        relation,
        note,
        undirected,
      });
    } catch (err) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: `Failed to construct canonical link pack: ${err instanceof Error ? err.message : "invalid descriptor"}`,
      };
    }

    const postRes = await launchpadJsonRequest(
      `${sess.session.origin}/try/graph/api?room=connections`,
      {
        method: "POST",
        headers: {
          origin: sess.session.origin,
          cookie: sess.session.cookie,
          "x-id-viewer": sess.session.public_id,
          "content-type": "application/octet-stream",
          "content-length": String(packed.bytes.byteLength),
        },
        body: packed.bytes,
      },
      adapterEnv,
      secrets,
      fetchFn,
    );
    if (!postRes.ok) return postRes;
    const upstreamId =
      record(postRes.data) && typeof postRes.data["id"] === "string" ? postRes.data["id"] : packed.rootId;
    return {
      ok: true,
      data: {
        id: upstreamId,
        pack_id: packed.rootId,
        link_id: packed.linkId,
        version: packed.version,
        from: packed.from,
        to: packed.to,
        relation: packed.relation,
        note: packed.note,
        undirected: packed.undirected,
        upstream: postRes.data,
      },
    };
  }

  // 18. id.blob.put (id:write) — 3-step upload=init -> upload=part -> upload=complete
  if (toolName === "id.blob.put") {
    const allowed = new Set(["content_base64", "text", "media_type", "label", "room", "chunk_bytes"]);
    if (hasUnknownKeys(args, allowed)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Unexpected argument for id.blob.put." };
    }
    const hasBase64 = args["content_base64"] !== undefined;
    const hasText = args["text"] !== undefined;
    if (hasBase64 === hasText) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "Provide exactly one of content_base64 or text.",
      };
    }
    let bytes: Uint8Array;
    if (hasBase64) {
      if (typeof args["content_base64"] !== "string") {
        return { ok: false, status: 400, error: "invalid_args", message: "content_base64 must be a string." };
      }
      if (args["content_base64"] === "") {
        bytes = new Uint8Array(0);
      } else {
        const decoded = decodeBase64Strict(args["content_base64"], MAX_BLOB_PUT_BYTES);
        if (!decoded) {
          return {
            ok: false,
            status: 400,
            error: "invalid_args",
            message: "content_base64 must be valid base64 (<= 1 MiB).",
          };
        }
        bytes = decoded;
      }
    } else {
      if (typeof args["text"] !== "string") {
        return { ok: false, status: 400, error: "invalid_args", message: "text must be a string." };
      }
      bytes = UTF8_ENC.encode(args["text"]);
      if (bytes.byteLength > MAX_BLOB_PUT_BYTES) {
        return { ok: false, status: 400, error: "invalid_args", message: "text exceeds 1 MiB limit." };
      }
    }

    const room = args["room"] === undefined ? "connections" : args["room"];
    if (typeof room !== "string" || !ROOM_RE.test(room) || room === "sprites") {
      return { ok: false, status: 400, error: "invalid_args", message: "Invalid room for id.blob.put." };
    }
    const mediaType =
      args["media_type"] === undefined
        ? hasText
          ? "text/plain; charset=utf-8"
          : "application/octet-stream"
        : args["media_type"];
    if (
      typeof mediaType !== "string" ||
      !mediaType.trim() ||
      mediaType.length > 128 ||
      CONTROL_CHAR_RE.test(mediaType)
    ) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "media_type must be 1..128 printable characters.",
      };
    }
    const label = args["label"] === undefined ? "id.blob/v1" : args["label"];
    if (typeof label !== "string" || !label.trim() || label.length > 256 || CONTROL_CHAR_RE.test(label)) {
      return { ok: false, status: 400, error: "invalid_args", message: "label must be 1..256 printable characters." };
    }
    const requestedChunkBytes = args["chunk_bytes"] === undefined ? DEFAULT_UPLOAD_CHUNK_BYTES : args["chunk_bytes"];
    if (
      typeof requestedChunkBytes !== "number" ||
      !Number.isInteger(requestedChunkBytes) ||
      requestedChunkBytes < 1024 ||
      requestedChunkBytes > MAX_BLOB_PUT_BYTES
    ) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "chunk_bytes must be an integer between 1024 and 1048576.",
      };
    }

    const sess = await requireLaunchpadSession(context.clientId, adapterEnv, fetchFn);
    if (!sess.ok) return sess.result;
    const secrets = [sess.session.cookie];
    // Launchpad graph.mjs:2989 rejects expectedHash when Math.ceil(totalSize / chunkBytes) > 64.
    const estimatedParts = Math.ceil(bytes.byteLength / requestedChunkBytes);
    const expectedHash = estimatedParts <= 64 ? graphDigest(bytes) : undefined;

    // Step 1: upload=init
    const initPayloadBytes = UTF8_ENC.encode(
      JSON.stringify({
        totalSize: bytes.byteLength,
        chunkBytes: requestedChunkBytes,
        room,
        ...(expectedHash !== undefined ? { expectedHash } : {}),
        mediaType: mediaType.trim(),
        label: label.trim(),
      }),
    );
    const initRes = await launchpadJsonRequest(
      `${sess.session.origin}/try/graph/api?upload=init&room=${encodeURIComponent(room)}`,
      {
        method: "POST",
        headers: {
          origin: sess.session.origin,
          cookie: sess.session.cookie,
          "x-id-viewer": sess.session.public_id,
          "content-type": "application/json",
          "content-length": String(initPayloadBytes.byteLength),
        },
        body: initPayloadBytes,
      },
      adapterEnv,
      secrets,
      fetchFn,
    );
    if (!initRes.ok) return initRes;
    const uploadId =
      record(initRes.data) && typeof initRes.data["uploadId"] === "string" ? initRes.data["uploadId"] : "";
    const effectiveChunkBytes =
      record(initRes.data) && typeof initRes.data["chunkBytes"] === "number" && initRes.data["chunkBytes"] >= 1024
        ? initRes.data["chunkBytes"]
        : requestedChunkBytes;
    if (!uploadId) {
      return { ok: false, status: 502, error: "id_unavailable", message: "Upload init did not return an uploadId." };
    }

    // Step 2: upload=part
    const partCount = bytes.byteLength === 0 ? 1 : Math.ceil(bytes.byteLength / effectiveChunkBytes);
    for (let partIdx = 0; partIdx < partCount; partIdx += 1) {
      const start = partIdx * effectiveChunkBytes;
      const end = Math.min(start + effectiveChunkBytes, bytes.byteLength);
      const slice = bytes.subarray(start, end);
      const partUrl =
        `${sess.session.origin}/try/graph/api?upload=part` +
        `&id=${encodeURIComponent(uploadId)}` +
        `&part=${partIdx}` +
        `&room=${encodeURIComponent(room)}`;
      const partRes = await launchpadJsonRequest(
        partUrl,
        {
          method: "POST",
          headers: {
            origin: sess.session.origin,
            cookie: sess.session.cookie,
            "x-id-viewer": sess.session.public_id,
            "content-type": "application/octet-stream",
            "content-length": String(slice.byteLength),
          },
          body: slice,
        },
        adapterEnv,
        secrets,
        fetchFn,
      );
      if (!partRes.ok) return partRes;
    }

    // Step 3: upload=complete
    const completeUrl =
      `${sess.session.origin}/try/graph/api?upload=complete` +
      `&id=${encodeURIComponent(uploadId)}` +
      `&room=${encodeURIComponent(room)}`;
    return launchpadJsonRequest(
      completeUrl,
      {
        method: "POST",
        headers: {
          origin: sess.session.origin,
          cookie: sess.session.cookie,
          "x-id-viewer": sess.session.public_id,
          "content-length": "0",
        },
      },
      adapterEnv,
      secrets,
      fetchFn,
    );
  }

  // 19. id.publications.publish (id:write)
  if (toolName === "id.publications.publish") {
    const allowed = new Set([
      "listing",
      "filename",
      "base64",
      "sourceFiles",
      "sourceEntry",
      "licenseFiles",
      "spdx",
      "spdxIds",
      "repo",
      "githubRepo",
      "dtRepo",
      "commit",
    ]);
    if (hasUnknownKeys(args, allowed)) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "Unexpected argument for id.publications.publish.",
      };
    }
    if (!record(args["listing"])) {
      return { ok: false, status: 400, error: "invalid_args", message: "listing must be a JSON object." };
    }
    const filename = args["filename"];
    if (
      typeof filename !== "string" ||
      !filename.trim() ||
      filename.length > 180 ||
      /[/\\\x00-\x1f\x7f]/u.test(filename) ||
      /^\.+$/u.test(filename.trim())
    ) {
      return { ok: false, status: 400, error: "invalid_args", message: "Invalid filename." };
    }
    const hasBase64 = typeof args["base64"] === "string" && args["base64"].length > 0;
    const hasSourceFiles = Array.isArray(args["sourceFiles"]) && args["sourceFiles"].length > 0;
    if (!hasBase64 && !hasSourceFiles) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "Provide base64 package content or non-empty sourceFiles.",
      };
    }
    if (hasBase64 && !decodeBase64Strict(args["base64"] as string, MAX_BLOB_PUT_BYTES)) {
      return { ok: false, status: 400, error: "invalid_args", message: "base64 must decode to <= 1 MiB." };
    }

    const sess = await requireLaunchpadSession(context.clientId, adapterEnv, fetchFn);
    if (!sess.ok) return sess.result;

    const payloadBytes = UTF8_ENC.encode(JSON.stringify({ op: "publish", ...args }));
    return launchpadJsonRequest(
      `${sess.session.origin}/try/store/api`,
      {
        method: "POST",
        headers: {
          origin: sess.session.origin,
          cookie: sess.session.cookie,
          "content-type": "application/json",
          "content-length": String(payloadBytes.byteLength),
        },
        body: payloadBytes,
      },
      adapterEnv,
      [sess.session.cookie],
      fetchFn,
    );
  }

  // 20. id.circles.create (id:write)
  if (toolName === "id.circles.create") {
    const allowed = new Set(["name"]);
    if (hasUnknownKeys(args, allowed)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Unexpected argument for id.circles.create." };
    }
    const name = args["name"];
    if (typeof name !== "string" || !name.trim() || [...name.trim()].length > 80 || CONTROL_CHAR_RE.test(name)) {
      return { ok: false, status: 400, error: "invalid_args", message: "name must be 1..80 printable characters." };
    }
    const sess = await requireLaunchpadSession(context.clientId, adapterEnv, fetchFn);
    if (!sess.ok) return sess.result;

    const bodyBytes = UTF8_ENC.encode(
      JSON.stringify({ op: "create", viewer: sess.session.public_id, name: name.trim() }),
    );
    return launchpadJsonRequest(
      `${sess.session.origin}/try/community/circles`,
      {
        method: "POST",
        headers: {
          origin: sess.session.origin,
          cookie: sess.session.cookie,
          "content-type": "application/json",
          "content-length": String(bodyBytes.byteLength),
        },
        body: bodyBytes,
      },
      adapterEnv,
      [sess.session.cookie],
      fetchFn,
    );
  }

  // 21. id.circles.post (id:write)
  if (toolName === "id.circles.post") {
    const allowed = new Set(["circle", "text", "nonce", "target", "category", "replyTo", "quote", "image"]);
    if (hasUnknownKeys(args, allowed)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Unexpected argument for id.circles.post." };
    }
    const circle = args["circle"];
    const text = args["text"];
    if (typeof circle !== "string" || !UUID_V4_RE.test(circle)) {
      return { ok: false, status: 400, error: "invalid_args", message: "circle must be a valid lowercase UUIDv4." };
    }
    if (typeof text !== "string" || !text.trim() || UTF8_ENC.encode(text).byteLength > 8192) {
      return { ok: false, status: 400, error: "invalid_args", message: "text must be non-empty UTF-8 (<= 8 KiB)." };
    }
    let nonce: string;
    if (args["nonce"] !== undefined) {
      if (typeof args["nonce"] !== "string" || !UUID_V4_RE.test(args["nonce"])) {
        return { ok: false, status: 400, error: "invalid_args", message: "nonce must be a valid lowercase UUIDv4." };
      }
      nonce = args["nonce"];
    } else {
      nonce = crypto.randomUUID().toLowerCase();
    }
    if (args["target"] !== undefined) {
      if (
        typeof args["target"] !== "string" ||
        !args["target"].trim() ||
        args["target"].length > 256 ||
        CONTROL_CHAR_RE.test(args["target"])
      ) {
        return {
          ok: false,
          status: 400,
          error: "invalid_args",
          message: "target must be a non-empty printable string (<= 256 chars).",
        };
      }
    }
    if (args["category"] !== undefined) {
      if (
        typeof args["category"] !== "string" ||
        !args["category"].trim() ||
        args["category"].length > 64 ||
        CONTROL_CHAR_RE.test(args["category"])
      ) {
        return {
          ok: false,
          status: 400,
          error: "invalid_args",
          message: "category must be a non-empty printable string (<= 64 chars).",
        };
      }
    }
    if (args["replyTo"] !== undefined && (typeof args["replyTo"] !== "string" || !UUID_V4_RE.test(args["replyTo"]))) {
      return { ok: false, status: 400, error: "invalid_args", message: "replyTo must be a valid lowercase UUIDv4." };
    }
    if (args["quote"] !== undefined && (typeof args["quote"] !== "string" || !UUID_V4_RE.test(args["quote"]))) {
      return { ok: false, status: 400, error: "invalid_args", message: "quote must be a valid lowercase UUIDv4." };
    }
    if (args["image"] !== undefined && (typeof args["image"] !== "string" || !UUID_V4_RE.test(args["image"]))) {
      return { ok: false, status: 400, error: "invalid_args", message: "image must be a valid lowercase UUIDv4." };
    }

    const sess = await requireLaunchpadSession(context.clientId, adapterEnv, fetchFn);
    if (!sess.ok) return sess.result;

    const payload: Record<string, unknown> = {
      op: "post",
      viewer: sess.session.public_id,
      circle,
      text,
      nonce,
      ...(args["target"] !== undefined ? { target: args["target"] } : {}),
      ...(args["category"] !== undefined ? { category: args["category"] } : {}),
      ...(args["replyTo"] !== undefined ? { replyTo: args["replyTo"] } : {}),
      ...(args["quote"] !== undefined ? { quote: args["quote"] } : {}),
      ...(args["image"] !== undefined ? { image: args["image"] } : {}),
    };
    const bodyBytes = UTF8_ENC.encode(JSON.stringify(payload));
    return launchpadJsonRequest(
      `${sess.session.origin}/try/community/circles`,
      {
        method: "POST",
        headers: {
          origin: sess.session.origin,
          cookie: sess.session.cookie,
          "content-type": "application/json",
          "content-length": String(bodyBytes.byteLength),
        },
        body: bodyBytes,
      },
      adapterEnv,
      [sess.session.cookie],
      fetchFn,
    );
  }

  // 22. id.circles.membership (id:write)
  if (toolName === "id.circles.membership") {
    const allowed = new Set(["op", "circle", "member"]);
    if (hasUnknownKeys(args, allowed)) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "Unexpected argument for id.circles.membership.",
      };
    }
    const op = args["op"];
    const circle = args["circle"];
    const member = args["member"];
    if (op !== "add" && op !== "remove") {
      return { ok: false, status: 400, error: "invalid_args", message: 'op must be "add" or "remove".' };
    }
    if (typeof circle !== "string" || !UUID_V4_RE.test(circle)) {
      return { ok: false, status: 400, error: "invalid_args", message: "circle must be a valid lowercase UUIDv4." };
    }
    if (typeof member !== "string" || !PUBLIC_ID_RE.test(member)) {
      return { ok: false, status: 400, error: "invalid_args", message: "member must match u-<64 lowercase hex>." };
    }

    const sess = await requireLaunchpadSession(context.clientId, adapterEnv, fetchFn);
    if (!sess.ok) return sess.result;

    const bodyBytes = UTF8_ENC.encode(JSON.stringify({ op, viewer: sess.session.public_id, circle, member }));
    return launchpadJsonRequest(
      `${sess.session.origin}/try/community/circles`,
      {
        method: "POST",
        headers: {
          origin: sess.session.origin,
          cookie: sess.session.cookie,
          "content-type": "application/json",
          "content-length": String(bodyBytes.byteLength),
        },
        body: bodyBytes,
      },
      adapterEnv,
      [sess.session.cookie],
      fetchFn,
    );
  }

  // 23. id.host.exec (id:write AND hosts:exec) -> fleet-hosted host.exec
  if (toolName === ID_HOST_EXEC_TOOL) {
    const allowed = new Set([
      "subcommand",
      "args",
      "host",
      "pool",
      "session_id",
      "cwd",
      "timeout_sec",
      "idempotency_key",
    ]);
    if (hasUnknownKeys(args, allowed)) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "Unexpected argument for id.host.exec (raw shell commands are forbidden; use subcommand + args[]).",
      };
    }
    const subcommand = args["subcommand"];
    if (typeof subcommand !== "string" || !HOST_EXEC_SUBCOMMAND_SET.has(subcommand)) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: `Unsupported id subcommand; expected one of: ${ID_HOST_EXEC_SUBCOMMANDS.join(", ")}.`,
      };
    }
    const cmdArgs: string[] = [];
    if (args["args"] !== undefined) {
      if (!Array.isArray(args["args"]) || args["args"].length > 64) {
        return {
          ok: false,
          status: 400,
          error: "invalid_args",
          message: "args must be an array of at most 64 strings.",
        };
      }
      for (const item of args["args"]) {
        if (typeof item !== "string" || item.length > 1024 || CONTROL_CHAR_RE.test(item)) {
          return {
            ok: false,
            status: 400,
            error: "invalid_args",
            message: "Each entry in args must be a printable string (<= 1024 chars, no NUL or control characters).",
          };
        }
        cmdArgs.push(item);
      }
    }
    const validateOptStr = (
      key: "host" | "pool" | "session_id" | "cwd" | "idempotency_key",
      maxLen: number,
    ): string | undefined | null => {
      const val = args[key];
      if (val === undefined) return undefined;
      if (typeof val !== "string" || !val.trim() || val.length > maxLen || CONTROL_CHAR_RE.test(val)) return null;
      return val.trim();
    };
    const host = validateOptStr("host", 128);
    const pool = validateOptStr("pool", 128);
    const sessionId = validateOptStr("session_id", 128);
    const cwd = validateOptStr("cwd", 512);
    const explicitIdemKey = validateOptStr("idempotency_key", 128);
    if (host === null || pool === null || sessionId === null || cwd === null || explicitIdemKey === null) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "Invalid host, pool, session_id, cwd, or idempotency_key.",
      };
    }
    let timeoutSec: number | undefined;
    if (args["timeout_sec"] !== undefined) {
      if (
        typeof args["timeout_sec"] !== "number" ||
        !Number.isInteger(args["timeout_sec"]) ||
        args["timeout_sec"] < 1 ||
        args["timeout_sec"] > 600
      ) {
        return { ok: false, status: 400, error: "invalid_args", message: "timeout_sec must be an integer 1..600." };
      }
      timeoutSec = args["timeout_sec"];
    }

    const upstream = resolveFleetUpstream(adapterEnv);
    if (!upstream) {
      return {
        ok: false,
        status: 503,
        error: "fleet_hosted_unconfigured",
        message: "id.host.exec requires FLEET_HOSTED_SERVICE_TOKEN and FLEET_HOSTED/FLEET_HOSTED_BASE.",
      };
    }

    const quotedCommand = ["id", shellSingleQuote(subcommand), ...cmdArgs.map(shellSingleQuote)].join(" ");
    const idempotencyKey = explicitIdemKey ?? `id-host-exec-${crypto.randomUUID()}`;
    const execArgs = {
      command: quotedCommand,
      ...(host ? { host } : {}),
      ...(pool ? { pool } : {}),
      ...(sessionId ? { session_id: sessionId } : {}),
      ...(cwd ? { cwd } : {}),
      ...(timeoutSec !== undefined ? { timeout_sec: timeoutSec } : {}),
    };
    const fleetBody = {
      name: "host.exec",
      arguments: execArgs,
      tool: "host.exec",
      args: execArgs,
      idempotency_key: idempotencyKey,
      caller: {
        agent_id: context.clientId,
        seat: context.clientId,
        scopes: [...context.grantedScopes],
        repos: [],
        capabilities: ["host.exec", ID_HOST_EXEC_TOOL],
        ...(context.issuer ? { oidc_issuer: context.issuer } : {}),
        ...(context.oidcClaims ? { oidc_claims: context.oidcClaims } : {}),
      },
    };
    const executeFleetFetch: FetchFn = adapterEnv.FLEET_HOSTED ? (url, init) => upstream.fetcher(url, init) : fetchFn;

    return launchpadJsonRequest(
      `${upstream.baseUrl}/v1/mcp/tools/call`,
      {
        method: "POST",
        headers: {
          "content-type": "application/json",
          accept: "application/json",
          authorization: `Bearer ${upstream.serviceToken}`,
        },
        body: JSON.stringify(fleetBody),
      },
      adapterEnv,
      [upstream.serviceToken],
      executeFleetFetch,
      HOST_EXEC_FETCH_TIMEOUT_MS,
    );
  }

  return { ok: false, status: 404, error: "unknown_tool", message: `Unknown ID tool: ${toolName}` };
}
