import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";

import packaged from "../src/packaged.json" with { type: "json" };
import {
  REPO_DEFAULT_AUTHOR,
  REPO_DEFAULT_COPYRIGHT,
  REPO_DEFAULT_LICENSE,
  REPO_SOURCE_COMMIT,
  buildRepoLicenseUrl,
  buildRepoSourceUrl,
  bundled,
  defaultRepoLicenseFile,
} from "../src/bundled.mjs";
import { DEFAULT_SOURCE_COMMIT, buildPlatformSourceUrl } from "../platforms/platform.mjs";

const EXPLORER_DIR = path.resolve(path.dirname(new URL(import.meta.url).pathname), "..");
const REPO_ROOT = path.resolve(EXPLORER_DIR, "../..");
const SHA40_RE = /^[0-9a-f]{40}$/;
const MUTABLE_REF_RE = /\/(?:tree|blob)\/(?:main|master)(?:\/|$|[?#])|\/refs\/(?:heads|tags)\//i;

test("every packaged.json entry has repo-default license inheritance and 40-char commit-SHA sourceUrl & licenseUrl pointing to existing paths (oracle: M2 Interface Contract #1 + R8 F13/B2)", () => {
  assert.ok(Array.isArray(packaged) && packaged.length >= 379);
  const commits = new Set();

  for (const row of packaged) {
    assert.equal(typeof row.license, "string", `${row.id}: missing license`);
    assert.ok(row.license.length > 0, `${row.id}: empty license`);
    assert.ok(
      ["repo-default", "app-toml", "cartridge-manifest"].includes(row.licenseSource),
      `${row.id}: unexpected licenseSource ${row.licenseSource}`,
    );
    assert.equal(typeof row.author, "string", `${row.id}: missing author`);
    assert.equal(typeof row.copyright, "string", `${row.id}: missing copyright`);
    assert.equal(typeof row.sourcePath, "string", `${row.id}: missing sourcePath`);
    assert.ok(
      fs.existsSync(path.join(REPO_ROOT, row.sourcePath)),
      `${row.id}: sourcePath does not exist on disk: ${row.sourcePath}`,
    );
    assert.match(row.sourceCommit, SHA40_RE, `${row.id}: invalid sourceCommit`);
    commits.add(row.sourceCommit);

    const expectedUrl = `https://github.com/developing-today/code/tree/${row.sourceCommit}/${row.sourcePath}`;
    assert.equal(row.sourceUrl, expectedUrl, `${row.id}: sourceUrl mismatch`);
    assert.doesNotMatch(row.sourceUrl, MUTABLE_REF_RE, `${row.id}: mutable branch/tag ref in sourceUrl`);

    const expectedLicFile = defaultRepoLicenseFile(row.license, row.licenseFile);
    const expectedLicUrl = buildRepoLicenseUrl(expectedLicFile, row.sourceCommit);
    assert.equal(row.licenseUrl, expectedLicUrl, `${row.id}: licenseUrl mismatch`);
    assert.doesNotMatch(row.licenseUrl, MUTABLE_REF_RE, `${row.id}: mutable branch/tag ref in licenseUrl`);
    assert.ok(
      fs.existsSync(path.join(REPO_ROOT, expectedLicFile)),
      `${row.id}: licenseFile does not exist on disk: ${expectedLicFile}`,
    );

    if (row.upstreamSourceUrl || row.upstreamRevision) {
      assert.match(row.upstreamRevision, SHA40_RE, `${row.id}: invalid upstreamRevision`);
      assert.ok(row.upstreamSourceUrl.includes(row.upstreamRevision), `${row.id}: upstreamSourceUrl missing SHA`);
      assert.doesNotMatch(row.upstreamSourceUrl, MUTABLE_REF_RE, `${row.id}: mutable ref in upstreamSourceUrl`);
    }
    if (row.vendorUrl || row.vendorRevision) {
      assert.match(row.vendorRevision, SHA40_RE, `${row.id}: invalid vendorRevision`);
      assert.ok(row.vendorUrl.includes(row.vendorRevision), `${row.id}: vendorUrl missing SHA`);
      assert.doesNotMatch(row.vendorUrl, MUTABLE_REF_RE, `${row.id}: mutable ref in vendorUrl`);
    }
  }

  assert.equal(commits.size, 1, "all packaged.json rows must share one consistent sourceCommit");

  // chip8 specifically inherits upstream + vendor archive provenance from cartridges/manifest.json
  const chip8 = packaged.find((r) => r.id === "chip8");
  assert.ok(chip8);
  assert.equal(chip8.license, REPO_DEFAULT_LICENSE);
  assert.equal(chip8.licenseSource, "repo-default");
  assert.match(chip8.upstreamRevision, SHA40_RE);
  assert.equal(
    chip8.upstreamSourceUrl,
    `https://github.com/JohnEarnest/chip8Archive/tree/${chip8.upstreamRevision}`,
  );
  assert.doesNotMatch(chip8.upstreamSourceUrl, MUTABLE_REF_RE);
  assert.match(chip8.vendorRevision, SHA40_RE);
  assert.equal(
    chip8.vendorUrl,
    `https://github.com/developing-today-vendored/chip8Archive/tree/${chip8.vendorRevision}`,
  );
  assert.doesNotMatch(chip8.vendorUrl, MUTABLE_REF_RE);
});

test("every bundled.mjs entry (apps, garden, driftline, super, platforms) carries valid license and commit-SHA sourceUrl & licenseUrl (oracle: bundled provenance completeness)", () => {
  assert.match(REPO_SOURCE_COMMIT, SHA40_RE);
  assert.equal(REPO_DEFAULT_LICENSE, "MIT OR Apache-2.0");
  assert.ok(REPO_DEFAULT_AUTHOR.length > 0);
  assert.ok(REPO_DEFAULT_COPYRIGHT.length > 0);

  for (const item of bundled) {
    assert.ok(item.license, `${item.id}: missing license`);
    assert.ok(item.author, `${item.id}: missing author`);
    assert.ok(item.copyright, `${item.id}: missing copyright`);
    assert.ok(item.sourcePath, `${item.id}: missing sourcePath`);
    assert.ok(
      fs.existsSync(path.join(REPO_ROOT, item.sourcePath)),
      `${item.id}: bundled sourcePath does not exist: ${item.sourcePath}`,
    );
    assert.match(item.sourceCommit, SHA40_RE, `${item.id}: invalid bundled sourceCommit`);
    assert.equal(
      item.sourceUrl,
      buildRepoSourceUrl(item.sourcePath, item.sourceCommit),
      `${item.id}: bundled sourceUrl mismatch`,
    );
    assert.doesNotMatch(item.sourceUrl, MUTABLE_REF_RE, `${item.id}: mutable ref in bundled sourceUrl`);
    const expectedLicFile = defaultRepoLicenseFile(item.license, item.licenseFile);
    assert.equal(
      item.licenseUrl,
      buildRepoLicenseUrl(expectedLicFile, item.sourceCommit),
      `${item.id}: bundled licenseUrl mismatch`,
    );
    assert.doesNotMatch(item.licenseUrl, MUTABLE_REF_RE, `${item.id}: mutable ref in bundled licenseUrl`);
  }

  const bundledChip8 = bundled.find((item) => item.id === "chip8");
  assert.ok(bundledChip8, "bundled.mjs must include chip8");
  assert.match(bundledChip8.upstreamRevision, SHA40_RE);
  assert.equal(
    bundledChip8.upstreamSourceUrl,
    `https://github.com/JohnEarnest/chip8Archive/tree/${bundledChip8.upstreamRevision}`,
  );
  assert.doesNotMatch(bundledChip8.upstreamSourceUrl, MUTABLE_REF_RE);
  assert.match(bundledChip8.vendorRevision, SHA40_RE);
  assert.equal(
    bundledChip8.vendorUrl,
    `https://github.com/developing-today-vendored/chip8Archive/tree/${bundledChip8.vendorRevision}`,
  );
  assert.doesNotMatch(bundledChip8.vendorUrl, MUTABLE_REF_RE);

  assert.throws(() => buildRepoSourceUrl("pkgs/id/apps/chip8", "main"), TypeError);
  assert.throws(() => buildRepoSourceUrl("pkgs/id/apps/chip8", "v1.0.0"), TypeError);

  // buildRepoLicenseUrl & defaultRepoLicenseFile validation
  assert.equal(
    buildRepoLicenseUrl(),
    `https://github.com/developing-today/code/blob/${REPO_SOURCE_COMMIT}/LICENSE-MIT`,
  );
  assert.equal(
    buildRepoLicenseUrl("LICENSE-APACHE-2.0", REPO_SOURCE_COMMIT),
    `https://github.com/developing-today/code/blob/${REPO_SOURCE_COMMIT}/LICENSE-APACHE-2.0`,
  );
  assert.equal(defaultRepoLicenseFile("MIT OR Apache-2.0"), "LICENSE-MIT");
  assert.equal(defaultRepoLicenseFile("MIT"), "LICENSE-MIT");
  assert.equal(defaultRepoLicenseFile("Apache-2.0"), "LICENSE-APACHE-2.0");
  assert.equal(defaultRepoLicenseFile("MIT", "NOTICE"), "NOTICE");
  assert.throws(() => buildRepoLicenseUrl("LICENSE-MIT", "main"), TypeError);
  assert.throws(() => buildRepoLicenseUrl("LICENSE-MIT", "v1.0.0"), TypeError);
  assert.throws(() => buildRepoLicenseUrl("../LICENSE-MIT", REPO_SOURCE_COMMIT), TypeError);
  assert.throws(() => buildRepoLicenseUrl("%2e%2e/LICENSE-MIT", REPO_SOURCE_COMMIT), TypeError);

  // Full adversarial path hardening parity with system-registry.mjs (Round 8 M4)
  assert.equal(
    buildRepoLicenseUrl("LICENSES/Apache-2.0.txt", REPO_SOURCE_COMMIT),
    `https://github.com/developing-today/code/blob/${REPO_SOURCE_COMMIT}/LICENSES/Apache-2.0.txt`,
  );
  const adversarialRepoPaths = [
    "",
    null,
    123,
    "foo/../LICENSE",
    "./LICENSE",
    "%25252e%25252e/LICENSE",
    "%2525252e%2525252e/LICENSE",
    "%252525252541/LICENSE",
    "foo%2fbar/LICENSE",
    "foo%252fbar/LICENSE",
    "foo%5cbar/LICENSE",
    "foo%255cbar/LICENSE",
    "%ff/LICENSE",
    "%25ff/LICENSE",
    "%2525ff/LICENSE",
    "%2/LICENSE",
    "%ZZ/LICENSE",
    "//LICENSE",
    "dir//LICENSE",
    "LICENSE//",
    "LIC\u202eENSE",
    "LIC\u200bENSE",
    "LIC\u2028ENSE",
    "LIC\u2029ENSE",
    "LIC%e2%80%aeENSE",
    "LIC%e2%80%8bENSE",
    "LICENSE%00",
    "LICENSE\n",
    "LICENSE\r",
    "\tLICENSE",
    " LICENSE",
    "LICENSE ",
    "LICENSE MIT",
    "LICENSE%20MIT",
    "LICENSE\"MIT",
    "LICENSE'MIT",
    "LICENSE<x>",
    "a\\b/LICENSE",
    "LICENSE?raw=1",
    "LICENSE#L1",
    "javascript:alert(1)",
    "javascript%3aalert(1)",
    "data:text/plain,MIT",
  ];
  for (const badPath of adversarialRepoPaths) {
    assert.throws(
      () => buildRepoLicenseUrl(badPath, REPO_SOURCE_COMMIT),
      TypeError,
      `buildRepoLicenseUrl must reject adversarial path: ${JSON.stringify(badPath)}`,
    );
    assert.throws(
      () => buildRepoSourceUrl(badPath, REPO_SOURCE_COMMIT),
      TypeError,
      `buildRepoSourceUrl must reject adversarial path: ${JSON.stringify(badPath)}`,
    );
  }
});

test("platform.mjs buildPlatformSourceUrl always emits 40-char commit-SHA URLs and rejects mutable/unpinned refs (oracle: zero tree/main and strict host/path pinning in platform.mjs)", () => {
  assert.match(DEFAULT_SOURCE_COMMIT, SHA40_RE);

  const url = buildPlatformSourceUrl({ path: "examples/roc-world" });
  assert.equal(
    url,
    `https://github.com/developing-today/code/tree/${DEFAULT_SOURCE_COMMIT}/pkgs/id/examples/roc-world`,
  );
  assert.doesNotMatch(url, MUTABLE_REF_RE);

  // Rejects mutable branch/tag overrides and falls back to valid commit SHA
  const customSha = "f".repeat(40);
  const fallbackUrl = `https://github.com/developing-today/code/tree/${DEFAULT_SOURCE_COMMIT}/pkgs/id/platforms/fantasy-console`;
  assert.equal(
    buildPlatformSourceUrl({ path: "platforms/fantasy-console" }, customSha),
    `https://github.com/developing-today/code/tree/${customSha}/pkgs/id/platforms/fantasy-console`,
  );
  assert.equal(
    buildPlatformSourceUrl({ path: "platforms/fantasy-console" }, "main"),
    fallbackUrl,
  );

  // Valid commit-pinned explicit sourceUrl overrides are accepted
  const validOverrides = [
    `https://github.com/developing-today/code/tree/${customSha}/pkgs/id/platforms/fantasy-console`,
    `https://www.github.com/owner/repo/blob/${customSha}/src/main.zig`,
    `https://github.com/owner/repo/commit/${customSha}`,
    `https://raw.githubusercontent.com/owner/repo/${customSha}/src/main.js`,
    `https://gitlab.com/owner/repo/-/tree/${customSha}/src`,
  ];
  for (const goodUrl of validOverrides) {
    assert.equal(
      buildPlatformSourceUrl({ path: "platforms/fantasy-console", sourceUrl: goodUrl }),
      goodUrl,
      `expected valid commit-pinned sourceUrl to be accepted: ${goodUrl}`,
    );
  }

  // Adversarial / mutable / unpinned sourceUrl overrides must be rejected and fall back
  const rejectedOverrides = [
    "https://github.com/developing-today/code/tree/main/pkgs/id/platforms/fantasy-console",
    "https://github.com/developing-today/code/tree/master/pkgs/id/platforms/fantasy-console",
    "https://github.com/owner/repo/tree/v1.0.0/src",
    "https://github.com/owner/repo/refs/heads/main/src",
    "https://github.com/owner/repo/refs/tags/v1.0.0/src",
    `https://github.com:443/owner/repo/tree/v1.0.0/file`,
    `https://github.com:443/owner/repo/tree/v1.0.0?x=${customSha}`,
    `https://user@github.com/owner/repo/tree/${customSha}`,
    `https://user:pass@github.com/owner/repo/tree/${customSha}`,
    `https://@github.com/owner/repo/tree/${customSha}`,
    `https://github.com./owner/repo/tree/v1.0.0/${customSha}`,
    `https://raw.githubusercontent.com./owner/repo/v1.0.0/${customSha}`,
    `https://github.com/owner/repo/tree/${customSha}/../main`,
    `https://github.com/owner/repo/tree/${customSha}/../v1.0.0`,
    `https://github.com/owner/repo/tree/${customSha}/%2e%2e/v1.0.0`,
    `https://github.com/owner/repo/tree/${customSha}/%252e%252e/v1.0.0`,
    `https://github.com/owner/repo/tree/${customSha}/foo%2fbar`,
    `https://raw.githubusercontent.com/owner/repo/${customSha}/../main/file.js`,
    `https://codeberg.org/owner/repo/${customSha}/../main/file`,
    "https://github.com/owner/repo",
    `https://github.com/owner/repo?ref=${customSha}`,
    "https://raw.githubusercontent.com/owner/repo/main/file.js",
    "https://raw.githubusercontent.com/owner/repo/v1.0.0/file.js",
    `https://raw.githubusercontent.com:443/owner/repo/main/file.js#${customSha}`,
    "https://evil.example.com/phish",
    `https://evil.example.com/phish?x=${customSha}`,
    `https://evil.example.com/phish#${customSha}`,
    `http://github.com/owner/repo/tree/${customSha}`,
    `javascript:alert('${customSha}')`,
  ];
  for (const badUrl of rejectedOverrides) {
    assert.equal(
      buildPlatformSourceUrl({ path: "platforms/fantasy-console", sourceUrl: badUrl }),
      fallbackUrl,
      `expected unpinned/unsafe sourceUrl to be rejected: ${badUrl}`,
    );
  }

  // Traversal or unsafe profile.path values must never produce traversal segments
  const defaultPlatformsUrl = `https://github.com/developing-today/code/tree/${DEFAULT_SOURCE_COMMIT}/pkgs/id-explorer/platforms`;
  for (const unsafePath of [
    "examples/../secret",
    "../../../tree/main",
    "examples/./secret",
    "examples/%2e%2e/secret",
    "examples/%252e%252e/secret",
    "examples//secret",
    "examples/secret?x=1",
  ]) {
    const built = buildPlatformSourceUrl({ path: unsafePath });
    assert.equal(
      built,
      defaultPlatformsUrl,
      `expected unsafe profile.path to fall back cleanly: ${unsafePath}`,
    );
    assert.ok(!built.includes(".."), `constructed URL must not contain '..': ${built}`);
  }

  // Verify no literal tree/main or blob/main remains in platform.mjs
  const platformSrc = fs.readFileSync(path.join(EXPLORER_DIR, "platforms/platform.mjs"), "utf8");
  assert.doesNotMatch(platformSrc, /github\.com\/[^\s"'`]+\/(?:tree|blob)\/(?:main|master)/i);
});

test("catalog.py validation helpers reject branch/tag/authority/unpinned URLs and tampered packaged.json rows while allowing commit-SHA drift across commits (oracle: fail-closed provenance check)", () => {
  const pyCode = `
import importlib.util, pathlib, sys
spec = importlib.util.spec_from_file_location("catalog", ${JSON.stringify(path.join(EXPLORER_DIR, "catalog.py"))})
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

sha = "a" * 40
other_sha = "b" * 40
# Valid commit-pinned URLs pass (github /tree/, /blob/, /commit/, www.github.com, raw.githubusercontent.com, generic host path segment)
for good_url in [
    f"https://github.com/developing-today/code/tree/{sha}/pkgs/id/apps/chip8",
    f"https://github.com/developing-today/code/blob/{sha}/pkgs/id/apps/chip8/app.toml",
    f"https://github.com/developing-today/code/commit/{sha}",
    f"https://www.github.com/JohnEarnest/chip8Archive/tree/{sha}",
    f"https://raw.githubusercontent.com/JohnEarnest/chip8Archive/{sha}/roms/1dcell.ch8",
    f"https://gitlab.com/owner/repo/-/tree/{sha}/src",
]:
    mod.validate_commit_pinned_url(good_url, sha, "test")

# Branch/tag/short-SHA/mismatch/authority/unpinned URLs (including spoofed query/fragment SHA) must fail
for bad_url in [
    "https://github.com/developing-today/code/tree/main/pkgs/id/apps/chip8",
    "https://github.com/developing-today/code/tree/master/pkgs/id/apps/chip8",
    "https://github.com/developing-today/code/blob/main/pkgs/id/apps/chip8/app.toml",
    "https://github.com/developing-today/code/tree/v1.0.0/pkgs/id/apps/chip8",
    "https://github.com/developing-today/code/tree/refs/heads/main/pkgs/id/apps/chip8",
    "https://github.com/developing-today/code/tree/1234567/pkgs/id/apps/chip8",
    f"https://github.com/developing-today/code/tree/{other_sha}/pkgs/id/apps/chip8",
    f"https://github.com/developing-today/code/tree/{other_sha}/pkgs/id/apps/chip8?ref={sha}",
    f"https://github.com/developing-today/code/blob/{other_sha}/pkgs/id/apps/chip8/app.toml#{sha}",
    f"https://github.com/owner/repo/commit/{other_sha}?x={sha}",
    f"https://github.com:443/owner/repo/tree/v1.0.0?x={sha}",
    f"https://user@github.com/owner/repo/tree/v1.0.0?x={sha}",
    f"https://user@github.com/owner/repo/tree/{sha}",
    f"https://@github.com/owner/repo/tree/{sha}",
    f"https://github.com./owner/repo/tree/v1.0.0/{sha}",
    f"https://raw.githubusercontent.com./owner/repo/v1.0.0/{sha}",
    f"https://github.com/owner/repo/tree/{sha}/../main",
    f"https://github.com/owner/repo/tree/{sha}/../v1.0.0",
    f"https://github.com/owner/repo/tree/{sha}/%2e%2e/v1.0.0",
    f"https://github.com/owner/repo/tree/{sha}/%252e%252e/v1.0.0",
    f"https://github.com/owner/repo/tree/{sha}/foo%2fbar",
    f"https://github.com/owner/repo/tree/{sha}/foo%00bar",
    f"https://raw.githubusercontent.com/owner/repo/{sha}/../main/file.js",
    f"https://raw.githubusercontent.com/owner/repo/{sha}/../v1.0.0/file.js",
    f"https://codeberg.org/owner/repo/{sha}/../main/file",
    f"https://raw.githubusercontent.com/JohnEarnest/chip8Archive/{other_sha}/roms/1dcell.ch8?sha={sha}",
    f"https://raw.githubusercontent.com:443/owner/repo/{other_sha}/file#{sha}",
    "https://raw.githubusercontent.com/owner/repo/main/file.js",
    "https://raw.githubusercontent.com/owner/repo/v1.0.0/file.js",
    "https://github.com/owner/repo",
    f"https://github.com/owner/repo?x={sha}",
    "https://evil.example.com/phish",
    f"https://evil.example.com/phish?x={sha}",
    f"https://evil.example.com/phish#{sha}",
    f"http://github.com/developing-today/code/tree/{sha}/pkgs/id/apps/chip8",
]:
    try:
        mod.validate_commit_pinned_url(bad_url, sha, "test")
    except ValueError:
        pass
    else:
        raise AssertionError(f"expected ValueError for {bad_url}")

# validate_packaged_source_fields catches mixed commits and tampered URLs
good_rows = [
    {"id": "a", "sourceCommit": sha, "sourcePath": "pkgs/id/apps/a", "sourceUrl": f"https://github.com/developing-today/code/tree/{sha}/pkgs/id/apps/a"},
    {"id": "b", "sourceCommit": sha, "sourcePath": "pkgs/id/apps/b", "sourceUrl": f"https://github.com/developing-today/code/tree/{sha}/pkgs/id/apps/b"},
]
mod.validate_packaged_source_fields(good_rows)

# Normalization allows different valid SHAs to compare equal when content matches
sha2 = "b" * 40
good_rows_other_sha = [
    {"id": "a", "sourceCommit": sha2, "sourcePath": "pkgs/id/apps/a", "sourceUrl": f"https://github.com/developing-today/code/tree/{sha2}/pkgs/id/apps/a"},
    {"id": "b", "sourceCommit": sha2, "sourcePath": "pkgs/id/apps/b", "sourceUrl": f"https://github.com/developing-today/code/tree/{sha2}/pkgs/id/apps/b"},
]
assert mod.normalize_for_check(good_rows) == mod.normalize_for_check(good_rows_other_sha)

# Mixed commit SHAs across rows must fail
mixed_rows = [good_rows[0], good_rows_other_sha[1]]
try:
    mod.validate_packaged_source_fields(mixed_rows)
except ValueError:
    pass
else:
    raise AssertionError("expected ValueError for mixed sourceCommit")

print("OK")
`;
  const out = execFileSync("python3", ["-I", "-c", pyCode], { encoding: "utf8" });
  assert.equal(out.trim(), "OK");
});

test("catalog.py --provenance-json emits deduplicated repo license files, Repo/GitHubRepo/DtRepo/GitCommit metadata, and enforces strict #3352 CLI flags (oracle: F15 & F16 catalog provenance)", async () => {
  const { spawnSync } = await import("node:child_process");
  const catalogScript = path.join(EXPLORER_DIR, "catalog.py");
  const dtUrl = "https://git.security.cab/developing-today/code.git";

  const run = spawnSync("python3", [catalogScript, "--provenance-json", "--dt-repo-url", dtUrl], {
    cwd: EXPLORER_DIR,
    encoding: "utf8",
  });
  assert.equal(run.status, 0, `catalog.py --provenance-json failed:\n${run.stderr}`);
  const prov = JSON.parse(run.stdout);

  assert.equal(prov.schema, "id.catalog-provenance/v1");
  assert.equal(prov.spdxExpression, "MIT OR Apache-2.0");
  assert.deepEqual(prov.spdxIds, ["MIT", "Apache-2.0"]);

  const mit = prov.licenseFiles.find((f) => f.path === "LICENSE-MIT");
  const notice = prov.licenseFiles.find((f) => f.path === "NOTICE");
  const apache = prov.licenseFiles.find((f) => f.path === "LICENSE-APACHE-2.0");
  assert.ok(mit && notice && apache, "expected LICENSE-MIT, NOTICE, and LICENSE-APACHE-2.0 in provenance");
  assert.equal(mit.sha256, notice.sha256, "LICENSE-MIT and NOTICE must deduplicate to the same SHA-256");
  assert.equal(mit.size, notice.size);
  assert.equal(mit.spdxId, "MIT");
  assert.equal(notice.spdxId, "MIT");
  assert.equal(apache.spdxId, "Apache-2.0");
  assert.notEqual(mit.sha256, apache.sha256);

  assert.equal(prov.repo.fullName, "developing-today/code");
  assert.equal(prov.githubRepo.url, "https://github.com/developing-today/code");
  assert.equal(prov.dtRepo.url, dtUrl);
  assert.equal(prov.dtRepo.host, "git.security.cab");
  assert.equal(prov.dtRepo.provider, "cloudflare-r2");
  assert.match(prov.gitCommit.sha, SHA40_RE);
  assert.equal(prov.gitCommit.url, `https://github.com/developing-today/code/commit/${prov.gitCommit.sha}`);

  // Strict #3352 CLI rejection tests
  for (const badArgs of [
    ["--unknown-flag"],
    ["--provenance-json", "--dt-repo-url"],
    ["--provenance-json", "--dt-repo-url", ""],
    ["--provenance-json", "--dt-repo-url", "http://git.security.cab/developing-today/code.git"],
    ["--provenance-json", "--dt-repo-url", "https://git.security.cab/../evil"],
    ["--provenance-json", "--dt-repo-url", "https://git.security.cab/org/.."],
    ["--provenance-json", "--dt-repo-url", "https://git.security.cab/./repo"],
    ["--provenance-json", "--dt-repo-url", "https://git.security.cab/%2e%2e/evil"],
    ["--provenance-json", "--dt-repo-url", "https://git.security.cab/%252e%252e/evil"],
    ["--provenance-json", "--dt-repo-url", "https://git.security.cab\\..\\evil"],
    ["--provenance-json", "--dt-repo-url", "https://git.security.cab/..%2f.."],
    ["--provenance-json", "--dt-repo-url", "https://git.security.cab/%2e%2e%2fevil"],
    ["--provenance-json", "--dt-repo-url", "https://git.security.cab/..%5cevil"],
    ["--provenance-json", "--dt-repo-url", "https://git.security.cab/%252e%252e%252fevil"],
    ["--provenance-json", "--dt-repo-url", "https://git.security.cab/..%255cevil"],
    ["--provenance-json", "--dt-repo-url", "https://git.security.cab/org/repo/..%2f.."],
    ["--provenance-json", "--dt-repo-url", "https://git.security.cab/org/repo/%2e%2e%2fevil"],
    ["--provenance-json", "--dt-repo-url", "https://git.security.cab/org/repo/..%5cevil"],
    ["--provenance-json", "--dt-repo-url", "https://git.security.cab/org/repo/%252e%252e%252fevil"],
    ["--provenance-json", "--dt-repo-url", "https://git.security.cab/org/repo/..%255cevil"],
    ["--check", "--dt-repo-url", dtUrl],
  ]) {
    const bad = spawnSync("python3", [catalogScript, ...badArgs], {
      cwd: EXPLORER_DIR,
      encoding: "utf8",
    });
    assert.notEqual(bad.status, 0, `expected non-zero exit for args: ${badArgs.join(" ")}`);
  }
});

