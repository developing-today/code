// Private, wallet-bound preferences. Never restore authority or a permission
// decision from these rules. Clearing browser storage restores separate asks.
import { checkRideAlong, rideAlongPolicy } from "./conditions.mjs";
import { signDecision, verifyDecision } from "./launch.mjs";
import { browserPreferenceStore } from "./preference-store.mjs";

const schema = "id.host.permission-conditions/v1";
const database = "id.host.permission-conditions";
const check = ok => { if (!ok) throw Error("permission-conditions"); };

function freeze(value) {
  if (value && typeof value === "object") {
    for (const child of Object.values(value)) freeze(child);
    Object.freeze(value);
  }
  return value;
}

// A snapshot is bound to its account and lifetime. A policy change ends
// any old permission-channel session. The host must reopen under the new
// policy. Other tabs receive an invalidation, never the actual preferences.
export function conditionSettings({ user, keys, signal, attributes,
  store = browserPreferenceStore(database, schema) }) {
  check(signal instanceof AbortSignal && !signal.aborted && keys?.publicKey && keys.privateKey);
  checkRideAlong(rideAlongPolicy({ user, attributes }), user);
  const issued = new WeakSet();
  const channel = typeof window !== "undefined" && typeof BroadcastChannel === "function"
    ? new BroadcastChannel(database) : null;
  let head = null, generation = 0;
  function invalidate() {
    ++generation;
    head?.controller.abort();
    head = null;
  }
  if (channel) channel.onmessage = event => {
    if (event.data?.user === user && (!head || event.data.revision > head.value.revision)) invalidate();
  };
  signal.addEventListener("abort", () => { invalidate(); channel?.close(); }, { once: true });
  function snapshot(revision, rules) {
    check(!signal.aborted);
    // Validate before recursive freeze. User patterns and depth are bounded.
    rideAlongPolicy({ user, rules });
    if (head?.value.revision === revision) {
      check(JSON.stringify(head.value.rules) === JSON.stringify(rules));
      return head.value;
    }
    check(!head || head.value.revision < revision);
    invalidate();
    const controller = new AbortController();
    const rideAlong = rideAlongPolicy({ user, rules, attributes(scope) {
      check(!controller.signal.aborted && !signal.aborted);
      return attributes ? attributes(scope) : {};
    } });
    const value = Object.freeze({ rules: freeze(rules), revision, rideAlong, signal: controller.signal });
    issued.add(value);
    head = { controller, value };
    return value;
  }

  async function read() {
    check(!signal.aborted);
    const ticket = generation;
    try {
      const row = await store.read(user, signal);
      if (row === undefined) {
        check(ticket === generation || head?.value.revision === 0);
        return snapshot(0, []);
      }
      check(row?.schema === schema && row.user === user && Number.isSafeInteger(row.revision) &&
        row.revision > 0 && typeof row.receipt?.record === "string" && row.receipt.record.length <= 256000 &&
        await verifyDecision(keys.publicKey, row.receipt));
      const event = JSON.parse(row.receipt.record);
      check(event.schema === schema && event.user === user && event.revision === row.revision &&
        (ticket === generation || head?.value.revision === row.revision));
      return snapshot(row.revision, event.rules);
    } catch (error) {
      if (ticket === generation) invalidate();
      throw error;
    }
  }

  async function save(previous, input) {
    check(issued.has(previous) && !previous.signal.aborted && !signal.aborted &&
      previous.revision < Number.MAX_SAFE_INTEGER);
    rideAlongPolicy({ user, rules: input });
    const revision = previous.revision + 1;
    const rules = structuredClone(input);
    check(Array.isArray(rules));
    const receipt = await signDecision(keys, { schema, user, revision, rules });
    check(!previous.signal.aborted && receipt.record.length <= 256000);
    const committed = await store.commit(user, previous.revision, { schema, user, revision, receipt }, signal);
    if (committed !== true) {
      if (head?.value === previous) invalidate();
      throw Error("permission-conditions-conflict");
    }
    if (!signal.aborted) channel?.postMessage({ user, revision });
    return snapshot(revision, rules);
  }

  return Object.freeze({ read, save });
}
