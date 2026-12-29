import assert from "node:assert/strict";
import { test } from "node:test";
import { compareReleaseCensus } from "../release-census.mjs";

const sha = "a".repeat(40);

test("oracle: a bundled alias cannot shadow a stable Launchpad app ID", () => {
  const roster = [
    { id: "irc", title: "IRC", platforms: ["Web"] },
    { id: "chat", title: "Chat Room", platforms: ["Web"] },
  ];
  const rows = roster.map(({ id, title }) => ({ id, title }));
  const report = compareReleaseCensus({
    candidateSha: sha,
    deployedSha: sha,
    roster,
    bundled: rows,
    deployed: rows,
  });

  const conflict = [{ alias: "chat", target: "irc", stableId: "chat" }];
  assert.deepEqual(report.aliasCollisions, {
    source: conflict,
    bundled: conflict,
    deployed: conflict,
  });
  assert.equal(report.aliasMappingsClean, false);
});

test("oracle: bundled aliases remain clear when their names do not shadow app IDs", () => {
  const report = compareReleaseCensus({
    candidateSha: sha,
    deployedSha: sha,
    roster: [{ id: "irc", title: "IRC", platforms: ["Web"] }],
    bundled: [{ id: "irc", title: "IRC" }],
    deployed: [{ id: "irc", title: "IRC" }],
  });

  assert.deepEqual(report.aliasCollisions, { source: [], bundled: [], deployed: [] });
  assert.equal(report.aliasMappingsClean, true);
});
