import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const workflow = readFileSync(
  new URL("../../../.github/workflows/id-explorer-deploy.yml", import.meta.url),
  "utf8",
);
const publicWorker = readFileSync(
  new URL("../src/public.ts", import.meta.url),
  "utf8",
);

function launchpadReleaseStep() {
  const name = "      - name: Enable the community store and private package storage\n";
  const start = workflow.indexOf(name);
  assert.notEqual(start, -1, "the automatic launchpad release step exists");
  const end = workflow.indexOf("\n      - name:", start + name.length);
  return workflow.slice(start, end === -1 ? undefined : end);
}

test("oracle: Launchpad /version reports the complete source commit SHA", () => {
  const releaseStep = launchpadReleaseStep();

  assert.match(
    releaseStep,
    /deploy -c wrangler\.launchpad\.jsonc --var "VERSION:\$\{GITHUB_SHA\}"/,
  );
  assert.doesNotMatch(releaseStep, /VERSION:\$\{GITHUB_SHA:0:12\}/);
  assert.match(
    publicWorker,
    /url\.pathname === "\/version"\) return Response\.json\(\{ version: env\.VERSION/,
  );
});
