// Private, top-level host only. IDs and supporting text remain data.
// Account controls require their own authorization and signed command.
export function showReportForm({ list, detail, candidates, element, labelled, select, button, commit, display }) {
  list.replaceChildren(element("h2", "Report an account"),
    element("p", "Choose the affected account and check its full ID before signing."),
    element("p", "An operator can see your ID, statement and evidence. Filing has no automatic effect on this account."));
  const target = select(candidates.map(({ label }, i) => [String(i), label]));
  const exact = element("p", candidates[0].id, "hash");
  const reason = element("textarea"), proof = element("input");
  reason.rows = 5;
  reason.required = true;
  reason.maxLength = 2048;
  reason.autocomplete = "off";
  proof.autocomplete = "off";
  proof.maxLength = 96;
  proof.spellcheck = false;
  target.addEventListener("change", () => {
    exact.textContent = candidates[Number(target.value)].id;
    reason.value = proof.value = "";
  });
  list.append(labelled("Account to report", target), exact);
  detail.replaceChildren(labelled("Why are you reporting this account?", reason),
    labelled("Supporting graph ID (optional)", proof),
    button("Sign account report", async () => {
      const note = reason.value.trim(), id = proof.value.trim(), selected = exact.textContent;
      if (!note) return "Give a reason for this report.";
      if (id && !/^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(id))
        return "Enter a complete graph ID or clear the optional field.";
      if (!selected || selected !== candidates[Number(target.value)].id) throw Error("Account changed");
      await commit("reportUser", "file-user-report", {
        target: selected, reason: note, evidence: id ? [{ id, kind: "support" }] : [],
      });
      await display("inbox");
      return "Your private report was submitted for review.";
    }, true));
}

export async function showAccountReport({ detail, element, labelled, select, button, call, commit, actor }, id) {
  const { report, ruling } = await call("accountReport", { id });
  if (report.id !== id) throw Error("Wrong account report");
  const { actor: reporter, data: { target, reason, evidence } } = report.signed.event;
  const heading = element("h2", "Account report");
  heading.tabIndex = -1;
  detail.replaceChildren(heading, element("p", "Reported by", "byline"), element("p", reporter, "hash"),
    element("h3", "Reported account"), element("p", target, "hash"),
    element("h3", "Statement"), element("p", reason), element("h3", "Evidence"));
  if (!evidence.length) detail.append(element("p", "Signed statement only."));
  for (const row of evidence) detail.append(element("p", row.kind + " · " + row.id, "hash"));
  detail.append(element("p", "Verified report · " + id, "hash"));
  heading.focus();
  if (ruling) {
    const { actor: reviewer, data } = ruling.signed.event;
    if (data.report !== id) throw Error("Wrong review");
    detail.append(element("h3", data.decision === "refer" ? "Referred for account action" : "Dismissed"),
      element("p", data.reason), element("p", "Reviewed by " + reviewer, "hash"));
    return;
  }
  if (actor === reporter || actor === target) {
    detail.append(element("p", "Another operator must review this report."));
    return;
  }
  const action = select([["", "Choose an outcome"], ["refer", "Refer for account action"], ["dismiss", "Dismiss"]]);
  const why = element("textarea");
  why.rows = 3;
  why.required = true;
  why.maxLength = 2048;
  why.autocomplete = "off";
  detail.append(labelled("Account report decision", action), labelled("Review reason", why),
    element("p", "A referral records the review. Apply any restriction separately in Administration."),
    button("Sign account review", async () => {
      if (!why.value.trim() || !action.value) return "Choose an outcome and give a reason.";
      const fresh = await call("accountReport", { id });
      if (fresh.report.id !== id || fresh.ruling) throw Error("Review changed");
      await commit("reviewUser", "review-user-report", { report: id, decision: action.value, reason: why.value.trim() });
      await showAccountReport({ detail, element, labelled, select, button, call, commit, actor }, id);
      return "Account review recorded.";
    }, true));
}
