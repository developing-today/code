import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { assertTargetIdentity } from "./check-target.mjs";
import { releaseMetadata } from "./release-metadata.mjs";
import { resolveDeployableVersion, selectTaggedDeployableVersion } from "./resolve-deployable-version.mjs";

const commit = "0123456789abcdef0123456789abcdef01234567";
assert.deepEqual(releaseMetadata(commit), {
  tag: "git-0123456789ab",
  message: `GitHub Actions release ${commit}`,
});
assert.throws(() => releaseMetadata("0123456789ab"), /full lowercase 40-character SHA/);
// Oracle: for every sampled valid SHA, the tag is its 12-character prefix
// and the message retains the entire commit identifier.
for (let prefix = 0; prefix < 256; prefix += 1) {
  const sample = `${prefix.toString(16).padStart(2, "0")}${"a".repeat(38)}`;
  const metadata = releaseMetadata(sample);
  assert.equal(metadata.tag, `git-${sample.slice(0, 12)}`);
  assert.equal(metadata.message, `GitHub Actions release ${sample}`);
}

const deployWorkflow = await readFile(
  new URL("../../../.github/workflows/decision-events-worker-deploy.yml", import.meta.url),
  "utf8",
);
const deployStep = deployWorkflow
  .split("      - name: Deploy this commit\n")[1]
  ?.split("      - name: Require the deployed health version to match this commit")[0];
assert.ok(deployStep, "automatic release workflow keeps its deploy step");
assert.match(deployStep, /releaseMetadata\(process\.env\.GITHUB_SHA \?\? ""\)/, "tag and message derive from the checked-out commit");
assert.match(deployStep, /--tag "\$release_tag"/, "release records a source-derived version tag");
assert.match(deployStep, /--message "\$release_message"/, "release records the full source SHA in its message");

const payload = {
  success: true,
  result: [
    { id: "older", created_on: "2026-01-01T00:00:00Z", annotations: { "workers/tag": "git-0123456789ab" } },
    { id: "other", created_on: "2026-02-01T00:00:00Z", annotations: { "workers/tag": "git-aaaaaaaaaaaa" } },
    { id: "newer", created_on: "2026-03-01T00:00:00Z", annotations: { "workers/tag": "git-0123456789ab" } },
  ],
};

assert.equal(selectTaggedDeployableVersion(payload, "git-0123456789ab"), "newer");
assert.equal(selectTaggedDeployableVersion({ success: true, result: { items: payload.result } }, "git-0123456789ab"), "newer");
assert.throws(() => selectTaggedDeployableVersion({ success: false, result: [] }, "git-0123456789ab"));
assert.throws(() => selectTaggedDeployableVersion({ success: true, result: [] }, "git-0123456789ab"));

let request;
const id = await resolveDeployableVersion({
  tag: "git-0123456789ab",
  accountId: "0123456789abcdef0123456789abcdef",
  apiToken: "test-only-token",
  fetchImpl: async (url, options) => {
    request = { url: new URL(url), options };
    return { ok: true, status: 200, json: async () => payload };
  },
});
assert.equal(id, "newer");
assert.equal(request.url.pathname, "/client/v4/accounts/0123456789abcdef0123456789abcdef/workers/scripts/decision-events/versions");
assert.equal(request.url.searchParams.get("deployable"), "true");
assert.equal(request.url.searchParams.get("per_page"), "100");
assert.equal(request.options.headers.Authorization, "Bearer test-only-token");

assert.doesNotThrow(() =>
  assertTargetIdentity(
    { result: { name: "decision-events" } },
    { result: { name: "decision-events", uuid: "68ade85e-6835-46a8-af6a-a9f2f2d966ae" } },
  ),
);
assert.throws(() =>
  assertTargetIdentity(
    { result: { name: "another-worker" } },
    { result: { name: "decision-events", uuid: "68ade85e-6835-46a8-af6a-a9f2f2d966ae" } },
  ),
);
assert.throws(() =>
  assertTargetIdentity(
    { result: { name: "decision-events" } },
    { result: { name: "decision-events", uuid: "00000000-0000-0000-0000-000000000000" } },
  ),
);

console.log("Release target and version selection tests passed without Cloudflare credentials or network access.");
