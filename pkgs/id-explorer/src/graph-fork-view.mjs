// #32464. Private Explorer surface. All object access, signatures,
// publication and decision storage stay in the trusted reader's host.
import { descriptor, digest } from "../graph/pack.mjs";
import { compareRevisions } from "./graph-compare.mjs";
import { graphRecord } from "./namespace-registry.mjs";

const tiers = ["public", "internal", "private"];
const exact = id => typeof id === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(id);
const short = id => id.slice(id.lastIndexOf(".") + 1).slice(0, 10);
const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

function check(ok) {
  if (!ok) throw Error("Unavailable revision");
}

function verify(object) {
  check(object && exact(object.id) && descriptor(object.file) === object.id &&
    object.bytes instanceof Uint8Array && object.bytes.length === object.file.size &&
    digest(object.bytes) === object.file.hash);
  return object;
}

function source(object) {
  if (object.file.format === "bytes" || object.bytes.length > 1 << 20) return null;
  try {
    const text = decoder.decode(object.bytes);
    if (text.includes("\0")) return null;
    if (object.file.format !== "text") JSON.parse(text);
    return text;
  } catch { return null; }
}

function el(tag, text, css) {
  const node = document.createElement(tag);
  if (text != null) node.textContent = text;
  if (css) node.className = css;
  return node;
}

function box(title, css = "") {
  const node = el("section", null, "gf-box " + css);
  node.append(el("h3", title));
  return node;
}

function line(...children) {
  const node = el("div", null, "gf-row");
  node.append(...children);
  return node;
}

function evidence(label, value) {
  const field = el("div", null, "gf-proof");
  field.append(el("strong", label), el("code", value));
  return field;
}

function reviewMarks(field, marks = []) {
  for (const mark of marks) {
    const label = mark.state === "annotated" ? "under takedown review" : "suspended";
    field.append(el("p", mark.scope + " · " + label + " · " + mark.rationale, "gf-review"));
  }
}

function version(label, id) {
  const node = el("code", label + " · " + short(id));
  node.title = id;
  return node;
}

function revisionText(object) {
  return el("pre", source(object) ?? "Preview unavailable for this format or size.");
}

function documentChanges(changes) {
  const node = box("Document steps");
  for (const side of ["left", "right"]) {
    node.append(el("h4", side === "left" ? "Left changes" : "Right changes"));
    for (const edit of changes[side]) {
      const item = el("details");
      const label = edit.step.stepType + " · base range [" + edit.from + ", " + edit.to + ")";
      item.append(el("summary", label), evidence("Operation", edit.operation),
        evidence("Step offset", edit.offset), el("pre", JSON.stringify(edit.step, null, 2)));
      node.append(item);
    }
  }
  return node;
}

const percentage = fraction => Number((100 * fraction).toFixed(2)) + "%";
const neighborLimit = 6;

// No recursive discovery. Only the signed edges in this one authorized
// view may propose a candidate. Keep the receipts for a fresh scope check.
function neighborhood({ object, parents, children, related }) {
  const edges = new Map();
  for (const id of parents) edges.set(id, object.proof);
  for (const row of children) edges.set(row.signed.event.data.target, row.id);
  for (const row of related) {
    const { source, target } = row.signed.event.data;
    check(source === object.id || target === object.id);
    const id = source === object.id ? target : source;
    if (!edges.has(id)) edges.set(id, row.id);
  }
  edges.delete(object.id);
  return [...edges].slice(0, neighborLimit);
}

function diff(left, right) {
  const node = box("Revision comparison");
  node.append(line(version("From", left.id), version("To", right.id)));
  const delta = left.document || right.document ? null : compareRevisions(left, right);
  if (!delta?.edits) {
    node.append(el("p", "Line comparison unavailable. Binary, document and incompatible revisions retain their own identities."));
    return node;
  }
  node.append(el("p", percentage(delta.similarity) + " shared lines", "gf-similarity"),
    el("p", "Line overlap does not establish ancestry.", "gf-meta"));
  if (!delta.edits.length) node.append(el("p", "No line changes."));
  for (const edit of delta.edits) {
    node.append(el("h4", "Before line " + (edit.start + 1) + " → After line " + (edit.next + 1)));
    for (const [changes, sign, css] of [[edit.removed, "−", "gf-remove"], [edit.added, "+", "gf-add"]]) {
      if (!changes.length) continue;
      node.append(el("pre", changes.map((s, i) => {
        const end = s.endsWith("\r\n") ? " ␍↵" : s.endsWith("\n") ? " ↵" : " · EOF";
        return sign + " " + ((sign === "−" ? edit.start : edit.next) + i + 1) + "  " + s.replace(/\r?\n$/, "") + end;
      }).join("\n"), css));
    }
  }
  return node;
}

// A pair of independently authorized roots need not be related by a fork.
export function revisionComparison(left, right) {
  check(tiers.includes(left.classification) && tiers.includes(right.classification));
  const panel = el("div", null, "gf");
  panel.append(el("style", css), diff(verify(left), verify(right)));
  return panel;
}

const css = `
.gf {--ink:#193333;--teal:#08635e;--rule:#d5ded9;font:14px/1.5 system-ui,sans-serif;color:var(--ink);
  background:#f5f7f5;border:1px solid var(--rule);border-radius:14px;overflow-wrap:anywhere;container-type:inline-size}
.gf * {box-sizing:border-box;min-width:0}
.gf header,.gf .gf-box {padding:16px;background:white}
.gf header {border-bottom:1px solid var(--rule);border-radius:14px 14px 0 0}
.gf h2,.gf h3,.gf h4,.gf p {margin:0 0 9px}
.gf h2 {font-size:22px;letter-spacing:-.03em}
.gf h3 {font-size:15px}
.gf h4 {font-size:13px;margin-top:12px}
.gf .gf-caption {color:var(--teal);font-size:11px;letter-spacing:.14em;text-transform:uppercase;font-weight:750}
.gf .gf-meta {color:#4d6868;font-size:13px}
.gf .gf-body {display:grid;grid-template-columns:minmax(240px,30%) minmax(0,1fr);gap:14px;padding:14px}
.gf .gf-box {border:1px solid var(--rule);border-radius:10px;margin-bottom:12px}
.gf .gf-row {display:flex;align-items:center;gap:7px;flex-wrap:wrap;margin:6px 0}
.gf button,.gf select {padding:7px 11px;border:1px solid #b3c9c3;background:#fff;color:var(--teal);
  font:600 13px system-ui,sans-serif;cursor:pointer;border-radius:7px;min-height:36px;max-width:100%}
.gf button.gf-main {background:var(--teal);border-color:var(--teal);color:white}
.gf button:hover:enabled {box-shadow:0 0 0 2px #9edbd1}
.gf button:disabled {opacity:.53;cursor:not-allowed}
.gf :focus-visible {outline:3px solid #b35619;outline-offset:3px}
.gf summary,.gf label {cursor:pointer;font-weight:600}
.gf label {display:block;margin:9px 0}
.gf select,.gf textarea {display:block;margin-top:5px}
.gf .gf-ledger {display:block;width:100%;margin-top:5px;font:13px/1.55 ui-monospace,monospace;
  border:1px solid #9eb8b2;border-radius:6px;padding:10px}
.gf textarea {width:100%;min-height:120px;resize:vertical;border:1px solid #9eb8b2;border-radius:6px;padding:10px}
.gf code,.gf pre,.gf textarea {font:13px/1.55 ui-monospace,monospace;unicode-bidi:plaintext}
.gf code {display:block;overflow-wrap:anywhere;color:#385454}
.gf pre {white-space:pre-wrap;overflow:auto;max-height:27rem;border-radius:7px;background:#eff3f1;padding:12px;margin:6px 0}
.gf pre.gf-add {background:#dcf3e8;color:#164c3c}
.gf pre.gf-remove {background:#fce8e5;color:#73352b}
.gf .gf-triple {display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:8px}
.gf .gf-proof,.gf .gf-branch {padding:9px 0;border-top:1px solid var(--rule)}
.gf .gf-error {color:#903c1b;background:#fff3e7;padding:8px}
.gf .gf-review {color:#70420b;background:#fff2d9;padding:8px;border-radius:5px;font-weight:600}
.gf .gf-status:not(:empty) {margin-top:10px}
.gf [hidden] {display:none}
@container (max-width:750px){.gf .gf-body,.gf .gf-triple {grid-template-columns:1fr}
  .gf button,.gf select {min-height:44px}.gf .gf-body {padding:9px}.gf .gf-box {padding:12px}}
`;

export function mountForkView(root, host) {
  const panel = el("div", null, "gf");
  panel.setAttribute("role", "region");
  panel.setAttribute("aria-label", "Revision explorer");
  const style = el("style", css);
  const history = [], choices = new Map();
  let generation = 0, closed = false, active = null;

  function close() {
    closed = true;
    generation++;
    choices.clear();
    history.length = 0;
    panel.remove();
    host.signal?.removeEventListener("abort", close);
  }

  async function read(id) {
    check(exact(id));
    const view = await host.view(id);
    check(view?.object?.id === id && tiers.includes(view.object.classification));
    verify(view.object);
    return view;
  }

  async function open(id, push = true, expected = null) {
    check(!closed && exact(id));
    const turn = ++generation;
    const live = () => !closed && turn === generation;
    const notice = el("div", "Opening revision…", "gf-status");
    notice.setAttribute("role", "status");
    const header = el("header");
    header.append(notice);
    panel.replaceChildren(style, header);
    let view;
    try {
      view = await read(id);
      if (expected) check(view.revision?.id === expected.revision && view.parents.includes(expected.parent));
    } catch {
      if (live()) notice.textContent = "Revision unavailable for this reader.";
      return false;
    }
    if (!live()) return false;
    if (push && active && active !== id) history.push(active);
    active = id;
    notice.textContent = "";
    const { object, revision, parents, children, related, bindings } = view;
    const body = el("div", null, "gf-body"), side = el("aside"), main = el("div"), workspace = el("div");
    body.append(side, main);
    panel.append(body);
    let busy = false;
    function action(label, task, primary = false) {
      const button = el("button", label, primary ? "gf-main" : "");
      button.type = "button";
      button.addEventListener("click", async event => {
        if (busy || !live() || !panel.contains(button)) return;
        busy = true;
        panel.setAttribute("aria-busy", "true");
        // Do not let a late preview supersede a newer choice or a user
        // change the reviewed publication intent during the commit.
        const locked = [...panel.querySelectorAll("textarea:enabled,input:enabled,select:enabled,button:enabled")];
        for (const control of locked) control.disabled = true;
        notice.textContent = "";
        notice.className = "gf-status";
        try { await task(event); }
        catch {
          if (live()) {
            notice.className = "gf-status gf-error";
            notice.textContent = "Action unavailable. Review the inputs and current access, then try again.";
          }
        } finally {
          busy = false;
          if (live()) {
            for (const control of locked) control.disabled = false;
            panel.removeAttribute("aria-busy");
          }
        }
      });
      return button;
    }
    panel.removeAttribute("aria-busy");
    const title = el("h2", object.file.label);
    title.dir = "auto";
    const top = line(el("span", "Explorer / Revisions", "gf-caption"));
    if (history.length) top.append(action("Back", () => open(history.pop(), false)));
    top.append(action("Refresh", () => open(id, false)));
    const meta = [object.document ? "Document" : object.file.format, object.classification,
      revision ? revision.signed.event.data.nominated ? "Public candidate" : "Personal edit" : "Source"];
    header.replaceChildren(top, title, el("p", meta.join(" · "), "gf-meta"), el("code", id), notice);

    function show(...items) {
      if (!live()) return;
      workspace.replaceChildren(...items);
      workspace.tabIndex = -1;
      workspace.focus();
    }

    function branch(target, label, compareFirst = id, prefix = "") {
      const node = el("div", null, "gf-branch");
      node.append(version(label, target));
      const controls = line(action("Open " + prefix + short(target), () => open(target)),
        action("Compare " + prefix + short(target), async () => {
          const other = (await read(target)).object;
          show(compareFirst === id ? diff(object, other) : diff(other, object));
        }));
      node.append(controls);
      return { node, controls };
    }

    const proofs = el("details", null, "gf-box");
    proofs.append(el("summary", "Provenance and bindings"), evidence("Object evidence", object.proof));
    reviewMarks(proofs, object.takedowns);
    if (object.document) proofs.append(evidence("Document", object.document));
    if (revision) {
      const event = revision.signed.event;
      proofs.append(evidence("Operation", event.operation), evidence("Actor", event.actor),
        evidence("Namespace", event.namespace), evidence("Ownership era", event.era),
        evidence("Recorded", new Date(revision.receipt.event.timestamp).toISOString()),
        evidence("Home", revision.receipt.event.home), evidence("Authorization", revision.evidence.authorization),
        evidence("Base", event.data.base));
      for (const input of revision.evidence.inputs) proofs.append(evidence("Input " + short(input.id), input.proof));
      if (event.data.proof) proofs.append(evidence("Merge proof", event.data.proof));
    }
    if (!bindings.length) proofs.append(el("p", "No visible bindings."));
    for (const b of bindings) {
      const row = el("div", null, "gf-proof");
      row.append(el("strong", (b.current ? "Current" : "Historical") + " · " + b.path + (b.version ? " @ " + b.version : "")),
        evidence("Namespace", b.namespace), evidence("Binding", b.binding));
      reviewMarks(row, b.takedowns);
      proofs.append(row);
    }
    main.append(proofs);
    if (object.document && object.classification === "private" &&
        revision?.signed.event.operation === "merge" && host.prepareDocument) {
      const review = box("Confirm on the note owner’s device");
      review.append(el("p", "The catalog has recorded this decision. The document still needs a signed merge."),
        action("Prepare signed decision", async event => {
          if (!event.isTrusted) return;
          const prepared = await host.prepareDocument(id, revision.id);
          if (!live()) return;
          check(prepared === revision.id);
          review.replaceChildren(el("h3", "Decision ready for owner review"),
            evidence("Catalog decision", prepared), el("p", "Check both parents and the proposed text before signing."));
        }, true));
      main.append(review);
    }

    const childIds = children.map(row => row.signed.event.data.target);
    const decisions = box("Saved choices");
    function decisionEvidence(selected) {
      const info = el("details");
      info.append(el("summary", "Decision evidence"), evidence("Selected revision", selected.target),
        evidence("Decision ledger", selected.ledger));
      if (selected.revision) info.append(evidence("Signed child proof", selected.revision));
      for (const [label, key] of [["Policy", "policy"], ["Weights", "weights"], ["Winning binding", "winner"],
        ["Selection rule", "via"], ["Determinism", "mode"]])
        if (selected.trace[key]) info.append(evidence(label, selected.trace[key]));
      return info;
    }

    // A replay checks one signed decision. It never calls the live ranker,
    // saves a new choice, or treats the newest visible receipt as current.
    async function reviewHistory() {
      const board = box("Decision history"), result = el("div");
      board.setAttribute("aria-label", "Decision history");
      board.append(el("p", "Review a saved decision without changing your pin or ranked choice.", "gf-meta"));
      const field = el("label", "Decision ledger ID"), input = el("input", null, "gf-ledger");
      input.autocomplete = "off";
      input.spellcheck = false;
      input.maxLength = 256;
      input.placeholder = "Paste a saved ledger ID";
      field.append(input);
      if (host.choices) {
        const rows = await host.choices(id);
        if (!live()) return;
        check(Array.isArray(rows) && rows.length <= 32);
        const recent = el("label", "Recent decision"), list = el("select");
        for (const row of rows.slice().reverse()) {
          if (row.parent !== id || !exact(row.ledger) || !childIds.includes(row.target) ||
              !["pin-exact", "float-ranked"].includes(row.rule)) continue;
          const label = row.rule === "pin-exact" ? "Pin" : "Ranked";
          const option = el("option", label + " · " + short(row.target) + " · " + short(row.ledger));
          option.value = row.ledger;
          list.append(option);
        }
        if (list.length) {
          list.addEventListener("change", () => { input.value = list.value; result.replaceChildren(); });
          input.addEventListener("input", () => { list.value = input.value; });
          input.value = list.value;
          recent.append(list);
          board.append(recent);
        }
      }
      input.addEventListener("input", () => result.replaceChildren());
      async function verified(ledger) {
        try {
          const item = await host.replayChoice(id, ledger);
          if (!live()) return null;
          const child = children.find(row => row.id === item?.revision && row.signed.event.data.target === item?.target);
          check(child && item.parent === id && item.ledger === ledger && item.trace?.target === item.target &&
            (item.rule === "pin-exact" ? item.trace.revision === child.id :
              item.rule === "float-ranked" && child.signed.event.data.nominated === true &&
              exact(item.trace.winner) && exact(item.trace.policy) && exact(item.trace.weights)));
          return item;
        } catch (error) {
          if (live()) board.replaceChildren(el("p", "Decision unavailable. Reopen the history to try again."));
          throw error;
        }
      }
      board.append(field, action("Replay decision", async () => {
        result.replaceChildren();
        const ledger = input.value;
        check(exact(ledger));
        const item = await verified(ledger);
        if (!live() || input.value !== ledger) return;
        const info = decisionEvidence(item);
        info.open = true;
        const label = item.rule === "pin-exact" ? "Recorded pin" : "Recorded ranked choice";
        result.append(el("h4", label), info, action("Open recorded child", async () => {
          result.replaceChildren();
          const current = await verified(ledger);
          if (!live()) return;
          check(current.target === item.target && current.revision === item.revision);
          await open(item.target, true, item);
        }));
      }, true), result);
      show(board);
    }

    const refreshChoices = () => {
      const saved = choices.get(id) ?? {};
      const visible = item => item && childIds.includes(item.target) ? item : null;
      const pin = visible(saved.pin), ranked = visible(saved.ranked), previous = visible(saved.previous);
      decisions.replaceChildren(el("h3", "Saved choices"));
      if (!pin && !ranked) decisions.append(el("p", "Pin a child to keep its exact revision, or follow nominated candidates.", "gf-meta"));
      for (const selected of [pin, ranked]) {
        if (!selected) continue;
        const pinned = selected === pin;
        const info = decisionEvidence(selected);
        decisions.append(el("h4", pinned ? "Exact pin" : "Ranked choice"));
        if (!pinned && previous && previous.target !== selected.target)
          decisions.append(el("p", short(previous.target) + " → " + short(selected.target)));
        decisions.append(version("Chosen", selected.target), el("p", pinned ?
          "Fixed at the selected child." : "Highest ranked eligible nomination.", "gf-meta"),
        action(pinned ? "Open pinned" : "Open ranked", () => open(selected.target)), info);
      }
      if (childIds.length && host.query && host.resolve && host.remember)
        decisions.append(line(action("Follow ranked", event => event.isTrusted && choose({ query: host.query }))));
      if (host.replayChoice) decisions.append(line(action("Review decisions", reviewHistory)));
    };
    async function choose(options) {
      const result = await host.resolve(id, options);
      if (!live()) return;
      check(result && children.some(child => child.id === result.revision?.id &&
        child.signed.event.data.target === result.target) && result.trace?.target === result.target &&
        (options.pin ? result.rule === "pin-exact" && options.pin === result.target :
          result.rule === "float-ranked" && exact(result.trace.policy) && exact(result.trace.winner) &&
          result.revision.signed.event.data.nominated === true));
      const record = Object.freeze({ parent: id, target: result.target, rule: result.rule,
        trace: Object.freeze(structuredClone(result.trace)) });
      const ledger = await host.remember(record);
      if (!live()) return;
      check(exact(ledger));
      if (host.currentChoices) {
        try { await restoreChoices(); }
        finally { if (live()) refreshChoices(); }
        if (!live()) return;
        check(choices.get(id)?.[options.pin ? "pin" : "ranked"]?.ledger === ledger);
      } else {
        const saved = choices.get(id) ?? {}, selected = { ...record, ledger };
        choices.set(id, options.pin ? { ...saved, pin: selected } :
          { pin: saved.pin, ranked: selected, previous: saved.ranked });
        refreshChoices();
      }
      notice.textContent = "Saved " + (options.pin ? "exact pin" : "ranked choice") + " · " + short(result.target);
    }
    async function restoreChoices() {
      // The bounded, visibility-filtered history cannot identify current choices.
      choices.delete(id);
      const saved = await host.currentChoices(id);
      if (!live()) return;
      const accept = (item, rule) => item?.rule === rule && item.parent === id &&
        exact(item.ledger) && item.trace?.target === item.target ? item : null;
      choices.set(id, { pin: accept(saved.pin, "pin-exact"), ranked: accept(saved.ranked, "float-ranked"),
        previous: accept(saved.previous, "float-ranked") });
    }
    if (host.currentChoices) {
      try { await restoreChoices(); }
      catch { if (live()) choices.delete(id); }
    }
    if (!live()) return false;
    refreshChoices();
    const lineage = box("Lineage");
    if (!parents.length && !children.length) lineage.append(el("p", "No visible parents or children.", "gf-meta"));
    for (const parent of parents) lineage.append(branch(parent, "Parent", parent).node);
    for (const child of children) {
      const { target, nominated } = child.signed.event.data;
      const { node, controls } = branch(target, nominated ? "Candidate" : "Personal");
      if (host.resolve && host.remember) controls.append(action("Pin " + short(target), event => event.isTrusted && choose({ pin: target })));
      lineage.append(node);
    }
    side.append(lineage);
    if (childIds.length && (host.replayChoice || host.currentChoices || (host.resolve && host.remember)))
      side.append(decisions);
    const links = box("Related posts");
    links.append(el("p", "Explicit links only. These do not establish ancestry.", "gf-meta"));
    for (const link of related) {
      const { data } = link.signed.event;
      const target = data.source === id ? data.target : data.source;
      const node = branch(target, "Linked").node;
      const details = el("details");
      details.append(el("summary", "Link evidence"), evidence("Signed record", link.id),
        evidence("Actor", link.signed.event.actor), evidence("Authority", link.evidence.authorization));
      node.append(details);
      links.append(node);
    }
    if (related.length) side.append(links);
    const nearby = host.similar === "neighbors" ? neighborhood(view) : null;
    if (nearby ? nearby.length && !object.document && object.file.format !== "bytes" : host.similar) {
      const matches = box("Similar content"), results = el("div");
      results.setAttribute("aria-live", "polite");
      const scope = nearby ? "Checks up to six visible parents, children and related posts here." :
        "Checks the candidates supplied by this host.";
      async function confirm() {
        const current = await read(id);
        if (!live()) return false;
        if (current.object.proof === object.proof && current.object.classification === object.classification &&
            current.object.document === object.document &&
            JSON.stringify(neighborhood(current)) === JSON.stringify(nearby)) return true;
        await open(id, false);
        return false;
      }
      matches.append(el("p", scope + " Shared lines do not establish ancestry.", "gf-meta"),
        action("Find similar", async () => {
          results.replaceChildren();
          if (nearby && !await confirm()) return;
          const ids = nearby ? nearby.map(([target]) => target) : await host.similar(id);
          const items = [];
          for (const other of new Set(ids)) {
            if (!live()) return;
            if (other === id) continue;
            const candidate = (await read(other)).object;
            if (!live()) return;
            if (candidate.document || object.document) continue;
            const delta = compareRevisions(object, candidate);
            if (delta.similarity !== null)
              items.push({ other, similarity: delta.similarity });
          }
          // A missing edge, changed binding, expired login or navigation
          // during a scan must not leave partial results on screen.
          if (!live() || (nearby && !await confirm())) return;
          items.sort((a, b) => b.similarity - a.similarity);
          results.replaceChildren(...items.map(({ other, similarity }) =>
            branch(other, percentage(similarity) + " shared", id, nearby ? "result " : "").node));
          if (!items.length) results.append(el("p", "No compatible matches."));
        }), results);
      side.append(matches);
    }

    function publish(operation, details, output, classification, guard = run => run()) {
      const node = box("Publication");
      const target = descriptor(output.file);
      verify({ ...output, id: target });
      const label = el("label"), nominate = el("input");
      nominate.type = "checkbox";
      nominate.disabled = classification !== "public";
      label.append(nominate, " Nominate as a public candidate");
      const save = action("Publish " + operation, async event => {
        if (!event.isTrusted) return;
        check(live() && (!nominate.checked || classification === "public"));
        const data = { ...details, target, classification, nominated: nominate.checked };
        const record = await guard(() => host.commit({ operation, data, output }));
        if (!live()) return;
        check(record?.signed?.event?.data?.target === target && exact(record.id));
        await open(target);
      }, true);
      node.append(evidence("New object", target), el("p", "Visibility · " + classification),
        el("p", "A personal edit keeps this visibility. Publishing creates a new object and leaves existing names unchanged.",
          "gf-meta"), label, save);
      return node;
    }

    const initial = source(object);
    function edit(operation) {
      const editor = box(operation === "fork" ? "New fork" : "New update");
      const label = el("label", "Revision text"), area = el("textarea"), review = el("div");
      area.value = initial;
      area.spellcheck = false;
      const original = area.value;
      label.append(area);
      const inspect = action("Review " + operation, () => {
        check(area.value !== original);
        const text = /\r\n/.test(initial) && !/(^|[^\r])\n/.test(initial) ?
          area.value.replace(/\n/g, "\r\n") : area.value;
        const bytes = new TextEncoder().encode(text);
        // Reverting to an ancestor or converging on a sibling's bytes
        // still produces a revision of this parent. Its original sources
        // remain reachable through the signed parent edge.
        const input = graphRecord({ schema: "id.fork.edit/v1", parent: id, operation }).id;
        const file = { ...object.file, sources: [input], size: bytes.length, hash: digest(bytes) };
        const output = { file, bytes, id: descriptor(file) };
        check(source(output) !== null && output.id !== id);
        review.replaceChildren(diff(object, output),
          publish(operation, { base: id, parents: [id] }, output, object.classification));
      });
      area.addEventListener("input", () => review.replaceChildren());
      editor.append(label, inspect, review);
      show(editor);
      area.focus();
    }
    const summary = box("Revision content");
    summary.append(revisionText(object));
    const operations = line(action("View source", () => show(summary)));
    if (host.commit && initial !== null && !object.document)
      operations.append(action("Create update", () => edit("update")), action("Create fork", () => edit("fork")));
    main.append(operations);

    if (children.length >= 2) {
      const selector = box("Compare sibling edits");
      // Keep only signed edge IDs in a trail. Each navigation reopens
      // the route from the base within this reader's existing view.
      const maxDepth = 8, maxChildren = 32;
      let selection = 0;
      function changed() {
        selection++;
        workspace.replaceChildren(summary);
      }
      async function guard(run) {
        try { return await run(); }
        catch (error) {
          // A denied path or stale preview must not leave old content
          // or publication controls on screen. Reopen under fresh scope.
          if (live()) {
            header.replaceChildren(notice, action("Reload branches", () => open(id, false)));
            panel.replaceChildren(style, header);
          }
          throw error;
        }
      }
      const edges = view => view.children.map(row => {
        const { target, parents } = row.signed.event.data;
        check(exact(row.id) && exact(target) && parents.includes(view.object.id));
        return { target, proof: row.id };
      });
      async function walk(path, current, start = read(id)) {
        let parent = await start;
        check(current() && parent.object.proof === object.proof &&
          parent.object.classification === object.classification && parent.object.document === object.document);
        for (const { target, proof } of path) {
          check(edges(parent).some(edge => edge.target === target && edge.proof === proof));
          const next = await read(target);
          check(current() && next.object.proof === proof && next.parents.includes(parent.object.id));
          parent = next;
        }
        return parent;
      }
      function chooseSide(side, index) {
        const controls = el("div");
        let path;
        function render(trail, options, selected) {
          const label = el("label", side + " revision"), select = el("select");
          for (const { target } of options) {
            const option = el("option", short(target));
            option.value = option.title = target;
            select.append(option);
          }
          select.value = selected.target;
          check(select.value === selected.target);
          label.append(select);
          path = () => [...trail, options[select.selectedIndex]];
          select.addEventListener("change", changed);
          function move(back) {
            changed();
            const turn = selection, current = () => live() && selection === turn;
            const route = back ? trail.slice(0, -1) : path();
            return guard(async () => {
              const view = await walk(route, current);
              if (!current()) return;
              const choices = edges(view);
              if (!back && (!choices.length || choices.length > maxChildren)) {
                notice.textContent = choices.length ? "Too many children. Open a narrower branch." :
                  "No visible children for this revision.";
                return;
              }
              const chosen = back ? trail.at(-1) : choices[0];
              check(choices.some(edge => edge.target === chosen.target && edge.proof === chosen.proof));
              render(route, choices, chosen);
              controls.querySelector("select").focus();
            });
          }
          const name = side.toLowerCase();
          controls.replaceChildren(label);
          if (trail.length) controls.append(version("From", trail.at(-1).target),
            action("Undo " + name, () => move(true)));
          if (trail.length + 1 < maxDepth) controls.append(action("Advance " + name, () => move(false)));
          else controls.append(el("span", "Depth limit reached", "gf-meta"));
        }
        const initial = edges(view);
        render([], initial, initial[index]);
        return { controls, path: () => path() };
      }
      const left = chooseSide("Left", 0), right = chooseSide("Right", 1);
      const compare = action(host.preview && host.commit ? "Review merge" : "Compare siblings", async () => {
        changed();
        const a = left.path(), b = right.path();
        const ids = { base: id, left: a.at(-1).target, right: b.at(-1).target };
        if (ids.left === ids.right || a[0].target === b[0].target) {
          notice.textContent = "Choose different branches and different revisions.";
          return;
        }
        const turn = selection, current = () => live() && selection === turn;
        const reopen = () => {
          const start = read(id);
          return Promise.all([walk(a, current, start), walk(b, current, start)]);
        };
        const [l, r] = await guard(reopen);
        if (!current()) return;
        const inputs = [object, l.object, r.object];
        const classification = tiers[Math.max(...inputs.map(input => tiers.indexOf(input.classification)))];
        const columns = el("div", null, "gf-triple");
        for (const [i, item] of inputs.entries()) {
          const column = el("div");
          column.append(version(["Base", "Left", "Right"][i], item.id), revisionText(item));
          columns.append(column);
        }
        const board = box(host.preview && host.commit ? "Three-way merge" : "Base and revisions"), resolution = el("div");
        board.append(columns);
        const changes = el("details");
        changes.append(el("summary", "Changes from the common parent"), diff(object, l.object), diff(object, r.object));
        if (object.document) show(board, resolution);
        else show(board, changes, diff(l.object, r.object), resolution);
        if (!host.preview || !host.commit) return;

        async function preview(resolutions) {
          const plan = await guard(async () => {
            if (resolutions.length) await reopen();
            check(current());
            return host.preview({ ...ids, resolutions });
          });
          if (!current() || !panel.contains(resolution)) return;
          const steps = plan.changes && object.document ? [documentChanges(plan.changes)] : [];
          if (plan.conflicts.length) {
            const form = box(plan.conflicts.length + " unresolved " + (plan.conflicts.length === 1 ? "conflict" : "conflicts"));
            const controls = [];
            for (const [i, problem] of plan.conflicts.entries()) {
              check(exact(problem.conflict));
              const region = el("div", null, "gf-triple");
              for (const key of ["base", "left", "right"]) {
                const value = el("div");
                value.append(el("strong", key), el("pre", problem[key]));
                region.append(value);
              }
              if (problem.reason === "transform") {
                form.append(evidence("Step could not be transformed", problem.conflict), region,
                  el("p", "Repair this edit on its branch before merging.", "gf-error"));
                resolution.replaceChildren(...steps, form);
                return;
              }
              const label = el("label", "Resolve conflict " + (i + 1)), select = el("select");
              for (const [value, title] of [["", "Choose a resolution"], ["left", "Keep left"],
                ["right", "Keep right"], ["base", "Restore base"], ["edit", "Custom text"]]) {
                if (object.document && ["base", "edit"].includes(value)) continue;
                const option = el("option", title);
                option.value = value;
                select.append(option);
              }
              label.append(select);
              const area = el("textarea");
              area.hidden = true;
              area.setAttribute("aria-label", "Custom text " + (i + 1));
              select.addEventListener("change", () => { area.hidden = select.value !== "edit"; });
              controls.push(() => {
                check(select.value);
                return { conflict: problem.conflict, choice: select.value, ...(select.value === "edit" ? { text: area.value } : {}) };
              });
              form.append(evidence("Conflict " + (i + 1) + " · base range [" + problem.start + ", " + problem.end + ")",
                problem.conflict), region, label, area);
            }
            const apply = action("Preview resolved merge", () => preview([...resolutions, ...controls.map(read => read())]));
            apply.disabled = true;
            form.addEventListener("change", () => { apply.disabled = [...form.querySelectorAll("select")].some(s => !s.value); });
            form.append(apply);
            resolution.replaceChildren(...steps, form);
          } else {
            check(plan.output && exact(plan.proof));
            const merged = box("Resolved preview");
            merged.append(revisionText(plan.output), evidence("Merge proof", plan.proof));
            const target = descriptor(plan.output.file);
            if (Object.values(ids).includes(target)) merged.append(el("p", "This result already exists. Choose a different resolution to create a new object."));
            else merged.append(publish("merge", { base: id, parents: [ids.left, ids.right],
              proof: plan.proof, resolutions }, plan.output, classification, run => guard(async () => {
                await reopen();
                check(current() && panel.contains(resolution));
                return run();
              })));
            resolution.replaceChildren(...steps, merged);
          }
        }
        await preview([]);
      }, true);
      selector.append(line(left.controls, right.controls), compare);
      main.append(selector);
    }
    main.append(workspace);
    workspace.append(summary);
    return true;
  }

  check(!host.signal?.aborted);
  root.replaceChildren(panel);
  host.signal?.addEventListener("abort", close, { once: true });
  return Object.freeze({ open, close });
}
