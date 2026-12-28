// Shared private owner inbox and operator review for #32531 and #32553.
// Server projections decide who can see a counter. The same signed review
// commands back each action, with their authoritative window and prior.
export async function showCounters(operator, ui, after = 0, selected = null, linked = false) {
  const { list, detail, element, labelled, select, button, call, pages, commit } = ui;
  list.replaceChildren();
  detail.replaceChildren();
  const fetchOne = decision => call("notices", { review: operator, decision, limit: 1 });
  const rows = linked ? await fetchOne(selected) : await call("notices", { review: operator, after, limit: 16 });
  list.append(element("h2", operator ? "Counters and pleas" : "Takedown notices"));
  if (!rows.length) list.append(element("p", "No notices to show."));

  async function open(card) {
    detail.replaceChildren();
    const [row] = await fetchOne(card.decision);
    if (!row || row.decision !== card.decision) throw Error("Notice unavailable");
    const phase = row.status?.status;
    const title = element("h2", operator ? "Review counter" : "Your notice");
    title.tabIndex = -1;
    detail.append(title);
    if (operator) {
      detail.append(element("p", "Original report by " + row.accuser, "byline"),
        element("p", "Affected owner · " + row.owner, "hash"));
    }
    detail.append(element("p", (row.grant ? "Grant" : "Suspension") + " · " + row.rationale + " · " + row.target.scope),
      element("p", row.target.id, "hash"),
      element("p", "Decision · " + row.decision, "hash"));
    if (row.target.namespace) detail.append(element("p", "Namespace · " + row.target.namespace, "hash"));
    if (row.actingFor) detail.append(element("p", "Representing · " + row.actingFor, "hash"));
    if (!operator && Object.hasOwn(row, "agent")) {
      if (row.agent) {
        detail.append(element("p", "Representative · " + row.agent, "hash"));
        textAction("Revoke representative", "Revocation reason",
          reason => act("representative", { agent: null, reason }, "Representative revoked."));
      } else if (row.current && !row.restricted) {
        const agent = element("input");
        agent.required = true;
        agent.autocomplete = "off";
        detail.append(element("p", "Authorize one ID account to view and respond to this notice only."),
          labelled("Representative account ID", agent));
        textAction("Authorize representative", "Authorization reason", reason => agent.value.trim() ?
          act("representative", { agent: agent.value.trim(), reason }, "Representative authorized.") :
          "Enter the representative’s account ID.");
      }
    }
    if (!row.current) {
      detail.append(element("p", "A later decision replaced this ruling."));
      title.focus();
      return;
    }
    detail.append(element("p", "Current state · " + row.effect));
    if (row.status) {
      detail.append(element("p", (row.status.round ? "Appeal" : "Counter") + " · " + phase));
      if (phase === "decided") {
        const outcome = row.effect === "clear" ? "Restored" : "Takedown upheld";
        detail.append(element("p", outcome + (row.status.round ? " · Final appeal decision" : "")));
      }
      if (row.status.deadline && phase === "evidence")
        detail.append(element("p", "Evidence deadline · " + new Date(row.status.deadline).toLocaleString()));
    }
    if (row.requested) detail.append(element("p", "Temporary lift requested."));
    if (operator) {
      const log = element("details");
      log.open = true;
      log.append(element("summary", "Counter history"));
      await pages("reviews", row.decision, event => {
        const { action, details } = event.signed.event.data;
        const text = details.evidence ?? details.reason ?? details.rationale;
        if (action === "plea" || action === "representative") {
          const label = action === "plea" ? details.kind : details.agent ? "authorized " + details.agent : "revoked";
          log.append(element("p", label + " · signed by " + event.actor, "hash"));
        }
        log.append(element("p", action + (text ? " · " + text : ""), "report-text"));
        return false;
      });
      detail.append(log);
    }

    async function act(action, details, message) {
      await commit("review", "review-takedown", {
        action, decision: row.decision, prior: row.prior, details,
      });
      await showCounters(operator, ui, after, row.decision, linked);
      return message;
    }
    function textAction(title, field, perform) {
      const input = element("input");
      input.required = true;
      input.autocomplete = "off";
      input.maxLength = 2048;
      detail.append(labelled(field, input), button(title, () => {
        const text = input.value.trim();
        return text ? perform(text) : "Fill in " + field.toLowerCase() + ".";
      }, true));
    }
    function decision(label, options, title, field, perform) {
      const option = select([["", "Choose a decision"], ...options]);
      detail.append(labelled(label, option));
      textAction(title, field, text => option.value ? perform(option.value, text) : "Choose a decision.");
    }
    const evidence = phase === "evidence" && Date.now() < row.status.deadline;
    if (!operator) {
      if (row.restricted) {
        detail.append(element("p", "Responses are restricted. This notice remains available to read."));
        title.focus();
        return;
      }
      const message = select([["plea", "Plea"], ["apology", "Apology"]]);
      detail.append(element("p", "A private response does not open a dispute or change its deadline."),
        labelled("Response type", message));
      textAction("Sign private response", "Private message",
        reason => act("plea", { kind: message.value, reason }, "Private response recorded."));
      if (!row.dispute) {
        detail.append(element("p", row.instructions));
        textAction("Sign counter-notice", "Counter evidence ID",
          evidence => act("counter", { evidence }, "Counter filed. The suspension remains in force."));
      } else if (phase === "decided") {
        if (row.status.round === 0 && row.effect !== "clear")
          textAction("Sign appeal", "New evidence ID", evidence => act("appeal", { evidence }, "Appeal filed."));
      } else {
        if (evidence) textAction("Sign evidence", "Supporting evidence ID",
          evidence => act("evidence", { evidence }, "Evidence recorded."));
        if (row.effect === "suspended" && !row.requested) textAction("Request temporary lift", "Lift reason",
          reason => act("request-lift", { reason }, "Lift requested. The suspension remains in force."));
      }
    } else {
      if (["filed", "appealed"].includes(phase)) {
        decision("Counter screening", [["accept", "Accept for review"], ["reject", "Reject"]],
          "Sign screening", "Public screening rationale", (answer, rationale) =>
            act("screen", { accepted: answer === "accept", rationale }, "Screening recorded."));
      }
      if (row.requested) {
        decision("Temporary lift", [["approve", "Approve lift"], ["deny", "Deny lift"]],
          "Sign lift decision", "Private lift reason", (answer, reason) =>
            act("decide-lift", { approve: answer === "approve", reason }, "Lift decision recorded."));
      }
      if (phase === "evidence" && !evidence) {
        decision("Counter outcome", [["restore", "Restore"], ["dismiss", "Dismiss"]],
          "Sign outcome", "Public outcome rationale", (outcome, rationale) =>
            act("decide", { outcome, rationale }, "Outcome recorded."));
      } else if (evidence && !row.status.extended) {
        textAction("Extend evidence window", "Public extension rationale",
          rationale => act("extend", { rationale }, "Evidence window extended."));
      }
    }
    requestAnimationFrame(() => title.focus());
  }

  for (const row of rows) {
    const card = element("article");
    const label = row.current ? row.status?.status ?? row.effect : "Earlier ruling";
    card.append(element("h3", row.target.scope + " · " + label),
      element("p", row.rationale + " · " + row.decision.slice(-12)));
    if (row.requested) card.append(element("p", "Lift requested"));
    card.append(button(operator ? "Review counter" : "View notice", () => open(row)));
    list.append(card);
  }
  if (linked) list.append(button("All takedown notices", () => showCounters(operator, ui)));
  if (rows.length === 16) list.append(button("More notices", () => showCounters(operator, ui, rows.at(-1).seq)));
  if (after) list.append(button("First notices", () => showCounters(operator, ui)));
  const current = selected && rows.find(row => row.decision === selected);
  if (current) await open(current);
}
