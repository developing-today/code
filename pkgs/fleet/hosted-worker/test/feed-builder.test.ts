// Hosted feed builder tests (#20764). Oracles are the
// completion bar of the producer cutover and the ledger
// pipeline's own consumption contract:
//   1. the projection is regenerated from hosted state: a
//      resolution recorded on a door set appears in the stored
//      feed without any laptop read (the dropped-thread
//      catcher's setId:qid dedupe is the consumer contract);
//   2. the door is the store of record for its sets: on a
//      setId:qid collision the door's record replaces the
//      carried one, while unrelated carried records (laptop-
//      raised history) and the carried answers ride along
//      verbatim — carried, never edited, never invented;
//   3. an empty hosted state still publishes an honest
//      projection (zero counts, sections stamped) — the feed
//      exists and ages truthfully instead of reading absent;
//   4. no store wired -> the build refuses and writes nothing
//      (the house fail-closed posture).

import assert from "node:assert/strict";
import { test } from "node:test";
import type { AuthDeps } from "../src/auth.ts";
import { configFromEnv } from "../src/config.ts";
import { FixtureDecisionsStore, type StoredDecisionSet } from "../src/decisions-door.ts";
import { runHostedFeedBuild } from "../src/feed-builder.ts";
import { FixtureFeedStore } from "../src/feed-door.ts";

const NOW = new Date("2026-12-08T02:00:00.000Z");

function doorSet(): StoredDecisionSet {
  return {
    setId: "door-set-1",
    title: "Door set",
    token: "tok-door-set-1",
    createdAt: "2026-12-08T01:00:00.000Z",
    source: "test",
    items: [
      {
        ledgerId: "door-item",
        title: "Door item",
        links: [],
        questions: [
          {
            qid: "door-item#1",
            question: "Ship it?",
            options: [
              { id: "yes", label: "Yes" },
              { id: "no", label: "No" },
            ],
            resolution: {
              kind: "answered",
              optionId: "yes",
              optionLabel: "Yes",
              at: "2026-12-08T01:30:00.000Z",
              via: "decisions-page",
            },
          },
        ],
      },
    ],
  };
}

function makeDeps(decisionsStore: FixtureDecisionsStore, feedStore: FixtureFeedStore): AuthDeps {
  return { config: configFromEnv({}), decisionsStore, feedStore };
}

test("builder publishes door resolutions into the feed projection", async () => {
  const decisionsStore = new FixtureDecisionsStore();
  await decisionsStore.putSet(doorSet());
  const feedStore = new FixtureFeedStore();
  const build = await runHostedFeedBuild(makeDeps(decisionsStore, feedStore), NOW);
  assert.equal(build.doorSets, 1);
  assert.equal(build.doorResolutions, 1);
  assert.equal(build.carriedResolutions, 0);
  const stored = await feedStore.get();
  assert.ok(stored);
  assert.equal(stored.publishedAt, NOW.toISOString());
  assert.equal(stored.feed.generatedAt, NOW.toISOString());
  const records = stored.feed.decisionResolutions as Array<Record<string, unknown>>;
  assert.equal(records.length, 1);
  assert.equal(records[0]?.setId, "door-set-1");
  assert.equal(records[0]?.qid, "door-item#1");
  assert.equal(records[0]?.optionLabel, "Yes");
  const sections = stored.feed.sections as Record<string, Record<string, unknown>>;
  assert.equal(sections.decisions?.status, "ok");
  assert.equal(sections.decisions?.sets, 1);
  assert.equal(sections["feed-hosted"]?.status, "ok");
});

test("door record wins a setId:qid collision; unrelated carried records and answers ride along", async () => {
  const decisionsStore = new FixtureDecisionsStore();
  await decisionsStore.putSet(doorSet());
  const feedStore = new FixtureFeedStore();
  await feedStore.put({
    publishedAt: "2026-12-08T01:45:00.000Z",
    feed: {
      generatedAt: "2026-12-08T01:44:00.000Z",
      answers: [{ ledgerId: "console-item", answeredAt: "2026-12-01T00:00:00.000Z", via: "push" }],
      decisionResolutions: [
        // Same key as the door's record, older value: the door replaces it.
        {
          setId: "door-set-1",
          qid: "door-item#1",
          kind: "answered",
          optionLabel: "STALE",
          at: "2026-12-08T01:10:00.000Z",
          via: "decisions-page",
        },
        // Laptop-raised history: carried verbatim.
        {
          setId: "laptop-set-9",
          qid: "laptop-item#1",
          kind: "answered",
          optionLabel: "Kept",
          at: "2026-12-05T00:00:00.000Z",
          via: "decisions-page",
        },
      ],
      sections: { quota: { status: "ok", at: "2026-12-08T01:44:00.000Z" } },
    },
  });
  const build = await runHostedFeedBuild(makeDeps(decisionsStore, feedStore), NOW);
  assert.equal(build.carriedResolutions, 1);
  assert.equal(build.decisionResolutions, 2);
  assert.equal(build.answers, 1);
  const stored = await feedStore.get();
  assert.ok(stored);
  const records = stored.feed.decisionResolutions as Array<Record<string, unknown>>;
  const doorRecord = records.find((r) => r.setId === "door-set-1");
  assert.equal(doorRecord?.optionLabel, "Yes");
  assert.ok(records.some((r) => r.setId === "laptop-set-9" && r.optionLabel === "Kept"));
  const sections = stored.feed.sections as Record<string, Record<string, unknown>>;
  // Carried sections keep their own stamps; the builder owns only its two.
  assert.equal(sections.quota?.at, "2026-12-08T01:44:00.000Z");
  assert.equal(sections.decisions?.at, NOW.toISOString());
});

test("empty hosted state publishes an honest empty projection", async () => {
  const feedStore = new FixtureFeedStore();
  const build = await runHostedFeedBuild(makeDeps(new FixtureDecisionsStore(), feedStore), NOW);
  assert.equal(build.decisionResolutions, 0);
  assert.equal(build.answers, 0);
  const stored = await feedStore.get();
  assert.ok(stored);
  assert.deepEqual(stored.feed.decisionResolutions, []);
  assert.deepEqual(stored.feed.answers, []);
});

test("missing stores refuse the build and write nothing", async () => {
  const feedStore = new FixtureFeedStore();
  await assert.rejects(() => runHostedFeedBuild({ config: configFromEnv({}), feedStore }, NOW), /decisions store/);
  await assert.rejects(
    () => runHostedFeedBuild({ config: configFromEnv({}), decisionsStore: new FixtureDecisionsStore() }, NOW),
    /feed store/,
  );
  assert.equal(await feedStore.get(), null);
});
