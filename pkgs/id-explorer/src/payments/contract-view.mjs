// Private wallet panel (#32578). A normal transfer never mounts it. The
// authenticated host supplies a session-scoped book adapter and signer.
// In particular, confirmUnbounded on the authority remains mandatory.
import { contractGraph, contractTerms, unboundedWarning } from "./contract-terms.mjs";
import { verifies } from "./signing.mjs";
import { publicKey } from "./stage.mjs";

const mounted = new WeakMap();
const accent = "#106054", ink = "#182e31", muted = "#526669", line = "#d4e0dc";
const check = ok => { if (!ok) throw Error("contract-unavailable"); };
const graph = id => typeof id === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(id);
const direct = principal => ({ mode: "direct", principal, signer: principal });
const bounds = [["attempts", "Attempts"], ["successes", "Successes"], ["conditionFailures", "Condition failures"],
  ["legFailures", "Leg failures"]];
const short = id => id.slice(0, 7) + "…" + id.slice(-6);
const rows = template => template.stages.flatMap(stage => stage.ops ?? rows(stage));

export function mountContracts(region, { advanced, principal, signal, current, book, sign, platformRate,
  pageSize = 12, now = Date.now } = {}) {
  mounted.get(region)?.();
  if (advanced !== true) return null;
  const doc = region.ownerDocument;
  check(doc.defaultView === doc.defaultView?.top && region !== doc.body && doc.body?.contains(region) &&
    publicKey(principal) && signal instanceof AbortSignal && !signal.aborted && current(principal) === true &&
    typeof sign === "function" && Number.isInteger(pageSize) && pageSize > 0 && pageSize <= 100);
  function add(parent, tag, text, style) {
    const el = doc.createElement(tag);
    if (text !== null) el.textContent = text;
    if (style) Object.assign(el.style, style);
    parent.append(el);
    return el;
  }
  const panel = add(region, "section", null, { font: "15px/1.5 system-ui, sans-serif", color: ink,
    maxWidth: "52rem", margin: "0 auto", background: "#f5f8f6", padding: "16px", borderRadius: "18px",
    overflowWrap: "anywhere", boxSizing: "border-box" });
  panel.setAttribute("aria-label", "Transaction contracts");
  const small = (parent, text) => add(parent, "div", text, { color: muted, fontSize: "13px" });
  const flex = parent => add(parent, "div", null, {
    display: "flex", gap: "8px", alignItems: "center", flexWrap: "wrap", marginTop: "12px",
  });
  const grid = parent => add(parent, "div", null, {
    display: "grid", gap: "12px", gridTemplateColumns: "repeat(auto-fit,minmax(min(100%,145px),1fr))",
  });
  const card = parent => add(parent, "article", null, {
    background: "white", border: "1px solid " + line, borderRadius: "12px", padding: "16px", marginTop: "14px",
  });
  const heading = (parent, text) => add(parent, "h3", text, { margin: "0 0 10px", fontSize: "18px" });
  const warn = parent => add(parent, "strong", "Unbounded. " + unboundedWarning, {
    display: "block", padding: "12px", background: "#fff1ce", color: "#753e0a", borderRadius: "8px", margin: "10px 0",
  });
  small(panel, "ADVANCED  /  " + short(principal));
  add(panel, "h2", "Transaction contracts", { margin: "4px 0", fontSize: "24px", letterSpacing: "-0.03em" });
  const status = small(panel, "");
  status.setAttribute("role", "status");
  const content = add(panel, "div", null);
  let busy = false;
  function close() {
    if (mounted.get(region) === close) mounted.delete(region);
    signal.removeEventListener("abort", close);
    panel.remove();
  }
  mounted.set(region, close);
  signal.addEventListener("abort", close, { once: true });
  function active() {
    try {
      if (panel.isConnected && panel.parentNode === region && mounted.get(region) === close &&
        !signal.aborted && current(principal) === true) return true;
    } catch { /* A closed wallet cannot continue an interaction. */ }
    close();
    return false;
  }
  async function run(task) {
    if (busy || !active()) return;
    busy = true;
    panel.setAttribute("aria-busy", "true");
    status.textContent = "";
    try { await task(); }
    catch {
      if (active()) status.textContent = "Could not complete this action. Check the terms and refresh your wallet.";
    } finally {
      busy = false;
      panel.removeAttribute("aria-busy");
    }
  }
  function button(parent, text, fn, primary = false) {
    const button = add(parent, "button", text, { background: primary ? accent : "#fff", color: primary ? "#fff" : ink,
      border: "1px solid " + (primary ? accent : line), borderRadius: "8px", cursor: "pointer",
      padding: "10px 14px", font: "600 14px system-ui", minHeight: "42px" });
    button.type = "button";
    button.addEventListener("click", event => {
      if (event.isTrusted && content.contains(button) && !button.disabled) void run(fn);
    });
    return button;
  }
  function input(parent, label, value = "", type = "text") {
    const wrap = add(parent, "label", label, { display: "block", minWidth: "0", fontSize: "13px",
      marginTop: "8px", color: muted });
    const control = add(wrap, "input", null, { boxSizing: "border-box", border: "1px solid " + line,
      borderRadius: "7px", padding: "9px", color: ink, background: "white", font: "15px system-ui" });
    control.type = type;
    control.autocomplete = "off";
    if (type === "checkbox") control.style.marginLeft = "10px";
    else {
      Object.assign(control.style, { display: "block", width: "100%", marginTop: "4px" });
      control.value = value;
    }
    return control;
  }

  function describe(parent, terms, counters) {
    if (terms.unbounded) warn(parent);
    const summary = grid(parent);
    for (const [key, label] of bounds) {
      const stat = add(summary, "div", null, { padding: "8px", borderRadius: "8px", background: "#f2f6f4" });
      small(stat, label);
      add(stat, "b", (counters?.[key] ?? 0) + " / " + (terms.limits[key] ?? "No limit"));
    }
    const expiry = terms.expires;
    small(parent, expiry === null ? "No expiry" : "Expires " + (expiry <= 8640000000000000
      ? new Date(expiry).toISOString() : String(expiry) + " ms UTC"));
    add(parent, "p", terms.threshold + " of " + terms.executors.length + " executors required",
      { fontWeight: "600", margin: "12px 0 4px" });
    for (const { principal: key, delegable } of terms.executors) {
      const entry = small(parent, (key === principal ? "You · " : "") + (delegable ? "May delegate" : "Personal only"));
      add(entry, "code", key, { display: "block", color: ink });
    }
    const cancel = terms.cancel;
    small(parent, "Cancellation requires " + (cancel.rule === "any-executor" ? "one executor" :
      terms.threshold + " executors") + (cancel.conditions.length ? " and " +
      (cancel.mode === "any" ? "any" : "all") + " listed conditions" : "") + ".");
    const details = add(parent, "details", null, { marginTop: "12px" });
    add(details, "summary", "Complete terms", { cursor: "pointer", fontWeight: "600", color: accent });
    add(details, "pre", JSON.stringify(terms, null, 2), { whiteSpace: "pre-wrap", fontSize: "12px" });
  }

  async function verified(raw) {
    const s = structuredClone(raw);
    const terms = contractTerms(s.terms, { platformRate: () => true });
    check(graph(s.id) && contractGraph({ record: terms, signature: s.signature }).id === s.id &&
      await verifies(terms.creator, s.signature, "contract-create", terms) && active());
    const parties = new Set(rows(terms.template).flatMap(op => [op.from, op.to]));
    check(terms.creator === principal || parties.has(principal) ||
      terms.executors.some(e => e.principal === principal));
    check(s.unbounded === terms.unbounded && Number.isSafeInteger(s.epoch) && s.epoch > 0 &&
      bounds.every(([key]) => Number.isSafeInteger(s.counters[key]) && s.counters[key] >= 0));
    check(Array.isArray(s.approvals) && s.approvals.length <= parties.size);
    for (const approval of s.approvals) {
      check(parties.delete(approval.signer) && await verifies(approval.signer, approval.signature, "contract-arm", terms));
    }
    check(active() && (s.status === "draft" || parties.size === 0));
    return { ...s, terms, needsApproval: parties.has(principal) };
  }

  async function read(id) {
    check(graph(id) && active());
    const item = await verified(await book.view(id, principal));
    check(item.id === id);
    return item;
  }
  const home = parent => button(parent, "Live contracts", () => list());
  const shown = node => {
    const original = node.textContent;
    return () => check(active() && content.contains(node) && node.textContent === original);
  };
  async function approve(domain, record, intact) {
    intact();
    const signature = await sign(domain, record);
    check(await verifies(principal, signature, domain, record));
    intact();
    return signature;
  }

  async function list(after = null) {
    check(active());
    const items = await book.list(principal, after, pageSize);
    check(Array.isArray(items) && items.length <= pageSize);
    const contracts = [];
    for (const item of items) {
      const s = await verified(item);
      check(["armed", "partially-executed"].includes(s.status) && s.id > (contracts.at(-1)?.id ?? after ?? ""));
      contracts.push(s);
    }
    check(active());
    content.replaceChildren();
    status.textContent = "Live contracts for this wallet";
    const tools = flex(content);
    button(tools, "New contract", create, true);
    button(tools, "Refresh", () => list());
    const lookup = add(content, "details", null, { marginTop: "12px" });
    add(lookup, "summary", "Open a draft", { cursor: "pointer" });
    const ref = input(lookup, "Contract graph ID");
    button(flex(lookup), "Review draft", async () => detail(await read(ref.value.trim()), true));
    if (!contracts.length) small(content, after ? "End of list" : "You have no live contracts.");
    for (const s of contracts) detail(s);
    const pager = flex(content);
    if (after) button(pager, "First page", () => list());
    if (contracts.length === pageSize) button(pager, "Next page", () => list(contracts.at(-1).id));
  }

  function detail(s, standalone = false) {
    if (standalone) content.replaceChildren();
    const box = card(content);
    heading(box, s.terms.unit + " · " + s.status);
    small(box, s.id);
    describe(box, s.terms, s.counters);
    const tools = flex(box);
    if (s.status === "draft" && s.needsApproval) {
      button(tools, "Review approval", () => review(s, "arm"), true);
    } else if (["armed", "partially-executed"].includes(s.status)) {
      const held = s.held.filter(r => r.signed.record.action === "cancel");
      if (held.length) small(box, held.length + " cancellation signatures held.");
      if (s.terms.executors.some(e => e.principal === principal) &&
        !held.some(r => r.signed.record.actor.principal === principal))
        button(tools, "Review cancellation", () => review(s, "cancel"));
    }
    if (standalone) home(tools);
  }

  function create() {
    content.replaceChildren();
    const form = card(content);
    heading(form, "New contract");
    small(form, "Transfers execute in the order shown. Each sender and recipient must first sign all terms.");
    const unit = input(form, "Currency unit");
    const transfers = add(form, "div", null);
    const legs = [];
    function appendLeg() {
      check(legs.length < 64);
      const entry = card(transfers);
      const from = input(entry, "Sender public key", principal), to = input(entry, "Recipient public key");
      const pair = grid(entry);
      const amount = input(pair, "Amount in base units");
      const fee = input(pair, "Fee in base units", "0");
      const next = legs.length ? input(entry, "Start a new stage", "", "checkbox") : null;
      const row = { from, to, amount, fee, next };
      legs.push(row);
      if (next) button(flex(entry), "Remove transfer", () => {
        legs.splice(legs.indexOf(row), 1);
        entry.remove();
      });
    }
    appendLeg();
    button(flex(form), "Add transfer", appendLeg);
    const atomic = input(form, "Settle every stage together", "", "checkbox");
    const group = add(form, "div", null);
    const people = [];
    function appendExecutor() {
      check(people.length < 64);
      const entry = card(group);
      const key = input(entry, "Executor public key", people.length ? "" : principal);
      const delegate = input(entry, "May delegate execution", "", "checkbox");
      const row = { key, delegate };
      if (people.length) button(flex(entry), "Remove executor", () => {
        people.splice(people.indexOf(row), 1);
        entry.remove();
      });
      people.push(row);
    }
    appendExecutor();
    button(flex(form), "Add executor", appendExecutor);
    const threshold = input(form, "Required executor signatures", "1", "number");
    const cancel = input(form, "Require the same quorum to cancel", "", "checkbox");
    const limits = grid(form);
    const fields = bounds.map(([key, label]) => [key, input(limits, "Maximum " + label.toLowerCase(), "1", "number")]);
    const expiry = input(form, "Expiry in local time (optional)", "", "datetime-local");
    const unlimited = input(form, "Remove all limits and expiry", "", "checkbox");
    const warning = warn(form);
    warning.style.display = "none";
    unlimited.addEventListener("change", () => {
      for (const field of [expiry, ...fields.map(pair => pair[1])]) field.disabled = unlimited.checked;
      warning.style.display = unlimited.checked ? "block" : "none";
    });
    const tools = flex(form);
    button(tools, "Review contract", () => {
      const stages = [];
      for (const { from, to, amount, fee, next } of legs) {
        if (!stages.length || next?.checked) stages.push({ ops: [] });
        const sender = from.value.trim();
        stages.at(-1).ops.push({ kind: "transfer", actor: direct(sender), from: sender, to: to.value.trim(),
          amount: amount.value.trim(), fee: fee.value.trim(), contingent: "all" });
      }
      const unbounded = unlimited.checked;
      const terms = contractTerms({ creator: principal, nonce: crypto.randomUUID(), unit: unit.value.trim(),
        template: { stages, mode: atomic.checked ? "all-atomic" : "stage-atomic" },
        executors: people.map(({ key, delegate }) => ({ principal: key.value.trim(), delegable: delegate.checked })),
        threshold: Number(threshold.value), cancel: { rule: cancel.checked ? "m-of-n-cancel" : "any-executor" },
        limits: Object.fromEntries(fields.map(([name, field]) => [name, unbounded ? null : Number(field.value)])),
        expires: unbounded || !expiry.value ? null : new Date(expiry.value).getTime(), unbounded }, { platformRate });
      check(terms.expires === null || terms.expires > now());
      return review({ terms }, "create");
    }, true);
    home(tools);
  }

  async function review(item, action) {
    const fresh = action === "create" ? item : await read(item.id);
    check(active());
    const { terms, id } = fresh;
    const cancel = action === "cancel";
    if (cancel) check(["armed", "partially-executed"].includes(fresh.status) &&
      terms.executors.some(e => e.principal === principal));
    if (action === "arm") check(fresh.status === "draft" && fresh.needsApproval);
    content.replaceChildren();
    const box = card(content);
    heading(box, cancel ? "Cancel remaining execution" : action === "arm" ? "Approve all transfers" : "Review contract");
    if (id) small(box, id);
    if (cancel) small(box, "Settled transfers stand. Cancellation voids pending execution once the cancellation rule is met.");
    describe(box, terms, fresh.counters);
    small(box, terms.template.mode === "all-atomic" ? "All stages settle together." : "Stages settle in order.");
    let number = 0;
    for (const op of rows(terms.template)) {
      const title = op.kind === "transfer" ? op.amount + " " + terms.unit + " · fee " + op.fee : "Object " + op.object;
      add(box, "h4", ++number + ". " + title, { margin: "12px 0 0" });
      small(box, "From " + op.from);
      small(box, "To " + op.to);
    }
    const tools = flex(box);
    const label = cancel ? "Sign cancellation" : action === "arm" ? "Sign approval" : "Sign contract";
    button(tools, label, async () => {
      intact();
      check(terms.expires === null || terms.expires > now());
      if (action === "create") {
        const signature = await approve("contract-create", terms, intact);
        const creation = { record: terms, signature };
        const ref = contractGraph(creation).id;
        const publish = async confirmation => {
          check(active());
          const created = await book.create(confirmation ? { ...creation, confirmation } : creation);
          check(created.id === ref);
          detail(await read(ref), true);
        };
        if (!terms.unbounded) return publish();
        // A separate, trusted human gesture signs the warning for exactly
        // this graph ID. Declining never sends a draft to the authority.
        tools.replaceChildren();
        const prompt = Object.freeze({ contract: ref, warning: unboundedWarning });
        add(tools, "b", "Signed draft. Confirm unlimited execution separately to save it.");
        button(tools, "Confirm unlimited execution", async () => {
          const proof = await approve("contract-unbounded", prompt, unchanged);
          await publish(proof);
        }, true);
        home(tools);
        const unchanged = shown(box);
      } else if (cancel) {
        const nonce = crypto.randomUUID();
        const record = Object.freeze(structuredClone(await book.command(id, { action: "cancel",
          actor: direct(principal), nonce })));
        check(record.action === "cancel" && record.contract === id && record.epoch === fresh.epoch &&
          record.index === fresh.index && record.prior === null && record.nonce === nonce &&
          record.actor.mode === "direct" && record.actor.principal === principal && record.actor.signer === principal);
        Object.freeze(record.actor);
        const signature = await approve("contract-order", record, intact);
        intact();
        await book.submit({ record, signature });
        detail(await read(id), true);
      } else {
        const signature = await approve("contract-arm", terms, intact);
        intact();
        await book.arm(id, { signer: principal, signature });
        detail(await read(id), true);
      }
    }, true);
    home(tools);
    const intact = shown(box);
  }

  return Object.freeze({ ready: run(() => list()), close });
}
