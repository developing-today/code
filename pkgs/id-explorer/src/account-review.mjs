// #32561, #32553. Mount only inside the authenticated top-level host.
// Both surfaces use one inbox and the same server-authorized actions.
// No cookies, private keys, inbox rows or contacts are cached locally.
import { signedNotificationStore } from "../player/isolation/signed-notification-store.mjs";
import { transactionNotifications } from "../player/isolation/notification-policy.mjs";
import { showTransactionNotifications } from "../player/isolation/notification-view.mjs";
import { mountReceiptInbox } from "./payments/receipt-inbox.mjs";
import { mountPrivateStorage } from "../player/isolation/private-storage.mjs";
import { showAccountReport, showReportForm } from "./account-report-view.mjs";
import { caseReview } from "./account-case-review.mjs";
import { showOutbox } from "./account-notice-outbox.mjs";
import { showStageMetrics } from "./account-stage-metrics.mjs";
import { showCounters } from "./account-counter-review.mjs";

const names = {
  activity: "New activity", comment: "New comment", content: "Content report", namespace: "Namespace report",
  user: "Account report", copyright: "Copyright report", "dmca-form": "Official DMCA claim",
  "dmca-email": "Priority DMCA review", "takedown-owner": "Takedown notice", "takedown-update": "Takedown update",
};
const ownerTitles = {
  screen: "Namespace dispute opened", extend: "Evidence deadline extended", detect: "Dormancy recorded",
  notice: "Dormancy reminder", "request-claim": "Dormant namespace claim requested",
};
function deadlineLabel(item) {
  if (item.deadline === null) return "This evidence period is closed.";
  const label = item.deadline <= Date.now() ? "Evidence period ended" : "Evidence due";
  return label + " " + new Date(item.deadline).toLocaleString(undefined, {
    year: "numeric", month: "short", day: "numeric", hour: "numeric", minute: "2-digit", timeZoneName: "short",
  });
}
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
  const wallet = host.transactions?.user;
  const store = host.transactions?.store ?? (wallet && typeof host.sign === "function" ?
    signedNotificationStore({ actor, namespace, era, wallet, call,
      sign: (event, abort) => { live(); return host.sign(event, abort); } }) : undefined);
  const preferences = wallet && transactionNotifications({ user: wallet, store, signal });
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
    if (!root.contains(shell) || active.actor !== actor || active.era !== era ||
        active.namespace !== namespace || host.transactions?.user !== wallet) {
      shell.remove();
      throw Error("Account changed");
    }
  }

  async function call(op, input, abort = signal) {
    live();
    abort.throwIfAborted();
    const value = await host.call(op, input, abort);
    abort.throwIfAborted();
    live();
    if (!value || value.refused) throw Error("Denied");
    return value;
  }

  let moreTransactions, walletOffline, receiptPanel;
  function clearDetail() {
    receiptPanel?.close();
    receiptPanel = undefined;
    detail.replaceChildren();
  }
  async function notify(data) {
    const input = { owner: actor, ...data };
    if (preferences && ["inbox", "resolve", "mark"].includes(data.op)) {
      const newest = data.op === "inbox" && !data.before;
      if (newest) moreTransactions = walletOffline = false;
      try {
        live();
        const { enabled, mode } = await preferences.read();
        live();
        if (enabled) {
          input.transactions = { wallet, enabled, mode };
          if (newest) {
            const synced = await call("notifications", { owner: actor, op: "sync-transactions", wallet });
            moreTransactions = synced.more === true;
          }
        }
      } catch {
        // A wallet outage or an unreadable preference must never block
        // unrelated inbox items, or silently opt in to transaction notices.
        live();
        delete input.transactions;
        walletOffline = true;
      }
    }
    return call("notifications", input);
  }
  async function commit(op, operation, data) {
    live();
    const signed = await host.sign({ schema: "id.namespace.control/v1", actor, namespace, era, operation,
      at: Date.now(), nonce: crypto.randomUUID(), data }, signal);
    live();
    const change = { "review-recording": "recording", "set-run-controls": "runtime", "set-login-access": "admission",
      "set-response-access": "responses",
      "curate-release": "curate", "set-profile-visibility": "profile" }[operation];
    const result = await call(op, op === "administration" ? { owner: actor, op: change, signed } : signed);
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
      clearDetail();
      list.replaceChildren();
      clearFollows();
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
      const page = { limit: 16, after, ...(op === "reports" && { includeAccounts: true }) };
      const data = await call(op, id ? { id, page } : { ...page, pending: op === "notices" });
      const rows = data.reports ?? data.decisions ?? data.reviews ?? data;
      for (const item of rows) if (accept(item)) return item;
      if (rows.length < 16) return null;
      const next = rows.at(-1).seq;
      if (!(next > after)) throw Error("Invalid page");
      after = next;
    }
  }

  async function showMail(item) {
    const { id, ref } = item;
    const { bytes, parts, extraction, ambiguous } = await call("mail-summary", { id });
    if (!Number.isSafeInteger(bytes) || bytes < 0 || !Number.isSafeInteger(parts) || parts < 0 || parts > 32 ||
        !["complete", "manual"].includes(extraction) || typeof ambiguous !== "boolean" ||
        host.mailEvidence !== true) throw Error("Invalid delivery");
    const heading = element("h2", "Retained email");
    heading.tabIndex = -1;
    detail.append(heading, element("p", bytes + " bytes · " + parts + " extracted " + (parts === 1 ? "part" : "parts")));
    if (ambiguous) detail.append(element("p", "Mailbox history changed. Check for an earlier copy before acting."));
    if (extraction === "manual") detail.append(element("p", "Extraction incomplete. Review the original email manually."));
    detail.append(element("p", "This email is awaiting review. It does not establish a complete claim."),
      element("p", "Parts may include message text or attachments. Open downloaded files only in an isolated viewer."));
    const actions = element("div", undefined, "actions");
    detail.append(actions);

    async function checkAccess() {
      const active = await notify({ op: "resolve", id });
      if (host.mailEvidence !== true || !detail.contains(actions) || active.id !== id ||
          active.ref !== ref || active.kind !== "dmca-email" || active.destination !== "priority")
        throw Error("Delivery unavailable");
    }
    async function save(part) {
      await checkAccess();
      const file = await host.downloadMail(id, part, signal);
      live();
      if (!(file instanceof Blob) || file.type !== "application/octet-stream" ||
          (part === null && file.size !== bytes)) throw Error("Invalid evidence");
      await checkAccess();
      live();
      const link = element("a");
      const url = URL.createObjectURL(file);
      link.href = url;
      link.download = part === null ? "original-email.bin" : "email-part-" + (part + 1) + ".bin";
      const revoke = () => {
        URL.revokeObjectURL(url);
        signal.removeEventListener("abort", revoke);
      };
      signal.addEventListener("abort", revoke, { once: true });
      setTimeout(revoke, 1000);
      link.click();
      return "Download requested.";
    }
    actions.append(button("Download original email", () => save(null)));
    for (let i = 0; i < parts; i++)
      actions.append(button("Download part " + (i + 1), () => save(i)));
    heading.focus();
    return "Showing the retained delivery.";
  }

  function receiptHost(item) {
    const receipts = host.transactions?.receipts;
    if (wallet && item.destination === "transaction" && item.outcome === "settled" &&
        typeof item.tx_id === "string" && receipts?.unit === item.unit) return receipts;
  }
  const manage = host.administration === true && host.caseDispositions === true ?
    link => display("admin", link) : null;
  async function review(item, receipts) {
    clearDetail();
    const held = item.destination === "screening";
    if (!held && !item.caseId) {
      // Recheck a stale card before handing an opaque link to the host.
      // Opening the linked resource still requires its own access check.
      const active = await notify({ op: "resolve", id: item.id });
      if (active.id !== item.id || active.ref !== item.ref || active.kind !== item.kind ||
          active.destination !== item.destination) throw Error("Record unavailable");
      if (active.destination === "transaction" &&
          (active.tx_id !== item.tx_id || active.unit !== item.unit || active.outcome !== item.outcome))
        throw Error("Transaction changed");
      if (receipts) {
        if (receiptHost(active) !== receipts) throw Error("Receipt unavailable");
        const { unit, tx_id } = active;
        receiptPanel = mountReceiptInbox(detail, {
          ...receipts, account: wallet, unit, tx_id, signal,
          current(account, currency) {
            live();
            return view === "inbox" && receiptHost(active) === receipts &&
              receipts.current(account, currency, tx_id) === true;
          },
        });
        await receiptPanel.ready;
        return;
      }
      if (active.destination === "account-review") {
        await showAccountReport({ detail, element, labelled, select, button, call, commit, actor, review, manage }, active.ref);
        return "Showing the verified private report.";
      }
      if (active.destination === "takedown-owner") {
        if (active.decision !== item.decision) throw Error("Notice changed");
        await display("owner", active.decision);
        return "Showing the current decision and counter options.";
      }
      if (active.destination === "namespace-owner") {
        const heading = element("h2", ownerTitles[active.reason]);
        heading.tabIndex = -1;
        detail.append(heading, element("bdi", active.name), element("p", active.namespace, "hash"));
        if (active.kind === "namespace-dispute") detail.append(element("p", deadlineLabel(active)));
        else detail.append(element("p", active.reason === "request-claim" ?
          "A new claim was requested. Ownership changes only after a signed approval." :
          "Dormancy leaves the name, contents and ownership in place."));
        detail.append(element("p", "Signed event"), element("p", active.ref, "hash"));
        heading.focus();
        return "Showing your current namespace notice.";
      }
      if (active.destination === "activity" && host.circleFollows === true && host.readCircle) {
        const resolve = () => call("circle-open", { owner: actor, id: active.id });
        const { viewer, op, circle, id } = await resolve();
        if (viewer !== actor || op !== "object" || typeof circle !== "string" || typeof id !== "string")
          throw Error("Invalid circle post");
        const post = await host.readCircle({ viewer, op, circle, id }, signal);
        live();
        // Permission or membership may have changed while the text was in flight.
        const latest = await resolve();
        live();
        if (latest.viewer !== actor || latest.op !== op || latest.circle !== circle || latest.id !== id ||
            post?.viewer !== actor || post.circle !== circle || post.id !== id || typeof post.text !== "string")
          throw Error("Post unavailable");
        const dialog = element("dialog");
        dialog.setAttribute("aria-label", "Selected circle post");
        const close = element("button", "Close post");
        close.type = "button";
        close.addEventListener("click", () => dialog.close());
        dialog.addEventListener("close", () => dialog.remove(), { once: true });
        dialog.append(element("h2", "Circle post"), element("p", post.text, "report-text"), close);
        detail.append(dialog);
        dialog.showModal();
        return "Showing the selected circle post.";
      }
      if (host.mailEvidence === true && active.kind === "dmca-email" && active.destination === "priority")
        return showMail(active);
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
    const ladder = element("ol");
    ladder.setAttribute("aria-label", "Evidence checklist");
    for (const [key, text] of [["provenance", "Signature and provenance"],
      ["first-publish", "First publication"], ["statement", "Signed statement alone"],
      ["ownership", "Registry ownership for T3"]]) {
      const current = row.review.tier === key;
      const entry = element("li", text + (current ? " · Recorded" : ""));
      if (current) entry.setAttribute("aria-current", "true");
      ladder.append(entry);
    }
    detail.append(ladder);
    if (!held && row.accountReview) {
      detail.append(button("View account reports in this case", async () => {
        const source = { caseId: item.caseId, id: row.id, seq: row.seq };
        await showAccountReport({ detail, element, labelled, select, button, call, commit, actor, review, manage },
          row.accountReview, null, source);
        return "Showing the verified private report.";
      }));
    }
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
    if (!held && !Array.from(decisions.values()).some(row => row.signed.event.operation === "find-bad-faith"))
      decision.add(new Option("Record a finding against the filer", "finding"));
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
    const warning = element("p", "This clears the selected item and records one finding against the filer. " +
      "Future reports may skip annotation or require operator screening.");
    warning.hidden = true;
    decision.addEventListener("change", () => {
      const finding = decision.value === "finding";
      if (warning.hidden === !finding) return;
      warning.hidden = !finding;
      apply.textContent = finding ? "Sign filer finding" : "Sign decision";
      const options = finding ? [["bad-faith", "Bad faith"], ["not-substantiated", "Not substantiated"]] : reasons;
      rationale.replaceChildren(new Option("Choose a rationale", ""),
        ...options.map(([value, text]) => new Option(text, value)));
      note.value = "";
    });
    rule.append(warning, apply);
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
        const grant = decision.value === "grant", finding = decision.value === "finding";
        const operation = finding ? "find-bad-faith" : grant ? "grant-takedown" : "decide-takedown";
        await commit("decide", operation, {
          filing: row.id, item: index, prior: latest.get(index)?.id ?? null,
          rationale: rationale.value, reason, state: finding ? "clear" : grant ? "suspended" : decision.value,
        });
        await review(item);
        return finding ? "Filer finding recorded." : "Decision recorded.";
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
    if (!held) detail.append(caseReview(item.caseId, {
      element, labelled, select, button, call, commit, peers: host.deliveryPeers,
    }));
    requestAnimationFrame(() => { if (!signal.aborted) heading.focus(); });
  }

  let cursor = null;
  async function refresh(before = null) {
    clearFollows();
    list.replaceChildren();
    clearDetail();
    const priority = view === "priority";
    const page = await notify({ op: priority ? "priority" : "inbox", before, limit: 17 });
    const rows = page.slice(0, 16);
    cursor = before;
    list.append(element("h2", priority ? "Retained deliveries" : "Inbox"),
      element("p", rows.filter(row => !row.read).length + " unread on this page"));
    if (!priority && preferences) {
      if (walletOffline) list.append(element("p", "Could not refresh transaction notices."));
      if (moreTransactions) list.append(button("Check next transactions", () => refresh()));
    }
    if (priority) list.append(element("p", "Marking a receipt read leaves it in the queue. Open the record to review it."));
    // Never turn a read or an expired hold into a delivery. Keep an
    // outstanding notice visible even if its report was already read.
    if (!priority && host.administration === true) {
      let due;
      try { due = await call("notices", { pending: true, bucket: "due", limit: 1 }); }
      catch { live(); } // Account admins may have no takedown permission.
      if (due?.length) list.append(element("p", "An owner notice is due."),
        button("Review due notices", () => display("outbox")));
    }
    if (!rows.length) list.append(element("p", priority ? "No priority receipts to show." : "No notifications to show."));
    for (const item of rows) {
      const card = element("article", undefined, item.read ? "seen" : "new");
      const owner = item.destination === "namespace-owner";
      const payment = item.destination === "transaction";
      const titleText = payment ? (item.outcome === "failed" ? "Transaction failed" : "Transaction settled") :
        owner ? ownerTitles[item.reason] : names[item.kind];
      card.append(element("h3", titleText),
        element("time", new Date(item.at).toLocaleString()));
      if (payment) card.append(element("p", item.unit + " · " + item.tx_id.slice(-12)));
      if (owner) {
        card.append(element("p", item.name));
        if (item.kind === "namespace-dispute") card.append(element("p", deadlineLabel(item)));
      }
      const choices = element("div", undefined, "actions");
      if (item.destination === "takedown-owner") {
        const reason = { grant: "Grant", suspended: "Suspension", screen: "Screening", extend: "Deadline extended",
          "decide-lift": "Temporary lift decision", decide: "Dispute outcome" }[item.reason];
        card.append(element("p", reason + " · " + item.decision.slice(-12)));
      }
      const title = payment ? "Open transaction" : item.destination === "takedown-owner" ? "Open takedown notice" :
        owner ? "View namespace notice" : item.destination === "screening" ? "Screen filing" :
        item.destination === "priority" ? "Open priority review" :
        item.destination === "activity" ? "Open activity" : "Review report";
      if (item.destination === "reviewed") choices.append(element("p", "Screening complete"));
      else choices.append(button(title, () => review(item)));
      const receipts = receiptHost(item);
      if (receipts) choices.append(button("Review receipt", () => review(item, receipts)));
      choices.append(button(item.read ? "Mark unread" : "Mark read", async () => {
        await notify({ op: "mark", id: item.id, read: !item.read });
        await refresh(cursor);
        return item.read ? "Marked unread." : "Marked read.";
      }));
      card.append(choices);
      list.append(card);
    }
    if (page.length > rows.length) list.append(button("Older notifications", () => refresh(rows.at(-1).id)));
    if (before) list.append(button("Newest notifications", () => refresh()));
    if (!priority && host.topics?.length) await showFollows();
  }

  let releaseId, context, subjectId, runtimeId, recordingId;
  async function administration(link = null) {
    list.replaceChildren();
    detail.replaceChildren();
    const send = data => call("administration", { owner: actor, ...data });
    const { releases, policies, subjects: allowed = [], runs = [], recordings = [] } = await send({ op: "overview" });
    const subjects = link ? allowed.filter(row => row.kind === "ip" || row.id === link.target) : allowed;
    if (link) {
      if (!subjects.length) throw Error("No eligible access controls");
      subjectId = link.target;
    }
    const reason = () => {
      const input = element("input");
      input.maxLength = 512;
      input.required = true;
      input.autocomplete = "off";
      return input;
    };
    list.append(element("h2", "Catalog controls"));
    if (releases.length) {
      const release = select(releases.map(row => [row.id, row.kind + " · " + row.name]));
      if (releases.some(row => row.id === releaseId)) release.value = releaseId;
      const editor = element("div");
      function editRelease() {
        const row = releases.find(row => row.id === release.value);
        releaseId = row.id;
        const action = select([["", "Choose a change"], ["featured", row.featured ? "Remove from Featured" : "Add to Featured"],
          ["hidden", row.hidden ? "Show in catalog" : "Hide from catalog"]]);
        const why = reason();
        const state = [row.featured ? "Featured" : "Unfeatured", row.hidden ? "Hidden" : "Listed"];
        editor.replaceChildren(element("p", state.join(" · ")),
          element("p", row.namespace + " · " + row.id, "hash"));
        if (row.suspended) editor.append(element("p", "Package suspended. Catalog edits cannot lift the suspension."));
        editor.append(labelled("Catalog change", action), labelled("Catalog reason", why),
          button("Sign catalog change", async () => {
            const field = action.value;
            if (!field || !why.value.trim()) return "Choose a change and give a reason.";
            await commit("administration", "curate-release", { id: row.id, kind: row.kind, expected: row.expected,
              field, value: !row[field], reason: why.value.trim() });
            await administration();
            return "Catalog change recorded.";
          }, true));
      }
      release.addEventListener("change", editRelease);
      list.append(labelled("Publisher release", release), editor);
      editRelease();
    } else list.append(element("p", "No releases available to manage."));
    if (subjects.length) {
      const choices = select([...(link ? [["", "Choose a subject"]] : []),
        ...subjects.map(row => [row.id, (row.kind === "ip" ? "IP" : "User") + " · " + row.label])]);
      if (subjects.some(row => row.id === subjectId)) choices.value = subjectId;
      const area = element("div");
      function editAccess() {
        const row = subjects.find(entry => entry.id === choices.value);
        if (!row) return area.replaceChildren();
        subjectId = row.id;
        const state = row.blocked ? (row.until ? "Blocked until " + new Date(row.until).toLocaleString() :
          "Blocked until restored") : "Sign-in permitted";
        const why = reason();
        area.replaceChildren(element("p", state), element("p", row.id, "hash"));
        const rationale = select([["", "Choose a public reason"], ...reasons.filter(([key]) => key !== "not-substantiated")]);
        const context = () => link ? { disposition: { caseId: link.caseId, report: link.report,
          ruling: link.ruling, rationale: rationale.value } } : {};
        if (link) area.append(element("p", "Linked case · " + link.caseId, "hash"),
          element("p", "Reported account · " + link.target, "hash"),
          element("p", "The selected reason may appear in the public log. Written notes stay private."),
          labelled("Case rationale", rationale));
        if (row.profile) {
          const note = reason(), { hidden, prior } = row.profile;
          area.append(element("p", hidden ? "Profile hidden from others" : "Profile visible to others"),
            labelled("Profile visibility reason", note),
            button(hidden ? "Sign profile restoration" : "Sign profile hide", async () => {
              if (!note.value.trim()) return "Give a reason for changing profile visibility.";
              if (link && !rationale.value) return "Choose a case rationale.";
              await commit("administration", "set-profile-visibility", {
                ...context(),
                id: row.id, kind: "user", hidden: !hidden, prior, reason: note.value.trim(),
              });
              await administration();
              return hidden ? "Profile restored." : "Profile hidden.";
            }));
        }
        if (row.responses) {
          const note = reason(), { blocked, prior } = row.responses;
          area.append(element("p", blocked ? "Pleas and appeals blocked" : "Pleas and appeals permitted"),
            labelled("Response restriction reason", note),
            button(blocked ? "Sign response restoration" : "Sign response restriction", async () => {
              if (!note.value.trim()) return "Give a reason for changing response access.";
              if (link && !rationale.value) return "Choose a case rationale.";
              await commit("administration", "set-response-access", {
                ...context(),
                id: row.id, kind: "user", blocked: !blocked, prior, reason: note.value.trim(),
              });
              await administration();
              return blocked ? "Response access restored." : "Response access restricted.";
            }, true));
        }
        const duration = select([["", "Choose duration"], ["manual", "Until manually restored"],
          ["minutes", "Set a timeout"]]);
        const minutes = element("input");
        minutes.type = "number";
        minutes.min = "1";
        minutes.step = "1";
        const expires = labelled("Timeout in minutes", minutes);
        expires.hidden = true;
        const timed = !row.blocked && row.kind === "ip";
        if (timed) {
          duration.addEventListener("change", () => { expires.hidden = duration.value !== "minutes"; });
          area.append(labelled("Block duration", duration), expires);
        }
        area.append(labelled("Access reason", why),
          button(row.blocked ? "Sign restoration" : "Sign block", async () => {
            if (!why.value.trim()) return "Give a reason for the sign-in change.";
            if (timed && !duration.value) return "Choose how long to block this connection.";
            let until = null;
            if (timed && duration.value === "minutes") {
              const count = minutes.valueAsNumber;
              until = Date.now() + count * 60000;
              if (count < 1 || !Number.isSafeInteger(count) || !Number.isSafeInteger(until) ||
                !Number.isFinite(new Date(until).valueOf())) return "Enter a valid number of minutes.";
            }
            if (link && !rationale.value) return "Choose a case rationale.";
            await commit("administration", "set-login-access", { ...context(), id: row.id, kind: row.kind,
              prior: row.prior, blocked: !row.blocked, until, reason: why.value.trim() });
            await administration();
            return row.blocked ? "Sign-in restored." : "Sign-in blocked.";
          }, true));
      }
      choices.addEventListener("change", editAccess);
      list.append(element("h2", "Sign-in access"), labelled("Sign-in subject", choices), area);
      editAccess();
    }
    if (runs.length) {
      const choices = select(runs.map(row => [row.id, row.kind + " · " + row.name]));
      if (runs.some(row => row.id === runtimeId)) choices.value = runtimeId;
      const area = element("div");
      function editRun() {
        const row = runs.find(entry => entry.id === choices.value);
        runtimeId = row.id;
        const state = select([["enabled", "Enabled"], ["disabled", "Disabled"]]);
        state.value = row.disabled ? "disabled" : "enabled";
        const why = reason(), controls = new Map();
        area.replaceChildren(element("p", row.namespace + " · " + row.id, "hash"),
          labelled("Connected execution", state));
        for (const [name, title] of [["timeMs", "Timeout in milliseconds"], ["fuel", "Fuel units"],
          ["pages", "Memory pages"], ["outputBytes", "Output bytes"], ["bandwidthBytes", "Transfer bytes"]]) {
          const field = element("input");
          field.type = "number";
          field.min = ["timeMs", "pages"].includes(name) ? "1" : "0";
          field.max = String(row.ceiling[name]);
          field.step = "1";
          field.required = true;
          field.value = String(row.limits[name]);
          area.append(labelled(title, field), element("small", "Maximum " + field.max));
          controls.set(name, field);
        }
        area.append(labelled("Execution reason", why), button("Sign execution settings", async () => {
          const limits = {};
          for (const [name, field] of controls) {
            if (!field.validity.valid) return "Check the execution limits against their maximums.";
            limits[name] = field.valueAsNumber;
          }
          const disabled = state.value === "disabled";
          if (disabled === row.disabled && Object.keys(limits).every(key => limits[key] === row.limits[key]))
            return "Choose a change to save.";
          if (!why.value.trim()) return "Give a reason for the execution change.";
          await commit("administration", "set-run-controls", { id: row.id, kind: row.kind, expected: row.expected,
            disabled, limits, reason: why.value.trim() });
          await administration();
          return "Execution settings recorded.";
        }, true));
      }
      choices.addEventListener("change", editRun);
      list.append(element("h2", "Execution limits"),
        element("p", "Changes end current connected runs. They leave catalog visibility and local copies unchanged."),
        labelled("Managed release", choices), area);
      editRun();
    }
    if (recordings.length) {
      const choices = select(recordings.map((row, index) => [row.id, row.unit + " · " + (index + 1)]));
      if (recordings.some(row => row.id === recordingId)) choices.value = recordingId;
      const area = element("div");
      function editRecording() {
        const row = recordings.find(entry => entry.id === choices.value);
        recordingId = row.id;
        area.replaceChildren(element("p", "Transaction"), element("p", row.tx_id, "hash"),
          element("p", "Unit operator"), element("p", row.operator, "hash"),
          element("p", "Output digest"), element("p", row.digest, "hash"));
        if (row.decision !== null) {
          area.append(element("p", row.decision === "approve" ? "Request approved. Amount remains public." :
            "Request rejected. Amount remains public."));
          return;
        }
        const action = select([["", "Choose a decision"], ["reject", "Reject"], ["approve", "Approve"]]);
        const why = reason();
        area.append(labelled("Withholding decision", action), labelled("Withholding reason", why),
          button("Sign recording review", async () => {
            if (!action.value || !why.value.trim()) return "Choose a decision and give a reason.";
            const { id, unit, operator, tx_id, digest, visibility } = row;
            await commit("administration", "review-recording", {
              id, unit, operator, tx_id, digest, visibility, decision: action.value, reason: why.value.trim(),
            });
            await administration();
            return "Recording review saved. Amounts remain public.";
          }, true));
      }
      choices.addEventListener("change", editRecording);
      list.append(element("h2", "Amount visibility"),
        element("p", "Review a request to withhold the amount on one transfer. This decision cannot change the published amount."),
        labelled("Transfer to review", choices), area);
      editRecording();
    }
    if (!policies.length) return;
    const contexts = select(policies.map(row => [row.context, row.context]));
    if (policies.some(row => row.context === context)) contexts.value = context;
    const editor = element("div");
    function editPolicy() {
      const row = policies.find(row => row.context === contexts.value);
      context = row.context;
      const modes = [["newest-within-branch", "Newest within branch"], ["float-to-newest", "Float to newest"]];
      const ties = [["ascii", "ASCII order"], ["ranked", "Ranked"], ["recent", "Most recent"]];
      const fields = [["stable", "Stable versions"], ["pre1", "Before 1.0"], ["nonSemVer", "Other versions"],
        ["tie", "Break ties"]];
      const controls = new Map(), why = reason();
      const composition = row.settings?.strategies.join(", ") ?? "ladder";
      editor.replaceChildren(element("p", row.previous ? "Current policy" : "No policy set"),
        element("p", row.previous ?? "", "hash"), element("p", "Strategies · " + composition));
      for (const [name, title] of fields) {
        const choice = select([["", "Choose a rule"], ...(name === "tie" ? ties : modes)]);
        if (row.settings) choice.value = row.settings[name];
        controls.set(name, choice);
        editor.append(labelled(title, choice));
      }
      editor.append(labelled("Policy reason", why), button("Sign float policy", async () => {
        const settings = { ...row.settings };
        for (const [name, input] of controls) {
          if (!input.value) return "Choose a rule for each version group and tie.";
          settings[name] = input.value;
        }
        if (!why.value.trim()) return "Give a reason for the policy.";
        const signed = await host.signPolicy({ context: row.context, admin: row.admin,
          previous: row.previous, settings, reason: why.value.trim() }, signal);
        await send({ op: "policy", signed });
        await administration();
        return "Float policy recorded.";
      }, true));
    }
    contexts.addEventListener("change", editPolicy);
    detail.append(element("h2", "Version selection"), labelled("Resolution context", contexts), editor);
    editPolicy();
  }

  async function showPeerNotices(after = 0) {
    list.replaceChildren();
    detail.replaceChildren();
    const rows = await call("peerNotices", { after, limit: 17 });
    list.append(element("h2", "Decisions from other servers"),
      element("p", "These historical notices have no effect here. Local action requires a separate review."));
    if (!rows.length) list.append(element("p", "No peer notices to show."));
    for (const row of rows.slice(0, 16)) {
      const card = element("article");
      card.append(element("h3", row.action + " · " + row.status),
        element("time", new Date(row.at).toLocaleString()), element("p", row.rationale),
        element("p", "Source server · " + row.home, "hash"),
        element("p", row.scope + " · " + row.hash, "hash"));
      if (row.namespace) card.append(element("p", "Namespace · " + row.namespace, "hash"));
      card.append(element("p", "Case · " + row.caseId, "hash"),
        element("p", "Decision · " + row.provenance, "hash"));
      if (row.original) card.append(element("p", "Original decision · " + row.original, "hash"));
      list.append(card);
    }
    if (rows.length > 16) list.append(button("More peer notices", () => showPeerNotices(rows[15].seq)));
    if (after) list.append(button("First peer notices", () => showPeerNotices()));
  }

  const heading = element("h1", "Notifications");
  let settingsPanel;
  const candidates = (host.reportTargets ?? []).filter(row => row.id !== actor)
    .map(({ id, label }) => ({ id, label }));
  const views = new Map([
    ["inbox", "Notifications"], ["owner", "Owner notices"],
    ...(host.circleFollows === true ? [["circles", "Circle follows"]] : []),
    ...(candidates.length ? [["report", "Report an account"]] : []),
    ...(preferences ? [["transactions", "Transaction settings"]] : []),
    ...(host.storage === true ? [["storage", "Storage"]] : []),
    ...(host.stageMetrics === true ? [["stages", "Stage metrics"]] : []),
    ...(host.administration === true ? [
      ...(host.peerNotices === true ? [["peers", "Peer notices"]] : []),
      ["priority", "Priority review"], ["outbox", "Notice outbox"], ["operator", "Counter review"], ["admin", "Administration"],
    ] : []),
  ]);
  const navigation = new Map();
  let view = "inbox";
  async function display(name, decision = null) {
    clearDetail();
    settingsPanel?.close();
    settingsPanel = undefined;
    view = name;
    heading.textContent = views.get(name);
    for (const [key, control] of navigation) control.hidden = name === key;
    const admin = name === "admin";
    list.setAttribute("aria-label", admin ? "Catalog" : views.get(name));
    detail.setAttribute("aria-label", admin ? "Version selection" : "Review");
    clearFollows();
    if (name === "report") {
      showReportForm({ list, detail, candidates, element, labelled, select, button, commit, display });
    } else if (name === "transactions") {
      list.replaceChildren();
      detail.replaceChildren();
      settingsPanel = showTransactionNotifications(list, { ...host.transactions, user: wallet, store, signal });
    } else if (name === "stages") {
      list.replaceChildren();
      if (host.stageMetrics !== true) throw Error("Metrics unavailable");
      const report = await call("administration", { owner: actor, op: "stages" });
      live();
      if (host.stageMetrics !== true || view !== name) throw Error("Metrics unavailable");
      showStageMetrics(list, report, element);
    } else if (name === "storage") {
      list.replaceChildren();
      detail.replaceChildren();
      if (host.storage !== true || !actor) throw Error("Storage unavailable");
      // The service, never the host navigation flags, chooses the role.
      settingsPanel = mountPrivateStorage(list, {
        signal, expectedActor: actor,
        current() {
          live();
          return view === "storage" && host.storage === true;
        },
      });
      await settingsPanel.ready;
    } else if (admin) await administration(decision);
    else if (name === "inbox" || name === "priority") await refresh();
    else if (name === "circles") await showCircles();
    else if (name === "peers") await showPeerNotices();
    else if (name === "outbox") await showOutbox({ list, detail, element, labelled, button, call, commit });
    else await showCounters(name === "operator", {
      list, detail, element, labelled, select, button, call, pages, commit,
    }, 0, decision, !!decision);
  }
  bar.append(brand, heading, button("Refresh", () => display(view)));
  for (const [key, name] of views) {
    const control = button(key === "inbox" ? "Back to inbox" : name, () => display(key));
    control.hidden = key === view;
    navigation.set(key, control);
    bar.append(control);
  }
  const followControls = element("div", undefined, "actions");
  let selectedTopic;
  function clearFollows() {
    followControls.replaceChildren();
    followControls.remove();
  }
  async function showCircles(room = null, before = null) {
    clearFollows();
    clearDetail();
    list.replaceChildren();
    const read = input => call("circle-choices", { owner: actor, ...input });
    if (!room) {
      const { rooms } = await read({});
      if (!rooms.length) {
        list.append(element("p", "No available circles."));
        return;
      }
      const choices = select(rooms.map(({ name, id }, i) => [String(i), name + " · " + id.slice(-6)]));
      list.append(labelled("Choose a circle", choices),
        button("Show discussions", () => showCircles(rooms[choices.selectedIndex])));
      return;
    }
    const { posts, next } = await read({ circle: room.id, before });
    const discussion = select([["", "Room activity only"], ...posts.map(({ id, created }, i) =>
      [String(i), id.slice(-8) + " · " + new Date(created).toLocaleString()])]);
    async function loadTopics() {
      clearFollows();
      const post = discussion.value ? posts[Number(discussion.value)].id : null;
      const topics = await call("circle-topics", { owner: actor, circle: room.id, post });
      await showFollows(topics, detail, loadTopics);
    }
    discussion.addEventListener("change", clearFollows);
    list.append(element("h2", room.name), element("p", "Match the post ID shown beside its time in Circles."),
      labelled("Choose a discussion", discussion), button("Show follow options", loadTopics));
    if (next) list.append(button("Older discussions", () => showCircles(room, next)));
    if (before) list.append(button("Newest discussions", () => showCircles(room)));
    list.append(button("Other circles", () => showCircles()));
    await loadTopics();
  }
  async function showFollows(supplied = host.topics, container = bar, reload = () => refresh()) {
    const topics = supplied.map(({ kind, subject, label }) => ({ kind, subject, label }));
    const visible = [];
    for (let start = 0; start < topics.length; start += 64) {
      const batch = topics.slice(start, start + 64);
      const states = await notify({ op: "follow-state", topics: batch.map(({ kind, subject }) => ({ kind, subject })) });
      if (!Array.isArray(states) || states.length !== batch.length) throw Error("Missing follow state");
      for (const [i, enabled] of states.entries())
        if (typeof enabled === "boolean") visible.push({ ...batch[i], enabled });
    }
    const selected = visible.findIndex(row => row.kind === selectedTopic?.kind && row.subject === selectedTopic?.subject);
    selectedTopic = undefined;
    if (!visible.length) return;
    const choices = select(visible.map(({ kind, label, enabled }, i) =>
      [String(i), (enabled ? "Following" : "Not following") + " · " + kind + " · " + label]));
    choices.selectedIndex = Math.max(0, selected);
    const toggle = button("", async () => {
      const { kind, subject, enabled: wasFollowing } = visible[choices.selectedIndex];
      const enabled = !wasFollowing;
      clearFollows();
      await notify({ op: "follow", kind, subject, enabled });
      await reload();
      if (selectedTopic?.kind === kind && selectedTopic.subject === subject && selectedTopic.enabled === enabled)
        return enabled ? "Following." : "Stopped following.";
    });
    function update() {
      selectedTopic = visible[choices.selectedIndex];
      toggle.textContent = selectedTopic.enabled ? "Unfollow" : "Follow";
    }
    choices.addEventListener("change", update);
    update();
    followControls.append(labelled("Follow activity", choices), toggle);
    container.append(followControls);
  }
  return run(() => refresh());
}
