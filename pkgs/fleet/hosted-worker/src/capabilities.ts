// The hosted capabilities document (#12583): the native
// `fleet capabilities` JSON shape (pkgs/fleet/crates/fleet/src/main.rs
// print_capabilities, registry pkgs/fleet/crates/fleet-registry) with
// the hosted door's values, so a caller can feature-detect the hosted
// door with the same code it uses on the native one.
//
// Mirrored fields keep native semantics:
//   build        — identity of THIS door: name fleet-hosted.
//   capabilities — capability ids usable at this door today.
//   compiled_capabilities — capability ids compiled into this build.
//   domains[]    — the native registry domains (name / summary /
//                  aliases / capabilities verbatim from fleet-registry),
//                  each with available + state in the native vocabulary
//                  (available | not-in-build | narrowed-by-name |
//                  disabled-by-config).
// Hosted additions (additive only):
//   domains[].hosted — the design §2 disposition for the domain.
//   domains[].filling_issue — the C issue that lands the door, when one
//                  owns it.
//   doors[]      — the component-C front doors of design §3.1 and their
//                  skeleton state.
//
// Truth, kept current per door: the route modules for the hosted
// doors are compiled in; a domain reports available only when its
// filling issue has landed the business logic. The stamping create
// path (#12585) made the hosted-transformed `gh` domain available,
// the query door (#12587) is live over the same domain, the
// queue door (#12589) made the `queue` domain available, and the
// ingestion door (#12590) and the sync door (#12591) are live —
// every component-C door has landed, and the document says so.
// The bridge door (#14373) then wired the `bridge` domain to the
// message bridge over its service binding, with the PM stack's own
// credential: the PM service API and the console's edge share that
// one send path, and the domain reports available for it.
// The secrets door (#17180) then gave the `secrets` domain its
// hosted front door: by-name lookups from the Cloudflare-side
// store the sync path keeps current, behind the door's own
// service-token scope. The native chain wiring that consults the
// door (local broker -> Cloudflare door -> laptop broker) is the
// sibling slice #17181.
// The ingestion door then gained its backfill + divergence surface
// (#14312, the #9074 remainder): recorded backfill runs and the
// body-vs-DB divergence report ride the same door, so the door's
// route list names them while its filling issue stays #12590.

import { SERVICE_NAME, type HostedConfig } from "./config.ts";

export interface HostedDoor {
  id: string;
  routes: string[];
  fillingIssue: string;
  /** "live" once the filling issue landed the door's logic. */
  state?: "live" | "stub";
}

export const HOSTED_DOORS: HostedDoor[] = [
  { id: "stamping", routes: ["POST /v1/stamps"], fillingIssue: "#12585", state: "live" },
  { id: "query", routes: ["GET /v1/query", "POST /v1/query"], fillingIssue: "#12587", state: "live" },
  {
    id: "queue",
    routes: [
      "POST /v1/queue/validate",
      "POST /v1/queue/enqueue",
      "POST /v1/queue/claim",
      "POST /v1/queue/lane",
      "POST /v1/queue/bind",
      "POST /v1/queue/heartbeat",
      "POST /v1/queue/checkpoint",
      "POST /v1/queue/park",
      "POST /v1/queue/release",
      "POST /v1/queue/wake",
      "POST /v1/queue/block",
      "POST /v1/queue/unblock",
      "POST /v1/queue/dep-recheck",
      "POST /v1/queue/cancel",
      "POST /v1/queue/fail",
      "POST /v1/queue/complete",
      "POST /v1/queue/list",
      "POST /v1/queue/show",
      "POST /v1/queue/timeline",
      "POST /v1/queue/health",
      "POST /v1/queue/revive",
      "POST /v1/queue/events-append",
      "POST /v1/queue/events-seen",
      "POST /v1/queue/events-count",
      "POST /v1/queue/events-prune",
      "POST /v1/queue/events-list",
      "POST /v1/queue/outbox-list",
      "POST /v1/queue/outbox-metrics",
      "POST /v1/queue/meta",
      "POST /v1/queue/staleness",
      "POST /v1/queue/needs-user",
      "POST /v1/queue/signal-count",
      "POST /v1/queue/lane-share-rows",
      "POST /v1/queue/note-add",
      "POST /v1/queue/note-edit",
      "POST /v1/queue/note-remove",
      "POST /v1/queue/note-list",
      "POST /v1/queue/link-add",
      "POST /v1/queue/link-remove",
      "POST /v1/queue/link-list",
      "POST /v1/queue/repair",
      "POST /v1/queue/manual-only-update",
      "POST /v1/queue/stack-record",
      "POST /v1/queue/stack-list",
      "POST /v1/queue/stack-transition",
      "POST /v1/queue/stack-restack",
      "POST /v1/queue/reprioritize",
      "POST /v1/queue/quarantine-recheck",
      "POST /v1/queue/time-recheck",
      "POST /v1/queue/actions-exec-open",
      "POST /v1/queue/actions-exec-bind",
      "POST /v1/queue/actions-exec-command",
      "POST /v1/queue/actions-exec-stream",
      "POST /v1/queue/actions-exec-renew",
      "POST /v1/queue/actions-exec-extend-request",
      "POST /v1/queue/actions-exec-extend-decide",
      "POST /v1/queue/actions-exec-close",
      "POST /v1/queue/history",
      "POST /v1/queue/models",
      "POST /v1/queue/surfaces",
      "POST /v1/queue/placement-load",
      "POST /v1/queue/verify-disposition",
      "POST /v1/queue/fallback/status",
      "POST /v1/queue/fallback/claim",
      "POST /v1/queue/fallback/heartbeat",
      "POST /v1/queue/fallback/release",
    ],
    fillingIssue: "#12589",
    state: "live",
  },
  {
    // The actions-exec agent door (#18230): the public runner
    // surface of the fleet Actions exec engine (#13774). The seat
    // half of the family rides the queue door above; these routes
    // sit at the Worker root, where the seat's broker_url points,
    // and authenticate per request with the job's GitHub OIDC JWT.
    id: "actions-exec",
    routes: [
      "POST /actions-exec-register",
      "POST /actions-exec-poll",
      "POST /actions-exec-io",
      "POST /actions-exec-result",
      "POST /actions-exec-close",
    ],
    fillingIssue: "#18230",
    state: "live",
  },
  {
    id: "ingestion",
    routes: [
      "POST /v1/ingestion/github",
      "POST /v1/ingestion/sweep",
      "POST /v1/ingestion/backfill",
      "GET /v1/ingestion/backfill/runs",
      "POST /v1/ingestion/divergence",
    ],
    fillingIssue: "#12590",
    state: "live",
  },
  {
    id: "sync",
    routes: ["POST /v1/sync/project", "POST /v1/sync/queue-github"],
    fillingIssue: "#12591",
    state: "live",
  },
  {
    id: "bridge",
    routes: [
      "POST /v1/bridge/send",
      "GET /v1/bridge/agents",
      "GET /v1/bridge/messages",
      "GET /v1/bridge/health",
      "POST /v1/bridge/offer",
      "GET /v1/bridge/offers",
      "GET /v1/bridge/pipeline",
      "GET /v1/bridge/directory",
      "GET /v1/bridge/credentials",
      "GET /v1/bridge/enroll-tokens",
      "GET /v1/bridge/wake-hooks",
      "POST /v1/bridge/hello",
      "GET /v1/bridge/inbox",
      "POST /v1/bridge/ack",
      "POST /v1/bridge/claim",
      "GET /v1/bridge/notes",
      "POST /v1/bridge/notes",
    ],
    fillingIssue: "#14373",
    state: "live",
  },
  {
    id: "kv",
    routes: [
      "POST /v1/kv/v2/pipeline",
      "POST /v1/kv/groups/:database/v2/pipeline",
      "POST /v1/kv/get",
      "POST /v1/kv/set",
      "POST /v1/kv/list",
      "POST /v1/kv/delete",
      "GET /v1/kv/namespaces",
      "GET /v1/kv/grants",
    ],
    fillingIssue: "#13316",
    state: "live",
  },
  {
    id: "kv-upload",
    routes: ["PUT /v1/kv/blobs", "POST /v1/kv/blobs/capability", "GET /v1/kv/blobs/read", "POST /v1/kv/blobs/purge"],
    fillingIssue: "#13318",
    state: "live",
  },
  {
    id: "secrets",
    routes: [
      "GET /v1/secrets/lookup",
      "GET /v1/secrets/list",
      "POST /v1/secrets/sync",
      "POST /v1/secrets/sync-managed",
    ],
    fillingIssue: "#17180",
    state: "live",
  },
  {
    id: "decisions",
    routes: [
      "POST /v1/decisions/sets",
      "POST /v1/decisions/import",
      "GET /v1/decisions/sets",
      "GET /v1/decisions/sets/:setId",
      "GET /v1/decisions/sets/:setId/draft",
      "PUT /v1/decisions/sets/:setId/draft",
      "GET /v1/decisions/drafts",
      "GET /v1/decisions/feed",
      "POST /v1/decisions/sets/:setId/retire",
      "GET /decisions/:setId",
      "POST /decisions/:setId/answers",
    ],
    fillingIssue: "#18224",
    state: "live",
  },
  {
    id: "feed",
    routes: ["POST /v1/feed/publish", "GET /v1/feed", "GET /v1/feed/health"],
    fillingIssue: "#18229",
    state: "live",
  },
  {
    id: "mcp-tools",
    routes: ["GET /v1/mcp/tools", "POST /v1/mcp/tools/call"],
    fillingIssue: "#32235",
    state: "live",
  },
  {
    id: "hosts",
    routes: [
      "GET /v1/hosts",
      "POST /v1/hosts",
      "GET /v1/hosts/:id",
      "PATCH /v1/hosts/:id",
      "DELETE /v1/hosts/:id",
      "PUT /v1/hosts/:id/transports",
      "POST /v1/hosts/:id/checkin",
      "GET /v1/hosts/:id/desired-config",
      "POST /v1/hosts/:id/selftest",
      "POST /v1/hosts/:id/configure",
      "POST /v1/hosts/:id/telemetry",
      "GET /v1/hosts/:id/telemetry",
      "POST /v1/hosts/exec",
      "POST /v1/hosts/commander",
      "POST /v1/hosts/commander/exec",
      "POST /v1/hosts/commander/read-file",
      "POST /v1/hosts/commander/write-file",
      "POST /v1/hosts/commander/list-dir",
      "POST /v1/hosts/commander/process-list",
      "POST /v1/hosts/commander/process-kill",
      "GET /v1/hosts/sessions",
      "GET /v1/hosts/sessions/:session_id/history",
      "POST /v1/hosts/sessions/:session_id/close",
      "GET /v1/pools",
      "POST /v1/pools",
      "GET /v1/pools/:id",
      "PATCH /v1/pools/:id",
      "DELETE /v1/pools/:id",
      "POST /v1/pools/:id/members",
      "DELETE /v1/pools/:id/members/:host_id",
      "POST /v1/pools/:id/members/:host_id/drain",
      "GET /v1/pools/:id/select-preview",
      "POST /v1/agents/run",
      "GET /v1/agents/models",
      "GET /v1/agents/sessions",
      "GET /v1/agents/sessions/:id",
      "GET /v1/agents/sessions/:id/messages",
      "POST /v1/agents/sessions/:id/prompt",
      "POST /v1/agents/sessions/:id/interrupt",
    ],
    fillingIssue: "#35795",
    state: "live",
  },
  {
    id: "fleet",
    routes: [
      "GET /v1/fleet/orgs",
      "POST /v1/fleet/orgs/sync",
      "GET /v1/fleet/deploy/registry",
      "POST /v1/fleet/deploy/plan",
      "GET /v1/fleet/cert/algorithms",
      "GET /v1/fleet/cert/profile",
      "GET /v1/fleet/cert/inventory",
      "GET /v1/fleet/cert/doctor",
      "POST /v1/fleet/cert/explain",
      "POST /v1/fleet/cert/verify",
      "GET /v1/fleet/agent/kinds",
      "GET /v1/fleet/agent/doctor",
      "GET /v1/fleet/agent/next",
      "GET /v1/fleet/agent/shortlist",
      "POST /v1/fleet/agent/shortlist",
      "DELETE /v1/fleet/agent/shortlist/:id",
      "GET /v1/fleet/dispatch/status",
      "POST /v1/fleet/dispatch/launch",
      "POST /v1/fleet/dispatch/enqueue",
      "GET /v1/fleet/dispatch-test/status",
      "GET /v1/fleet/dispatch-test/scan",
      "POST /v1/fleet/dispatch-test/submit",
      "GET /v1/fleet/remote",
      "POST /v1/fleet/remote",
      "GET /v1/fleet/remote/stats",
      "GET /v1/fleet/remote/:name",
      "DELETE /v1/fleet/remote/:name",
      "POST /v1/actions-exec/open",
      "POST /v1/actions-exec/bind",
      "POST /v1/actions-exec/command",
      "POST /v1/actions-exec/stream",
      "POST /v1/actions-exec/renew",
      "POST /v1/actions-exec/extend-request",
      "POST /v1/actions-exec/extend-decide",
      "POST /v1/actions-exec/close",
    ],
    fillingIssue: "#35795",
    state: "live",
  },
];

interface NativeDomain {
  name: string;
  summary: string;
  aliases: string[];
  capabilities: string[];
  hosted: string;
  fillingIssue?: string;
  /** True once the filling issue landed this domain at the door. */
  available?: boolean;
}

// Name / summary / aliases / capabilities verbatim from
// fleet-registry's DOMAINS; `hosted` is the design §2 disposition.
const NATIVE_DOMAINS: NativeDomain[] = [
  {
    name: "queue",
    summary: "Repo work queue: enqueue, claim, and complete tasks through the queue broker.",
    aliases: ["repo-queue"],
    capabilities: ["queue"],
    hosted: "hosted-front-door",
    fillingIssue: "#12589",
    available: true,
  },
  {
    name: "serve",
    summary: "Run a fleet daemon role (queue-broker, secrets-broker, search, proxy) in the foreground.",
    aliases: ["queue-broker", "secrets-broker"],
    capabilities: ["queue-broker", "secrets-broker", "search-serve", "proxy-serve"],
    hosted: "transformed",
  },
  {
    name: "proxy",
    summary:
      "The session proxy: serve the broker socket, connect or init through it, run recovery SSH, splice raw TCP streams, or transfer files (get/put).",
    aliases: ["laptop-agent-broker"],
    capabilities: ["proxy-serve", "proxy-connect", "proxy-raw-splice"],
    hosted: "native-only",
  },
  {
    name: "dispatch",
    summary: "Thin client over pm-stack dispatch: status, launch, and enqueue verbs.",
    aliases: [],
    capabilities: ["dispatch"],
    hosted: "native-only",
  },
  {
    name: "dispatch-test",
    summary:
      "Explicit-dispatch CI test: scan fleet repos for free Actions capacity, submit a job, track its stored status.",
    aliases: [],
    capabilities: ["dispatch-test"],
    hosted: "native-only",
  },
  {
    name: "secrets",
    summary: "Resolve secrets by name: the laptop secrets-broker first, Bitwarden as fallback.",
    aliases: [],
    capabilities: ["secrets"],
    hosted: "hosted-front-door",
    fillingIssue: "#17180",
    available: true,
  },
  {
    name: "gh",
    summary:
      "The real `gh` CLI, passed through under a rotating fleet token (personal, then the developing.today App's installations); rate-limit and permission failures fail over to the next token.",
    aliases: [],
    capabilities: ["gh"],
    hosted: "hosted-transformed",
    fillingIssue: "#12585",
    available: true,
  },
  {
    name: "bridge",
    summary:
      "Fleet messaging through the message bridge: central sends messages or commands to an agent, a group or all; agents read their mailbox, answer and ack.",
    aliases: [],
    capabilities: ["bridge"],
    hosted: "already-hosted",
    fillingIssue: "#14373",
    available: true,
  },
  {
    name: "agent",
    summary:
      "The agent's front door: enrol an agent of any kind, check what this seat reaches, and take the next piece of work down the intake ladder (pushed command, queue, local shortlist, highest priority).",
    aliases: [],
    capabilities: ["agent"],
    hosted: "hosted",
  },
  {
    name: "shell",
    summary: "Run a command, or open a shell, where builds belong: the laptop, a codespace, or here.",
    aliases: [],
    capabilities: ["agent"],
    hosted: "native-only",
  },
  {
    name: "search",
    summary: "Atlas corpus search over the session history (Snowflake hybrid, via atlas-search).",
    aliases: ["atlas-search"],
    capabilities: ["search"],
    hosted: "already-hosted",
  },
  {
    name: "laptop-agent",
    summary: "Client for the laptop-agent daemon: run and manage jobs on the laptop.",
    aliases: ["laptop-agent"],
    capabilities: ["laptop-agent"],
    hosted: "native-only",
  },
];

export function buildCapabilitiesDocument(config: HostedConfig): Record<string, unknown> {
  const availableCapabilities = NATIVE_DOMAINS.filter((d) => d.available).flatMap((d) => d.capabilities);
  return {
    build: {
      name: SERVICE_NAME,
      version: config.version,
      invoked_as: SERVICE_NAME,
      profile: "hosted",
      edition: "hosted",
    },
    capabilities: availableCapabilities,
    compiled_capabilities: availableCapabilities,
    domains: NATIVE_DOMAINS.map((d) => ({
      name: d.name,
      summary: d.summary,
      aliases: d.aliases,
      capabilities: d.capabilities,
      available: d.available ?? false,
      state: d.available ? "available" : "not-in-build",
      hosted: d.hosted,
      ...(d.fillingIssue ? { filling_issue: d.fillingIssue } : {}),
    })),
    doors: HOSTED_DOORS.map((d) => ({
      id: d.id,
      routes: d.routes,
      state: d.state ?? "stub",
      filling_issue: d.fillingIssue,
    })),
  };
}
