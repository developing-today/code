// Hermetic tests for F13: eligible refs/pull/* serving, fork/visibility
// isolation, tombstones, safe pack key validation, and generation/multi-pack
// selection in fleet-git-rehost.
//
// Oracle: IC-1 contract (PROJECT.md § IC-1) and git smart-HTTP protocol-v0
// pkt-line framing + security invariants (no tombstoned or untrusted fork
// ref advertised/served; no pack key escaping <owner>/<repo>/).

import assert from "node:assert/strict";
import { execFile, execFileSync } from "node:child_process";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createServer } from "node:http";
import { promisify } from "node:util";
import test from "node:test";

import worker from "../src/index.js";
import {
  buildAdvertisement,
  classifyRef,
  collectMatchedDeltaBases,
  computePackBytes,
  eligibleRefs,
  isSafeGenerationId,
  isSafePackKey,
  knownOids,
  parsePktLines,
  pktLine,
  selectPack,
} from "../src/protocol.js";

const REPO = "developing-today/code";
const OID_MAIN = "1".repeat(40);
const OID_TAG = "2".repeat(40);
const OID_TAG_PEEL = "3".repeat(40);
const OID_PR_SAME = "4".repeat(40);
const OID_PR_FORK = "5".repeat(40);
const OID_PR_IS_FORK = "6".repeat(40);
const OID_PR_UNTRUSTED = "7".repeat(40);
const OID_PR_RESTRICTED = "8".repeat(40);
const OID_PR_ALLOWLISTED = "9".repeat(40);
const OID_PR_DENIED = "a".repeat(40);
const OID_DELETED = "b".repeat(40);
const OID_TOMBSTONED_ALLOW = "c".repeat(40);
const OID_UNKNOWN = "f".repeat(40);

function makeR2(entries) {
  const calls = [];
  return {
    calls,
    async get(key) {
      calls.push(key);
      if (!(key in entries)) return null;
      const val = entries[key];
      if (val instanceof Uint8Array) {
        return {
          body: new ReadableStream({
            start(controller) {
              controller.enqueue(val);
              controller.close();
            },
          }),
        };
      }
      if (typeof val === "string") {
        return {
          async json() {
            return JSON.parse(val);
          },
        };
      }
      return {
        async json() {
          return structuredClone(val);
        },
      };
    },
  };
}

function makeUploadPackBody(wants, haves = []) {
  let body = "";
  wants.forEach((oid, idx) => {
    body += pktLine(idx === 0 ? `want ${oid} ofs-delta\n` : `want ${oid}\n`);
  });
  body += "0000";
  for (const oid of haves) {
    body += pktLine(`have ${oid}\n`);
  }
  body += pktLine("done\n");
  return body;
}

async function gzipText(text) {
  const stream = new Blob([text]).stream().pipeThrough(new CompressionStream("gzip"));
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

function makeSeededRng(seed) {
  let state = seed >>> 0;
  return () => {
    state = (state * 1664525 + 1013904223) >>> 0;
    return state / 0x100000000;
  };
}

const MIXED_DOC = {
  version: 1,
  repo: REPO,
  head_ref: "refs/heads/main",
  head: OID_MAIN,
  pack: "packs/base.pack",
  pack_bytes: 2048,
  pack_sha256: "e".repeat(64),
  generated_at: "2026-12-26T03:00:00Z",
  refs: [
    { name: "refs/heads/main", oid: OID_MAIN, peeled: null },
    { name: "refs/tags/v1", oid: OID_TAG, peeled: OID_TAG_PEEL },
    { name: "refs/pull/10/head", oid: OID_PR_SAME, peeled: null },
    { name: "refs/pull/11/head", oid: OID_PR_FORK, peeled: null, fork: true },
    { name: "refs/pull/12/head", oid: OID_PR_IS_FORK, peeled: null, is_fork: true },
    { name: "refs/pull/13/head", oid: OID_PR_UNTRUSTED, peeled: null, untrusted: true },
    { name: "refs/pull/14/head", oid: OID_PR_RESTRICTED, peeled: null, visibility: "restricted" },
    {
      name: "refs/pull/15/head",
      oid: OID_PR_ALLOWLISTED,
      peeled: null,
      fork: true,
      visibility: "public",
      eligible: true,
    },
    { name: "refs/pull/16/head", oid: OID_PR_DENIED, peeled: null, eligible: false },
    { name: "refs/heads/old-deleted", oid: OID_DELETED, peeled: null },
    {
      name: "refs/pull/17/head",
      oid: OID_TOMBSTONED_ALLOW,
      peeled: null,
      eligible: true,
    },
  ],
  tombstones: [
    { ref: "refs/heads/old-deleted", deleted_at: "2026-12-26T02:00:00Z", last_oid: OID_DELETED },
    {
      ref: "refs/pull/17/head",
      deleted_at: "2026-12-26T02:10:00Z",
      last_oid: OID_TOMBSTONED_ALLOW,
    },
  ],
};

test("fork/visibility isolation and tombstone filtering in info/refs and knownOids", () => {
  // Oracle: IC-1 fork/visibility guardrail & tombstone contract.
  const advLines = parsePktLines(buildAdvertisement(MIXED_DOC)).filter((l) => l !== null);
  const joined = advLines.join("");
  const known = knownOids(MIXED_DOC);

  for (const oid of [OID_MAIN, OID_TAG, OID_TAG_PEEL, OID_PR_SAME, OID_PR_ALLOWLISTED]) {
    assert.ok(known.has(oid), `expected eligible oid ${oid}`);
    assert.ok(joined.includes(oid), `expected advertised oid ${oid}`);
  }
  for (const oid of [
    OID_PR_FORK,
    OID_PR_IS_FORK,
    OID_PR_UNTRUSTED,
    OID_PR_RESTRICTED,
    OID_PR_DENIED,
    OID_DELETED,
    OID_TOMBSTONED_ALLOW,
  ]) {
    assert.ok(!known.has(oid), `expected hidden oid ${oid}`);
    assert.ok(!joined.includes(oid), `expected unadvertised oid ${oid}`);
  }
  assert.ok(joined.includes("refs/pull/10/head"));
  assert.ok(joined.includes("refs/pull/15/head"));
  assert.ok(!joined.includes("refs/heads/old-deleted"));
  assert.ok(!joined.includes("refs/pull/17/head"));
});

test("HTTP info/refs, repo summary, and git-upload-pack enforce isolation and serve eligible PR refs", async () => {
  // Oracle: smart-HTTP v0 response framing + IC-1 refusal of hidden OIDs.
  const baseBytes = new TextEncoder().encode("PACK-BASE");
  const r2 = makeR2({
    [`${REPO}/refs.json`]: MIXED_DOC,
    [`${REPO}/packs/base.pack`]: baseBytes,
  });

  // Repo summary reports only eligible ref count (4: main, v1, pr/10, pr/15).
  const summaryRes = await worker.fetch(new Request(`https://git.security.cab/${REPO}`), {
    REHOST: r2,
  });
  assert.equal(summaryRes.status, 200);
  assert.match(await summaryRes.text(), /4 refs,/);

  // info/refs advertises eligible PR refs and hides fork/tombstoned refs.
  const infoRes = await worker.fetch(
    new Request(`https://git.security.cab/${REPO}/info/refs?service=git-upload-pack`),
    { REHOST: r2 },
  );
  assert.equal(infoRes.status, 200);
  assert.equal(infoRes.headers.get("content-type"), "application/x-git-upload-pack-advertisement");
  const infoText = await infoRes.text();
  assert.ok(infoText.includes("refs/pull/10/head"));
  assert.ok(infoText.includes("refs/pull/15/head"));
  assert.ok(!infoText.includes("refs/pull/11/head"));
  assert.ok(!infoText.includes("refs/heads/old-deleted"));

  // Eligible PR ref can be fetched via gzip-compressed git-upload-pack.
  const compressed = await gzipText(makeUploadPackBody([OID_PR_SAME]));
  const fetchRes = await worker.fetch(
    new Request(`https://git.security.cab/${REPO}/git-upload-pack`, {
      method: "POST",
      headers: { "content-encoding": "gzip" },
      body: compressed,
    }),
    { REHOST: r2 },
  );
  assert.equal(fetchRes.status, 200);
  assert.equal(fetchRes.headers.get("content-type"), "application/x-git-upload-pack-result");
  const fetchBody = await fetchRes.text();
  assert.equal(fetchBody, `${pktLine("NAK\n")}PACK-BASE`);

  // Ineligible fork PR ref and tombstoned ref are refused with in-band ERR pkt-line.
  for (const deniedOid of [OID_PR_FORK, OID_DELETED, OID_TOMBSTONED_ALLOW, OID_UNKNOWN]) {
    const res = await worker.fetch(
      new Request(`https://git.security.cab/${REPO}/git-upload-pack`, {
        method: "POST",
        body: makeUploadPackBody([deniedOid]),
      }),
      { REHOST: r2 },
    );
    assert.equal(res.status, 200);
    const lines = parsePktLines(await res.text());
    assert.equal(lines.length, 1);
    assert.ok(lines[0].startsWith(`ERR object not in this rehost: ${deniedOid}`));
  }

  // git-receive-pack stays 403 read-only.
  const rxInfo = await worker.fetch(
    new Request(`https://git.security.cab/${REPO}/info/refs?service=git-receive-pack`),
    { REHOST: r2 },
  );
  assert.equal(rxInfo.status, 403);
  const rxPost = await worker.fetch(
    new Request(`https://git.security.cab/${REPO}/git-receive-pack`, { method: "POST" }),
    { REHOST: r2 },
  );
  assert.equal(rxPost.status, 403);
});

test("multi-pack delta selection chooses delta only on matching have+covers_oids and falls back safely", async () => {
  // Oracle: delta pack safety invariant — never serve a delta unless client
  // has a declared base OID and every want is covered by covers_oids.
  const baseBytes = new TextEncoder().encode("PACK-FULL-BASE");
  const deltaBytes = new TextEncoder().encode("PACK-DELTA-1");
  const parentOid = "0".repeat(40);
  const doc = {
    version: 1,
    repo: REPO,
    generation_id: "gen-0002",
    head_ref: "refs/heads/main",
    head: OID_MAIN,
    pack: "packs/legacy.pack",
    generated_at: "2026-12-26T03:00:00Z",
    refs: [
      { name: "refs/heads/main", oid: OID_MAIN, peeled: null },
      { name: "refs/pull/10/head", oid: OID_PR_SAME, peeled: null },
    ],
  };
  const genManifest = {
    version: 2,
    generation_id: "gen-0002",
    packs: [
      {
        key: "generations/gen-0002/delta.pack",
        bytes: deltaBytes.byteLength,
        sha256: "d".repeat(64),
        kind: "delta",
        base_oids: [parentOid],
        covers_oids: [OID_MAIN],
      },
      {
        key: "generations/gen-0002/base.pack",
        bytes: baseBytes.byteLength,
        sha256: "b".repeat(64),
        kind: "base",
      },
    ],
  };
  const r2 = makeR2({
    [`${REPO}/refs.json`]: doc,
    [`${REPO}/generations/gen-0002/manifest.json`]: genManifest,
    [`${REPO}/generations/gen-0002/delta.pack`]: deltaBytes,
    [`${REPO}/generations/gen-0002/base.pack`]: baseBytes,
  });

  // Matching have + covered want -> delta pack.
  const deltaRes = await worker.fetch(
    new Request(`https://git.security.cab/${REPO}/git-upload-pack`, {
      method: "POST",
      body: makeUploadPackBody([OID_MAIN], [parentOid]),
    }),
    { REHOST: r2 },
  );
  assert.equal(await deltaRes.text(), `${pktLine("NAK\n")}PACK-DELTA-1`);

  // Matching have, uncovered want -> safe fallback to base pack.
  const uncoveredRes = await worker.fetch(
    new Request(`https://git.security.cab/${REPO}/git-upload-pack`, {
      method: "POST",
      body: makeUploadPackBody([OID_PR_SAME], [parentOid]),
    }),
    { REHOST: r2 },
  );
  assert.equal(await uncoveredRes.text(), `${pktLine("NAK\n")}PACK-FULL-BASE`);

  // Non-matching have -> safe fallback to base pack.
  const missHaveRes = await worker.fetch(
    new Request(`https://git.security.cab/${REPO}/git-upload-pack`, {
      method: "POST",
      body: makeUploadPackBody([OID_MAIN], [OID_UNKNOWN]),
    }),
    { REHOST: r2 },
  );
  assert.equal(await missHaveRes.text(), `${pktLine("NAK\n")}PACK-FULL-BASE`);

  // Missing delta object in R2 -> clean fallback to base pack.
  const r2NoDelta = makeR2({
    [`${REPO}/refs.json`]: doc,
    [`${REPO}/generations/gen-0002/manifest.json`]: genManifest,
    [`${REPO}/generations/gen-0002/base.pack`]: baseBytes,
  });
  const fallbackRes = await worker.fetch(
    new Request(`https://git.security.cab/${REPO}/git-upload-pack`, {
      method: "POST",
      body: makeUploadPackBody([OID_MAIN], [parentOid]),
    }),
    { REHOST: r2NoDelta },
  );
  assert.equal(await fallbackRes.text(), `${pktLine("NAK\n")}PACK-FULL-BASE`);
});

test("real fresh and stale Git clients recover through the self-contained generation fallback", { timeout: 30_000 }, async (t) => {
  // Oracle: real Git clone/fetch and cat-file succeed, and the Worker serves
  // the self-contained base pack when no advertised have matches the delta's
  // required base. This exercises Git's actual smart-HTTP requests and pack
  // parser rather than synthetic pack bytes or a mocked client.
  const root = mkdtempSync(join(tmpdir(), "rehost-git-fallback-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const source = join(root, "source");
  mkdirSync(source);
  const gitClient = promisify(execFile);
  const runGitClient = async (...args) => {
    const { stdout } = await gitClient("git", args, { encoding: "utf8", timeout: 15_000 });
    return stdout.trim();
  };
  const git = (...args) => execFileSync("git", ["-C", source, ...args], { encoding: "utf8" }).trim();
  git("init", "-b", "main");
  git("config", "user.name", "rehost-test");
  git("config", "user.email", "rehost-test@example.invalid");
  writeFileSync(join(source, "history.txt"), "generation one\n");
  git("add", "history.txt");
  git("commit", "-m", "generation one");
  const gen1 = git("rev-parse", "HEAD");

  const staleClient = join(root, "stale-client");
  execFileSync("git", ["clone", `file://${source}`, staleClient], { encoding: "utf8" });

  writeFileSync(join(source, "history.txt"), "generation one\ngeneration two\n");
  git("commit", "-am", "generation two");
  const gen2 = git("rev-parse", "HEAD");
  writeFileSync(join(source, "history.txt"), "generation one\ngeneration two\ngeneration three\n");
  git("commit", "-am", "generation three");
  const head = git("rev-parse", "HEAD");

  const fullPack = execFileSync("git", ["-C", source, "pack-objects", "--revs", "--stdout"], {
    input: `${head}\n`,
  });
  const deltaPack = execFileSync("git", ["-C", source, "pack-objects", "--revs", "--stdout"], {
    input: `${head}\n^${gen2}\n`,
  });
  const fullKey = "generations/gen-20261226-01/full.pack";
  const deltaKey = "generations/gen-20261226-01/delta.pack";
  const doc = {
    version: 2,
    repo: REPO,
    generation_id: "gen-20261226-01",
    head_ref: "refs/heads/main",
    head,
    pack: "packs/legacy.pack",
    packs: [
      { key: deltaKey, kind: "delta", base_oids: [gen2], covers_oids: [head] },
      { key: fullKey, kind: "base" },
    ],
    refs: [{ name: "refs/heads/main", oid: head, peeled: null }],
  };
  const requestedPacks = [];
  const r2 = {
    async get(key) {
      if (key === `${REPO}/refs.json`) return { async json() { return doc; } };
      const packKey = key.slice(`${REPO}/`.length);
      if (packKey === fullKey || packKey === deltaKey) requestedPacks.push(packKey);
      const bytes = packKey === fullKey ? fullPack : packKey === deltaKey ? deltaPack : null;
      return bytes ? { body: new ReadableStream({ start(controller) { controller.enqueue(bytes); controller.close(); } }) } : null;
    },
  };

  const server = createServer(async (req, res) => {
    try {
      const chunks = [];
      for await (const chunk of req) chunks.push(chunk);
      const request = new Request(`http://127.0.0.1:${server.address().port}${req.url}`, {
        method: req.method,
        headers: req.headers,
        ...(chunks.length ? { body: Buffer.concat(chunks), duplex: "half" } : {}),
      });
      const response = await worker.fetch(request, { REHOST: r2 });
      res.writeHead(response.status, Object.fromEntries(response.headers));
      res.end(Buffer.from(await response.arrayBuffer()));
    } catch (error) {
      res.writeHead(500, { "content-type": "text/plain" });
      res.end(String(error));
    }
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  t.after(() => new Promise((resolve) => {
    server.close(resolve);
    server.closeAllConnections();
  }));
  const remote = `http://127.0.0.1:${server.address().port}/${REPO}`;

  const freshClient = join(root, "fresh-client");
  await runGitClient("clone", remote, freshClient);
  assert.equal(await runGitClient("-C", freshClient, "rev-parse", "HEAD"), head);

  await runGitClient("-C", staleClient, "fetch", remote, "refs/heads/main:refs/remotes/rehost/main");
  assert.equal(await runGitClient("-C", staleClient, "rev-parse", "refs/remotes/rehost/main"), head);
  await runGitClient("-C", staleClient, "cat-file", "-e", gen1);
  await runGitClient("-C", staleClient, "cat-file", "-e", gen2);
  assert.deepEqual(requestedPacks, [fullKey, fullKey]);
});

test("real Git smart-HTTP proofs: Gen-2 delta delivery, missing-delta full fallback, fork ref refusal, and atomic pointer retention", { timeout: 30_000 }, async (t) => {
  // Oracle:
  // 1. A Gen-2 client whose advertised have matches delta.base_oids receives
  //    deltaKey (not full/base) and verifies Gen-1/Gen-2/Gen-3 via cat-file -e.
  // 2. When deltaKey vanishes from R2, fetchSelectedPack() preserves parsed.wants
  //    and falls back to the covering kind="full" pack (never an uncovered base).
  // 3. Private/fork refs/pull/* refs never appear in `git ls-remote` and fetching
  //    their OIDs fails with an in-band ERR pkt-line.
  // 4. If a Gen-N+1 manifest/pack is missing or unpublished while refs.json still
  //    points at Gen-N, real Git continues reading Gen-N cleanly.
  const root = mkdtempSync(join(tmpdir(), "rehost-m2b-proofs-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const source = join(root, "source");
  mkdirSync(source);
  const gitClient = promisify(execFile);
  const runGitClient = async (...args) => {
    const { stdout } = await gitClient("git", args, { encoding: "utf8", timeout: 15_000 });
    return stdout.trim();
  };
  const git = (...args) => execFileSync("git", ["-C", source, ...args], { encoding: "utf8" }).trim();
  git("init", "-b", "main");
  git("config", "user.name", "rehost-test");
  git("config", "user.email", "rehost-test@example.invalid");

  writeFileSync(join(source, "log.txt"), "gen1\n");
  git("add", "log.txt");
  git("commit", "-m", "gen1");
  const gen1 = git("rev-parse", "HEAD");

  writeFileSync(join(source, "log.txt"), "gen1\ngen2\n");
  git("commit", "-am", "gen2");
  const gen2 = git("rev-parse", "HEAD");

  // Clone client at Gen-2 so its advertised `have` matches delta.base_oids = [gen2].
  const gen2Client = join(root, "gen2-client");
  execFileSync("git", ["clone", `file://${source}`, gen2Client], { encoding: "utf8" });
  const gen2MissingDeltaClient = join(root, "gen2-missing-delta-client");
  execFileSync("git", ["clone", `file://${source}`, gen2MissingDeltaClient], { encoding: "utf8" });

  writeFileSync(join(source, "log.txt"), "gen1\ngen2\ngen3\n");
  git("commit", "-am", "gen3");
  const gen3 = git("rev-parse", "HEAD");

  // Private fork PR commit (must NEVER appear in ls-remote or be fetchable).
  git("checkout", "-b", "secret-fork-pr", gen2);
  writeFileSync(join(source, "secret.txt"), "private fork payload\n");
  git("add", "secret.txt");
  git("commit", "-m", "secret fork pr");
  const privatePrOid = git("rev-parse", "HEAD");
  git("checkout", "main");

  const oldBasePack = execFileSync("git", ["-C", source, "pack-objects", "--revs", "--stdout"], {
    input: `${gen1}\n`,
  });
  const fullPack = execFileSync("git", ["-C", source, "pack-objects", "--revs", "--stdout"], {
    input: `${gen3}\n`,
  });
  const deltaPack = execFileSync("git", ["-C", source, "pack-objects", "--revs", "--stdout"], {
    input: `${gen3}\n^${gen2}\n`,
  });

  const oldBaseKey = "generations/gen-20261227-01/base.pack";
  const fullKey = "generations/gen-20261227-03/full.pack";
  const deltaKey = "generations/gen-20261227-03/delta.pack";

  const docGen3 = {
    version: 2,
    repo: REPO,
    generation_id: "gen-20261227-03",
    head_ref: "refs/heads/main",
    head: gen3,
    pack: oldBaseKey,
    packs: [
      { key: oldBaseKey, kind: "base", covers_oids: [gen1] },
      { key: fullKey, kind: "full", covers_oids: [gen3] },
      { key: deltaKey, kind: "delta", base_oids: [gen2], covers_oids: [gen3] },
    ],
    refs: [
      { name: "refs/heads/main", oid: gen3, peeled: null },
      { name: "refs/pull/42/head", oid: privatePrOid, peeled: null, fork: true, visibility: "private" },
    ],
  };

  let activeDoc = docGen3;
  let dropDelta = false;
  const requestedPacks = [];
  const r2 = {
    async get(key) {
      if (key === `${REPO}/refs.json`) return { async json() { return activeDoc; } };
      const packKey = key.slice(`${REPO}/`.length);
      if ([oldBaseKey, fullKey, deltaKey].includes(packKey)) {
        requestedPacks.push(packKey);
      }
      if (packKey === deltaKey && dropDelta) return null;
      const map = {
        [oldBaseKey]: oldBasePack,
        [fullKey]: fullPack,
        [deltaKey]: deltaPack,
      };
      const bytes = map[packKey];
      return bytes
        ? { body: new ReadableStream({ start(controller) { controller.enqueue(bytes); controller.close(); } }) }
        : null;
    },
  };

  const server = createServer(async (req, res) => {
    try {
      const chunks = [];
      for await (const chunk of req) chunks.push(chunk);
      const request = new Request(`http://127.0.0.1:${server.address().port}${req.url}`, {
        method: req.method,
        headers: req.headers,
        ...(chunks.length ? { body: Buffer.concat(chunks), duplex: "half" } : {}),
      });
      const response = await worker.fetch(request, { REHOST: r2 });
      res.writeHead(response.status, Object.fromEntries(response.headers));
      res.end(Buffer.from(await response.arrayBuffer()));
    } catch (error) {
      res.writeHead(500, { "content-type": "text/plain" });
      res.end(String(error));
    }
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  t.after(() => new Promise((resolve) => {
    server.close(resolve);
    server.closeAllConnections();
  }));
  const remote = `http://127.0.0.1:${server.address().port}/${REPO}`;

  // 1. Gen-2 client matching delta.base_oids receives deltaKey and has Gen-1/2/3.
  requestedPacks.length = 0;
  await runGitClient("-C", gen2Client, "fetch", remote, "refs/heads/main:refs/remotes/rehost/main");
  assert.equal(await runGitClient("-C", gen2Client, "rev-parse", "refs/remotes/rehost/main"), gen3);
  await runGitClient("-C", gen2Client, "cat-file", "-e", gen1);
  await runGitClient("-C", gen2Client, "cat-file", "-e", gen2);
  await runGitClient("-C", gen2Client, "cat-file", "-e", gen3);
  assert.deepEqual(requestedPacks, [deltaKey]);

  // 2. Missing-delta R2 object fallback serves covering fullKey (NOT uncovered oldBaseKey).
  dropDelta = true;
  requestedPacks.length = 0;
  await runGitClient("-C", gen2MissingDeltaClient, "fetch", remote, "refs/heads/main:refs/remotes/rehost/main");
  assert.equal(await runGitClient("-C", gen2MissingDeltaClient, "rev-parse", "refs/remotes/rehost/main"), gen3);
  await runGitClient("-C", gen2MissingDeltaClient, "cat-file", "-e", gen1);
  await runGitClient("-C", gen2MissingDeltaClient, "cat-file", "-e", gen2);
  await runGitClient("-C", gen2MissingDeltaClient, "cat-file", "-e", gen3);
  assert.deepEqual(requestedPacks, [deltaKey, fullKey]);
  dropDelta = false;

  // 3. Private/fork refs/pull/* never appear in `git ls-remote` and are refused on fetch.
  const lsRemote = await runGitClient("ls-remote", remote);
  assert.equal(lsRemote.includes("refs/pull/42/head"), false);
  assert.equal(lsRemote.includes(privatePrOid), false);
  const deniedFetch = await worker.fetch(
    new Request(`https://git.security.cab/${REPO}/git-upload-pack`, {
      method: "POST",
      body: makeUploadPackBody([privatePrOid]),
    }),
    { REHOST: r2 },
  );
  assert.equal(deniedFetch.status, 200);
  const deniedLines = parsePktLines(await deniedFetch.text());
  assert.ok(deniedLines[0].startsWith(`ERR object not in this rehost: ${privatePrOid}`));

  // 4. Atomic pointer retention: refs.json remains pinned to Gen-2 when Gen-3 fails to publish.
  activeDoc = {
    version: 2,
    repo: REPO,
    generation_id: "gen-20261227-02",
    head_ref: "refs/heads/main",
    head: gen2,
    pack: fullKey,
    packs: [{ key: fullKey, kind: "full", covers_oids: [gen2] }],
    refs: [{ name: "refs/heads/main", oid: gen2, peeled: null }],
  };
  const retainedClient = join(root, "retained-client");
  await runGitClient("clone", remote, retainedClient);
  assert.equal(await runGitClient("-C", retainedClient, "rev-parse", "HEAD"), gen2);
});

test("selectPack refuses unsafe pack keys and never escapes repo prefix", async () => {
  // Oracle: R2 key confinement invariant — only safe relative paths under <owner>/<repo>/.
  const badKeys = [
    "",
    "/abs/path.pack",
    "../other-repo/secret.pack",
    "packs/../../secret.pack",
    "packs/a\\b.pack",
    "packs//double.pack",
    "packs/a?b.pack",
    "packs/a#b.pack",
    "packs/a\0b.pack",
    "packs/trailing/",
    "packs/has space.pack",
  ];
  for (const key of badKeys) {
    assert.equal(isSafePackKey(key), false, `expected unsafe key rejected: ${JSON.stringify(key)}`);
  }
  assert.equal(isSafePackKey("packs/abc123.pack"), true);
  assert.equal(isSafePackKey("generations/gen-001/delta_2.pack"), true);
  assert.equal(isSafeGenerationId("gen-20261226-01"), true);
  assert.equal(isSafeGenerationId("../escape"), false);
  assert.equal(isSafeGenerationId("a/b"), false);

  // Delta without covers_oids or base_oids must fall back to base pack.
  assert.equal(
    selectPack(
      {
        pack: "packs/base.pack",
        packs: [
          { key: "packs/delta-no-covers.pack", kind: "delta", base_oids: [OID_MAIN] },
          { key: "packs/delta-no-base.pack", kind: "delta", covers_oids: [OID_PR_SAME] },
        ],
      },
      { wants: [OID_PR_SAME], haves: [OID_MAIN] },
    ).key,
    "packs/base.pack",
  );

  // Manifest with only traversal pack key fails closed (500) without calling R2.get on escaped key.
  const r2 = makeR2({
    [`${REPO}/refs.json`]: {
      head: OID_MAIN,
      head_ref: "refs/heads/main",
      pack: "../../other/secret.pack",
      refs: [{ name: "refs/heads/main", oid: OID_MAIN }],
    },
  });
  const res = await worker.fetch(
    new Request(`https://git.security.cab/${REPO}/git-upload-pack`, {
      method: "POST",
      body: makeUploadPackBody([OID_MAIN]),
    }),
    { REHOST: r2 },
  );
  assert.equal(res.status, 500);
  assert.ok(!r2.calls.some((k) => k.includes("secret.pack")));
});

test("tombstoned head_ref is excluded from knownOids and helpers handle edge cases", () => {
  // Oracle: IC-1 tombstone invariant & pack byte aggregation.
  const doc = {
    head: OID_MAIN,
    head_ref: "refs/heads/main",
    refs: [{ name: "refs/heads/main", oid: OID_MAIN }],
    tombstones: [{ ref: "refs/heads/main", deleted_at: "2026-12-26T01:00:00Z", last_oid: OID_MAIN }],
  };
  assert.equal(knownOids(doc).size, 0);
  assert.equal(eligibleRefs(doc).length, 0);
  assert.equal(classifyRef("refs/heads/main"), "head");
  assert.equal(classifyRef("refs/tags/v1"), "tag");
  assert.equal(classifyRef("refs/pull/42/head"), "pull");
  assert.equal(classifyRef("refs/notes/commits"), "other");
  assert.equal(computePackBytes({ pack_bytes: 500 }), 500);
  assert.equal(computePackBytes({ packs: [{ bytes: 100 }, { bytes: 250 }, { bytes: -5 }] }), 350);
  assert.equal(computePackBytes({}), 0);
});

test("property: randomized ref eligibility and tombstone isolation invariants (500 cases)", () => {
  // Oracle: invariant check over 500 generated manifests — no tombstoned ref
  // ever survives into eligibleRefs/advertisement/knownOids, and no ref marked
  // fork/is_fork/untrusted/non-public survives unless eligible === true.
  const rng = makeSeededRng(0x32234f13);
  const visChoices = [undefined, "public", "restricted", "private"];

  for (let trial = 0; trial < 500; trial += 1) {
    const count = 1 + Math.floor(rng() * 15);
    const refs = [];
    const tombstones = [];
    const headOid = `00000000000000000000000000000000${trial.toString(16).padStart(8, "0")}`;

    for (let i = 0; i < count; i += 1) {
      const kind = i % 3 === 0 ? "pull" : i % 3 === 1 ? "heads" : "tags";
      const name = `refs/${kind}/item-${i}`;
      const oid = `${(trial + 1).toString(16).padStart(8, "0")}${i.toString(16).padStart(32, "0")}`;
      const ref = { name, oid, peeled: null };
      if (rng() < 0.25) ref.fork = true;
      if (rng() < 0.2) ref.is_fork = true;
      if (rng() < 0.2) ref.untrusted = true;
      const vis = visChoices[Math.floor(rng() * visChoices.length)];
      if (vis !== undefined) ref.visibility = vis;
      const eligRoll = rng();
      if (eligRoll < 0.15) ref.eligible = true;
      else if (eligRoll < 0.25) ref.eligible = false;
      refs.push(ref);
      if (rng() < 0.2) tombstones.push({ ref: name, deleted_at: "2026-12-26T00:00:00Z", last_oid: oid });
    }

    const doc = { head: headOid, head_ref: "refs/heads/main", refs, tombstones };
    const tombSet = new Set(tombstones.map((t) => t.ref));
    const filtered = eligibleRefs(doc);
    const advText = parsePktLines(buildAdvertisement(doc))
      .filter((l) => l !== null)
      .join("");
    const known = knownOids(doc);

    for (const ref of filtered) {
      assert.equal(tombSet.has(ref.name), false, `trial ${trial}: tombstoned ref leaked: ${ref.name}`);
      assert.notEqual(ref.eligible, false, `trial ${trial}: eligible:false ref leaked: ${ref.name}`);
      assert.notEqual(ref.untrusted, true, `trial ${trial}: untrusted ref leaked: ${ref.name}`);
      if (ref.visibility != null) {
        assert.equal(ref.visibility, "public", `trial ${trial}: non-public ref leaked: ${ref.name}`);
      }
      if (ref.fork === true || ref.is_fork === true) {
        assert.equal(ref.eligible, true, `trial ${trial}: fork ref leaked without eligible:true`);
      }
      assert.ok(known.has(ref.oid));
    }

    for (const ref of refs) {
      const hardDenied =
        tombSet.has(ref.name) ||
        ref.eligible === false ||
        ref.untrusted === true ||
        (ref.visibility != null && ref.visibility !== "public");
      const expected =
        !hardDenied &&
        (ref.eligible === true || !(ref.fork === true || ref.is_fork === true));
      const inAdv = advText.includes(` ${ref.name}\n`) || advText.includes(` ${ref.name}\0`);
      assert.equal(inAdv, expected, `trial ${trial}: advertisement mismatch for ${ref.name}`);
      if (!expected) {
        assert.equal(known.has(ref.oid), false, `trial ${trial}: ineligible oid leaked into knownOids`);
      }
    }
  }
});

test("M3 remediation: conjunctive base_oids, isEligibleRef precedence, tombstoned HEAD, corrupt gzip, and >1MB gzip bomb", async () => {
  // 1. Conjunctive base_oids: partial have set must fall back to base pack.
  const c1 = "1".repeat(40);
  const c2 = "2".repeat(40);
  const c3 = "3".repeat(40);
  const multiDoc = {
    head: c3,
    head_ref: "refs/heads/main",
    pack: "packs/base.pack",
    packs: [
      { key: "packs/base.pack", kind: "base", bytes: 100, covers_oids: [c1] },
      { key: "packs/delta3.pack", kind: "delta", bytes: 20, base_oids: [c1, c2], covers_oids: [c3] },
    ],
    refs: [{ name: "refs/heads/main", oid: c3 }],
  };
  assert.equal(selectPack(multiDoc, { wants: [c3], haves: [c1] }).key, "packs/base.pack");
  assert.equal(selectPack(multiDoc, { wants: [c3], haves: [c2] }).key, "packs/base.pack");
  assert.equal(selectPack(multiDoc, { wants: [c3], haves: [c1, c2] }).key, "packs/delta3.pack");

  // 2. untrusted:true and non-public visibility ALWAYS reject even with eligible:true.
  const overrideDoc = {
    head: OID_MAIN,
    head_ref: "refs/heads/main",
    refs: [
      { name: "refs/heads/main", oid: OID_MAIN },
      { name: "refs/pull/20/head", oid: OID_PR_UNTRUSTED, untrusted: true, eligible: true },
      { name: "refs/pull/21/head", oid: OID_PR_RESTRICTED, visibility: "private", eligible: true },
      { name: "refs/pull/22/head", oid: OID_PR_FORK, visibility: "restricted", eligible: true },
      { name: "refs/pull/23/head", oid: OID_PR_ALLOWLISTED, fork: true, visibility: "public", eligible: true },
    ],
  };
  const overrideNames = eligibleRefs(overrideDoc).map((r) => r.name);
  assert.deepEqual(overrideNames, ["refs/heads/main", "refs/pull/23/head"]);

  // 3. Tombstoned head_ref must NOT appear in buildAdvertisement HEAD line.
  const tombHeadDoc = {
    head: OID_MAIN,
    head_ref: "refs/heads/main",
    refs: [
      { name: "refs/heads/main", oid: OID_MAIN },
      { name: "refs/heads/feat", oid: OID_PR_SAME },
    ],
    tombstones: [{ ref: "refs/heads/main", deleted_at: "2026-12-26T01:00:00Z", last_oid: OID_MAIN }],
  };
  const tombAdv = parsePktLines(buildAdvertisement(tombHeadDoc)).filter((l) => l !== null).join("");
  assert.equal(tombAdv.includes(OID_MAIN), false);
  assert.equal(tombAdv.includes("HEAD"), false);
  assert.equal(tombAdv.includes(OID_PR_SAME), true);

  // Empty repo when head_ref is tombstoned and no other refs remain.
  const emptyTombAdv = parsePktLines(
    buildAdvertisement({
      head: OID_MAIN,
      head_ref: "refs/heads/main",
      refs: [{ name: "refs/heads/main", oid: OID_MAIN }],
      tombstones: [{ ref: "refs/heads/main", deleted_at: "2026-12-26T01:00:00Z", last_oid: OID_MAIN }],
    }),
  )
    .filter((l) => l !== null)
    .join("");
  assert.equal(emptyTombAdv.includes(OID_MAIN), false);
  assert.equal(emptyTombAdv.includes("capabilities^{}"), true);

  // 4. Corrupt gzip returns clean 400 (no uncaught exception).
  const r2 = makeR2({
    [`${REPO}/refs.json`]: MIXED_DOC,
    [`${REPO}/packs/base.pack`]: new TextEncoder().encode("PACK-BASE"),
  });
  const badGzipRes = await worker.fetch(
    new Request(`https://git.security.cab/${REPO}/git-upload-pack`, {
      method: "POST",
      headers: { "content-encoding": "gzip" },
      body: new Uint8Array([0x1f, 0x8b, 0xff, 0xff, 0xde, 0xad, 0xbe, 0xef]),
    }),
    { REHOST: r2 },
  );
  assert.equal(badGzipRes.status, 400);

  // 5. >1MB decompressed gzip bomb aborts streaming decompression with clean 400.
  const bombPayload = "A".repeat(1024 * 1024 + 4096);
  const bombCompressed = await gzipText(bombPayload);
  assert.ok(bombCompressed.byteLength < 100_000, "bomb fixture should compress tightly");
  const bombRes = await worker.fetch(
    new Request(`https://git.security.cab/${REPO}/git-upload-pack`, {
      method: "POST",
      headers: { "content-encoding": "gzip" },
      body: bombCompressed,
    }),
    { REHOST: r2 },
  );
  assert.equal(bombRes.status, 400);
  assert.match(await bombRes.text(), /too large/);
});

test("buildAdvertisement suppresses HEAD and symref=HEAD when head_ref is ineligible or missing", () => {
  // Oracle: HEAD line and symref=HEAD are emitted only when doc.head_ref is
  // present in eligibleRefs(doc), not merely absent from tombstones.
  const cases = [
    { label: "untrusted head_ref", headRefEntry: { name: "refs/heads/main", oid: OID_MAIN, untrusted: true } },
    { label: "private head_ref", headRefEntry: { name: "refs/heads/main", oid: OID_MAIN, visibility: "private" } },
    { label: "internal head_ref", headRefEntry: { name: "refs/heads/main", oid: OID_MAIN, visibility: "internal" } },
    { label: "restricted head_ref", headRefEntry: { name: "refs/heads/main", oid: OID_MAIN, visibility: "restricted" } },
    { label: "eligible:false head_ref", headRefEntry: { name: "refs/heads/main", oid: OID_MAIN, eligible: false } },
    { label: "absent head_ref", headRefEntry: null },
  ];
  for (const tc of cases) {
    const refs = tc.headRefEntry
      ? [tc.headRefEntry, { name: "refs/heads/other", oid: OID_PR_SAME }]
      : [{ name: "refs/heads/other", oid: OID_PR_SAME }];
    const adv = parsePktLines(
      buildAdvertisement({
        head: OID_MAIN,
        head_ref: "refs/heads/main",
        refs,
      }),
    )
      .filter((l) => l !== null)
      .join("");
    assert.equal(adv.includes(" HEAD\0"), false, `${tc.label}: HEAD line leaked`);
    assert.equal(adv.includes("symref=HEAD:"), false, `${tc.label}: symref=HEAD leaked`);
    assert.equal(adv.includes(OID_MAIN), false, `${tc.label}: ineligible head oid leaked`);
    assert.equal(adv.includes(OID_PR_SAME), true, `${tc.label}: eligible other ref missing`);
  }
});

test("uploadPack zero-copy streaming supports FixedLengthStream, ctx.waitUntil, TransformStream fallback, and early cancel", async () => {
  // Oracle: uploadPack pipes multi-chunk pack bodies with exact prefix + pack bytes
  // (using FixedLengthStream when available + pack.size is finite, registering pump
  // with ctx.waitUntil, and cancelling pack.body cleanly on early consumer abort).
  const chunk1 = new TextEncoder().encode("PACK-CHUNK-1-");
  const chunk2 = new TextEncoder().encode("PACK-CHUNK-2-END");
  const totalPackLen = chunk1.byteLength + chunk2.byteLength;
  const expectedPrefix = pktLine("NAK\n");

  const doc = {
    version: 1,
    repo: REPO,
    head_ref: "refs/heads/main",
    head: OID_MAIN,
    pack: "packs/base.pack",
    refs: [{ name: "refs/heads/main", oid: OID_MAIN, peeled: null }],
  };

  function makeChunkedR2(onCancel = null) {
    return {
      async get(key) {
        if (key === `${REPO}/refs.json`) return { async json() { return doc; } };
        if (key === `${REPO}/packs/base.pack`) {
          return {
            size: totalPackLen,
            body: new ReadableStream({
              start(controller) {
                controller.enqueue(chunk1);
                controller.enqueue(chunk2);
                controller.close();
              },
              cancel(reason) {
                if (onCancel) onCancel(reason);
              },
            }),
          };
        }
        return null;
      },
    };
  }

  // 1. TransformStream fallback (default Node 22 environment without FixedLengthStream)
  const waitUntilPromises = [];
  const resFallback = await worker.fetch(
    new Request(`https://git.security.cab/${REPO}/git-upload-pack`, {
      method: "POST",
      body: makeUploadPackBody([OID_MAIN]),
    }),
    { REHOST: makeChunkedR2() },
    { waitUntil(p) { waitUntilPromises.push(p); } },
  );
  assert.equal(resFallback.status, 200);
  assert.equal(
    resFallback.headers.get("content-length"),
    String(expectedPrefix.length + totalPackLen),
  );
  assert.equal(await resFallback.text(), `${expectedPrefix}PACK-CHUNK-1-PACK-CHUNK-2-END`);
  assert.equal(waitUntilPromises.length, 1);
  await waitUntilPromises[0];

  // 2. Simulated Cloudflare Workers FixedLengthStream
  const flsLengths = [];
  const prevFls = globalThis.FixedLengthStream;
  globalThis.FixedLengthStream = class FakeFixedLengthStream extends TransformStream {
    constructor(expectedLen) {
      super();
      flsLengths.push(expectedLen);
    }
  };
  try {
    const flsWaitUntil = [];
    const resFls = await worker.fetch(
      new Request(`https://git.security.cab/${REPO}/git-upload-pack`, {
        method: "POST",
        body: makeUploadPackBody([OID_MAIN]),
      }),
      { REHOST: makeChunkedR2() },
      { waitUntil(p) { flsWaitUntil.push(p); } },
    );
    assert.equal(resFls.status, 200);
    assert.equal(await resFls.text(), `${expectedPrefix}PACK-CHUNK-1-PACK-CHUNK-2-END`);
    assert.deepEqual(flsLengths, [expectedPrefix.length + totalPackLen]);
    assert.equal(flsWaitUntil.length, 1);
    await flsWaitUntil[0];
  } finally {
    if (prevFls === undefined) delete globalThis.FixedLengthStream;
    else globalThis.FixedLengthStream = prevFls;
  }

  // 3. Early consumer cancellation (like bounded 20-byte header probe) cancels pack.body cleanly
  let cancelled = false;
  const cancelWaitUntil = [];
  const slowR2 = {
    async get(key) {
      if (key === `${REPO}/refs.json`) return { async json() { return doc; } };
      return {
        size: 1024 * 1024,
        body: new ReadableStream({
          pull(controller) {
            controller.enqueue(new Uint8Array(64));
          },
          cancel() {
            cancelled = true;
          },
        }),
      };
    },
  };
  const resCancel = await worker.fetch(
    new Request(`https://git.security.cab/${REPO}/git-upload-pack`, {
      method: "POST",
      body: makeUploadPackBody([OID_MAIN]),
    }),
    { REHOST: slowR2 },
    { waitUntil(p) { cancelWaitUntil.push(p); } },
  );
  const reader = resCancel.body.getReader();
  const first = await reader.read();
  assert.equal(first.done, false);
  await reader.cancel();
  await cancelWaitUntil[0];
  assert.equal(cancelled, true);
});

test("real Git stateless-RPC v0 multi-POST fetch (>16 commits) negotiates delta via multi_ack_detailed", { timeout: 30_000 }, async (t) => {
  // Oracle: a real Git client with 24 local commits (> INITIAL_FLUSH=16) sends
  // multiple POSTs where POST #1 has done=false; the Worker must reply with
  // ACK <base> common/ready + NAK (no premature PACK!) so POST #2 selects the
  // delta pack and `git fetch` succeeds with exact HEAD parity.
  const root = mkdtempSync(join(tmpdir(), "rehost-multipost-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const source = join(root, "source");
  mkdirSync(source);
  const gitClient = promisify(execFile);
  const runGitClient = async (...args) => {
    const { stdout } = await gitClient("git", args, { encoding: "utf8", timeout: 15_000 });
    return stdout.trim();
  };
  const git = (...args) => execFileSync("git", ["-C", source, ...args], { encoding: "utf8" }).trim();
  git("init", "-b", "main");
  git("config", "user.name", "rehost-test");
  git("config", "user.email", "rehost-test@example.invalid");
  for (let i = 1; i <= 24; i += 1) {
    writeFileSync(join(source, "n.txt"), `commit ${i}\n`);
    git("add", "n.txt");
    git("commit", "-m", `c${i}`);
  }
  const baseOid = git("rev-parse", "HEAD");
  const client = join(root, "client");
  execFileSync("git", ["clone", "--quiet", `file://${source}`, client], { encoding: "utf8" });

  writeFileSync(join(source, "n.txt"), "commit 25\n");
  git("commit", "-am", "c25");
  const head = git("rev-parse", "HEAD");

  const fullPack = execFileSync("git", ["-C", source, "pack-objects", "--revs", "--delta-base-offset", "--stdout"], {
    input: `${head}\n`,
  });
  const deltaPack = execFileSync("git", ["-C", source, "pack-objects", "--revs", "--delta-base-offset", "--stdout"], {
    input: `${head}\n^${baseOid}\n`,
  });
  const doc = {
    version: 1,
    repo: REPO,
    generation_id: "gen-20261231-25",
    head_ref: "refs/heads/main",
    head,
    pack: "packs/full.pack",
    packs: [
      { key: "packs/full.pack", kind: "full", bytes: fullPack.length, covers_oids: [head] },
      { key: "packs/delta.pack", kind: "delta", bytes: deltaPack.length, base_oids: [baseOid], covers_oids: [head] },
    ],
    refs: [{ name: "refs/heads/main", oid: head, peeled: null }],
  };
  const requestedPacks = [];
  let postCount = 0;
  const r2 = {
    async get(key) {
      if (key === `${REPO}/refs.json`) return { async json() { return doc; } };
      const packKey = key.slice(`${REPO}/`.length);
      requestedPacks.push(packKey);
      const bytes = packKey === "packs/delta.pack" ? deltaPack : packKey === "packs/full.pack" ? fullPack : null;
      return bytes
        ? {
            size: bytes.length,
            body: new ReadableStream({ start(c) { c.enqueue(bytes); c.close(); } }),
          }
        : null;
    },
  };

  const server = createServer(async (req, res) => {
    try {
      const chunks = [];
      for await (const ch of req) chunks.push(ch);
      if (req.method === "POST" && req.url.endsWith("/git-upload-pack")) postCount += 1;
      const request = new Request(`http://127.0.0.1:${server.address().port}${req.url}`, {
        method: req.method,
        headers: req.headers,
        ...(chunks.length ? { body: Buffer.concat(chunks), duplex: "half" } : {}),
      });
      const response = await worker.fetch(request, { REHOST: r2 });
      res.writeHead(response.status, Object.fromEntries(response.headers));
      res.end(Buffer.from(await response.arrayBuffer()));
    } catch (error) {
      res.writeHead(500, { "content-type": "text/plain" });
      res.end(String(error));
    }
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  t.after(() => new Promise((resolve) => {
    server.close(resolve);
    server.closeAllConnections();
  }));
  const remote = `http://127.0.0.1:${server.address().port}/${REPO}`;

  await runGitClient("-C", client, "fetch", remote, "refs/heads/main:refs/remotes/rehost/main");
  assert.equal(await runGitClient("-C", client, "rev-parse", "refs/remotes/rehost/main"), head);
  assert.ok(postCount >= 2, `expected multi-POST negotiation (>16 commits), got ${postCount}`);
  assert.deepEqual(requestedPacks, ["packs/delta.pack"]);
});

test("knownOids excludes ineligible non-tombstoned HEAD, collectMatchedDeltaBases ignores unsafe pack keys, and index.js requires safe integer pack.size", async () => {
  // Oracle (Challenger Minor #1 + Reviewer Rec #2 & #3):
  // 1. When head_ref is marked visibility="private" / eligible=false WITHOUT a tombstone,
  //    BOTH buildAdvertisement() and knownOids() MUST exclude doc.head.
  // 2. collectMatchedDeltaBases() MUST ignore delta packs with unsafe keys (e.g. ../evil.pack).
  // 3. uploadPack() MUST reject non-safe-integer pack.size (e.g. 12.5 or MAX_SAFE_INTEGER+2)
  //    when deciding whether to use FixedLengthStream / content-length.
  const privateHeadOid = "f".repeat(40);
  const publicOtherOid = "e".repeat(40);
  const ineligibleHeadDoc = {
    version: 1,
    repo: REPO,
    head_ref: "refs/heads/main",
    head: privateHeadOid,
    pack: "packs/base.pack",
    refs: [
      { name: "refs/heads/main", oid: privateHeadOid, peeled: null, visibility: "private", eligible: false },
      { name: "refs/heads/public", oid: publicOtherOid, peeled: null, visibility: "public", eligible: true },
    ],
  };
  const adv = buildAdvertisement(ineligibleHeadDoc);
  assert.equal(adv.includes(privateHeadOid), false);
  const known = knownOids(ineligibleHeadDoc);
  assert.equal(known.has(privateHeadOid), false);
  assert.equal(known.has(publicOtherOid), true);

  const unsafePackDoc = {
    packs: [
      { key: "../escape.pack", kind: "delta", base_oids: [OID_TAG], covers_oids: [OID_MAIN] },
      { key: "packs/safe-delta.pack", kind: "delta", base_oids: [publicOtherOid], covers_oids: [OID_MAIN] },
    ],
  };
  assert.deepEqual(
    collectMatchedDeltaBases(unsafePackDoc, [OID_TAG, publicOtherOid]),
    [publicOtherOid],
  );

  // Non-integer pack.size must NOT set content-length or invoke FixedLengthStream.
  const flsCalled = [];
  const prevFls = globalThis.FixedLengthStream;
  globalThis.FixedLengthStream = class FakeFixedLengthStream extends TransformStream {
    constructor(n) {
      super();
      flsCalled.push(n);
    }
  };
  try {
    const chunk = new TextEncoder().encode("PACKDATA");
    const doc = {
      version: 1,
      repo: REPO,
      head_ref: "refs/heads/main",
      head: OID_MAIN,
      pack: "packs/base.pack",
      refs: [{ name: "refs/heads/main", oid: OID_MAIN, peeled: null }],
    };
    for (const badSize of [12.5, Number.MAX_SAFE_INTEGER + 2, -1]) {
      const r2 = {
        async get(key) {
          if (key === `${REPO}/refs.json`) return { async json() { return doc; } };
          return {
            size: badSize,
            body: new ReadableStream({ start(c) { c.enqueue(chunk); c.close(); } }),
          };
        },
      };
      const res = await worker.fetch(
        new Request(`https://git.security.cab/${REPO}/git-upload-pack`, {
          method: "POST",
          body: makeUploadPackBody([OID_MAIN]),
        }),
        { REHOST: r2 },
      );
      assert.equal(res.status, 200);
      assert.equal(res.headers.get("content-length"), null);
      assert.equal(await res.text(), `${pktLine("NAK\n")}PACKDATA`);
    }
    assert.deepEqual(flsCalled, []);
  } finally {
    if (prevFls === undefined) delete globalThis.FixedLengthStream;
    else globalThis.FixedLengthStream = prevFls;
  }
});


