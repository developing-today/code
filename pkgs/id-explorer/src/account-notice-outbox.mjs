// #32531, #32553. Sending is a separate, signed operator action. Opening,
// filtering and delaying a notice never delivers it or changes enforcement.
export async function showOutbox(ui, bucket = "due", after = 0) {
  const { list, detail, element, labelled, button, call, commit } = ui;
  list.replaceChildren();
  detail.replaceChildren();
  const query = args => call("notices", { pending: true, bucket, ...args });
  const rows = await query({ after, limit: 17 });
  const held = bucket === "held";
  const date = at => new Date(at).toLocaleString();
  list.append(element("h2", held ? "Delayed notices" : "Notices due"),
    element("p", held ? "Refresh to check whether a delay still applies." :
      "Each suspension and grant needs its own notice. Review the decision before sending."),
    button(held ? "Show due" : "Show delayed", () => showOutbox(ui, held ? "due" : "held")));
  if (!rows.length) list.append(element("p", after ? "No more notices." : "No notices in this list."));

  async function open(card) {
    detail.replaceChildren();
    // Recheck this exact selection, including the current bucket. Do not
    // open a different record after a page shifts or a role is revoked.
    const [row] = await query({ decision: card.decision, limit: 1 });
    if (!row || row.decision !== card.decision || row.prior !== card.prior) throw Error("Refresh notices");
    const heading = element("h2", row.grant ? "Grant notice" : "Suspension notice");
    heading.tabIndex = -1;
    detail.append(heading, element("p", "Original report by " + row.accuser, "byline"),
      element("p", "Affected owner · " + row.owner, "hash"),
      element("p", row.target.scope + " · " + row.rationale),
      element("p", row.target.id, "hash"),
      element("p", "Decision · " + row.decision, "hash"));
    if (row.target.namespace) detail.append(element("p", "Namespace · " + row.target.namespace, "hash"));
    if (!row.current) detail.append(element("p", "A later decision replaced this ruling. Its notice is still due."));
    if (row.delayReason) detail.append(element("p", "Recorded delay reason", "byline"),
      element("p", row.delayReason, "report-text"));
    detail.append(element("p", (held ? "Delayed until " : "Due since ") + date(row.due)),
      element("p", "Send to the owner’s private inbox. The reporter and internal notes stay private."));
    async function act(action, details) {
      await commit("review", "review-takedown", { action, decision: row.decision, prior: row.prior, details });
      await showOutbox(ui, bucket);
      return action === "send" ? "Notice delivered to the owner’s private inbox." :
        "Delay recorded. An operator must still send the notice.";
    }
    detail.append(button(held ? "Send before deadline" : "Send owner notice", () => act("send", {}), true));
    if (row.delayLimit !== null) {
      const until = element("input"), reason = element("textarea");
      until.type = "datetime-local";
      until.step = "1";
      const end = new Date(row.delayLimit);
      until.max = new Date(+end - end.getTimezoneOffset() * 60_000).toISOString().slice(0, 19);
      until.required = reason.required = true;
      reason.maxLength = 2048;
      reason.rows = 3;
      detail.append(element("h3", "Ongoing fraud"),
        element("p", "One delay is available through " + date(row.delayLimit) + " in your local time."),
        labelled("Delay until", until), labelled("Private delay reason", reason),
        button("Sign delay", () => {
          const at = new Date(until.value).getTime();
          if (!until.reportValidity() || !Number.isSafeInteger(at) || at <= Date.now() || at > row.delayLimit)
            return "Choose a future time within the verified fraud window.";
          if (!reason.value.trim()) return "Give a reason for delaying the notice.";
          return act("delay", { reason: reason.value.trim(), until: at });
        }));
    }
    requestAnimationFrame(() => heading.focus());
  }

  for (const row of rows.slice(0, 16)) {
    const card = element("article");
    card.append(element("h3", (row.grant ? "Grant" : "Suspension") + " · " + row.target.scope),
      element("p", row.rationale + " · " + row.decision.slice(-12)),
      element("p", (held ? "Delayed until " : "Due since ") + date(row.due)),
      button("Review delivery", () => open(row)));
    list.append(card);
  }
  if (rows.length > 16) list.append(button("More deliveries", () => showOutbox(ui, bucket, rows[15].seq)));
  if (after) list.append(button("First deliveries", () => showOutbox(ui, bucket)));
}
