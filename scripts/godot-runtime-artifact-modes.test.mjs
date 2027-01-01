import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, statSync, writeFileSync, rmSync, mkdirSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";

const sourceSha = "0123456789012345678901234567890123456789";

function runArtifactBlock(root, script, runtimeSourceSha) {
  const env = { ...process.env, ID_GODOT_SAVE_RUNTIME: "1" };
  if (runtimeSourceSha !== undefined) env.ID_GODOT_HOST_SOURCE_SHA = runtimeSourceSha;
  return spawnSync("bash", ["-euo", "pipefail", "-c", `
    umask 077
    repo_root="$1"
    id_bin=/nix/store/fixture-id/bin/id
    readlink() { printf '%s\\n' /nix/store/fixture-id/bin/id; }
    nix-store() { if [[ "$1" == --query ]]; then printf '%s\\n' /nix/store/fixture-id; else printf '%s' fixture-closure; fi; }
    git() { printf '%s\\n' ${sourceSha}; }
    ${script}
  `, "fixture", root], { encoding: "utf8", env });
}

function artifactScript() {
  const script = readFileSync(process.env.GODOT_HOST_ARTIFACT_SCRIPT ?? new URL("./godot-sketch-host-smoke.sh", import.meta.url), "utf8");
  // shfmt may omit quotes inside [[ ... ]]. Match either form of this guard.
  const start = script.search(/^if \[\[ ("?)\$\{ID_GODOT_SAVE_RUNTIME:-0\}\1 == 1 \]\]; then$/m);
  const end = script.indexOf("\nhost_data=", start);
  assert.ok(start > 0 && end > start);
  return script.slice(start, end);
}

test("oracle: credential-free host artifacts stay uploader-readable under private umask", () => {
  const root = mkdtempSync(join(tmpdir(), "godot-artifact-mode-"));
  try {
    const privateDir = join(root, "private-host");
    mkdirSync(privateDir, { mode: 0o700 });
    writeFileSync(join(privateDir, "capability"), "fixture-private", { mode: 0o600 });
    const run = runArtifactBlock(root, artifactScript());
    assert.equal(run.status, 0, run.stderr);
    for (const name of ["fleet-output", "fleet-output/godot-runtime"]) {
      assert.equal(statSync(join(root, name)).mode & 0o777, 0o755, name);
    }
    for (const name of ["host-closure.nar.gz", "host-store-path.txt", "host-source-sha.txt"]) {
      assert.equal(statSync(join(root, "fleet-output/godot-runtime", name)).mode & 0o777, 0o644, name);
    }
    assert.equal(readFileSync(join(root, "fleet-output/godot-runtime/host-source-sha.txt"), "utf8").trim(), sourceSha);
    assert.equal(statSync(privateDir).mode & 0o777, 0o700);
    assert.equal(statSync(join(privateDir, "capability")).mode & 0o777, 0o600);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("oracle: an imported host closure can record its original source SHA", () => {
  const root = mkdtempSync(join(tmpdir(), "godot-artifact-source-"));
  const importedSourceSha = "abcdef0123456789abcdef0123456789abcdef01";
  try {
    const run = runArtifactBlock(root, artifactScript(), importedSourceSha);
    assert.equal(run.status, 0, run.stderr);
    assert.equal(readFileSync(join(root, "fleet-output/godot-runtime/host-source-sha.txt"), "utf8").trim(), importedSourceSha);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("oracle: invalid imported host source SHA fails before artifact writes", () => {
  const root = mkdtempSync(join(tmpdir(), "godot-artifact-invalid-source-"));
  try {
    const run = runArtifactBlock(root, artifactScript(), "not-a-sha");
    assert.notEqual(run.status, 0);
    assert.match(run.stderr, /runtime source SHA must be 40 lowercase hexadecimal characters/);
    assert.equal(existsSync(join(root, "fleet-output")), false);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
