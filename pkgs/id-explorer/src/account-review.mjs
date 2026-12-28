// #32561, #32553. Mount only inside the authenticated top-level host.
// Both surfaces use one inbox and the same server-authorized actions.
// No cookies, private keys, inbox rows or contacts are cached locally.
const names = {
  activity: "New activity", comment: "New comment", content: "Content report", namespace: "Namespace report",
  user: "Account report", copyright: "Copyright report", "dmca-form": "Official DMCA claim",
  "dmca-email": "Priority DMCA review",
};
const reasons = [["abusive-content", "Abusive content"], ["impersonation", "Impersonation"],
  ["misattribution", "Misattribution"], ["fraud-deception", "Fraud or deception"],
  ["not-substantiated", "Not substantiated"], ["other-with-note", "Other with note"]];

function element(tag, text, className) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  if (className) node.className = className;
  return node;
}

function labelled(text, input) {
  const label = element("label", text);
  label.append(input);
  return label;
}

function select(options) {
  const input = element("select");
  for (const [value, text] of options) input.add(new Option(text, value));
  return input;
}

export function mountAccountReview(root, { app, host, signal }) {
  signal.throwIfAborted();
  if (window.top !== window || !["pm", "id"].includes(app)) throw Error("Unknown account surface");
  const { actor, namespace, era } = host.principal();
  const shell = element("div", undefined, "account-review");
  shell.dataset.app = app;
  const bar = element("header"), brand = element("p", app === "pm" ? "PM · Review" : "ID Launchpad", "brand");
  const status = element("p", "", "feedback");
  status.setAttribute("role", "status");
  const list = element("section"), detail = element("section", undefined, "review-detail");
  list.setAttribute("aria-label", "Notifications");
  detail.setAttribute("aria-label", "Review");
  const columns = element("div", undefined, "review-columns");
  columns.append(list, detail);
  shell.append(bar, status, columns);
  root.replaceChildren(shell);
  signal.addEventListener("abort", () => shell.remove(), { once: true });

  function live() {
    signal.throwIfAborted();
    const active = host.principal();
    if (!root.contains(shell) || active.actor !== actor || active.era !== era || active.namespace !== namespace) {
      shell.remove();
      throw Error("Account changed");
    }
  }

  async function call(op, input) {
    live();
    const value = await host.call(op, input, signal);
    live();
    if (!value || value.refused) throw Error("Denied");
    return value;
  }

  const notify = data => call("notifications", { owner: actor, ...data });
  async function commit(op, operation, data) {
    live();
    const signed = await host.sign({ schema: "id.namespace.control/v1", actor, namespace, era, operation,
      at: Date.now(), nonce: crypto.randomUUID(), data }, signal);
    live();
    const result = await call(op, signed);
    if (!result.id) throw Error("Missing decision");
    return result;
  }

  async function run(action) {
    if (shell.inert || signal.aborted) return;
    shell.inert = true;
    status.textContent = "Working…";
    try {
      live();
      const message = await action();
      live();
      status.textContent = message || "";
    } catch {
      detail.replaceChildren();
      list.replaceChildren();
      status.textContent = "Could not confirm this action. Refresh to check your account and access.";
    } finally { shell.inert = false; }
  }

  function button(title, action, primary = false) {
    const control = element("button", title, primary ? "accent" : "");
    control.type = "button";
    control.addEventListener("click", event => {
      if (event.isTrusted) void run(action);
    });
    return control;
  }

  // Load bounded authenticated pages. Never infer permissions or command
  // predecessors from a notification, including one already marked read.
  async function pages(op, id, accept) {
    let after = 0;
    for (;;) {
      const page = { limit: 16, after };
      const data = await call(op, id ? { id, page } : { ...page, pending: op === "notices" });
      const rows = data.reports ?? data.decisions ?? data;
      for (const item of rows) if (accept(item)) return item;
      if (rows.length < 16) return null;
      const next = rows.at(-1).seq;
      if (!(next > after)) throw Error("Invalid page");
      after = next;
    }
  }

  async function review(item) {
    detail.replaceChildren();
    const held = item.destination === "screening";
    if (!held && !item.caseId) {
      // Recheck a stale card before handing an opaque link to the host.
      // Opening the linked resource still requires its own access check.
      const visible = await notify({ op: "inbox", before: cursor, limit: 16 });
      const active = visible.find(row => row.id === item.id && row.ref === item.ref &&
        row.destination === item.destination);
      if (!active) throw Error("Record unavailable");
      await host.open(active, signal);
      live();
      return "Opened the selected record.";
    }
    const row = await pages(held ? "pending" : "reports", item.caseId, candidate => candidate.id === item.ref);
    if (!row) throw Error("Report unavailable");
    const { targets, reason, copyright } = row.signed.event.data;
    const heading = element("h2", held ? "Screen a filing" : names[item.kind]);
    heading.tabIndex = -1;
    const by = element("p", "Filed by ", "byline");
    by.append(element("bdi", row.accuser));
    detail.append(heading, by, element("p", reason, "report-text"),
      element("p", "Evidence tier · " + row.review.tier));
    if (row.signed.event.data.evidence.length) {
      const references = element("details");
      references.append(element("summary", "Evidence references"));
      for (const ref of row.signed.event.data.evidence)
        references.append(element("p", ref.kind + " · " + ref.id, "hash"));
      detail.append(references);
    }
    if (copyright?.kind === "official") {
      const contact = element("div", undefined, "contact");
      const reveal = button("View restricted contact", async () => {
        if (contact.childElementCount) {
          contact.replaceChildren();
          reveal.textContent = "View restricted contact";
          return "Contact hidden.";
        }
        const value = await call("contact", { id: row.id });
        contact.append(element("bdi", value.realName), element("p", value.address));
        reveal.textContent = "Hide contact";
        return "Contact access recorded.";
      });
      detail.append(reveal, contact);
    }
    const latest = new Map(), decisions = new Map();
    if (!held) await pages("history", row.id, item => {
      latest.set(item.signed.event.data.item, item);
      decisions.set(item.id, item);
      return false;
    });
    const target = select(targets.map((entry, i) => [String(i), entry.scope + " · " + entry.id.slice(-12)]));
    const exact = element("p", "", "hash"), outbox = element("div");
    const decision = select(held ? [["accept", "Approve for review"], ["reject", "Reject screening"]] :
      [["grant", "Grant takedown"], ["suspended", "Suspend"], ["annotated", "Annotate"], ["clear", "Clear restriction"]]);
    const rationale = select([["", "Choose a rationale"], ...reasons]), note = element("textarea");
    decision.add(new Option("Choose a decision", ""), 0);
    decision.value = "";
    decision.required = rationale.required = true;
    note.rows = 3;
    note.required = true;
    note.maxLength = 2048;
    const rule = element("form");
    rule.method = "dialog";
    rule.append(labelled("Target", target), exact, labelled("Decision", decision));
    if (!held) rule.append(labelled("Rationale", rationale));
    rule.append(labelled("Private reason", note));
    const apply = element("button", "Sign decision", "accent");
    apply.type = "button";
    rule.append(apply);
    rule.addEventListener("submit", event => event.preventDefault());
    apply.addEventListener("click", event => {
      if (!event.isTrusted || !rule.reportValidity() || !note.value.trim()) return;
      void run(async () => {
        const reason = note.value.trim(), index = Number(target.value);
        if (held) {
          await commit("moderate", "screen-takedown", { accepted: decision.value === "accept", filing: row.id, reason });
          await refresh();
          return "Screening decision recorded.";
        }
        const grant = decision.value === "grant";
        await commit("decide", grant ? "grant-takedown" : "decide-takedown", {
          filing: row.id, item: index, prior: latest.get(index)?.id ?? null,
          rationale: rationale.value, reason, state: grant ? "suspended" : decision.value,
        });
        await review(item);
        return "Decision recorded.";
      });
    });
    // A later ruling never cancels an unsent notice for an earlier
    // suspension. Keep every pending decision for this filing reachable.
    const notices = [];
    if (decisions.size) await pages("notices", null, entry => {
      if (decisions.has(entry.decision)) notices.push(entry);
      return false;
    });
    function selected() {
      const index = Number(target.value);
      const current = latest.get(index);
      exact.textContent = [targets[index].id, targets[index].namespace].filter(Boolean).join(" · ");
      outbox.replaceChildren();
      if (current) outbox.append(element("p", "Latest decision · " + current.signed.event.data.state));
      for (const notice of notices) {
        const decision = decisions.get(notice.decision);
        if (decision.signed.event.data.item !== index) continue;
        const grant = decision.signed.event.operation === "grant-takedown";
        const when = new Date(notice.due).toLocaleString();
        const pending = element("article");
        pending.append(element("h3", grant ? "Grant notice" : "Suspension notice"),
          element("p", notice.rationale + " · Due " + when),
          element("p", "Owner · " + notice.owner, "hash"),
          button("Send owner notice", async () => {
            await commit("review", "review-takedown", {
              action: "send", decision: notice.decision, prior: notice.prior, details: {},
            });
            await review(item);
            return "Notice delivered to the owner’s private inbox.";
          }));
        outbox.append(pending);
      }
    }
    selected();
    target.addEventListener("change", selected);
    detail.append(outbox, rule);
    requestAnimationFrame(() => { if (!signal.aborted) heading.focus(); });
  }

  let cursor = null;
  async function refresh(before = null) {
    list.replaceChildren();
    detail.replaceChildren();
    const rows = await notify({ op: "inbox", before, limit: 16 });
    cursor = before;
    list.append(element("h2", "Inbox"), element("p", rows.filter(row => !row.read).length + " unread on this page"));
    if (!rows.length) list.append(element("p", "No notifications to show."));
    for (const item of rows) {
      const card = element("article", undefined, item.read ? "seen" : "new");
      card.append(element("h3", names[item.kind]), element("time", new Date(item.at).toLocaleString()));
      const choices = element("div", undefined, "actions");
      const title = item.destination === "screening" ? "Screen filing" :
        item.destination === "priority" ? "Open priority review" :
        item.destination === "activity" ? "Open activity" : "Review report";
      if (item.destination === "reviewed") choices.append(element("p", "Screening complete"));
      else choices.append(button(title, () => review(item)));
      choices.append(button(item.read ? "Mark unread" : "Mark read", async () => {
        await notify({ op: "mark", id: item.id, read: !item.read });
        await refresh(cursor);
        return item.read ? "Marked unread." : "Marked read.";
      }));
      card.append(choices);
      list.append(card);
    }
    if (rows.length === 16) list.append(button("Older notifications", () => refresh(rows.at(-1).id)));
    if (before) list.append(button("Newest notifications", () => refresh()));
  }

  bar.append(brand, element("h1", "Notifications"), button("Refresh", () => refresh()));
  if (host.topics?.length) {
    const topics = host.topics.map(({ kind, subject, label }) => ({ kind, subject, label }));
    const choices = select(topics.map(({ kind, label }, index) => [String(index), kind + " · " + label]));
    const controls = element("div", undefined, "actions");
    controls.append(labelled("Follow activity", choices));
    for (const enabled of [true, false]) controls.append(button(enabled ? "Follow" : "Unfollow", async () => {
      const { kind, subject } = topics[Number(choices.value)];
      await notify({ op: "follow", kind, subject, enabled });
      await refresh();
      return enabled ? "Following." : "Stopped following.";
    }));
    bar.append(controls);
  }
  return run(() => refresh());
}
