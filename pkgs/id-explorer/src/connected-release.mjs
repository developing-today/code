// Internal, per-account binding for publisher packages that are themselves
// the exact admitted artifact. No user-upload or public serving entry point.
import { recordDemonstration } from "./release-session.mjs";
import { verifyDemo } from "../player/isolation/release-demo.mjs";
import { isLaunchPolicy } from "../player/isolation/launch.mjs";
import { Refusal } from "../player/isolation/instrument.mjs";
import { runIsolated } from "../player/isolation/sandbox.mjs";

/**
 * The trusted host supplies the admission key, a fresh status lookup and a
 * live signal for this server and release. Abort on an effective withdrawal
 * or with "disconnected" on loss of contact. Filing, annotation and foreign
 * notices are not suspensions. A restored release needs a fresh binding.
 */
export function connectedRelease(catalog, { app, publisher, buildSha256 }, host) {
  const { status, releaseSignal, launchPolicy } = host;
  if (launchPolicy !== undefined && !isLaunchPolicy(launchPolicy))
    throw new TypeError("Expected a host wallet launch policy");
  if (typeof status !== "function" || !(releaseSignal instanceof AbortSignal) ||
      ![app, publisher].every(value => typeof value === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(value)) ||
      typeof buildSha256 !== "string" || !/^[a-f0-9]{64}$/.test(buildSha256)) {
    throw new TypeError("Expected an exact connected release and status channel");
  }
  // Optional binding from the private account host. Never sourced from a
  // guest command, release manifest or uploaded package.
  const execution = host.executionPolicy?.bind(app, host.budget);
  if (execution) host = { ...host, budget: execution.budget };
  const lease = new AbortController();
  // The local catalog pins a committed publication revision. Remote hosts
  // also supply a one-shot live signal for this particular connection.
  const revision = catalog.publicationRevision?.(app);
  let cached;
  const unwatch = catalog.watchPublication(app, refresh);
  const stopWatching = execution?.watch(refresh);
  function withdraw(reason) {
    if (lease.signal.aborted) return;
    // Only this connection's ephemeral copy. No save, replay or offline
    // pin is deleted, and another server's decision is independent.
    cached = undefined;
    unwatch();
    stopWatching?.();
    releaseSignal.removeEventListener("abort", notice);
    lease.abort(reason);
  }
  function notice() {
    withdraw(releaseSignal.reason === "disconnected" ? "disconnected" : "revoked");
  }
  function refresh() {
    if (lease.signal.aborted) return false;
    try {
      if (catalog.published(app, publisher, buildSha256, revision) && (!execution || execution.current())) return true;
      withdraw("revoked");
    } catch {
      withdraw("disconnected");
    }
    return false;
  }
  if (releaseSignal.aborted) notice();
  else releaseSignal.addEventListener("abort", notice, { once: true });
  if (execution) refresh();

  // runIsolated has already verified the signature before calling status.
  // The catalog check only narrows the existing admission decision.
  async function active(id, hash, signal, record) {
    if (id !== app || hash !== buildSha256 || JSON.parse(record).publisher !== publisher || !refresh())
      return "revoked";
    let decision;
    try { decision = await status(id, hash, signal, record); }
    catch { decision = "unavailable"; }
    if (signal.aborted) return "revoked";
    if (decision === "active" && refresh()) return "active";
    withdraw(["hidden", "revoked", "suspended"].includes(decision) ? "revoked" : "disconnected");
    return "revoked";
  }
  async function run({ bytes = cached, record, signature, seed, actions, replay }) {
    const input = { bytes, record, signature, seed, actions, replay };
    const controls = {
      ...host, status: active, releaseSignal: lease.signal, openPermissions: undefined,
      // Only retain the sandbox's private, verified copy, never a caller's view.
      acceptRelease(verified, commit) {
        // Commit the wallet evidence before this artifact becomes a cache hit.
        if (!refresh() || (commit && !commit())) return false;
        cached = verified;
        return true;
      },
    };
    // The host ceiling alone never authorizes an effect or a privileged
    // library. A wallet may narrow it only after checking this admission.
    if (!launchPolicy) return runIsolated(input, {
      ...controls, grants: new Set(), pins: new Map(), publicGraph: undefined, escalation: undefined,
    });
    const start = performance.now();
    try {
      return await launchPolicy.open(input, controls);
    } catch (error) {
      // A prompt may be interrupted before a worker exists. Do not expose
      // wallet errors, start a fallback run or count a second receipt.
      const safe = ["admission", "artifact", "capability", "library", "privileges", "revoked",
        "review", "provenance", "size"];
      const reason = lease.signal.aborted ? lease.signal.reason : controls.signal?.aborted ? "cancelled" :
        error instanceof Refusal && safe.includes(error.code) ? error.code : "admission";
      // Only interruptions leave a partial result. A final preflight refusal
      // has no worker counters, but the decision itself is known.
      const partial = ["revoked", "cancelled", "disconnected"].includes(reason);
      const metering = { outcome: reason, partial, elapsedMs: performance.now() - start,
        source: controls.budget?.source };
      try { Promise.resolve(controls.observe?.(structuredClone(metering))).catch(() => {}); } catch {}
      return { ok: false, reason, metering };
    }
  }
  // The authenticated release manifest supplies the permitted demo IDs.
  // The listing never trusts an uploaded success flag or guest-supplied ID.
  async function checkDemo({ bytes = cached, record, signature }, id, raw) {
    const permitted = () => !lease.signal.aborted && host.demoIds?.has(id) === true && refresh();
    if (!permitted()) throw Error("demo-unavailable");
    const { summary, metering } = await verifyDemo({ bytes, record, signature }, {
      ...host, status: active, releaseSignal: lease.signal, openPermissions: undefined, escalation: undefined,
    }, id, raw);
    const { expires } = JSON.parse(record);
    if (!permitted() || host.signal?.aborted || summary.buildSha256 !== buildSha256 ||
        Date.now() >= expires) throw Error("demo-unavailable");
    const signal = host.signal ? AbortSignal.any([host.signal, lease.signal]) : lease.signal;
    return recordDemonstration({ summary, expires, signal }, metering);
  }
  return Object.freeze({
    run, checkDemo,
    hasArtifact: () => cached !== undefined && refresh(),
    disconnect: () => withdraw("disconnected"),
  });
}
