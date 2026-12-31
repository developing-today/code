// Health + capabilities tests (#12583). Oracle: the native
// `fleet capabilities` document shape (fleet-registry / print_capabilities)
// for the mirrored fields, and the design §2 dispositions for the
// hosted values. The document must be truthful: a domain reports
// available only when its filling issue landed — the
// hosted-transformed `gh` domain via the stamping door (#12585),
// the `queue` domain via the queue door (#12589), the `bridge`
// domain via the bridge door (#14373), and the `secrets` domain
// via the secrets door (#17180).

import assert from "node:assert/strict";
import { test } from "node:test";
import { configFromEnv } from "../src/config.ts";
import { D1MetadataStore } from "../src/d1-metadata-stores.ts";
import { dispatch } from "../src/router.ts";
import { FixtureMetadataStore } from "../src/stamping.ts";
import { buildDeps } from "../src/worker.ts";
import { withDb } from "./d1-double.ts";
import { makeHarness } from "./helpers.ts";

const h = await makeHarness();

test("health answers publicly with the hosted door's identity", async () => {
  const res = await dispatch(new Request("https://fleet-hosted.test/health"), h.deps);
  assert.equal(res.status, 200);
  const body = (await res.json()) as {
    status: string;
    service: string;
    doors: string[];
    auth: { rp_configured: boolean; tenancy_configured: boolean; service_auth_configured: boolean };
  };
  assert.equal(body.status, "ok");
  assert.equal(body.service, "fleet-hosted");
  assert.deepEqual(body.doors, [
    "stamping",
    "query",
    "queue",
    "actions-exec",
    "ingestion",
    "sync",
    "bridge",
    "kv",
    "kv-upload",
    "secrets",
    "decisions",
    "feed",
    "mcp-tools",
    "hosts",
    "fleet",
  ]);
  assert.deepEqual(body.auth, { rp_configured: true, tenancy_configured: true, service_auth_configured: true });
});

test("capabilities mirrors the native shape with hosted values", async () => {
  const res = await dispatch(new Request("https://fleet-hosted.test/capabilities"), h.deps);
  assert.equal(res.status, 200);
  const doc = (await res.json()) as {
    build: { name: string; version: string; invoked_as: string; profile: string };
    capabilities: string[];
    compiled_capabilities: string[];
    domains: {
      name: string;
      summary: string;
      aliases: string[];
      capabilities: string[];
      available: boolean;
      state: string;
      hosted: string;
      filling_issue?: string;
    }[];
    doors: { id: string; state: string; filling_issue: string }[];
  };

  // Native shape: build identity + both capability lists + domains.
  assert.equal(doc.build.name, "fleet-hosted");
  assert.equal(doc.build.invoked_as, "fleet-hosted");
  assert.equal(doc.build.profile, "hosted");
  assert.ok(Array.isArray(doc.capabilities));
  assert.ok(Array.isArray(doc.compiled_capabilities));

  // The native registry's twelve domains, each fully shaped.
  assert.equal(doc.domains.length, 12);
  for (const d of doc.domains) {
    assert.equal(typeof d.name, "string");
    assert.equal(typeof d.summary, "string");
    assert.ok(Array.isArray(d.aliases));
    assert.ok(Array.isArray(d.capabilities));
    if (d.name === "gh") continue; // asserted below: landed by #12585
    if (d.name === "queue") continue; // asserted below: landed by #12589
    if (d.name === "bridge") continue; // asserted below: landed by #14373
    if (d.name === "secrets") continue; // asserted below: landed by #17180
    // Truth: no other business domain is available at this door yet.
    assert.equal(d.available, false, `${d.name} must not report available yet`);
    assert.equal(d.state, "not-in-build");
  }

  const byName = new Map(doc.domains.map((d) => [d.name, d]));
  assert.equal(byName.get("gh")?.hosted, "hosted-transformed");
  assert.equal(byName.get("gh")?.filling_issue, "#12585");
  // #12585 landed the hosted gh create path (through the stamping
  // door): the domain reports available and its capability is listed.
  assert.equal(byName.get("gh")?.available, true);
  assert.equal(byName.get("gh")?.state, "available");
  // #12589 landed the queue front door: the queue domain reports
  // available too, ahead of gh in the registry's domain order.
  assert.equal(byName.get("queue")?.available, true);
  assert.equal(byName.get("queue")?.state, "available");
  // #14373 wired the bridge domain to the message bridge over its
  // service binding: available too, after gh in the registry's order.
  assert.equal(byName.get("bridge")?.available, true);
  assert.equal(byName.get("bridge")?.state, "available");
  // #17180 landed the secrets door: the secrets domain reports
  // available too, between queue and gh in the registry's order.
  assert.equal(byName.get("secrets")?.available, true);
  assert.equal(byName.get("secrets")?.state, "available");
  assert.deepEqual(doc.capabilities, ["queue", "secrets", "gh", "bridge"]);
  assert.deepEqual(doc.compiled_capabilities, ["queue", "secrets", "gh", "bridge"]);
  assert.equal(byName.get("queue")?.hosted, "hosted-front-door");
  assert.equal(byName.get("queue")?.filling_issue, "#12589");
  assert.equal(byName.get("secrets")?.hosted, "hosted-front-door");
  assert.equal(byName.get("secrets")?.filling_issue, "#17180");
  assert.equal(byName.get("bridge")?.hosted, "already-hosted");
  assert.equal(byName.get("bridge")?.filling_issue, "#14373");

  // The component-C doors and the issues that fill them, and the
  // bridge and kv doors after them.
  assert.deepEqual(
    doc.doors.map((d) => [d.id, d.filling_issue]),
    [
      ["stamping", "#12585"],
      ["query", "#12587"],
      ["queue", "#12589"],
      ["actions-exec", "#18230"],
      ["ingestion", "#12590"],
      ["sync", "#12591"],
      ["bridge", "#14373"],
      ["kv", "#13316"],
      ["kv-upload", "#13318"],
      ["secrets", "#17180"],
      ["decisions", "#18224"],
      ["feed", "#18229"],
      ["mcp-tools", "#32235"],
      ["hosts", "#35795"],
      ["fleet", "#35795"],
    ],
  );
  const doorById = new Map(doc.doors.map((d) => [d.id, d]));
  assert.equal(doorById.get("stamping")?.state, "live");
  assert.equal(doorById.get("query")?.state, "live");
  assert.equal(doorById.get("queue")?.state, "live");
  assert.equal(doorById.get("ingestion")?.state, "live");
  // #12591 landed the sync door: every component-C door is live.
  assert.equal(doorById.get("sync")?.state, "live");
  assert.equal(doorById.get("bridge")?.state, "live");
  // #13316 added the fleet-kv door after them.
  assert.equal(doorById.get("kv")?.state, "live");
  // #13318 added the kv blob upload door.
  assert.equal(doorById.get("kv-upload")?.state, "live");
  // #17180 added the secrets door.
  assert.equal(doorById.get("secrets")?.state, "live");
  // #18224 added the decisions door.
  assert.equal(doorById.get("decisions")?.state, "live");
  // #18229 added the feed door.
  assert.equal(doorById.get("feed")?.state, "live");
  // #32235 added the typed fleet.* MCP tools door.
  assert.equal(doorById.get("mcp-tools")?.state, "live");
  // #35795 added the hosts and fleet doors.
  // Oracle: /capabilities must truthfully report "live" for hosts (all 31 routes mounted in
  // src/routes/hosts.ts) and "stub" for fleet until PR M4-B2 mounts /v1/fleet/* in router.ts,
  // while /health lists both "hosts" and "fleet" in doors.
  assert.equal(doorById.get("hosts")?.state, "live");
  assert.equal(doorById.get("fleet")?.state, "stub");
});

// Health reports metadata durability (#16096). Oracle: buildDeps in
// src/worker.ts resolves D1MetadataStore iff QUEUE_D1 is bound
// (#15456); the health signal must agree with that wiring, so the
// live readback gate can check one public boolean instead of reading
// code. The default harness has no binding: fixture, not durable.
test(
  "health reports whether the metadata store is durable",
  withDb(async (d1) => {
    const unset = await dispatch(new Request("https://fleet-hosted.test/health"), h.deps);
    assert.deepEqual(((await unset.json()) as { storage: unknown }).storage, {
      d1_bound: false,
      metadata_durable: false,
      feed_kv_bound: false,
    });

    const boundConfig = configFromEnv({ QUEUE_D1: d1 });
    assert.equal(boundConfig.d1Bound, true);
    assert.equal(configFromEnv({}).d1Bound, false);
    const set = await dispatch(new Request("https://fleet-hosted.test/health"), {
      ...h.deps,
      config: boundConfig,
    });
    const setText = await set.text();
    assert.deepEqual((JSON.parse(setText) as { storage: unknown }).storage, {
      d1_bound: true,
      metadata_durable: true,
      feed_kv_bound: false,
    });
    // A boolean, never binding details.
    assert.doesNotMatch(setText, /fleet-queue|c17186b0/);

    // The signal agrees with the wiring it claims to report.
    assert.ok(buildDeps({ QUEUE_D1: d1 }).metadataStore instanceof D1MetadataStore);
    assert.ok(buildDeps({}).metadataStore instanceof FixtureMetadataStore);
  }),
);
