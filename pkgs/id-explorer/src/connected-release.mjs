// Internal, per-account binding for publisher packages that are themselves
// the exact admitted artifact. No user-upload or public serving entry point.
import { verifyDemo } from "../player/isolation/release-demo.mjs";
import { runIsolated } from "../player/isolation/sandbox.mjs";

/**
 * The trusted host supplies the admission key, a fresh status lookup and a
 * live signal for this server and release. Abort on an effective withdrawal
 * or with "disconnected" on loss of contact. Filing, annotation and foreign
 * notices are not suspensions. A restored release needs a fresh binding.
 */
export function connectedRelease(catalog, { app, publisher, buildSha256 }, host) {
  const { status, releaseSignal } = host;
  if (typeof status !== "function" || !(releaseSignal instanceof AbortSignal) ||
      ![app, publisher].every(value => typeof value === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(value)) ||
      typeof buildSha256 !== "string" || !/^[a-f0-9]{64}$/.test(buildSha256)) {
    throw new TypeError("Expected an exact connected release and status channel");
  }
  const lease = new AbortController();
  let cached;
  const unwatch = catalog.watchPublication(app, refresh);
  function withdraw(reason) {
    if (lease.signal.aborted) return;
    // Only this connection's ephemeral copy. No save, replay or offline
    // pin is deleted, and another server's decision is independent.
    cached = undefined;
    unwatch();
    releaseSignal.removeEventListener("abort", notice);
    lease.abort(reason);
  }
  function notice() {
    withdraw(releaseSignal.reason === "disconnected" ? "disconnected" : "revoked");
  }
  function refresh() {
    if (lease.signal.aborted) return false;
    try {
      if (catalog.published(app, publisher, buildSha256)) return true;
      withdraw("revoked");
    } catch {
      withdraw("disconnected");
    }
    return false;
  }
  if (releaseSignal.aborted) notice();
  else releaseSignal.addEventListener("abort", notice, { once: true });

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
  function run({ bytes = cached, record, signature, seed, actions, replay }) {
    return runIsolated({ bytes, record, signature, seed, actions, replay }, {
      ...host, status: active, releaseSignal: lease.signal,
      // Only retain the sandbox's private, verified copy, never a caller's view.
      acceptRelease(verified) {
        if (!refresh()) return false;
        cached = verified;
        return true;
      },
    });
  }
  // The authenticated release manifest supplies the permitted demo IDs.
  // The listing never trusts an uploaded success flag or guest-supplied ID.
  async function checkDemo({ bytes = cached, record, signature }, id, raw) {
    const permitted = () => !lease.signal.aborted && host.demoIds?.has(id) === true && refresh();
    if (!permitted()) throw Error("demo-unavailable");
    const { summary } = await verifyDemo({ bytes, record, signature }, {
      ...host, status: active, releaseSignal: lease.signal,
    }, id, raw);
    const { expires } = JSON.parse(record);
    if (!permitted() || host.signal?.aborted || summary.buildSha256 !== buildSha256 ||
        Date.now() >= expires) throw Error("demo-unavailable");
    return { summary, expires, signal: host.signal ? AbortSignal.any([host.signal, lease.signal]) : lease.signal };
  }
  return Object.freeze({
    run, checkDemo,
    hasArtifact: () => cached !== undefined && refresh(),
    disconnect: () => withdraw("disconnected"),
  });
}
