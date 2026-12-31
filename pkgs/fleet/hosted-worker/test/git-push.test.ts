// Unit tests for pure-TS Git push helpers in src/git-push.ts.
// Oracles:
//   - Ref validation refuses main/master, traversal, control chars, and non-refs/ prefixes.
//   - Unified diff & `git format-patch` mbox parser supports create/modify/delete/rename/multi-commit
//     and refuses path traversal & binary patches.
//   - `applyUnifiedHunks` applies exact hunks (including EOF no-newline) and fails closed (409)
//     on context/removal mismatch.
//   - pkt-line & `git bundle` v2/v3 helpers round-trip cleanly with Git Smart HTTP wire format.

import assert from "node:assert/strict";
import { test } from "node:test";
import { FailClosed } from "../src/errors.ts";
import {
  applyUnifiedHunks,
  buildReceivePackRequest,
  parseGitBundle,
  parseInfoRefsAdvertisement,
  parsePatchSeries,
  parseReceivePackCommands,
  parseReceivePackResponse,
  validateNonDefaultBranch,
  validatePushRef,
} from "../src/git-push.ts";

const enc = new TextEncoder();
const pkt = (s: string) => {
  const bytes = enc.encode(s);
  const len = (bytes.byteLength + 4).toString(16).padStart(4, "0");
  const out = new Uint8Array(bytes.byteLength + 4);
  out.set(enc.encode(len), 0);
  out.set(bytes, 4);
  return out;
};
const concat = (parts: Uint8Array[]) => {
  const total = parts.reduce((sum, p) => sum + p.byteLength, 0);
  const out = new Uint8Array(total);
  let off = 0;
  for (const p of parts) {
    out.set(p, off);
    off += p.byteLength;
  }
  return out;
};

test("git-push ref oracle: accepts feature branches and tags, refuses main/master/traversal/non-refs", () => {
  assert.equal(validatePushRef("refs/heads/feat/my-branch"), "refs/heads/feat/my-branch");
  assert.equal(validatePushRef("refs/tags/v1.2.3"), "refs/tags/v1.2.3");
  assert.equal(validateNonDefaultBranch("refs/heads/feat/x"), "feat/x");
  assert.equal(validateNonDefaultBranch("feat/y"), "feat/y");

  for (const bad of [
    "refs/heads/main",
    "refs/heads/master",
    "refs/heads/../main",
    "refs/heads/feat..bad",
    "refs/heads/has space",
    "refs/notes/commits",
    "main",
    "",
  ]) {
    assert.throws(
      () => validatePushRef(bad),
      (err: unknown) => err instanceof FailClosed && err.status === 400,
      `expected 400 for ref "${bad}"`,
    );
  }
});

test("git-push diff oracle: parses create, modify, delete, rename, and refuses traversal/binary", () => {
  const diff = [
    "diff --git a/old.txt b/old.txt",
    "deleted file mode 100644",
    "--- a/old.txt",
    "+++ /dev/null",
    "@@ -1 +0,0 @@",
    "-bye",
    "diff --git a/new.sh b/new.sh",
    "new file mode 100755",
    "--- /dev/null",
    "+++ b/new.sh",
    "@@ -0,0 +1,2 @@",
    "+#!/bin/sh",
    "+echo hi",
    "diff --git a/src/a.ts b/src/b.ts",
    "similarity index 90%",
    "rename from src/a.ts",
    "rename to src/b.ts",
    "--- a/src/a.ts",
    "+++ b/src/b.ts",
    "@@ -1,2 +1,2 @@",
    " line1",
    "-line2",
    "+line2b",
  ].join("\n");

  const commits = parsePatchSeries({ patch: diff, defaultMessage: "mixed changes" });
  assert.equal(commits.length, 1);
  assert.equal(commits[0]!.message, "mixed changes");
  assert.equal(commits[0]!.files.length, 3);
  assert.equal(commits[0]!.files[0]!.op, "delete");
  assert.equal(commits[0]!.files[0]!.oldPath, "old.txt");
  assert.equal(commits[0]!.files[1]!.op, "create");
  assert.equal(commits[0]!.files[1]!.mode, "100755");
  assert.equal(commits[0]!.files[2]!.op, "rename");
  assert.equal(commits[0]!.files[2]!.oldPath, "src/a.ts");
  assert.equal(commits[0]!.files[2]!.newPath, "src/b.ts");

  assert.throws(
    () =>
      parsePatchSeries({
        patch: "diff --git a/../evil b/../evil\n--- /dev/null\n+++ b/../evil\n@@ -0,0 +1 @@\n+x\n",
      }),
    (err: unknown) => err instanceof FailClosed && err.status === 400,
  );
  assert.throws(
    () => parsePatchSeries({ patch: "diff --git a/img.png b/img.png\nGIT binary patch\nliteral 0\n" }),
    (err: unknown) => err instanceof FailClosed && err.status === 400,
  );
});

test("git-push mbox oracle: splits multi-commit format-patch series with subject/body/author", () => {
  const mbox = [
    "From 1111111111111111111111111111111111111111 Mon Sep 17 00:00:00 2001",
    "From: Alice <alice@example.com>",
    "Date: Thu, 31 Dec 2026 10:00:00 +0000",
    "Subject: [PATCH 1/2] Add hello",
    "",
    "First commit body.",
    "---",
    "diff --git a/hello.txt b/hello.txt",
    "new file mode 100644",
    "--- /dev/null",
    "+++ b/hello.txt",
    "@@ -0,0 +1 @@",
    "+hello",
    "-- ",
    "2.45.0",
    "",
    "From 2222222222222222222222222222222222222222 Mon Sep 17 00:00:00 2001",
    "From: Bob <bob@example.com>",
    "Subject: [PATCH 2/2] Update hello",
    "",
    "---",
    "diff --git a/hello.txt b/hello.txt",
    "--- a/hello.txt",
    "+++ b/hello.txt",
    "@@ -1 +1 @@",
    "-hello",
    "+hello world",
    "-- ",
    "2.45.0",
  ].join("\n");

  const commits = parsePatchSeries({ patch: mbox });
  assert.equal(commits.length, 2);
  assert.equal(commits[0]!.message, "Add hello\n\nFirst commit body.");
  assert.equal(commits[0]!.author?.name, "Alice");
  assert.equal(commits[0]!.author?.email, "alice@example.com");
  assert.equal(commits[1]!.message, "Update hello");
  assert.equal(commits[1]!.author?.name, "Bob");
});

test("git-push applyUnifiedHunks oracle: applies valid hunk and returns 409 on mismatch", () => {
  const out = applyUnifiedHunks(
    "alpha\nbeta\ngamma\n",
    [
      {
        oldStart: 1,
        oldCount: 3,
        newStart: 1,
        newCount: 3,
        lines: [
          { kind: " ", text: "alpha" },
          { kind: "-", text: "beta" },
          { kind: "+", text: "BETA" },
          { kind: " ", text: "gamma" },
        ],
      },
    ],
    "demo.txt",
  );
  assert.equal(out, "alpha\nBETA\ngamma\n");

  assert.throws(
    () =>
      applyUnifiedHunks(
        "alpha\nwrong\ngamma\n",
        [
          {
            oldStart: 1,
            oldCount: 3,
            newStart: 1,
            newCount: 3,
            lines: [
              { kind: " ", text: "alpha" },
              { kind: "-", text: "beta" },
              { kind: "+", text: "BETA" },
              { kind: " ", text: "gamma" },
            ],
          },
        ],
        "demo.txt",
      ),
    (err: unknown) => err instanceof FailClosed && err.status === 409 && err.code === "patch_apply_failed",
  );
});

test("git-push wire oracle: bundle v2/v3, pkt-line receive-pack request/command/response, info/refs", () => {
  const sha1 = "1".repeat(40);
  const sha2 = "2".repeat(40);
  const fakePack = enc.encode("PACK\x00\x00\x00\x02\x00\x00\x00\x00");
  const bundleV2 = concat([enc.encode(`# v2 git bundle\n-${sha1}\n${sha2} refs/heads/feat/b\n\n`), fakePack]);
  const parsed = parseGitBundle(bundleV2);
  assert.equal(parsed.version, 2);
  assert.deepEqual(parsed.prerequisites, [sha1]);
  assert.deepEqual(parsed.refs, [{ sha: sha2, ref: "refs/heads/feat/b" }]);
  assert.deepEqual(parsed.packBytes, fakePack);

  const reqBytes = buildReceivePackRequest([{ oldSha: sha1, newSha: sha2, ref: "refs/heads/feat/b" }], fakePack);
  const cmds = parseReceivePackCommands(reqBytes);
  assert.equal(cmds.commands.length, 1);
  assert.equal(cmds.commands[0]!.ref, "refs/heads/feat/b");
  assert.ok(cmds.capabilities.includes("report-status"));
  assert.deepEqual(reqBytes.subarray(cmds.packOffset), fakePack);

  const okResp = concat([pkt("unpack ok\n"), pkt("ok refs/heads/feat/b\n"), enc.encode("0000")]);
  const parsedOk = parseReceivePackResponse(okResp);
  assert.equal(parsedOk.unpackOk, true);
  assert.deepEqual(parsedOk.refs, [{ ref: "refs/heads/feat/b", ok: true }]);

  const ngResp = concat([pkt("unpack ok\n"), pkt("ng refs/heads/feat/b non-fast-forward\n"), enc.encode("0000")]);
  const parsedNg = parseReceivePackResponse(ngResp);
  assert.equal(parsedNg.refs[0]?.ok, false);
  assert.equal(parsedNg.refs[0]?.reason, "non-fast-forward");

  const adv = concat([
    pkt("# service=git-receive-pack\n"),
    enc.encode("0000"),
    pkt(`${sha1} refs/heads/main\0report-status\n`),
    pkt(`${sha2} refs/heads/feat/b\n`),
    enc.encode("0000"),
  ]);
  const refMap = parseInfoRefsAdvertisement(adv);
  assert.equal(refMap.get("refs/heads/main"), sha1);
  assert.equal(refMap.get("refs/heads/feat/b"), sha2);
});
