// #18559 (#1255 v1 slice 2): confirmed action proposals + audit
// correlation for /ask. Oracle: the #1255 design record and the issue
// acceptance —
//  - generating/rendering/declining a proposal submits nothing;
//  - a confirm submits exactly one validated DashAction through the
//    existing action contract, with the Access-derived author (the
//    module tests pin the body shape; the route tests pin the gates);
//  - a repeated confirm is idempotent (derived clientToken replay);
//  - the stored action carries the origin session/turn/proposal IDs
//    and no transcript;
//  - an outage-queued claim is reported unverified and unconfirmed,
//    and never lands in the action ledger;
//  - unsupported verbs, multiple targets, missing citations, an
//    unresolvable cited target, and stale target versions are refused.
import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { spawn, type Subprocess } from "bun";
import { existsSync, mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { AskService, type AskSource } from "../src/ask.ts";
import { proposalActionBody, proposalClientToken, renderProposal, validateAskProposal } from "../src/ask-proposals.ts";
import { validateNewAction } from "../src/actions.ts";

const REF = "developing-today/code#762";
const UPDATED = "2026-10-24T15:32:00Z";
const DREW = { kind: "drew", id: "drew", label: "Drew" } as const;

function boardSource(): AskSource {
  return {
    name: "board",
    label: "Board",
    read: async () => ({
      observedAt: UPDATED,
      rows: [
        {
          ref: REF,
          title: "Dispatch trial: doc/README.md starting point (#762)",
          url: "https://github.com/developing-today/code/issues/762",
          text: "Dispatch trial is in-review on the board.",
          updatedAt: UPDATED,
        },
      ],
    }),
  };
}

function proposalBody(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    proposalId: "prop-1",
    sessionId: "sess-1",
    turnId: "turn-1",
    source: "board",
    objectRef: `gh:${REF}`,
    kind: "triage",
    verb: "snooze",
    payload: { until: "2026-12-03T20:00:00Z" },
    why: "The item is already queued for the dispatch trial.",
    citations: [REF],
    targetUpdatedAt: UPDATED,
    ...overrides,
  };
}

describe("ask proposals: validation refusals", () => {
  const svc = new AskService([boardSource()]);

  test("a well-formed proposal validates against its cited row", async () => {
    const row = await svc.findRow("board", REF);
    const res = validateAskProposal(proposalBody(), row);
    expect(res.ok).toBe(true);
    if (!res.ok) throw new Error(res.error);
    expect(res.proposal.objectRef).toBe(`gh:${REF}`);
    expect(res.proposal.targetUpdatedAt).toBe(UPDATED);
  });

  test("missing citations are refused", async () => {
    const row = await svc.findRow("board", REF);
    const res = validateAskProposal(proposalBody({ citations: [] }), row);
    expect(res.ok).toBe(false);
    if (res.ok) throw new Error("unreachable");
    expect(res.error).toContain("citations");
  });

  test("a citation set that omits the cited item is refused", async () => {
    const row = await svc.findRow("board", REF);
    const res = validateAskProposal(proposalBody({ citations: ["developing-today/code#999"] }), row);
    expect(res.ok).toBe(false);
    if (res.ok) throw new Error("unreachable");
    expect(res.error).toContain("must include the cited source item");
  });

  test("an unresolvable cited target is refused", async () => {
    const res = validateAskProposal(proposalBody(), null);
    expect(res.ok).toBe(false);
    if (res.ok) throw new Error("unreachable");
    expect(res.error).toContain("not in the");
  });

  test("multiple targets are refused", async () => {
    const row = await svc.findRow("board", REF);
    for (const objectRef of [`gh:${REF},gh:developing-today/code#763`, [`gh:${REF}`]]) {
      const res = validateAskProposal(proposalBody({ objectRef }), row);
      expect(res.ok).toBe(false);
      if (res.ok) throw new Error("unreachable");
      expect(res.error).toContain("one target");
    }
  });

  test("an unsupported verb for the kind is refused", async () => {
    const row = await svc.findRow("board", REF);
    const res = validateAskProposal(proposalBody({ verb: "request-status" }), row);
    expect(res.ok).toBe(false);
    if (res.ok) throw new Error("unreachable");
    expect(res.error).toContain("verb must be one of");
  });

  test("a stale target version is refused and names both versions", async () => {
    const row = await svc.findRow("board", REF);
    const res = validateAskProposal(proposalBody({ targetUpdatedAt: "2026-10-24T15:10:00Z" }), row);
    expect(res.ok).toBe(false);
    if (res.ok) throw new Error("unreachable");
    expect(res.error).toContain("stale target version");
    expect(res.error).toContain(UPDATED);
  });

  test("a target that moved after the proposal was made is refused at re-validation", async () => {
    const svc = new AskService([boardSource()]);
    const rowBefore = await svc.findRow("board", REF);
    if (!rowBefore) throw new Error("fixture row missing");
    expect(validateAskProposal(proposalBody(), rowBefore).ok).toBe(true);
    const movedRow = { ...rowBefore, updatedAt: "2026-10-25T09:00:00Z" };
    const res = validateAskProposal(proposalBody(), movedRow);
    expect(res.ok).toBe(false);
    if (res.ok) throw new Error("unreachable");
    expect(res.error).toContain("stale target version");
  });
});

describe("ask proposals: rendering submits nothing, confirm body is one DashAction with origin", () => {
  test("the rendered proposal shows target, verb, effect and citations, and its only submit is the confirm form", async () => {
    const svc = new AskService([boardSource()]);
    const row = await svc.findRow("board", REF);
    if (!row) throw new Error("fixture row missing");
    const validated = validateAskProposal(proposalBody(), row);
    if (!validated.ok) throw new Error(validated.error);
    const html = renderProposal(validated.proposal, row);
    expect(html).toContain(`gh:${REF}`);
    expect(html).toContain("snooze");
    expect(html).toContain("2026-12-03T20:00:00Z");
    expect(html).toContain("already queued for the dispatch trial");
    expect(html).toContain(`href="https://github.com/developing-today/code/issues/762"`);
    expect(html).toContain("Nothing has been submitted");
    // Exactly one form: the confirm. Decline is a link, not a submit.
    expect(html.match(/<form/g)).toHaveLength(1);
    expect(html).toContain('action="/api/ask/confirm"');
    expect(html).toContain('href="/ask">Decline</a>');
  });

  test("the confirm body is a single validated DashAction carrying the origin triple and the derived idempotency token", async () => {
    const svc = new AskService([boardSource()]);
    const row = await svc.findRow("board", REF);
    const validated = validateAskProposal(proposalBody(), row);
    if (!validated.ok) throw new Error(validated.error);
    const body = proposalActionBody(validated.proposal, { ...DREW });
    const parsed = validateNewAction(body);
    expect(parsed.ok).toBe(true);
    if (!parsed.ok) throw new Error(parsed.error);
    expect(parsed.value.origin).toEqual({ sessionId: "sess-1", turnId: "turn-1", proposalId: "prop-1" });
    expect(parsed.value.clientToken).toBe(proposalClientToken(validated.proposal));
    expect(parsed.value.clientToken).toBe("ask-sess-1-turn-1-prop-1");
    // The body carries correlation IDs only — no transcript-shaped field.
    expect(JSON.stringify(body)).not.toContain("transcript");
    expect(Object.keys(body).sort()).toEqual(
      ["author", "clientToken", "kind", "objectRef", "origin", "payload", "verb"].sort(),
    );
  });
});

// --- Route-level integration: boot the real server -------------------
// Mirrors the #9608 outage-route suite's harness. Boot A runs with no
// Access/IdP configured (asserted author passes, as for the legacy
// dashboard forms); boot B runs with Access configured and no JWT —
// the outage case, where a confirm can only become an unverified
// outage-queued claim.
interface Boot {
  proc: Subprocess<"ignore", "pipe", "inherit">;
  port: number;
  actionsFile: string;
  outageQueueFile: string;
}

async function boot(extraEnv: Record<string, string>): Promise<Boot> {
  const dir = mkdtempSync(join(tmpdir(), "ask-18559-route-"));
  const actionsFile = join(dir, "actions.json");
  const outageQueueFile = join(dir, "outage-queue.json");
  const port = 5900 + Math.floor(Math.random() * 800);
  const proc = spawn({
    cmd: ["bun", "run", "src/server.ts"],
    cwd: import.meta.dir + "/..",
    env: {
      ...Bun.env,
      PM_AGG_PORT: String(port),
      PM_AGG_FRESHNESS_PORT: String(port + 1000),
      PM_AGG_SOURCE: "fixtures",
      PM_AGG_STORE_BACKEND: "file",
      PM_AGG_ACTIONS_FILE: actionsFile,
      PM_AGG_OUTAGE_QUEUE_FILE: outageQueueFile,
      PM_AGG_EVENTS_FILE: join(dir, "events.json"),
      PM_AGG_IDENTITY_REGISTRY_FILE: join(dir, "identity-registry.json"),
      PM_AGG_BREAK_GLASS_FILE: join(dir, "break-glass-tokens.json"),
      PM_AGG_REPORT_RECORDS_FILE: join(dir, "report-records.jsonl"),
      FLEET_METADATA_DB: join(dir, "pm-metadata.sqlite"),
      ...extraEnv,
    },
    stdout: "pipe",
    stderr: "inherit",
  });
  const deadline = Date.now() + 8000;
  let ready = false;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(`http://127.0.0.1:${port}/api/health`);
      if (res.ok) {
        ready = true;
        break;
      }
    } catch {
      /* not up yet */
    }
    await Bun.sleep(120);
  }
  expect(ready).toBe(true);
  return { proc, port, actionsFile, outageQueueFile };
}

async function post(port: number, path: string, body: unknown): Promise<Response> {
  return fetch(`http://127.0.0.1:${port}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
}

function storedActions(booted: Boot): { actions: Record<string, unknown>[] } {
  if (!existsSync(booted.actionsFile)) return { actions: [] };
  return JSON.parse(readFileSync(booted.actionsFile, "utf8")) as { actions: Record<string, unknown>[] };
}

describe("ask proposal routes (no Access configured)", () => {
  let booted: Boot;
  beforeAll(async () => {
    booted = await boot({});
  }, 60_000);
  afterAll(() => {
    booted?.proc.kill();
  });

  test("proposing renders the confirmation and writes nothing to the action ledger", async () => {
    const res = await post(booted.port, "/api/ask/proposals", proposalBody());
    expect(res.status).toBe(200);
    const body = (await res.json()) as { proposal: { proposalId: string }; html: string };
    expect(body.proposal.proposalId).toBe("prop-1");
    expect(body.html).toContain("confirmation required");
    expect(body.html).toContain('action="/api/ask/confirm"');
    expect(storedActions(booted).actions).toHaveLength(0);
  });

  test("a stale proposal is refused at the propose route", async () => {
    const res = await post(
      booted.port,
      "/api/ask/proposals",
      proposalBody({ targetUpdatedAt: "2026-10-24T15:10:00Z" }),
    );
    expect(res.status).toBe(400);
    const body = (await res.json()) as { error: string };
    expect(body.error).toContain("stale target version");
    expect(storedActions(booted).actions).toHaveLength(0);
  });

  test("confirm submits exactly one action with the origin correlation, and a repeat confirm replays it", async () => {
    const first = await post(booted.port, "/api/ask/confirm", proposalBody());
    expect(first.status).toBe(201);
    const firstBody = (await first.json()) as {
      confirmed: boolean;
      action: { id: string; origin?: unknown; author: unknown; state: string };
    };
    expect(firstBody.confirmed).toBe(true);
    expect(firstBody.action.origin).toEqual({ sessionId: "sess-1", turnId: "turn-1", proposalId: "prop-1" });
    expect(firstBody.action.author).toEqual(DREW);
    expect(firstBody.action.state).toBe("new");

    const second = await post(booted.port, "/api/ask/confirm", proposalBody());
    expect(second.status).toBe(200);
    const secondBody = (await second.json()) as { confirmed: boolean; deduped?: boolean; action: { id: string } };
    expect(secondBody.confirmed).toBe(true);
    expect(secondBody.deduped).toBe(true);
    expect(secondBody.action.id).toBe(firstBody.action.id);

    const stored = storedActions(booted).actions;
    expect(stored).toHaveLength(1);
    expect(stored[0].origin).toEqual({ sessionId: "sess-1", turnId: "turn-1", proposalId: "prop-1" });
    // The consumer result remains the authoritative outcome: the record
    // sits at state "new" until a consumer reports applied/rejected.
    expect(stored[0].state).toBe("new");
  });

  test("the browser form encoding confirms the same way (the /ask confirm form)", async () => {
    const form = new URLSearchParams();
    const body = proposalBody({ proposalId: "prop-form", turnId: "turn-9" });
    for (const [key, value] of Object.entries(body)) {
      form.set(key, typeof value === "string" ? value : JSON.stringify(value));
    }
    const res = await fetch(`http://127.0.0.1:${booted.port}/api/ask/confirm`, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: form.toString(),
    });
    expect(res.status).toBe(201);
    const parsed = (await res.json()) as { confirmed: boolean; action: { origin?: unknown } };
    expect(parsed.confirmed).toBe(true);
    expect(parsed.action.origin).toEqual({ sessionId: "sess-1", turnId: "turn-9", proposalId: "prop-form" });
  });
});

describe("ask proposal confirm during an Access outage", () => {
  let booted: Boot;
  beforeAll(async () => {
    booted = await boot({
      PM_AGG_ACCESS_TEAM_DOMAIN: "team.cloudflareaccess.com",
      PM_AGG_ACCESS_AUD: "aggregator-aud",
      PM_AGG_OWNER_IDS: "drew@example.com",
    });
  }, 60_000);
  afterAll(() => {
    booted?.proc.kill();
  });

  test("a caller with no verifiable identity cannot confirm: the write is an unverified outage-queued claim, held out of the ledger", async () => {
    const res = await post(booted.port, "/api/ask/confirm", proposalBody());
    expect(res.status).toBe(202);
    const body = (await res.json()) as {
      confirmed: boolean;
      unverified: boolean;
      provenance: string;
      message: string;
      queue: { state: string; provenance: string; action?: { origin?: unknown } };
    };
    expect(body.confirmed).toBe(false);
    expect(body.unverified).toBe(true);
    expect(body.provenance).toBe("outage-queued");
    expect(body.message).toContain("NOT a confirmed action");
    expect(body.queue.state).toBe("queued");
    expect(body.queue.provenance).toBe("outage-queued");
    // The claim carries the origin correlation for its later
    // fresh-login confirmation, but the action ledger stays empty.
    expect(storedActions(booted).actions).toHaveLength(0);
    const queue = JSON.parse(readFileSync(booted.outageQueueFile, "utf8")) as {
      records?: unknown[];
      writes?: unknown[];
    };
    const records = queue.records ?? queue.writes ?? [];
    expect(records.length).toBe(1);
  });
});
