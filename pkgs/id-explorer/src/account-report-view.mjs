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

// Enter the ordinary graph review with a verified filing and its exact
// case. A case ID alone confers no rights to the report or its actions.
function relatedGraphReports(host, id, caseId) {
  const { element, button, call, review } = host;
  const section = element("section");
  section.setAttribute("aria-label", "Related graph reports");
  async function current() {
    const { related } = await call("accountReport", { id });
    if (related?.caseId !== caseId || !related.graphCase) throw Error("Case unavailable");
  }
  async function open(after) {
    const page = await call("reports", { id: caseId, page: { after, limit: 9 } });
    if (page.caseId !== caseId) throw Error("Wrong graph case");
    await current();
    section.replaceChildren(element("h3", "Graph reports in this case"));
    for (const row of page.reports.slice(0, 8)) {
      const { copyright, targets } = row.signed.event.data;
      const kind = copyright ? (copyright.kind === "official" ? "dmca-form" : "copyright") :
        targets.every(target => target.scope === "object") ? "content" : "namespace";
      const entry = element("div");
      entry.append(element("p", "Filed by", "byline"), element("p", row.accuser, "hash"),
        element("p", row.id, "hash"));
      for (const target of targets) entry.append(element("p", target.scope + " · " + target.id, "hash"));
      entry.append(button("Open graph report", async () => {
        await current();
        return review({ kind, ref: row.id, caseId, destination: "review" });
      }));
      section.append(entry);
    }
    if (page.reports.length > 8)
      section.append(button("Next graph reports", () => open(page.reports[7].seq)));
    if (after) section.append(button("First graph reports", () => open(0)));
  }
  section.append(button("View graph reports in this case", () => open(0)));
  return section;
}

export async function showAccountReport(host, id, after = null, source = null) {
  const { detail, element, labelled, select, button, call, commit, actor } = host;
  const { report, ruling, related } = await call("accountReport", { id, ...(after && { after }) });
  if (report.id !== id) throw Error("Wrong account report");
  if (source) {
    // Resolving the account report already verified both signatures.
    // Check that this exact graph filing still offers the same link
    // before rendering any personal data, including after a grant change.
    if (!related?.graphCase || related.caseId !== source.caseId) throw Error("Case unavailable");
    const page = await call("reports", { id: source.caseId,
      page: { after: source.seq - 1, limit: 1, includeAccounts: true } });
    const current = page.reports[0];
    if (page.caseId !== source.caseId || current?.id !== source.id || current.accountReview !== id)
      throw Error("Report unavailable");
  }
  const { actor: reporter, data: { target, reason, evidence } } = report.signed.event;
  const heading = element("h2", "Account report");
  heading.tabIndex = -1;
  detail.replaceChildren(heading, element("p", "Reported by", "byline"), element("p", reporter, "hash"),
    element("h3", "Reported account"), element("p", target, "hash"),
    element("h3", "Statement"), element("p", reason), element("h3", "Evidence"));
  if (!evidence.length) detail.append(element("p", "Signed statement only."));
  for (const row of evidence) detail.append(element("p", row.kind + " · " + row.id, "hash"));
  detail.append(element("p", "Verified report · " + id, "hash"));
  if (related) {
    if (related.caseId !== report.review.caseId) throw Error("Wrong case");
    detail.append(element("h3", "Private case"), element("p", related.caseId, "hash"));
    if (related.graphCase) detail.append(relatedGraphReports(host, id, related.caseId));
    if (related.reports.length) {
      const group = element("section");
      group.setAttribute("aria-label", "Related account reports");
      group.append(element("h3", "Related account reports"),
        element("p", "Each report has its own decision. Opening another report clears your draft."));
      for (const row of related.reports) {
        const item = element("div");
        item.append(element("p", "Reported by", "byline"), element("p", row.reporter, "hash"),
          element("p", "Reported account"), element("p", row.target, "hash"),
          element("p", row.decision === "refer" ? "Referred" : row.decision === "dismiss" ? "Dismissed" : "Pending review"),
          element("p", row.id, "hash"), button("Open related report", () => showAccountReport(host, row.id)));
        group.append(item);
      }
      detail.append(group);
    }
    if (related.next) detail.append(button("Next related reports", () => showAccountReport(host, id, related.next)));
    if (after) detail.append(button("First related reports", () => showAccountReport(host, id)));
  }
  heading.focus();
  if (ruling) {
    const { actor: reviewer, data } = ruling.signed.event;
    if (data.report !== id) throw Error("Wrong review");
    detail.append(element("h3", data.decision === "refer" ? "Referred for account action" : "Dismissed"),
      element("p", data.reason), element("p", "Reviewed by " + reviewer, "hash"));
    if (host.manage && data.decision === "refer" && related?.graphCase && actor !== reporter && actor !== target)
      detail.append(button("Review access for this case", () => host.manage({
        caseId: related.caseId, report: id, ruling: ruling.id, target,
      })));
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
      await showAccountReport(host, id);
      return "Account review recorded.";
    }, true));
}
