import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, statSync, writeFileSync, rmSync, mkdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";

test("oracle: credential-free host artifacts are uploader-readable under private umask", () => {
  const root = mkdtempSync(join(tmpdir(), "godot-artifact-mode-"));
  try {
    const script = readFileSync(process.env.GODOT_HOST_ARTIFACT_SCRIPT ?? new URL("./godot-sketch-host-smoke.sh", import.meta.url), "utf8");
    const start = script.indexOf('if [[ "${ID_GODOT_SAVE_RUNTIME:-0}" == 1 ]]; then');
    const end = script.indexOf('\nhost_data=', start);
    assert.ok(start > 0 && end > start);
    const privateDir = join(root, "private-host");
    mkdirSync(privateDir, { mode: 0o700 });
    writeFileSync(join(privateDir, "capability"), "fixture-private", { mode: 0o600 });
    const run = spawnSync("bash", ["-euo", "pipefail", "-c", `
      umask 077
      repo_root="$1"
      id_bin=/nix/store/fixture-id/bin/id
      export ID_GODOT_SAVE_RUNTIME=1
      readlink() { printf '%s\\n' /nix/store/fixture-id/bin/id; }
      nix-store() { if [[ "$1" == --query ]]; then printf '%s\\n' /nix/store/fixture-id; else printf '%s' fixture-closure; fi; }
      git() { printf '%s\\n' 0123456789012345678901234567890123456789; }
      ${script.slice(start, end)}
    `, "fixture", root], { encoding: "utf8" });
    assert.equal(run.status, 0, run.stderr);
    for (const name of ["fleet-output", "fleet-output/godot-runtime"]) {
      assert.equal(statSync(join(root, name)).mode & 0o777, 0o755, name);
    }
    for (const name of ["host-closure.nar.gz", "host-store-path.txt", "host-source-sha.txt"]) {
      assert.equal(statSync(join(root, "fleet-output/godot-runtime", name)).mode & 0o777, 0o644, name);
    }
    assert.equal(statSync(privateDir).mode & 0o777, 0o700);
    assert.equal(statSync(join(privateDir, "capability")).mode & 0o777, 0o600);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
