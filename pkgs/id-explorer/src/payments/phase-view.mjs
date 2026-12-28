// #32569. Private wallet surface. The host binds the selected wallet,
// principal and transaction before exposing a signer. No guest hooks.
import { contestPhase, reviewPhase } from "./phase-verify.mjs";
import { commitment, verifies } from "./signing.mjs";
import { identifier, publicKey } from "./stage.mjs";

const mounted = new WeakMap();
const graph = value => typeof value === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(value);
const check = ok => { if (!ok) throw Error("wallet-unavailable"); };
const ink = "#152c32", muted = "#556871", accent = "#116050", amber = "#8c411d";
const compact = key => key.slice(0, 8) + "…" + key.slice(-8);

function settings(value, principal) {
  const { user, world, personal, revision } = value;
  check(principal === user && typeof world === "boolean" && typeof personal === "boolean" &&
    (revision === null || graph(revision)));
  return Object.freeze({ user, world, personal, revision });
}

async function eventId(input, review, options) {
  const { hash, record, signature } = structuredClone(input);
  const { action, unit, authority, account, tx_id, digest } = review;
  check(record.state === action && record.tx_id === tx_id && record.authority === authority && record.unit === unit &&
    commitment("entry", { record, signature }) === hash && await verifies(authority, signature, "event", record));
  const proof = record.detail;
  const msg = proof.record;
  check(msg.unit === unit && msg.account === account && msg.tx_id === tx_id && msg.digest === digest &&
    msg.next_intent === options.next_intent && msg.rationale === options.rationale &&
    await verifies(account, proof.signature, action, msg));
  return hash;
}

export function mountPhaseReview(region, { principal, account = principal, authority, unit, tx_id,
  load, signer, signal, current, nextIntent, now = Date.now }) {
  mounted.get(region)?.();
  const doc = region.ownerDocument;
  check(doc.defaultView && doc.defaultView === doc.defaultView.top && region !== doc.body &&
    doc.body?.contains(region) && publicKey(principal) && publicKey(account) && publicKey(authority) &&
    identifier(unit) && graph(tx_id) && signal instanceof AbortSignal && !signal.aborted &&
    typeof load === "function" && current(principal, account) === true);
  const next = nextIntent && structuredClone(nextIntent);
  const nextId = next ? commitment("intent", next) : null;

  function add(parent, tag, text, style) {
    const el = doc.createElement(tag);
    if (text !== null) el.textContent = text;
    if (style) Object.assign(el.style, style);
    parent.append(el);
    return el;
  }
  const panel = add(region, "section", null, {
    maxWidth: "46rem", margin: "0 auto", borderRadius: "18px", padding: "16px",
    color: ink, font: "15px/1.5 system-ui,sans-serif", background: "#f1f6f4", overflowWrap: "anywhere",
  });
  panel.setAttribute("aria-label", "Receipt review");
  const hint = (p, text) => add(p, "div", text, { color: muted, fontSize: "13px" });
  const card = () => add(panel, "article", null, {
    border: "1px solid #d6e2de", borderRadius: "12px", background: "white", padding: "16px", marginTop: "14px",
  });
  const title = (p, text) => add(p, "h3", text, { margin: "0 0 10px", fontSize: "18px" });
  function code(parent, value) {
    add(parent, "code", value, { display: "block", fontSize: "12px", marginBottom: "10px" });
  }
  hint(panel, "WALLET  /  " + compact(account));
  add(panel, "h2", "Transaction receipt", { margin: "4px 0", fontSize: "24px", letterSpacing: "-0.03em" });
  const message = hint(panel, "Checking the authority signature and signed intent…");
  message.setAttribute("role", "status");
  const receipt = card(), preferences = card();
  let working = false;
  function close() {
    if (mounted.get(region) === close) mounted.delete(region);
    signal.removeEventListener("abort", close);
    panel.remove();
  }
  signal.addEventListener("abort", close, { once: true });
  mounted.set(region, close);
  function active() {
    try {
      if (panel.isConnected && panel.parentNode === region && mounted.get(region) === close &&
        !signal.aborted && current(principal, account) === true) return true;
    } catch { /* Retire a session whose wallet can no longer be resolved. */ }
    close();
    return false;
  }
  async function run(task) {
    if (working || !active()) return;
    working = true;
    panel.setAttribute("aria-busy", "true");
    try { await task(); }
    catch {
      if (active()) {
        receipt.replaceChildren();
        preferences.replaceChildren();
        message.textContent = "Review unavailable. Refresh to check this wallet again.";
        button(receipt, "Refresh review", render);
      }
    } finally {
      working = false;
      panel.removeAttribute("aria-busy");
    }
  }
  function button(parent, label, task, color = accent) {
    const el = add(parent, "button", label, { display: "block", minHeight: "42px", border: "none",
      cursor: "pointer", background: color, color: "white", borderRadius: "9px", marginTop: "12px",
      font: "600 14px system-ui", padding: "11px 16px" });
    el.type = "button";
    el.addEventListener("click", event => {
      if (event.isTrusted && !el.disabled && panel.contains(el)) void run(task);
    });
  }
  function intact(parent) {
    const original = parent.textContent;
    return () => check(active() && panel.contains(parent) && original === parent.textContent);
  }

  async function review() {
    check(active());
    const { verification, proposal, policy, hold, treasury, transaction, lookup, registry, source } = await load();
    const evidence = structuredClone(verification);
    const result = await reviewPhase({ unit, authority, account, tx_id, verification: evidence,
      proposal, policy, hold, treasury, transaction, lookup, registry, source, now });
    check(active() && result.unit === unit && result.authority === authority &&
      result.account === account && result.tx_id === tx_id && result.digest === commitment("outputs", evidence.record));
    return { result, record: evidence.record };
  }

  function renderSettings(previous) {
    preferences.replaceChildren();
    title(preferences, "Automatic signatures");
    hint(preferences, "World receipts use an authorized backend when online. Personal receipts use your wallet.");
    const controls = [];
    function toggle(key, label) {
      const row = add(preferences, "label", null, { display: "flex", alignItems: "center", gap: "10px",
        marginTop: "14px", minHeight: "32px" });
      const input = add(row, "input", null, { width: "19px", height: "19px", accentColor: accent });
      input.type = "checkbox";
      input.checked = previous[key];
      let enabled = input.checked;
      input.addEventListener("change", event => {
        if (event.isTrusted && active() && !working) enabled = input.checked;
        else input.checked = enabled;
      });
      add(row, "span", label);
      controls.push(() => { check(input.checked === enabled && row.contains(input)); return [key, enabled]; });
    }
    toggle("world", "World transactions");
    toggle("personal", "Personal transactions");
    button(preferences, "Sign and save settings", async () => {
      const values = Object.freeze(Object.fromEntries(controls.map(read => read())));
      if (values.world === previous.world && values.personal === previous.personal) {
        message.textContent = "These settings are already saved.";
        return;
      }
      same();
      const saved = settings(await signer.save(previous, values), principal);
      check(saved.revision && saved.revision !== previous.revision &&
        saved.world === values.world && saved.personal === values.personal);
      same();
      renderSettings(saved);
      message.textContent = "Signature settings saved.";
    });
    const same = intact(preferences);
  }

  function renderReceipt(result, record) {
    receipt.replaceChildren();
    const { policy, reason, matches, action, digest } = result;
    const contest = action === "contest";
    title(receipt, unit + " · Class " + policy.class);
    const label = !matches ? "The result differs from the signed intent." :
      policy.class === "C" ? "Operator action. No receipt signature is required." : "Result matches the signed intent.";
    add(receipt, "strong", label, { display: "block", color: contest ? amber : accent, marginBottom: "10px" });
    if (reason) hint(receipt, reason === "intent-mismatch" ?
      "The signed proposal could not be matched to this transaction." :
      "The recorded movements did not match the signed proposal.");
    hint(receipt, "Transaction");
    code(receipt, tx_id);
    hint(receipt, "Verified output digest");
    code(receipt, digest);
    const mine = record.outputs.filter(row => row.account === account);
    for (const row of mine) {
      const amount = String(row.amount);
      add(receipt, "div", (amount.startsWith("-") ? amount : "+" + amount) + " " + unit + " · " + row.balance,
        { fontWeight: "650", marginBottom: "6px", fontVariantNumeric: "tabular-nums" });
    }
    const details = add(receipt, "details", null, { marginTop: "12px" });
    add(details, "summary", "Settled output set", { cursor: "pointer", color: accent });
    add(details, "pre", JSON.stringify({ outputs: record.outputs, instruments: record.instruments,
      bundle: record.bundle }, null, 2), { whiteSpace: "pre-wrap", fontSize: "12px" });
    if (result.contested) hint(receipt, "Contestation recorded.");
    if (result.acknowledged) hint(receipt, "Receipt already signed.");
    if (action === "none") return;
    check(action === "after" || contest);
    const phase = !contest && policy.class === "B";
    if (!contest) {
      check(matches && ["A", "B"].includes(policy.class));
      hint(receipt, "Settlement stands whether or not you sign.");
      button(receipt, "Contest this receipt", async () => {
        check(active());
        renderReceipt(contestPhase(result), record);
      }, amber);
      if (Number.isSafeInteger(policy.deadline) && now() >= policy.deadline)
        hint(receipt, "The receipt window has passed. Your signature will be linked as late evidence.");
      if (phase) {
        if (!next || (result.next_intent && result.next_intent !== nextId)) {
          hint(receipt, "A matching next intent is required to confirm the next phase.");
          return;
        }
        check(Array.isArray(next.ops) && next.ops.length > 0 && Number.isSafeInteger(next.valid_until));
        title(receipt, "Next phase");
        code(receipt, nextId);
        // Show movements and the exact commitment without giving grant
        // chains or private hold conditions to the presentation layer.
        check(identifier(next.unit) && next.ops.length <= 64);
        for (const op of next.ops) {
          check(identifier(op.kind));
          add(receipt, "b", op.kind + (op.amount ? " · " + op.amount + " " + next.unit : ""));
          if (op.from) hint(receipt, "From " + op.from);
          if (op.to) hint(receipt, "To " + op.to);
          if (op.fee) hint(receipt, "Fee " + op.fee + " " + next.unit);
          if (op.object) code(receipt, op.object);
        }
        if (now() >= next.valid_until) {
          hint(receipt, "This next intent has expired.");
          return;
        }
      }
    }
    let reasonCode;
    if (contest) {
      hint(receipt, "Choose why you want to contest this result. The original entry stays on the ledger.");
      const field = add(receipt, "label", "Reason", { display: "block", marginTop: "10px" });
      reasonCode = add(field, "select", null, { display: "block", maxWidth: "100%", padding: "9px", fontSize: "15px" });
      for (const [value, label] of [["", "Select a reason"], ["wrong-result", "Incorrect result"],
        ["unauthorized", "Unauthorized action"], ["wrong-account", "Incorrect account"]])
        add(reasonCode, "option", label).value = value;
    }
    const submit = contest ? "Sign contestation" : phase ? "Confirm next phase" : "Sign receipt";
    button(receipt, submit, async () => {
      unchanged();
      const rationale = reasonCode?.value;
      if (contest && !rationale) { message.textContent = "Select a reason before signing."; return; }
      const options = Object.freeze(contest ? { rationale } : phase ? { next_intent: nextId } : {});
      const { result: checked } = await review();
      const fresh = contest && matches && checked.action === "after" ? contestPhase(checked) : checked;
      check(fresh.digest === digest && fresh.matches === matches && fresh.reason === reason &&
        fresh.action === action && fresh.policy.class === policy.class && fresh.next_intent === result.next_intent &&
        (!phase || now() < next.valid_until) && reasonCode?.value === rationale);
      unchanged();
      const event = await signer.manual(fresh, options);
      const hash = await eventId(event, fresh, options);
      unchanged();
      receipt.replaceChildren();
      title(receipt, contest ? "Contestation recorded" : phase ? "Next phase confirmed" : "Receipt signed");
      hint(receipt, "Signed event");
      code(receipt, hash);
      message.textContent = "The original settlement is unchanged.";
    }, contest ? amber : accent);
    const unchanged = intact(receipt);
  }

  async function render() {
    const { result, record } = await review();
    const previous = settings(await signer.settings(), principal);
    check(active());
    renderReceipt(result, record);
    renderSettings(previous);
    message.textContent = "Wallet " + compact(account);
  }
  return Object.freeze({ ready: run(render), close });
}
