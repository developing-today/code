// Top-level wallet surface. Do not expose the signer, dialog, locale,
// session lifetime or pause callback to the proposing app.
import { sign, verifies } from "../../src/payments/signing.mjs";
import { amountOf, identifier, publicKey } from "../../src/payments/stage.mjs";

const id = value => typeof value === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(value);
const busy = new WeakSet();

async function validate(account, intent, context) {
  const op = intent.ops[0];
  if (intent.ops.length !== 1 || !identifier(intent.unit) || !identifier(intent.idempotency_key) ||
      !identifier(intent.submission_id) || !Number.isSafeInteger(intent.valid_until) ||
      !publicKey(account) || !publicKey(op.from) || !publicKey(op.to) || op.from === op.to ||
      !id(context.app) || !id(context.world) || op.from !== intent.caller ||
      op.actor.principal !== op.from || context.purpose !== op.kind ||
      amountOf(op.fee ?? "0", true) > amountOf(op.amount)) return false;
  if (op.kind === "charge") return context.role === "payer" && op.from === account &&
    op.actor.mode === "delegated" && op.actor.signer === op.to &&
    id(op.actor.chain_hash) && identifier(op.actor.capability_id);
  const proposal = context.proposal;
  if (op.kind === "purchase" || op.kind === "marketplace-order") {
    const { actor } = op;
    const direct = actor.mode === "direct" && actor.signer === account && Object.keys(actor).length === 3;
    const delegated = actor.mode === "delegated" && actor.signer === context.appKey &&
      id(actor.chain_hash) && identifier(actor.capability_id) && Object.keys(actor).length === 5;
    // Match the trusted host binding before displaying the proposal.
    return context.role === "payer" && account === op.from && (direct || delegated) &&
      publicKey(context.appKey) && context.appKey !== account &&
      id(op.listing_id) && (op.kind === "purchase" ? id(op.quote_id) && !Object.hasOwn(op, "fee") :
        id(op.order_id) && !Object.hasOwn(op, "quote_id") && Object.hasOwn(op, "fee")) &&
      Array.isArray(context.path) && Array.isArray(op.path) && context.path.length === op.path.length &&
      context.path.every((part, i) => identifier(part) && part === op.path[i] && part !== "." && part !== "..") &&
      op.proposal?.app === context.app && op.proposal.world === context.world &&
      op.proposal.key === context.appKey && proposal?.signer === context.appKey &&
      await verifies(context.appKey, proposal.signature, "proposal", intent);
  }
  return op.kind === "transfer" && op.actor.mode === "direct" && op.actor.signer === op.from &&
    (context.role === "sender" && account === op.from || context.role === "recipient" && account === op.to) &&
    op.proposal?.app === context.app && op.proposal.world === context.world &&
    proposal?.signer === op.proposal.key && await verifies(proposal.signer, proposal.signature, "proposal", intent);
}

function modal(doc, intent, context) {
  const op = intent.ops[0], dialog = doc.createElement("dialog");
  const purchase = op.kind === "purchase" || op.kind === "marketplace-order";
  const title = purchase ? "Approve purchase" : context.role === "recipient" ? "Accept transfer" :
    context.role === "sender" ? "Send transfer" : "Approve charge";
  dialog.setAttribute("aria-label", title);
  dialog.style.cssText = "font:1rem/1.45 system-ui;max-inline-size:min(86vw,32rem);max-block-size:85dvh;" +
    "border:1px solid GrayText;border-radius:1rem;padding:1.25rem;overflow:auto";
  function el(parent, name, label) {
    const node = doc.createElement(name);
    node.textContent = label;
    parent.append(node);
    return node;
  }
  el(dialog, "h2", title).style.margin = "0";
  el(dialog, "p", purchase ? "Check the seller and quote. The price is in minor units." :
    "Amounts are in minor units. The fee comes out of the sender’s payment.");
  const facts = el(dialog, "dl", "");
  const fee = op.fee ?? "0";
  for (const [label, value] of [
    ["Currency", intent.unit],
    ...(purchase ? [
      ["You pay", op.amount], ["Seller", op.to], ["Buyer", op.from], ["Listing", op.listing_id],
      ...(op.kind === "marketplace-order" ? [["Order", op.order_id], ["Fee", fee],
        ["Seller gets", String(BigInt(op.amount) - BigInt(fee))]] : [["Quote", op.quote_id]]),
      ["Authorization", op.actor.mode === "direct" ? "Direct" : "Delegated with confirmation"],
      ...(op.actor.mode === "delegated" ? [["Grant", op.actor.capability_id]] : []),
      ["App path", "/" + op.path.join("/")],
    ] : [
      ["Sender pays", op.amount], ["Fee", fee], ["Recipient gets", String(BigInt(op.amount) - BigInt(fee))],
      ["Sender", op.from], ["Recipient", op.to],
    ]),
    ["Proposing app", context.app], ["World", context.world],
    ["Expires", new Date(intent.valid_until).toISOString()],
  ]) {
    el(facts, "dt", label).style.fontWeight = "bold";
    const field = el(facts, "dd", value);
    field.style.cssText = "overflow-wrap:anywhere;margin:0 0 .65rem;font-family:monospace";
    field.dir = "ltr";
  }
  const decline = el(dialog, "button", "Cancel"), approve = el(dialog, "button", title);
  for (const b of [decline, approve]) {
    b.type = "button";
    b.style.cssText = "min-height:44px;padding:.65rem 1rem;margin:.2rem;font:inherit";
  }
  decline.autofocus = true;
  return { dialog, approve, decline };
}

export function paymentConsent({ account, privateKey, signal, surface, pause, active }) {
  const doc = surface.ownerDocument, win = doc.defaultView;
  if (!publicKey(account) || win !== win.top || surface === doc.body || !doc.body.contains(surface) ||
      !(signal instanceof win.AbortSignal) || privateKey?.type !== "private" ||
      privateKey.algorithm.name !== "Ed25519" || typeof active !== "function" || typeof pause !== "function")
    throw Error("Private wallet session required");
  const ready = () => !signal.aborted && active(account) === true && doc.body.contains(surface);
  return async (who, value, source) => {
    if (who !== account || busy.has(doc) || !ready()) return null;
    busy.add(doc);
    let dialog, timer, observer, finish, resume;
    const inert = surface.inert, opacity = surface.style.opacity, priority = surface.style.getPropertyPriority("opacity");
    const focus = doc.activeElement;
    let withdrawn = false;
    const cancel = () => { withdrawn = true; finish?.(false); };
    try {
      const intent = structuredClone(value), context = structuredClone(source);
      const valid = () => !withdrawn && ready() && Date.now() < intent.valid_until;
      if (!await validate(account, intent, context) || !valid() || doc.querySelector("dialog:modal")) return null;
      const view = modal(doc, intent, context);
      dialog = view.dialog;
      resume = pause();
      if (typeof resume !== "function" || !valid() || doc.querySelector("dialog:modal")) return null;
      surface.inert = true;
      surface.style.setProperty("opacity", "0.35", "important");
      doc.body.append(dialog);
      dialog.showModal();
      const live = () => valid() && surface.inert && dialog.parentNode === doc.body &&
        dialog.matches(":modal") && doc.querySelectorAll("dialog:modal").length === 1;
      if (!live()) return null;
      const decision = await new Promise(resolve => {
        finish = resolve;
        signal.addEventListener("abort", cancel, { once: true });
        win.addEventListener("pagehide", cancel, { once: true });
        dialog.addEventListener("cancel", cancel);
        dialog.addEventListener("close", cancel);
        view.decline.addEventListener("click", cancel);
        view.approve.addEventListener("click", e => {
          if (e.isTrusted && live() && dialog.contains(view.approve)) {
            view.approve.disabled = true;
            resolve(true);
          }
        });
        observer = new win.MutationObserver(changes => {
          if (!live() || changes.some(c => dialog.contains(c.target))) cancel();
        });
        observer.observe(doc, { subtree: true, childList: true, attributeFilter: ["inert", "open"] });
        observer.observe(dialog, { subtree: true, childList: true, characterData: true, attributeFilter: ["open"] });
        timer = win.setInterval(() => { if (!live()) cancel(); }, 250);
      });
      if (!decision || !live()) return null;
      const signature = await sign(privateKey, "intent", intent);
      return await verifies(account, signature, "intent", intent) && live() ? signature : null;
    } catch { return null; }
    finally {
      observer?.disconnect();
      win.clearInterval(timer);
      signal.removeEventListener("abort", cancel);
      win.removeEventListener("pagehide", cancel);
      if (dialog?.open) dialog.close();
      dialog?.remove();
      if (typeof resume === "function") {
        surface.inert = inert;
        surface.style.setProperty("opacity", opacity, priority);
        try { resume(); } finally { busy.delete(doc); }
        if (focus?.isConnected) focus.focus({ preventScroll: true });
      } else busy.delete(doc);
    }
  };
}
