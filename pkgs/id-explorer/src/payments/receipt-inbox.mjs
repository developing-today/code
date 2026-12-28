// Trusted top-level wallet. Receipt review and escalation use distinct
// signing domains. Neither a timeout nor a referral consumes the queue.
import { graphId } from "./evidence.mjs";
import { mountPhaseReview } from "./phase-view.mjs";
import { verifies } from "./signing.mjs";
import { identifier, publicKey } from "./stage.mjs";

const mounted = new WeakMap();
const check = ok => { if (!ok) throw Error("receipt-unavailable"); };
const routes = { site: "site admins", world: "world owners", both: "world owners and site admins" };

export function mountReceiptInbox(region, {
  account, unit, authority, signal, current, phase, signEscalation, tx_id: selected,
}) {
  const doc = region.ownerDocument, view = doc.defaultView;
  check(view && view === view.top && view.location.protocol === "https:" && region !== doc.body &&
    doc.body?.contains(region) && signal instanceof AbortSignal && !signal.aborted &&
    publicKey(account) && publicKey(authority) && identifier(unit) && current(account, unit) === true &&
    (selected === undefined || graphId(selected)));
  mounted.get(region)?.();
  const lifetime = new AbortController();
  const panel = doc.createElement("section");
  panel.setAttribute("aria-label", "Receipt inbox");
  Object.assign(panel.style, { maxWidth: "46rem", margin: "0 auto", font: "15px/1.5 system-ui",
    overflowWrap: "anywhere", color: "#152c32" });
  region.replaceChildren(panel);
  function add(parent, tag, text) {
    const node = doc.createElement(tag);
    if (text !== undefined) node.textContent = text;
    parent.append(node);
    return node;
  }
  add(panel, "h2", (selected ? "Receipt · " : "Pending receipts · ") + unit);
  if (selected) add(panel, "code", selected);
  const status = add(panel, "p");
  status.setAttribute("role", "status");
  const content = add(panel, "div");
  let nested, busy = false;
  function close() {
    nested?.close();
    if (mounted.get(region) === close) mounted.delete(region);
    signal.removeEventListener("abort", close);
    lifetime.abort();
    panel.remove();
  }
  signal.addEventListener("abort", close, { once: true });
  mounted.set(region, close);
  function live() {
    try {
      if (!lifetime.signal.aborted && mounted.get(region) === close && panel.parentNode === region &&
        panel.isConnected && current(account, unit) === true) return true;
    } catch { /* Retire a wallet that can no longer be resolved. */ }
    close();
    return false;
  }
  function reset() {
    nested?.close();
    nested = undefined;
    content.replaceChildren();
  }
  async function run(task) {
    if (busy || !live()) return;
    busy = true;
    panel.setAttribute("aria-busy", "true");
    try { await task(); }
    catch {
      if (live()) {
        reset();
        status.textContent = "Could not confirm this receipt. Reload to check its current state.";
        button(content, selected ? "Reload receipt" : "Reload receipts", open);
      }
    } finally {
      busy = false;
      panel.removeAttribute("aria-busy");
    }
  }
  function button(parent, label, task) {
    const el = add(parent, "button", label);
    el.type = "button";
    Object.assign(el.style, { padding: "10px 14px", minHeight: "44px", margin: "4px",
      color: "white", background: "#116050", border: "0", borderRadius: "8px", cursor: "pointer" });
    el.onclick = e => { if (e.isTrusted && !el.disabled && content.contains(el)) void run(task); };
  }
  async function request(action, input) {
    check(live());
    const response = await view.fetch("/private/receipts", { method: "POST", mode: "same-origin",
      credentials: "same-origin", cache: "no-store", redirect: "error", referrerPolicy: "origin",
      headers: { "content-type": "application/json" }, signal: lifetime.signal,
      body: JSON.stringify({ action, input: { ...input, account, unit } }) });
    check(response.status === 200 && !response.redirected);
    const result = await response.json();
    check(live());
    return result;
  }
  async function locate() {
    const { item, after } = await request("locate", { tx_id: selected });
    check(live() && (item === null || (item.tx_id === selected && graphId(item.digest) &&
      Number.isSafeInteger(after) && after >= 0)));
    return { item, after };
  }
  async function open() {
    if (!selected) return list(0);
    reset();
    status.textContent = "Checking this receipt…";
    const { item, after } = await locate();
    if (item) return review(item, after);
    status.textContent = "No pending receipt for this transaction.";
    button(content, "Refresh receipt", open);
  }
  async function list(after, notice) {
    reset();
    status.textContent = "Loading receipts…";
    const { items, next } = await request("queue", { after });
    check(live() && Array.isArray(items) && items.length <= 16);
    status.textContent = notice ?? (items.length ? "Choose a receipt to review." : "No pending receipts on this page.");
    button(content, "Refresh receipts", () => list(0));
    for (const item of items) {
      check(graphId(item.tx_id) && graphId(item.digest));
      const card = add(content, "article");
      Object.assign(card.style, { margin: "12px 0", padding: "12px", background: "#f1f6f4", borderRadius: "12px" });
      add(card, "h3", item.class === "A" ? "Acknowledgment" : "Next phase confirmation");
      add(card, "code", item.tx_id);
      add(card, "p", item.state === "absent" ? "Deadline passed. Still awaiting your response." : "Awaiting your response.");
      if (item.sent.length) add(card, "p", "Escalated to " + item.sent.map(target => routes[target]).join(" and ") + ".");
      button(card, "Review receipt", () => review(item, after));
    }
    if (next !== null) {
      check(Number.isSafeInteger(next) && next > after);
      button(content, "Next receipts", () => list(next));
    }
  }
  async function review(item, after) {
    reset();
    status.textContent = "Checking the published recording…";
    const { tx_id, digest } = item;
    const selection = { after, tx_id, digest };
    const proof = await request("verify", selection);
    check(live() && (proof.recording === null || graphId(proof.recording)));
    button(content, selected ? "Refresh receipt" : "Back to receipts", open);
    status.textContent = !proof.recording ? "Awaiting recording publication." :
      proof.verified ? "Recording verified." : "Recording verification incomplete.";
    const details = add(content, "details");
    add(details, "summary", "Publication checks");
    if (proof.recording) add(details, "code", proof.recording);
    for (const [name, result] of Object.entries(proof.elements)) add(details, "div", name + " · " + result);
    if (proof.verified) {
      if (proof.countersignatures) add(content, "p", "Signatures · " + proof.countersignatures);
      if (proof.contested) add(content, "strong", "Contested");
    }
    const { load, signer, nextIntent } = phase(tx_id);
    const box = add(content, "div");
    nested = mountPhaseReview(box, { signer, nextIntent, principal: account, account, unit, tx_id, authority,
      current: live, signal: lifetime.signal, async load() {
        check(live());
        // Recheck private access and queue residence even if the phase
        // loader can still read a published recording after withdrawal.
        if (selected) check((await locate()).item?.digest === digest);
        const data = await load();
        check(live() && data.verification.digest === digest);
        return data;
      } });
    await nested.ready;
    check(live());
    if (!item.choices.length || typeof signEscalation !== "function") return;
    const form = add(content, "section");
    add(form, "h3", "Request help");
    add(form, "p", "Escalation keeps this receipt in your queue until you sign or contest it.");
    add(form, "code", tx_id);
    for (const target of item.choices) {
      check(Object.hasOwn(routes, target));
      button(form, "Sign escalation to " + routes[target], async () => {
        const rows = selected ? [(await locate()).item] : (await request("queue", { after })).items;
        check(live() && form.textContent === original && rows.some(row =>
          row?.tx_id === tx_id && row.digest === digest && row.choices.includes(target)));
        const record = Object.freeze({ unit, tx_id, account, digest, target,
          idempotency_key: "receipt-" + crypto.randomUUID(), valid_until: Date.now() + 120_000 });
        const signature = await signEscalation(record);
        check(await verifies(account, signature, "escalate", record) && live() && form.textContent === original);
        const result = await request("escalate", { ...selection, proof: { record, signature } });
        check(graphId(result.event) && result.target === target);
        const notice = "Escalated to " + routes[target] + ". Refresh to check the queue.";
        if (!selected) return list(after, notice);
        reset();
        status.textContent = notice;
        button(content, "Refresh receipt", open);
      });
    }
    const original = form.textContent;
  }
  return Object.freeze({ ready: run(open), close });
}
