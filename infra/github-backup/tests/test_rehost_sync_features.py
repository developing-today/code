#!/usr/bin/env python3
"""Tests for M2 rehost sync features F8, F9, and F10 (#32234).

Oracles:
- F8 (PR refs & fork isolation): same-repo and allowlisted public forks are
  included in refs.json; untrusted/private/unverified forks are excluded from
  both refs.json and packfile objects (verified via git cat-file in a scratch
  repo); pulls.json matches IC-1 schema and omits private fork entries.
- F9 (generation manifests & tombstones): upload order ends at refs.json;
  generation manifest SHA-256 matches and refuses overwrite; tombstones match
  a reference set model across add/delete/recreate sequences and respect
  max_tombstones bounds; generation pruning retains current + previous + cap.
- F10 (incremental packs & verify_rehost_clones): loading [base, delta...]
  into a scratch bare repo reconstructs every commit; fallback to fresh base
  occurs on missing base, chain-limit, ratio-limit, and history rewrite;
  verify_rehost_clones checks eligible PR refs and /api/v1/.../status.

Run: python3 infra/github-backup/tests/test_rehost_sync_features.py
"""

import hashlib
import http.server
import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest
from contextlib import redirect_stderr
from datetime import datetime, timezone
from io import StringIO
from unittest.mock import patch

BIN = os.path.abspath(
    os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "bin")
)
sys.path.insert(0, BIN)

import rehost_publish
import verify_rehost_clones

REAL_RUN = rehost_publish._run


def git(*args, cwd=None):
    return subprocess.run(
        ["git", *args], cwd=cwd, capture_output=True, text=True, check=True
    )


def init_source_repo(root, repo="owner/repo"):
    src = os.path.join(root, "src")
    os.makedirs(src, exist_ok=True)
    git("init", "-b", "main", cwd=src)
    git("config", "user.email", "t@example.invalid", cwd=src)
    git("config", "user.name", "t", cwd=src)
    with open(os.path.join(src, "base.bin"), "wb") as fh:
        # Compressible-resistant pseudo-random base blob so small deltas stay << 50%.
        rng = random.Random(42)
        fh.write(rng.randbytes(4096))
    git("add", "base.bin", cwd=src)
    git("commit", "-m", "initial", cwd=src)
    git("tag", "-a", "-m", "v1", "v1", cwd=src)
    mirror = os.path.join(root, repo + ".git")
    os.makedirs(os.path.dirname(mirror), exist_ok=True)
    git("clone", "--mirror", src, mirror)
    with open(os.path.join(root, "plan.json"), "w", encoding="utf-8") as fh:
        json.dump([{"repo": repo}], fh)
    return src, mirror


def make_commit(src, filename, content, message, *, branch=None):
    if branch:
        git("checkout", "-B", branch, cwd=src)
    path = os.path.join(src, filename)
    mode = "wb" if isinstance(content, (bytes, bytearray)) else "w"
    with open(path, mode) as fh:
        fh.write(content)
    git("add", filename, cwd=src)
    git("commit", "-m", message, cwd=src)
    return git("rev-parse", "HEAD", cwd=src).stdout.strip()


def sync_mirror(src, mirror):
    git("--git-dir", mirror, "fetch", "--prune", "origin")


def load_packs_into_scratch(scratch_dir, pack_paths):
    if os.path.exists(scratch_dir):
        shutil.rmtree(scratch_dir)
    git("init", "--bare", scratch_dir)
    pack_dir = os.path.join(scratch_dir, "objects", "pack")
    os.makedirs(pack_dir, exist_ok=True)
    for src_pack in pack_paths:
        dst_pack = os.path.join(pack_dir, os.path.basename(src_pack))
        shutil.copyfile(src_pack, dst_pack)
        git("--git-dir", scratch_dir, "index-pack", dst_pack)


def object_exists(repo_dir, oid):
    res = subprocess.run(
        ["git", "--git-dir", repo_dir, "cat-file", "-e", oid],
        capture_output=True,
    )
    return res.returncode == 0


class RecordingFakeRclone:
    """Directory-backed rclone stub that also records operation order."""

    def __init__(self, bucket_dir):
        self.bucket_dir = bucket_dir
        self.ops = []

    def _path(self, remote):
        assert remote.startswith("r2bak:"), remote
        _bucket, key = remote[len("r2bak:") :].split("/", 1)
        return os.path.join(self.bucket_dir, key)

    def _key(self, remote):
        _bucket, key = remote[len("r2bak:") :].split("/", 1)
        return key

    def __call__(self, argv):
        assert argv[0] == "rclone", argv
        op = argv[1]
        if op == "copyto":
            src, dst = argv[2], argv[3]
            if dst.startswith("r2bak:"):
                self.ops.append(("put", self._key(dst)))
                dst = self._path(dst)
                if not os.path.isfile(src):
                    raise RuntimeError(f"rclone copyto failed: {src} not found")
                os.makedirs(os.path.dirname(dst), exist_ok=True)
                shutil.copyfile(src, dst)
            else:
                self.ops.append(("get", self._key(src)))
                src = self._path(src)
                if not os.path.isfile(src):
                    raise RuntimeError(f"rclone copyto failed: {src} not found")
                os.makedirs(os.path.dirname(dst), exist_ok=True)
                shutil.copyfile(src, dst)
            return ""
        if op == "lsf":
            base = self._path(argv[2])
            if not os.path.isdir(base):
                return ""
            return "\n".join(sorted(os.listdir(base)))
        if op == "deletefile":
            self.ops.append(("del", self._key(argv[2])))
            os.unlink(self._path(argv[2]))
            return ""
        raise AssertionError(f"unexpected rclone op {op}")


class RehostSyncFeatureTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.root = self._tmp.name
        self.bucket_dir = os.path.join(self.root, "bucket")
        os.makedirs(self.bucket_dir)
        self.fake = RecordingFakeRclone(self.bucket_dir)
        patcher = patch.object(rehost_publish, "_run", self._dispatch)
        patcher.start()
        self.addCleanup(patcher.stop)

    def _dispatch(self, argv, timeout=None, input_text=None):
        if argv[0] == "rclone":
            return self.fake(argv)
        return REAL_RUN(argv, timeout=timeout, input_text=input_text)

    # --- F8: PR head ref publishing & fork/visibility isolation ---

    def test_pull_refs_fork_isolation_and_pack_exclusion(self):
        # Oracle: only same-repo and allowlisted public fork PR heads appear in
        # refs.json AND only their objects appear in the published pack.
        src, mirror = init_source_repo(self.root)
        main_oid = git("rev-parse", "main", cwd=src).stdout.strip()
        pr1_oid = make_commit(src, "pr1.txt", "same repo\n", "pr1", branch="pr-same")
        pr2_oid = make_commit(
            src, "pr2.txt", "trusted fork\n", "pr2", branch="pr-ok-fork"
        )
        pr3_oid = make_commit(
            src, "pr3.txt", "untrusted secret\n", "pr3", branch="pr-bad-fork"
        )
        pr4_oid = make_commit(
            src, "pr4.txt", "private fork\n", "pr4", branch="pr-priv-fork"
        )
        git("checkout", "main", cwd=src)
        for branch in ("pr-same", "pr-ok-fork", "pr-bad-fork", "pr-priv-fork"):
            git("branch", "-D", branch, cwd=src)
        # Write PR refs directly into the bare mirror.
        git("--git-dir", mirror, "fetch", src, f"{pr1_oid}:refs/pull/1/head")
        git("--git-dir", mirror, "fetch", src, f"{pr2_oid}:refs/pull/2/head")
        git("--git-dir", mirror, "fetch", src, f"{pr3_oid}:refs/pull/3/head")
        git("--git-dir", mirror, "fetch", src, f"{pr4_oid}:refs/pull/4/head")
        # Add a non-head merge ref that must always be ignored.
        git("--git-dir", mirror, "fetch", src, f"{main_oid}:refs/pull/1/merge")

        pulls_meta = [
            {
                "number": 1,
                "title": "same",
                "head_repo": "owner/repo",
                "is_fork": False,
                "visibility": "public",
            },
            {
                "number": 2,
                "title": "ok-fork",
                "head_repo": "trusted/repo",
                "is_fork": True,
                "visibility": "public",
            },
            {
                "number": 3,
                "title": "bad-fork",
                "head_repo": "evil/repo",
                "is_fork": True,
                "visibility": "public",
            },
            {
                "number": 4,
                "title": "priv-fork",
                "head_repo": "trusted/secret",
                "is_fork": True,
                "head_repo_private": True,
                "visibility": "private",
            },
        ]

        doc = rehost_publish.publish_repo(
            "owner/repo",
            self.root,
            "test-bucket",
            include_pull_refs=True,
            allowed_fork_owners=["trusted"],
            pulls_metadata=pulls_meta,
            source_provenance="github-hosted-sync",
        )
        ref_map = {r["name"]: r for r in doc["refs"]}
        self.assertIn("refs/pull/1/head", ref_map)
        self.assertEqual(ref_map["refs/pull/1/head"]["fork"], False)
        self.assertEqual(ref_map["refs/pull/1/head"]["eligible"], True)
        self.assertEqual(ref_map["refs/pull/1/head"]["kind"], "pull")
        self.assertIn("refs/pull/2/head", ref_map)
        self.assertEqual(ref_map["refs/pull/2/head"]["fork"], True)
        self.assertEqual(ref_map["refs/pull/2/head"]["eligible"], True)
        self.assertNotIn("refs/pull/3/head", ref_map)
        self.assertNotIn("refs/pull/4/head", ref_map)
        self.assertNotIn("refs/pull/1/merge", ref_map)
        self.assertEqual(doc["pull_refs_count"], 2)
        self.assertEqual(doc["excluded_pull_refs_count"], 2)
        self.assertEqual(doc["stale_after_seconds"], 3600)

        # Oracle: pack contains eligible PR commits and excludes untrusted/private fork commits.
        scratch = os.path.join(self.root, "scratch.git")
        pack_path = os.path.join(self.bucket_dir, "owner/repo", doc["pack"])
        load_packs_into_scratch(scratch, [pack_path])
        self.assertTrue(object_exists(scratch, main_oid))
        self.assertTrue(object_exists(scratch, pr1_oid))
        self.assertTrue(object_exists(scratch, pr2_oid))
        self.assertFalse(object_exists(scratch, pr3_oid))
        self.assertFalse(object_exists(scratch, pr4_oid))

        # Oracle: pulls.json follows IC-1 schema and omits private fork entry.
        with open(
            os.path.join(self.bucket_dir, "owner/repo/pulls.json"), encoding="utf-8"
        ) as fh:
            pulls_doc = json.load(fh)
        self.assertEqual(pulls_doc["repo"], "owner/repo")
        self.assertEqual(pulls_doc["source_provenance"], "github-hosted-sync")
        nums = {p["number"]: p for p in pulls_doc["pulls"]}
        self.assertEqual(set(nums.keys()), {1, 2, 3})
        self.assertTrue(nums[1]["eligible"])
        self.assertTrue(nums[2]["eligible"])
        self.assertFalse(nums[3]["eligible"])
        self.assertTrue(nums[3]["untrusted"])

    def test_pull_refs_without_metadata_fail_closed(self):
        # Oracle: without PR metadata, provenance cannot be proved, so all
        # refs/pull/*/head refs are excluded fail-closed.
        src, mirror = init_source_repo(self.root)
        pr_oid = make_commit(src, "pr.txt", "x\n", "pr", branch="tmp-pr")
        git("checkout", "main", cwd=src)
        git("branch", "-D", "tmp-pr", cwd=src)
        git("--git-dir", mirror, "fetch", src, f"{pr_oid}:refs/pull/9/head")

        doc = rehost_publish.publish_repo(
            "owner/repo",
            self.root,
            "test-bucket",
            include_pull_refs=True,
        )
        names = {r["name"] for r in doc["refs"]}
        self.assertNotIn("refs/pull/9/head", names)
        self.assertEqual(doc["pull_refs_count"], 0)
        self.assertEqual(doc["excluded_pull_refs_count"], 1)

    def test_classify_pull_entry_invariant_property(self):
        # Oracle (PBT): across 200 randomized metadata records, eligible=True
        # implies NOT private AND (same-repo non-fork OR owner in allowlist).
        rng = random.Random(2026)
        owners = ["owner", "trusted", "other", "attacker", ""]
        for _ in range(200):
            head_owner = rng.choice(owners)
            is_fork = rng.choice([True, False])
            is_private = rng.choice([True, False])
            allowlist = [o for o in ("trusted", "partner") if rng.choice([True, False])]
            head_repo = f"{head_owner}/repo" if head_owner else None
            meta = {
                "number": rng.randint(1, 500),
                "head_repo": head_repo,
                "is_fork": is_fork,
                "private": is_private,
            }
            verdict = rehost_publish.classify_pull_entry(
                meta, repo="owner/repo", allowed_fork_owners=allowlist
            )
            if verdict["eligible"]:
                self.assertIsNotNone(head_repo)
                actual_fork = is_fork or head_repo.lower() != "owner/repo"
                if actual_fork:
                    self.assertTrue(verdict["fork"])
                    self.assertFalse(is_private)
                    self.assertIn(head_owner, allowlist)
                else:
                    self.assertFalse(verdict["fork"])
                    self.assertEqual(head_owner, "owner")

    # --- F9: Immutable generation manifests, upload order, tombstones ---

    def test_upload_order_manifest_immutability_and_generation_pruning(self):
        # Oracle: pack uploaded before generation manifest, manifest before
        # refs.json; existing manifest refuses overwrite; pruning retains
        # current + previous + bounded recent generations.
        src, mirror = init_source_repo(self.root)
        self.fake.ops.clear()
        d1 = rehost_publish.publish_repo(
            "owner/repo",
            self.root,
            "test-bucket",
            pulls_metadata=[
                {"number": 1, "title": "t", "head_repo": "owner/repo", "is_fork": False}
            ],
            max_retained_generations=2,
        )
        puts = [key for op, key in self.fake.ops if op == "put"]
        pack_idx = next(i for i, k in enumerate(puts) if "/packs/" in k)
        man_idx = next(i for i, k in enumerate(puts) if "/generations/" in k)
        pulls_idx = next(i for i, k in enumerate(puts) if k.endswith("/pulls.json"))
        refs_idx = next(i for i, k in enumerate(puts) if k.endswith("/refs.json"))
        self.assertLess(pack_idx, man_idx)
        self.assertLess(man_idx, pulls_idx)
        self.assertLess(pulls_idx, refs_idx)

        # Verify manifest content matches refs.json v1 + IC-1 fields.
        man_path = os.path.join(
            self.bucket_dir,
            "owner/repo/generations",
            d1["generation_id"],
            "manifest.json",
        )
        with open(man_path, encoding="utf-8") as fh:
            manifest = json.load(fh)
        self.assertEqual(manifest["generation_id"], d1["generation_id"])
        self.assertEqual(manifest["parent_generation_id"], None)
        self.assertEqual(manifest["packs"], d1["packs"])
        self.assertEqual(manifest["refs"], d1["refs"])
        self.assertEqual(manifest["tombstones"], [])

        # Immutability guard: if manifest already exists for next gen_id, refuse.
        fixed_dt = datetime(2026, 12, 26, 4, 0, 0, tzinfo=timezone.utc)
        next_id = rehost_publish.make_generation_id(
            fixed_dt, d1["head"], d1["generation_id"]
        )
        colliding_dir = os.path.join(self.bucket_dir, "owner/repo/generations", next_id)
        os.makedirs(colliding_dir, exist_ok=True)
        with open(
            os.path.join(colliding_dir, "manifest.json"), "w", encoding="utf-8"
        ) as fh:
            fh.write("{}\n")

        class FixedDateTime(datetime):
            @classmethod
            def now(cls, tz=None):
                return fixed_dt

        with patch.object(rehost_publish, "datetime", FixedDateTime):
            with self.assertRaisesRegex(
                RuntimeError, "immutable generation manifest already exists"
            ):
                rehost_publish.publish_repo("owner/repo", self.root, "test-bucket")

        shutil.rmtree(colliding_dir)

        # Publish two more generations with max_retained_generations=2.
        make_commit(src, "a.txt", "1\n", "c2")
        sync_mirror(src, mirror)
        d2 = rehost_publish.publish_repo(
            "owner/repo", self.root, "test-bucket", max_retained_generations=2
        )
        self.assertEqual(d2["parent_generation_id"], d1["generation_id"])
        make_commit(src, "a.txt", "2\n", "c3")
        sync_mirror(src, mirror)
        d3 = rehost_publish.publish_repo(
            "owner/repo", self.root, "test-bucket", max_retained_generations=2
        )
        self.assertEqual(d3["parent_generation_id"], d2["generation_id"])

        remaining_gens = []
        gen_root = os.path.join(self.bucket_dir, "owner/repo/generations")
        for name in sorted(os.listdir(gen_root)):
            if os.path.isfile(os.path.join(gen_root, name, "manifest.json")):
                remaining_gens.append(name)
        self.assertEqual(
            set(remaining_gens), {d2["generation_id"], d3["generation_id"]}
        )

    def test_tombstones_model_based_add_delete_recreate_bounded(self):
        # Oracle (MBT): compare compute_tombstones() against a reference set
        # model over 50 random steps of create/delete/recreate with max=5.
        rng = random.Random(7)
        live = {"refs/heads/main": f"{1:040x}"}
        model_deleted = {}  # ref -> (deleted_at, last_oid)
        prev_doc = None
        for step in range(1, 51):
            ts = f"2026-12-26T00:{step:02d}:00Z"
            branch = f"refs/heads/b{rng.randint(1, 10)}"
            if rng.random() < 0.5:
                # Create or update
                oid = f"{step:040x}"
                live[branch] = oid
                model_deleted.pop(branch, None)
            elif branch != "refs/heads/main" and branch in live:
                model_deleted[branch] = (ts, live.pop(branch))
            current_refs = [
                {"name": k, "oid": v, "peeled": None} for k, v in sorted(live.items())
            ]
            tombstones = rehost_publish.compute_tombstones(
                prev_doc, current_refs, ts, max_tombstones=5
            )
            # Invariants
            t_refs = [t["ref"] for t in tombstones]
            self.assertEqual(len(t_refs), len(set(t_refs)))
            self.assertLessEqual(len(tombstones), 5)
            for ref_name in live:
                self.assertNotIn(ref_name, t_refs)
            expected = sorted(
                (
                    {"ref": r, "deleted_at": d_ts, "last_oid": oid}
                    for r, (d_ts, oid) in model_deleted.items()
                ),
                key=lambda t: (t["deleted_at"], t["ref"]),
            )[-5:]
            self.assertEqual(tombstones, expected)
            prev_doc = {"refs": current_refs, "tombstones": tombstones}

    # --- F10: Incremental delta pack & automatic base fallback ---

    def test_incremental_delta_reconstructs_commits_and_protects_base_pack(self):
        # Oracle: gen 1 base + gen 2 delta + gen 3 ref-only reuse; loading
        # packs in order into a scratch bare repo recovers all commits, and
        # base pack is never pruned while referenced by active deltas.
        src, mirror = init_source_repo(self.root)
        c1 = git("rev-parse", "main", cwd=src).stdout.strip()
        d1 = rehost_publish.publish_repo(
            "owner/repo", self.root, "test-bucket", incremental=True
        )
        self.assertFalse(d1["incremental"])
        self.assertEqual(d1["delta_chain_length"], 0)
        self.assertEqual(d1["delta_pack_bytes"], 0)
        self.assertEqual(d1["base_pack_bytes"], d1["pack_bytes"])
        self.assertEqual(d1["packs"][0]["kind"], "base")

        # Small incremental commit -> delta pack << 50% of 4KB base blob.
        c2 = make_commit(src, "delta.txt", "small delta\n", "c2")
        sync_mirror(src, mirror)
        d2 = rehost_publish.publish_repo(
            "owner/repo", self.root, "test-bucket", incremental=True, max_delta_chain=4
        )
        self.assertTrue(d2["incremental"])
        self.assertEqual(d2["delta_chain_length"], 1)
        self.assertEqual(len(d2["packs"]), 3)
        self.assertEqual([p["kind"] for p in d2["packs"]], ["base", "full", "delta"])
        self.assertEqual(d2["pack"], d1["pack"])
        self.assertGreater(d2["delta_pack_bytes"], 0)
        self.assertGreater(d2["full_fallback_pack_bytes"], 0)
        self.assertEqual(
            d2["total_pack_bytes"],
            d2["base_pack_bytes"]
            + d2["full_fallback_pack_bytes"]
            + d2["delta_pack_bytes"],
        )

        # Base + delta reconstruct both commits in a fresh scratch bare repo.
        scratch = os.path.join(self.root, "scratch-inc.git")
        pack_paths = [
            os.path.join(self.bucket_dir, "owner/repo", p["key"])
            for p in d2["packs"]
            if p["kind"] in ("base", "delta")
        ]
        load_packs_into_scratch(scratch, pack_paths)
        self.assertTrue(object_exists(scratch, c1))
        self.assertTrue(object_exists(scratch, c2))

        # The Gen-N kind=full fallback pack alone also reconstructs every commit.
        scratch_full = os.path.join(self.root, "scratch-full-fallback.git")
        full_pack = next(p for p in d2["packs"] if p["kind"] == "full")
        self.assertTrue({c1, c2}.issubset(set(full_pack["covers_oids"])))
        load_packs_into_scratch(
            scratch_full,
            [os.path.join(self.bucket_dir, "owner/repo", full_pack["key"])],
        )
        self.assertTrue(object_exists(scratch_full, c1))
        self.assertTrue(object_exists(scratch_full, c2))

        # Ref-only change (new branch at existing commit) reuses pack chain.
        git("branch", "alias", c2, cwd=src)
        sync_mirror(src, mirror)
        d3 = rehost_publish.publish_repo(
            "owner/repo", self.root, "test-bucket", incremental=True, max_delta_chain=4
        )
        self.assertTrue(d3["incremental"])
        self.assertEqual(d3["delta_chain_length"], 1)
        self.assertEqual(d3["packs"], d2["packs"])
        self.assertTrue(
            os.path.isfile(os.path.join(self.bucket_dir, "owner/repo", d1["pack"]))
        )
        self.assertTrue(
            os.path.isfile(
                os.path.join(self.bucket_dir, "owner/repo", full_pack["key"])
            )
        )

    def test_incremental_summary_json_and_atomic_pointer_retention(self):
        # Oracle: --summary-json emits full_fallback_pack_bytes, delta_pack_bytes,
        # delta_chain_length, and publish_elapsed_seconds; a failed manifest upload
        # leaves the previous generation refs.json untouched.
        src, mirror = init_source_repo(self.root)
        summary_path = os.path.join(self.root, "summary.json")
        rc1 = rehost_publish.main(
            [
                "--repo",
                "owner/repo",
                "--root",
                self.root,
                "--bucket",
                "test-bucket",
                "--incremental",
                "--summary-json",
                summary_path,
            ]
        )
        self.assertEqual(rc1, 0)
        with open(summary_path, encoding="utf-8") as fh:
            s1 = json.load(fh)
        self.assertFalse(s1["incremental"])
        self.assertEqual(s1["delta_chain_length"], 0)
        self.assertEqual(s1["delta_pack_bytes"], 0)
        self.assertGreater(s1["full_fallback_pack_bytes"], 0)
        self.assertIsInstance(s1["publish_elapsed_seconds"], (int, float))
        self.assertGreaterEqual(s1["publish_elapsed_seconds"], 0.0)

        refs_json_path = os.path.join(self.bucket_dir, "owner/repo/refs.json")
        with open(refs_json_path, encoding="utf-8") as fh:
            gen1_doc = json.load(fh)

        # Gen-2 succeeds incrementally and records non-zero delta + full fallback bytes.
        make_commit(src, "m2b.txt", "gen2\n", "gen2")
        sync_mirror(src, mirror)
        rc2 = rehost_publish.main(
            [
                "--repo",
                "owner/repo",
                "--root",
                self.root,
                "--bucket",
                "test-bucket",
                "--incremental",
                "--summary-json",
                summary_path,
            ]
        )
        self.assertEqual(rc2, 0)
        with open(summary_path, encoding="utf-8") as fh:
            s2 = json.load(fh)
        self.assertTrue(s2["incremental"])
        self.assertEqual(s2["delta_chain_length"], 1)
        self.assertGreater(s2["delta_pack_bytes"], 0)
        self.assertGreater(s2["full_fallback_pack_bytes"], 0)
        self.assertIsInstance(s2["publish_elapsed_seconds"], (int, float))
        self.assertGreaterEqual(s2["publish_elapsed_seconds"], 0.0)
        with open(refs_json_path, encoding="utf-8") as fh:
            gen2_doc = json.load(fh)
        self.assertNotEqual(gen2_doc["generation_id"], gen1_doc["generation_id"])

        # Gen-3 fails during generation-manifest upload -> refs.json stays at Gen-2.
        make_commit(src, "m2b_fail.txt", "gen3\n", "gen3")
        sync_mirror(src, mirror)
        real_upload = rehost_publish._upload_and_verify_file

        def fail_manifest(bucket, key, local_path, staging, label):
            if label == "generation-manifest":
                raise RuntimeError("simulated manifest upload failure")
            return real_upload(bucket, key, local_path, staging, label)

        with patch.object(
            rehost_publish, "_upload_and_verify_file", side_effect=fail_manifest
        ):
            with self.assertRaisesRegex(
                RuntimeError, "simulated manifest upload failure"
            ):
                rehost_publish.publish_repo(
                    "owner/repo", self.root, "test-bucket", incremental=True
                )
        with open(refs_json_path, encoding="utf-8") as fh:
            after_fail_doc = json.load(fh)
        self.assertEqual(after_fail_doc, gen2_doc)

    def test_incremental_fallbacks_chain_cap_ratio_cap_and_missing_base(self):
        # Oracle: exceeding max_delta_chain, exceeding max_delta_ratio, or
        # losing the base pack in R2 forces fallback to a fresh kind=base pack.
        src, mirror = init_source_repo(self.root)
        d1 = rehost_publish.publish_repo(
            "owner/repo", self.root, "test-bucket", incremental=True
        )
        make_commit(src, "s1.txt", "a\n", "s1")
        sync_mirror(src, mirror)
        d2 = rehost_publish.publish_repo(
            "owner/repo", self.root, "test-bucket", incremental=True, max_delta_chain=1
        )
        self.assertTrue(d2["incremental"])
        self.assertEqual(d2["delta_chain_length"], 1)

        # Chain limit reached (1 >= 1) -> fallback to fresh base!
        make_commit(src, "s2.txt", "b\n", "s2")
        sync_mirror(src, mirror)
        d3 = rehost_publish.publish_repo(
            "owner/repo", self.root, "test-bucket", incremental=True, max_delta_chain=1
        )
        self.assertFalse(d3["incremental"])
        self.assertEqual(d3["delta_chain_length"], 0)
        self.assertEqual(len(d3["packs"]), 1)
        self.assertEqual(d3["packs"][0]["kind"], "base")

        # Next publish after fallback keeps new base; old base + delta pruned.
        make_commit(src, "s3.txt", "c\n", "s3")
        sync_mirror(src, mirror)
        d4 = rehost_publish.publish_repo(
            "owner/repo", self.root, "test-bucket", incremental=True, max_delta_chain=4
        )
        self.assertTrue(d4["incremental"])
        packs_dir = os.path.join(self.bucket_dir, "owner/repo/packs")
        on_disk = sorted(os.listdir(packs_dir))
        self.assertNotIn(os.path.basename(d1["pack"]), on_disk)
        self.assertIn(os.path.basename(d3["pack"]), on_disk)

        # Ratio limit exceeded -> fallback to fresh base!
        rng = random.Random(99)
        make_commit(src, "huge.bin", rng.randbytes(8192), "huge")
        sync_mirror(src, mirror)
        d5 = rehost_publish.publish_repo(
            "owner/repo",
            self.root,
            "test-bucket",
            incremental=True,
            max_delta_ratio=0.5,
        )
        self.assertFalse(d5["incremental"])
        self.assertEqual(d5["packs"][0]["kind"], "base")

        # Missing base pack on R2 -> fallback to fresh base!
        os.unlink(os.path.join(self.bucket_dir, "owner/repo", d5["pack"]))
        make_commit(src, "after_missing.txt", "x\n", "after missing")
        sync_mirror(src, mirror)
        d6 = rehost_publish.publish_repo(
            "owner/repo", self.root, "test-bucket", incremental=True
        )
        self.assertFalse(d6["incremental"])
        self.assertEqual(d6["packs"][0]["kind"], "base")

    def test_rehost_publish_strict_cli_rejects_bad_args_exit_2(self):
        # Oracle (#3352): invalid/unknown/out-of-range CLI arguments exit 2
        # before any R2 or git operation occurs.
        cases = [
            ["--repo", "owner/repo", "--unknown"],
            ["--repo", "owner/repo", "--max-delta-chain", "-1"],
            ["--repo", "owner/repo", "--max-delta-ratio", "1.5"],
            ["--repo", "owner/repo", "--max-delta-ratio", "0"],
            ["--repo", "owner/repo", "--max-retained-generations", "1"],
            ["--repo", "owner/repo", "--stale-after-seconds", "0"],
            ["--repo", "owner/repo", "--source-provenance", "bogus"],
            [
                "--repo",
                "owner/repo",
                "--pulls-metadata",
                os.path.join(self.root, "missing.json"),
            ],
        ]
        for argv in cases:
            with self.subTest(argv=argv):
                self.fake.ops.clear()
                with redirect_stderr(StringIO()):
                    self.assertEqual(rehost_publish.main(argv), 2)
                self.assertEqual(self.fake.ops, [])

    # --- F10: verify_rehost_clones PR refs + /api/v1/.../status check ---

    def test_verify_rehost_clones_pull_refs_and_api_status(self):
        # Oracle: verify_rehost_clones checks eligible refs/pull/<N>/head and
        # validates /api/v1/<owner>/<repo>/status fields against source mirror.
        src, mirror = init_source_repo(self.root)
        pr_oid = make_commit(src, "pr.txt", "pr\n", "pr", branch="pr-branch")
        git("checkout", "main", cwd=src)
        git("branch", "-D", "pr-branch", cwd=src)
        git("--git-dir", mirror, "fetch", src, f"{pr_oid}:refs/pull/7/head")
        head = git("--git-dir", mirror, "rev-parse", "HEAD").stdout.strip()

        status_payload = {
            "ok": True,
            "repo": "owner/repo",
            "read_only": True,
            "head_ref": "refs/heads/main",
            "head": head,
            "stale": False,
            "generation_id": "20261226T040000Z-abcdef12-0001",
            "pull_refs_count": 1,
            "tombstones_count": 0,
        }

        pulls_payload = {
            "ok": True,
            "repo": "owner/repo",
            "generated_at": "2026-12-26T04:00:00Z",
            "stale": False,
            "source": "pulls_manifest",
            "pulls": [
                {
                    "number": 7,
                    "title": "PR 7",
                    "body": "PR 7 description",
                    "body_available": True,
                    "state": "open",
                    "visibility": "public",
                }
            ],
            "next_cursor": None,
        }

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                if self.path == "/api/v1/owner/repo/status":
                    body = json.dumps(status_payload).encode("utf-8")
                    self.send_response(200)
                    self.send_header("content-type", "application/json")
                    self.end_headers()
                    self.wfile.write(body)
                elif self.path.startswith("/api/v1/owner/repo/pulls"):
                    body = json.dumps(pulls_payload).encode("utf-8")
                    self.send_response(200)
                    self.send_header("content-type", "application/json")
                    self.end_headers()
                    self.wfile.write(body)
                else:
                    self.send_response(404)
                    self.end_headers()

            def log_message(self, _fmt, *_args):
                pass

        server = http.server.HTTPServer(("127.0.0.1", 0), Handler)
        port = server.server_address[1]
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        self.addCleanup(server.shutdown)
        self.addCleanup(server.server_close)

        base_url = f"http://127.0.0.1:{port}"
        pulls_meta = [
            {
                "number": 7,
                "head_repo": "owner/repo",
                "is_fork": False,
                "body": "PR 7 description",
            }
        ]

        # Verify against real local mirror clone via patched _run_git mapping URL -> mirror path.
        real_run_git = verify_rehost_clones._run_git

        def map_url(args):
            mapped = [mirror if a == f"{base_url}/owner/repo" else a for a in args]
            return real_run_git(mapped)

        staging = os.path.join(self.root, "verify-staging")
        os.makedirs(staging)
        with patch.object(verify_rehost_clones, "_run_git", side_effect=map_url):
            got_head, got_count = verify_rehost_clones.verify_repo(
                "owner/repo",
                self.root,
                staging,
                base_url=base_url,
                include_pull_refs=True,
                pulls_metadata=pulls_meta,
                check_api=True,
                expected_generation_id="20261226T040000Z-abcdef12-0001",
            )
        self.assertEqual(got_head, head)
        self.assertEqual(got_count, 3)  # main + tag v1 + refs/pull/7/head

        # Mismatched generation_id must fail loudly.
        with patch.object(verify_rehost_clones, "_run_git", side_effect=map_url):
            with self.assertRaisesRegex(RuntimeError, "generation_id mismatch"):
                verify_rehost_clones.verify_repo(
                    "owner/repo",
                    self.root,
                    staging,
                    base_url=base_url,
                    include_pull_refs=True,
                    pulls_metadata=pulls_meta,
                    check_api=True,
                    expected_generation_id="wrong-gen",
                )

        # Mismatched pull_refs_count must fail loudly.
        status_payload["pull_refs_count"] = 99
        with self.assertRaisesRegex(RuntimeError, "pull_refs_count mismatch"):
            verify_rehost_clones.verify_api_status(
                base_url,
                "owner/repo",
                "refs/heads/main",
                head,
                expected_pull_refs_count=1,
            )

        # read_only=False must fail loudly.
        status_payload["pull_refs_count"] = 1
        status_payload["read_only"] = False
        with self.assertRaisesRegex(RuntimeError, "read_only != true"):
            verify_rehost_clones.verify_api_status(
                base_url, "owner/repo", "refs/heads/main", head
            )

    def test_verify_rehost_clones_strict_cli_rejects_bad_args(self):
        # Oracle (#3352): bad --repo or --base-url exits 2 before side effects.
        with tempfile.TemporaryDirectory() as parent:
            root = os.path.join(parent, "missing")
            with patch.object(verify_rehost_clones, "_run_git") as git_mock:
                with redirect_stderr(StringIO()):
                    self.assertEqual(
                        verify_rehost_clones.main(["--root", root, "--repo", "../bad"]),
                        2,
                    )
                    self.assertEqual(
                        verify_rehost_clones.main(
                            ["--root", root, "--base-url", "ftp://x"]
                        ),
                        2,
                    )
                self.assertFalse(os.path.exists(root))
                git_mock.assert_not_called()

    def test_missing_head_repo_fails_closed_even_when_is_fork_false_and_public(self):
        # Oracle: missing head_repo must NEVER be eligible or packed even if
        # is_fork=False and visibility="public".
        src, mirror = init_source_repo(self.root)
        pr_oid = make_commit(src, "leak.txt", "secret fork\n", "pr11", branch="pr-11")
        git("checkout", "main", cwd=src)
        git("branch", "-D", "pr-11", cwd=src)
        git("--git-dir", mirror, "fetch", src, f"{pr_oid}:refs/pull/11/head")

        verdict = rehost_publish.classify_pull_entry(
            {"number": 11, "is_fork": False, "visibility": "public"},
            repo="owner/repo",
            allowed_fork_owners=["owner"],
        )
        self.assertEqual(verdict["eligible"], False)
        self.assertEqual(verdict["fork"], True)
        self.assertEqual(verdict["untrusted"], True)
        self.assertEqual(verdict["reason"], "unknown_head_repo")

        doc = rehost_publish.publish_repo(
            "owner/repo",
            self.root,
            "test-bucket",
            include_pull_refs=True,
            pulls_metadata=[{"number": 11, "is_fork": False, "visibility": "public"}],
        )
        self.assertNotIn("refs/pull/11/head", {r["name"] for r in doc["refs"]})
        scratch = os.path.join(self.root, "scratch-pr11.git")
        load_packs_into_scratch(
            scratch, [os.path.join(self.bucket_dir, "owner/repo", doc["pack"])]
        )
        self.assertFalse(object_exists(scratch, pr_oid))

    def test_three_generation_delta_pack_base_oids_only_excludes_gen1_base_tips(self):
        # Oracle: Gen 1 (c1) -> Gen 2 (c2, fa) -> Gen 3 (c3, fb).
        # delta3.base_oids must equal [c1] (Gen 1 base pack tips ONLY, NOT c2/fa),
        # so a client holding Gen 1 base + delta3 passes `git rev-list --objects c3`
        # and has both fa and fb.
        src, mirror = init_source_repo(self.root)
        c1 = git("rev-parse", "main", cwd=src).stdout.strip()
        d1 = rehost_publish.publish_repo(
            "owner/repo", self.root, "test-bucket", incremental=True
        )
        self.assertFalse(d1["incremental"])
        gen1_base_oids = d1["packs"][0]["covers_oids"]
        self.assertIn(c1, gen1_base_oids)

        c2 = make_commit(src, "g2.txt", "gen2\n", "c2")
        fa = make_commit(src, "fa.txt", "fa\n", "fa", branch="feat-a")
        git("checkout", "main", cwd=src)
        sync_mirror(src, mirror)
        d2 = rehost_publish.publish_repo(
            "owner/repo", self.root, "test-bucket", incremental=True, max_delta_chain=4
        )
        self.assertTrue(d2["incremental"])
        self.assertEqual(d2["packs"][-1]["base_oids"], gen1_base_oids)

        c3 = make_commit(src, "g3.txt", "gen3\n", "c3")
        fb = make_commit(src, "fb.txt", "fb\n", "fb", branch="feat-b")
        git("checkout", "main", cwd=src)
        sync_mirror(src, mirror)
        d3 = rehost_publish.publish_repo(
            "owner/repo", self.root, "test-bucket", incremental=True, max_delta_chain=4
        )
        self.assertTrue(d3["incremental"])
        delta3 = d3["packs"][-1]
        self.assertEqual(delta3["kind"], "delta")
        self.assertEqual(delta3["base_oids"], gen1_base_oids)
        self.assertNotIn(c2, delta3["base_oids"])
        self.assertNotIn(fa, delta3["base_oids"])
        self.assertTrue({c3, fa, fb}.issubset(set(delta3["covers_oids"])))

        scratch = os.path.join(self.root, "scratch-gen3.git")
        load_packs_into_scratch(
            scratch,
            [
                os.path.join(self.bucket_dir, "owner/repo", d1["pack"]),
                os.path.join(self.bucket_dir, "owner/repo", delta3["key"]),
            ],
        )
        proc = subprocess.run(
            ["git", "--git-dir", scratch, "rev-list", "--objects", c3],
            capture_output=True,
            text=True,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertTrue(object_exists(scratch, c2))
        self.assertTrue(object_exists(scratch, fa))
        self.assertTrue(object_exists(scratch, fb))

    def test_lsf_optional_returns_empty_on_missing_prefix_and_raises_on_auth_error(
        self,
    ):
        # Oracle: exact missing R2 prefix messages return "" cleanly; unrelated
        # auth/DNS/binary/config errors containing bare "not found" propagate.
        for ok_msg in (
            "directory not found",
            "object not found",
            "no such file or directory",
            "bucket doesn't exist",
            "NoSuchKey",
        ):
            with self.subTest(ok_msg=ok_msg):
                with patch.object(
                    rehost_publish, "_run", side_effect=RuntimeError(ok_msg)
                ):
                    self.assertEqual(
                        rehost_publish._lsf_optional("b", "o/r/generations/g1/"), ""
                    )
        for bad_msg in (
            "403 AccessDenied",
            "401 Unauthorized: token not found",
            "dial tcp: lookup s3.r2.dev: host not found",
            "rclone: command not found",
            "section 'r2bak' not found",
        ):
            with self.subTest(bad_msg=bad_msg):
                with patch.object(
                    rehost_publish, "_run", side_effect=RuntimeError(bad_msg)
                ):
                    with self.assertRaises(RuntimeError):
                        rehost_publish._lsf_optional("b", "o/r/generations/g1/")

    def test_internal_and_restricted_visibility_fail_closed(self):
        # Oracle: visibility "internal" / "restricted" / "private" (any case)
        # fail closed even for same-repo or allowlisted forks.
        for vis in ("internal", "INTERNAL", "restricted", "Restricted", "private"):
            with self.subTest(vis=vis):
                verdict = rehost_publish.classify_pull_entry(
                    {
                        "number": 18,
                        "head_repo": "owner/repo",
                        "is_fork": False,
                        "visibility": vis,
                    },
                    repo="owner/repo",
                    allowed_fork_owners=["owner"],
                )
                self.assertEqual(verdict["eligible"], False)
                self.assertEqual(verdict["fork"], True)
                self.assertEqual(verdict["untrusted"], True)
                self.assertEqual(verdict["visibility"], vis.lower())
        nested = rehost_publish.classify_pull_entry(
            {
                "number": 19,
                "head_repo": "owner/repo",
                "is_fork": False,
                "visibility": "public",
                "head": {"repo": {"full_name": "owner/repo", "visibility": "Internal"}},
            },
            repo="owner/repo",
            allowed_fork_owners=["owner"],
        )
        self.assertEqual(nested["eligible"], False)
        self.assertEqual(nested["fork"], True)
        self.assertEqual(nested["untrusted"], True)

    def test_rehost_publish_invalid_repo_and_bucket_exit_2(self):
        # Oracle (#3352): unsafe --repo / --bucket / missing --pulls-meta-dir exit 2 before any R2/git work.
        for argv in (
            ["--repo", "../evil", "--bucket", "good-bucket"],
            ["--repo", "owner/repo..evil", "--bucket", "good-bucket"],
            ["--repo", "owner/repo", "--bucket", "../bad"],
            [
                "--repo",
                "owner/repo",
                "--pulls-meta-dir",
                os.path.join(self.root, "absent-dir"),
            ],
            [
                "--repo",
                "owner/repo",
                "--pulls-meta-summary",
                os.path.join(self.root, "absent.json"),
            ],
        ):
            with self.subTest(argv=argv):
                self.fake.ops.clear()
                with redirect_stderr(StringIO()):
                    self.assertEqual(rehost_publish.main(argv), 2)
                self.assertEqual(self.fake.ops, [])

    def test_normalize_pulls_preserves_public_body_and_fails_closed_for_non_public(
        self,
    ):
        # Oracle (P0-6 / #32402 / Reviewer B1 + Challenger BLOCKING-4): public PRs
        # preserve sanitized string body with body_available=True (stripping signed
        # URLs, *.actions.githubusercontent.com, backtick hosts, and raw emails);
        # private, internal, and restricted PRs are OMITTED fail-closed from pulls.json;
        # unknown head_repo fails closed with body=None, body_available=False.
        pulls_doc = rehost_publish.normalize_pulls_for_publish(
            [
                {
                    "number": 1,
                    "title": "Public with body",
                    "body": (
                        "Detailed PR description https://s3.amazonaws.com/x?X-Amz-Signature=leak123 "
                        "`https://objects.githubusercontent.com` "
                        "contact alice@corp.internal mailto:bob@private.org "
                        "keep https://github.com/owner/repo/pull/1"
                    ),
                    "html_url": "https://github.com/owner/repo/pull/1",
                    "head_repo": "owner/repo",
                    "is_fork": False,
                    "visibility": "public",
                },
                {
                    "number": 2,
                    "title": "Public empty body",
                    "body": "",
                    "html_url": "https://pipelinesghubeus23.actions.githubusercontent.com/bad",
                    "head_repo": "owner/repo",
                    "is_fork": False,
                    "visibility": "public",
                },
                {
                    "number": 3,
                    "title": "Public explicit body_available false",
                    "body": "suppressed",
                    "body_available": False,
                    "head_repo": "owner/repo",
                    "is_fork": False,
                    "visibility": "public",
                },
                {
                    "number": 4,
                    "title": "Internal PR must be omitted fail-closed",
                    "body": "internal secret",
                    "head_repo": "owner/repo",
                    "is_fork": False,
                    "visibility": "internal",
                },
                {
                    "number": 5,
                    "title": "Private fork omitted entirely",
                    "body": "fork secret",
                    "head_repo": "evil/repo",
                    "is_fork": True,
                    "head_repo_private": True,
                    "visibility": "private",
                },
                {
                    "number": 6,
                    "title": "Missing head_repo fails closed",
                    "body": "unknown secret",
                    "is_fork": False,
                    "visibility": "public",
                },
                {
                    "number": 7,
                    "title": "Restricted PR must be omitted fail-closed",
                    "body": "restricted secret",
                    "head_repo": "owner/repo",
                    "is_fork": False,
                    "visibility": "restricted",
                },
            ],
            repo="owner/repo",
            allowed_fork_owners=[],
            generated_at="2026-12-31T12:00:00Z",
            source_provenance="github-hosted-sync",
            stale_after_seconds=3600,
        )
        by_num = {p["number"]: p for p in pulls_doc["pulls"]}
        self.assertNotIn(4, by_num)
        self.assertNotIn(5, by_num)
        self.assertNotIn(7, by_num)
        self.assertTrue(by_num[1]["body_available"])
        self.assertNotIn("leak123", by_num[1]["body"])
        self.assertNotIn("objects.githubusercontent.com", by_num[1]["body"])
        self.assertNotIn("alice@corp.internal", by_num[1]["body"])
        self.assertNotIn("bob@private.org", by_num[1]["body"])
        self.assertIn("https://github.com/owner/repo/pull/1", by_num[1]["body"])
        self.assertEqual(by_num[1]["html_url"], "https://github.com/owner/repo/pull/1")
        self.assertEqual(by_num[2]["body"], "")
        self.assertTrue(by_num[2]["body_available"])
        self.assertIsNone(by_num[2]["html_url"])
        self.assertIsNone(by_num[3]["body"])
        self.assertFalse(by_num[3]["body_available"])
        self.assertIsNone(by_num[6]["body"])
        self.assertFalse(by_num[6]["body_available"])

    def test_pulls_meta_dir_uploads_before_refs_json_and_purges_non_public_manifests(
        self,
    ):
        # Oracle (P0-6 / #32402): validated public pulls-meta/<N>.json manifests upload
        # and byte-verify BEFORE refs.json commits; non-public manifests are refused and
        # any stale remote pulls-meta/<N>.json for private PRs (or purge_all_pulls_meta)
        # is deleted from R2; publish-summary.json records pulls_meta_uploaded_count & numbers.
        src, _mirror = init_source_repo(self.root)
        head = git("rev-parse", "main", cwd=src).stdout.strip()

        meta_out = os.path.join(self.root, "pulls-meta-out")
        local_meta = os.path.join(meta_out, "owner", "repo", "pulls-meta")
        os.makedirs(local_meta, exist_ok=True)
        with open(os.path.join(local_meta, "10.json"), "w", encoding="utf-8") as fh:
            json.dump(
                {
                    "version": 1,
                    "repo": "owner/repo",
                    "number": 10,
                    "visibility": "public",
                    "head_sha": head,
                    "completeness": "complete",
                    "comments": [],
                    "reviews": [],
                    "checks": [],
                },
                fh,
            )
        # Invalid/private local manifest #11 must NEVER be uploaded
        with open(os.path.join(local_meta, "11.json"), "w", encoding="utf-8") as fh:
            json.dump(
                {
                    "version": 1,
                    "repo": "owner/repo",
                    "number": 11,
                    "visibility": "private",
                    "head_sha": head,
                },
                fh,
            )

        # Pre-seed stale remote pulls-meta/11.json & pulls-meta/12.json in R2 bucket
        remote_meta_dir = os.path.join(self.bucket_dir, "owner/repo/pulls-meta")
        os.makedirs(remote_meta_dir, exist_ok=True)
        for stale_n in (11, 12):
            with open(
                os.path.join(remote_meta_dir, f"{stale_n}.json"), "w", encoding="utf-8"
            ) as fh:
                fh.write('{"stale": true}\n')

        summary_in = os.path.join(self.root, "fetch-summary.json")
        with open(summary_in, "w", encoding="utf-8") as fh:
            json.dump(
                {"skipped_non_public_numbers": [12], "purge_all_pulls_meta": False}, fh
            )

        pulls_file = os.path.join(self.root, "pulls.json")
        with open(pulls_file, "w", encoding="utf-8") as fh:
            json.dump(
                {
                    "pulls": [
                        {
                            "number": 10,
                            "title": "Public PR",
                            "body": "Public body",
                            "head_repo": "owner/repo",
                            "is_fork": False,
                            "visibility": "public",
                        }
                    ]
                },
                fh,
            )

        pub_summary_path = os.path.join(self.root, "publish-summary.json")
        self.fake.ops.clear()
        rc = rehost_publish.main(
            [
                "--repo",
                "owner/repo",
                "--root",
                self.root,
                "--bucket",
                "test-bucket",
                "--pulls-metadata",
                pulls_file,
                "--pulls-meta-dir",
                meta_out,
                "--pulls-meta-summary",
                summary_in,
                "--summary-json",
                pub_summary_path,
            ]
        )
        self.assertEqual(rc, 0)

        puts = [key for op, key in self.fake.ops if op == "put"]
        meta_idx = next(
            i for i, k in enumerate(puts) if k.endswith("/pulls-meta/10.json")
        )
        refs_idx = next(i for i, k in enumerate(puts) if k.endswith("/refs.json"))
        self.assertLess(meta_idx, refs_idx)
        self.assertTrue(os.path.isfile(os.path.join(remote_meta_dir, "10.json")))
        self.assertFalse(os.path.exists(os.path.join(remote_meta_dir, "11.json")))
        self.assertFalse(os.path.exists(os.path.join(remote_meta_dir, "12.json")))

        with open(pub_summary_path, encoding="utf-8") as fh:
            pub_summary = json.load(fh)
        self.assertEqual(pub_summary["pulls_meta_uploaded_count"], 1)
        self.assertEqual(pub_summary["pulls_meta_exported_numbers"], [10])

        # Now test repo becoming private (purge_all_pulls_meta=True) -> purges
        # BOTH 10.json AND stale pulls.json BEFORE refs.json commits, even when
        # --pulls-metadata is still supplied!
        remote_pulls_json = os.path.join(self.bucket_dir, "owner/repo/pulls.json")
        self.assertTrue(os.path.isfile(remote_pulls_json))
        with open(summary_in, "w", encoding="utf-8") as fh:
            json.dump(
                {"skipped_non_public_numbers": [10], "purge_all_pulls_meta": True}, fh
            )
        self.fake.ops.clear()
        rc2 = rehost_publish.main(
            [
                "--repo",
                "owner/repo",
                "--root",
                self.root,
                "--bucket",
                "test-bucket",
                "--pulls-metadata",
                pulls_file,
                "--pulls-meta-dir",
                meta_out,
                "--pulls-meta-summary",
                summary_in,
                "--summary-json",
                pub_summary_path,
            ]
        )
        self.assertEqual(rc2, 0)
        self.assertFalse(os.path.exists(os.path.join(remote_meta_dir, "10.json")))
        self.assertFalse(os.path.exists(remote_pulls_json))
        # Verify pulls.json was deleted BEFORE refs.json was put, and NEVER re-uploaded
        self.assertFalse(
            any(op == "put" and k.endswith("/pulls.json") for op, k in self.fake.ops)
        )
        del_pulls_idx = next(
            i
            for i, (op, k) in enumerate(self.fake.ops)
            if op == "del" and k.endswith("/pulls.json")
        )
        refs_put_idx = next(
            i
            for i, (op, k) in enumerate(self.fake.ops)
            if op == "put" and k.endswith("/refs.json")
        )
        self.assertLess(del_pulls_idx, refs_put_idx)
        with open(pub_summary_path, encoding="utf-8") as fh:
            pub_summary2 = json.load(fh)
        self.assertEqual(pub_summary2["pulls_meta_uploaded_count"], 0)
        self.assertEqual(pub_summary2["pulls_meta_exported_numbers"], [])
        self.assertTrue(pub_summary2["pulls_json_purged"])
        self.assertTrue(pub_summary2["purge_all_pulls_meta"])

    def test_pulls_meta_dir_rejects_symlinks_to_external_files(self):
        # Oracle (Challenger BLOCKING-3): _sync_pulls_meta_to_r2 MUST refuse
        # symlinked manifest files (and symlinked directories escaping root),
        # never opening or uploading external files into public R2.
        src, _mirror = init_source_repo(self.root)
        head = git("rev-parse", "main", cwd=src).stdout.strip()

        outside_secret = os.path.join(self.root, "outside_target.json")
        with open(outside_secret, "w", encoding="utf-8") as fh:
            json.dump(
                {
                    "version": 1,
                    "repo": "owner/repo",
                    "number": 6,
                    "visibility": "public",
                    "head_sha": head,
                    "comments": [{"id": 1, "body": "EXFILTRATED_SECRET"}],
                },
                fh,
            )

        meta_out = os.path.join(self.root, "pulls-meta-symlink-test")
        local_meta = os.path.join(meta_out, "owner", "repo", "pulls-meta")
        os.makedirs(local_meta, exist_ok=True)
        with open(os.path.join(local_meta, "1.json"), "w", encoding="utf-8") as fh:
            json.dump(
                {
                    "version": 1,
                    "repo": "owner/repo",
                    "number": 1,
                    "visibility": "public",
                    "head_sha": head,
                    "comments": [],
                    "reviews": [],
                    "checks": [],
                },
                fh,
            )
        os.symlink(outside_secret, os.path.join(local_meta, "6.json"))

        self.fake.ops.clear()
        doc = rehost_publish.publish_repo(
            "owner/repo",
            self.root,
            "test-bucket",
            pulls_meta_dir=meta_out,
        )
        self.assertEqual(doc["pulls_meta_exported_numbers"], [1])
        remote_meta_dir = os.path.join(self.bucket_dir, "owner/repo/pulls-meta")
        self.assertTrue(os.path.isfile(os.path.join(remote_meta_dir, "1.json")))
        self.assertFalse(os.path.exists(os.path.join(remote_meta_dir, "6.json")))
        self.assertFalse(
            any(
                op == "put" and k.endswith("/pulls-meta/6.json")
                for op, k in self.fake.ops
            )
        )

    def test_raw_github_base_repo_non_public_fails_closed_in_classify_and_normalize(
        self,
    ):
        # Oracle (R2-MINOR-2 / #32402): raw GitHub REST PR JSON fed directly to
        # classify_pull_entry() or normalize_pulls_for_publish() with private,
        # internal, or restricted base.repo MUST fail closed even when head.repo
        # is public and top-level private/visibility fields are absent or public.
        raw_private_base = {
            "number": 701,
            "title": "Private base PR",
            "body": "secret base body",
            "head": {"repo": {"full_name": "owner/repo", "private": False}},
            "base": {"repo": {"full_name": "owner/repo", "private": True}},
        }
        v_priv = rehost_publish.classify_pull_entry(
            raw_private_base, repo="owner/repo", allowed_fork_owners=["owner"]
        )
        self.assertFalse(v_priv["eligible"])
        self.assertTrue(v_priv["untrusted"])
        self.assertEqual(v_priv["visibility"], "private")

        raw_internal_base = {
            "number": 702,
            "title": "Internal base PR",
            "body": "internal base body",
            "visibility": "public",
            "head": {
                "repo": {
                    "full_name": "owner/repo",
                    "private": False,
                    "visibility": "public",
                }
            },
            "base": {
                "repo": {
                    "full_name": "owner/repo",
                    "private": False,
                    "visibility": "Internal",
                }
            },
        }
        v_int = rehost_publish.classify_pull_entry(
            raw_internal_base, repo="owner/repo", allowed_fork_owners=["owner"]
        )
        self.assertFalse(v_int["eligible"])
        self.assertTrue(v_int["untrusted"])
        self.assertEqual(v_int["visibility"], "internal")

        raw_restricted_base = {
            "number": 703,
            "title": "Restricted base PR",
            "body": "restricted base body",
            "head": {"repo": {"full_name": "owner/repo", "visibility": "public"}},
            "base": {"repo": {"full_name": "owner/repo", "visibility": "restricted"}},
        }
        v_res = rehost_publish.classify_pull_entry(
            raw_restricted_base, repo="owner/repo", allowed_fork_owners=["owner"]
        )
        self.assertFalse(v_res["eligible"])
        self.assertTrue(v_res["untrusted"])
        self.assertEqual(v_res["visibility"], "restricted")

        raw_private_fork_flag = {
            "number": 704,
            "head_repo": "owner/repo",
            "is_fork": False,
            "visibility": "public",
            "is_private_fork": True,
        }
        v_pf = rehost_publish.classify_pull_entry(
            raw_private_fork_flag, repo="owner/repo", allowed_fork_owners=["owner"]
        )
        self.assertFalse(v_pf["eligible"])
        self.assertEqual(v_pf["visibility"], "private")

        raw_public = {
            "number": 705,
            "title": "Public raw PR HTTPS://objects.githubusercontent.com./secret",
            "body": (
                "Clone git@github.com:developing-today/code.git with pkg@1.2.3-beta.rc; "
                "drop Https://s3.amazonaws.com/b/k?X-AMZ-SIGNATURE=SECRET and alice@corp.internal"
            ),
            "html_url": "HTTPS://objects.githubusercontent.com./bad",
            "head": {
                "repo": {
                    "full_name": "owner/repo",
                    "private": False,
                    "visibility": "public",
                }
            },
            "base": {
                "repo": {
                    "full_name": "owner/repo",
                    "private": False,
                    "visibility": "public",
                }
            },
        }
        v_pub = rehost_publish.classify_pull_entry(
            raw_public, repo="owner/repo", allowed_fork_owners=[]
        )
        self.assertTrue(v_pub["eligible"])
        self.assertFalse(v_pub["untrusted"])
        self.assertEqual(v_pub["visibility"], "public")

        doc = rehost_publish.normalize_pulls_for_publish(
            [
                raw_private_base,
                raw_internal_base,
                raw_restricted_base,
                raw_private_fork_flag,
                raw_public,
            ],
            repo="owner/repo",
            allowed_fork_owners=["owner"],
            generated_at="2026-12-31T20:30:00Z",
            source_provenance="github-hosted-sync",
            stale_after_seconds=3600,
        )
        self.assertEqual([p["number"] for p in doc["pulls"]], [705])
        p705 = doc["pulls"][0]
        self.assertEqual(p705["title"], "Public raw PR [redacted-url]")
        self.assertIsNone(p705["html_url"])
        self.assertIn("git@github.com:developing-today/code.git", p705["body"])
        self.assertIn("pkg@1.2.3-beta.rc", p705["body"])
        self.assertNotIn("SECRET", p705["body"])
        self.assertNotIn("alice@corp.internal", p705["body"])

    def test_publish_repo_programmatic_rejects_dotdot_in_repo_parts(self):
        # Oracle (Round 2 Reviewer note / #3352): programmatic publish_repo()
        # enforces the same '..' path-component rejection as CLI _validate_args().
        self.fake.ops.clear()
        for bad_repo in ("owner/repo..evil", "own..er/repo", "../evil"):
            with self.subTest(bad_repo=bad_repo):
                with self.assertRaisesRegex(ValueError, "safe path components"):
                    rehost_publish.publish_repo(bad_repo, self.root, "test-bucket")
        self.assertEqual(self.fake.ops, [])


if __name__ == "__main__":
    unittest.main()
