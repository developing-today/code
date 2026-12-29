// Tier 2 — Area 5: Fantasy Consoles & Interpreters Adversarial & Boundary Tests (13 Systems).
// Exercises real negative fixtures, fuel/loop cutoffs, sandbox-escape/bomb refusal,
// oversized ROM bounds, and non-destructive cross-system save rejection.

import assert from "node:assert/strict";
import test from "node:test";
import {
  getRepoRoot,
  importRepoModule,
  oracleName,
} from "../helpers/env.mjs";
import {
  FANTASY_13_SYSTEMS,
  loadSystemAdapter,
  loadSystemFixtures,
  SYSTEM_SPECS,
} from "../helpers/systems.mjs";

const RUNTIME_GUARD_RE =
  /(?:infinite[-_]?loop|sandbox[-_]?escape|oop[-_]?loop|oob[-_]?memory|dim[-_]?oom|gosub[-_]?overflow|stack[-_]?overflow|memory[-_]?limit|oom|overflow)/i;
const DEFAULT_DENY_PROBE_RE = /deny[-_]?probe/i;

for (const systemId of FANTASY_13_SYSTEMS) {
  const spec = SYSTEM_SPECS[systemId];
  test(
    oracleName(
      "ORA-ADAPT-FANTASY",
      `${spec.issue} ${systemId} rejects all negative fixtures, fuel/sandbox abuses, oversized bytes, and cross-system saves fail-closed`,
    ),
    async () => {
      const root = getRepoRoot();
      const { createSaveEnvelope } = await importRepoModule(
        "pkgs/id-explorer/platforms/save-envelope.mjs",
      );

      const { adapter, descriptor } = await loadSystemAdapter(root, systemId);
      const fixtures = loadSystemFixtures(root, systemId);
      assert.ok(
        fixtures.negative.length >= 1,
        `${systemId}: must provide >=1 negative/adversarial fixture in ${fixtures.dir}`,
      );

      // 1. Exercise every negative fixture on disk fail-closed.
      for (const neg of fixtures.negative) {
        assert.ok(neg.bytes instanceof Uint8Array, `${systemId}: missing bytes for negative fixture ${neg.file}`);
        const probeAdapter = (await loadSystemAdapter(root, systemId)).adapter;
        const val = probeAdapter.validate(neg.bytes);

        if (DEFAULT_DENY_PROBE_RE.test(neg.file || "")) {
          // Default-deny device probe (e.g. uxn/deny-probe.rom): executes bounded & halts safely with 0 host escapes.
          if (val.ok) {
            const loaded = probeAdapter.load(neg.bytes, { cartId: `${systemId}/deny-probe` });
            assert.equal(loaded.ok, true);
            const run = probeAdapter.runFrame();
            assert.ok(
              run.ok === false || probeAdapter.getDiagnostics().halted === true,
              `${systemId}/${neg.file}: default-deny probe must fail closed or halt cleanly`,
            );
          }
          continue;
        }

        if (RUNTIME_GUARD_RE.test(neg.file || "")) {
          // Runtime fuel / sandbox / OOB guard fixture: may pass static validate() and MUST halt/fail on runFrame().
          if (val.ok) {
            const loaded = probeAdapter.load(neg.bytes, { cartId: `${systemId}/runtime-neg` });
            if (loaded.ok) {
              let trapped = false;
              for (let frame = 0; frame < 6; frame += 1) {
                const run = probeAdapter.runFrame();
                const diag = probeAdapter.getDiagnostics();
                if (run.ok === false || run.halted === true || diag.lastErrorCode) {
                  trapped = true;
                  break;
                }
              }
              assert.equal(
                trapped,
                true,
                `${systemId}/${neg.file}: infinite loop / sandbox escape / OOB fixture MUST trigger bounded trap`,
              );
            }
          }
          continue;
        }

        // Structural / header / magic / import / bomb / oversized negative fixture MUST be rejected.
        if (val.ok) {
          const loaded = probeAdapter.load(neg.bytes, { cartId: `${systemId}/neg` });
          assert.equal(
            loaded.ok,
            false,
            `${systemId}/${neg.file}: negative fixture must be rejected at validate() or load()`,
          );
        } else {
          assert.equal(val.ok, false);
          assert.ok(val.code || val.reason, `${systemId}/${neg.file}: rejection must report code or reason`);
        }
      }

      // 2. Empty and oversized (> maxRomBytes) inputs must be rejected fail-closed without throwing.
      assert.equal(adapter.validate(new Uint8Array(0)).ok, false, `${systemId}: empty ROM must fail validate()`);
      const oversized = new Uint8Array(descriptor.limits.maxRomBytes + 16);
      assert.equal(
        adapter.validate(oversized).ok,
        false,
        `${systemId}: oversized ROM (${oversized.length} > ${descriptor.limits.maxRomBytes}) must fail validate()`,
      );

      // 3. Cross-system save restore must be rejected non-destructively without corrupting loaded state.
      const primary = fixtures.positive.find((f) => f.bytes instanceof Uint8Array);
      assert.equal(adapter.load(primary.bytes, { cartId: `${systemId}/pos` }).ok, true);
      adapter.runFrame();
      const framesBefore = adapter.getDiagnostics().frameCount;

      if (descriptor.capabilities.save) {
        const wrongSystemEnv = createSaveEnvelope({
          systemId: systemId === "wasm4" ? "tic80" : "wasm4",
          profileId: "other-profile-v1",
          cartId: "other/cart",
          sha256: "f".repeat(64),
          stateVersion: 1,
          payload: { bogus: true },
        });
        const badRestore = adapter.restore(wrongSystemEnv);
        assert.equal(badRestore.ok, false, `${systemId}: cross-system restore MUST return ok:false`);
        assert.equal(adapter.getDiagnostics().loaded, true, `${systemId}: rejected restore must not unload active cart`);
        assert.equal(adapter.getDiagnostics().frameCount, framesBefore);
      }

      adapter.eject();
    },
  );
}
