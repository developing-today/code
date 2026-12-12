import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { test } from "node:test";
import { compareReleaseCensus, parseArgs, runCensus } from "../release-census.mjs";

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

test("oracle: a release census matches stable app IDs and exposes a stale revision", () => {
  const report = compareReleaseCensus({
    candidateSha: "a".repeat(40),
    deployedSha: "b".repeat(40),
    roster: [
      { id: "unit-price", platforms: ["Web", "roc-stdio"] },
      { id: "web-preview", platforms: ["Web"], preview: true },
      { id: "native-only", platforms: ["roc-stdio"] },
      { id: "service-endpoint", platforms: ["Web"], service: true },
    ],
    bundled: [
      { id: "unit-price" },
      { id: "web-preview" },
    ],
    deployed: [
      { id: "unit-price" },
      { id: "unexpected-app" },
    ],
  });

  assert.deepEqual(report, {
    candidateSha: "a".repeat(40),
    deployedSha: "b".repeat(40),
    staleRelease: true,
    sourceTotalCount: 4,
    sourceWebCount: 2,
    bundledWebCount: 2,
    deployedWebCount: 2,
    serviceIds: ["service-endpoint"],
    nativeOnlyIds: ["native-only"],
    previewIds: ["web-preview"],
    previewDisclosure: "preview ids are explicitly flagged in the source roster",
    duplicateIds: { source: [], bundled: [], deployed: [] },
    sourceMissingFromBundle: [],
    bundleExtra: [],
    deployedMissingFromBundle: ["web-preview"],
    deployedExtra: ["unexpected-app"],
    idSetsClean: true,
  });
});

test("operator census arguments reject unaccounted, duplicate, and empty values", () => {
  assert.throws(() => parseArgs(["--candidate-sha", "a".repeat(40), "--typo"]), /unrecognised argument/);
  assert.throws(() => parseArgs(["--candidate-sha", "a".repeat(40), "--candidate-sha", "b".repeat(40)]), /more than once/);
  assert.throws(() => parseArgs(["--candidate-sha"]), /requires a value/);
  assert.throws(() => parseArgs([]), /--candidate-sha/);
  assert.throws(() => parseArgs(["--candidate-sha=" + "a".repeat(40)]), /unrecognised argument/);
  assert.throws(() => parseArgs(["--help", "--candidate-sha", "a".repeat(40)]), /unrecognised argument/);
  const valid = [
    "--candidate-sha", "a".repeat(40),
    "--roster", "roster.json",
    "--bundled-catalog", "catalog.json",
    "--version-url", "https://launchpad.example/version",
    "--catalog-url", "https://launchpad.example/catalog.json",
  ];
  assert.equal(parseArgs(valid).failOnDrift, false);
  assert.equal(parseArgs([...valid, "--fail-on-drift"]).failOnDrift, true);
  assert.throws(() => parseArgs([...valid, "--fail-on-drift", "--fail-on-drift"]), /more than once/);
});

test("census reads candidate files and joins them to bounded read-only endpoint results", async () => {
  const dir = mkdtempSync(`${tmpdir()}/launchpad-census-`);
  try {
    const candidateSha = "c".repeat(40);
    writeFileSync(`${dir}/roster.json`, JSON.stringify([
      { id: "unit-price", service: false, platforms: ["Web"] },
      { id: "catalog-api", service: true, platforms: ["Web"] },
    ]));
    writeFileSync(`${dir}/bundle.json`, JSON.stringify([{ id: "unit-price" }]));
    const calls = [];
    const report = await runCensus({
      candidateSha,
      rosterPath: "roster.json",
      bundledCatalogPath: "bundle.json",
      versionUrl: "https://launchpad.example/version",
      catalogUrl: "https://launchpad.example/catalog.json",
    }, {
      cwd: dir,
      fetchJsonImpl: async (url) => {
        calls.push(url);
        return url.endsWith("/version")
          ? { value: { version: candidateSha }, access: "default" }
          : { value: [{ id: "unit-price" }], access: "browser-user-agent-fallback" };
      },
    });

    assert.deepEqual(calls, [
      "https://launchpad.example/version",
      "https://launchpad.example/catalog.json",
    ]);
    assert.equal(report.staleRelease, false);
    assert.equal(report.sourceTotalCount, 2);
    assert.equal(report.serviceIds[0], "catalog-api");
    assert.equal(report.deployedWebCount, 1);
    assert.equal(report.retrieval.catalog, "browser-user-agent-fallback");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
