// Regression tests for #23926: entry guards compared the unresolved
// argv[1] symlink path against the real module path, so invoking any
// of these scripts through a symlink vacuously exited 0 with no
// output — a health/target check that certifies nothing and passes.
//
// Oracle: a bogus argument must produce the same non-zero usage exit
// via symlink as it does invoked directly.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const SCRIPTS = [
  'bin/catalog-model-designations.mjs',
  'bin/free-context-probe.mjs',
  'bin/opencode-db-churn.mjs',
  'pm-stack/decision-events-worker/scripts/check-health.mjs',
  'pm-stack/decision-events-worker/scripts/check-target.mjs',
  'pm-stack/decision-events-worker/scripts/resolve-deployable-version.mjs',
  'pm-stack/pm-service/scripts/active-version.mjs',
  'pm-stack/pm-service/scripts/check-health.mjs',
];

test('symlink invocation runs main and fails closed on a bogus argument (#23926)', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'be822-symlink-'));
  try {
    for (const [i, rel] of SCRIPTS.entries()) {
      const target = path.join(root, rel);
      const link = path.join(dir, `link-${i}.mjs`);
      fs.symlinkSync(target, link);
      const viaLink = spawnSync(process.execPath, [link, '--bogus-be822'], {
        encoding: 'utf8',
        timeout: 10_000,
      });
      const direct = spawnSync(process.execPath, [target, '--bogus-be822'], {
        encoding: 'utf8',
        timeout: 10_000,
      });
      assert.notEqual(direct.status, 0, `${rel}: direct bogus-arg exit must be non-zero`);
      assert.equal(
        viaLink.status,
        direct.status,
        `${rel}: symlink exit ${viaLink.status} must match direct exit ${direct.status}`,
      );
      assert.ok(
        (viaLink.stderr + viaLink.stdout).length > 0,
        `${rel}: symlink invocation must not be silent`,
      );
    }
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
