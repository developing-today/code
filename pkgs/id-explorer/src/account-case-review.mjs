// Private signed case controls. The preview contains only data from
// transparency(), never a raw filing, receipt or operator reason.
export function caseReview(caseId, ui) {
  const { element, labelled, select, button, call, commit } = ui;
  const section = element("section");
  section.setAttribute("aria-label", "Case decisions");
  async function open(after = null, prior = null) {
    section.replaceChildren();
    const row = await call("logReview", { caseId, after, prior });
    if (row.caseId !== caseId) throw Error("Wrong case");
    const heading = element("h3", "Case decision log");
    heading.tabIndex = -1;
    section.append(heading, element("p", "Case · " + caseId, "hash"),
      element("p", row.filings + (row.filings === 1 ? " graph report" : " graph reports") + " in this case."));
    const preview = element("section");
    preview.setAttribute("aria-label", "Public log preview");
    if (!row.entries.length) preview.append(element("p", "No public decisions to show."));
    for (const entry of row.entries) {
      const card = element("article");
      card.append(element("h3", entry.action + " · " + entry.status),
        element("time", new Date(entry.at).toLocaleString()), element("p", entry.reason));
      if (entry.hash) card.append(element("p", entry.scope + " · " + entry.hash, "hash"));
      if (entry.namespace) card.append(element("p", "Namespace · " + entry.namespace, "hash"));
      if (entry.username) card.append(element("p", "Target username · " + entry.username));
      card.append(element("p", "Receipt · " + entry.provenance, "hash"));
      if (ui.peers?.length && entry.hash && ["grant", "suspended", "clear", "annotated", "confirmed",
        "restored", "temporary-lift", "temporary-lift-denied"].includes(entry.action)) {
        const choose = select([["", "Choose a server"], ...ui.peers.map(({ home, label }) => [home, label])]);
        const selected = element("p", "", "hash"), state = element("p", "");
        choose.addEventListener("change", () => {
          selected.textContent = choose.value;
          state.textContent = "";
        });
        card.append(labelled("Send notice to", choose), selected,
          element("p", "Share the public decision without usernames or private evidence. The other server decides what to do."),
          button("Send peer notice", async () => {
            const home = choose.value;
            if (!home || selected.textContent !== home) return "Choose a server first.";
            const reply = await call("deliverPeerNotice", { home, provenance: entry.provenance });
            if (!reply.id || reply.peer !== home || reply.provenance !== entry.provenance)
              throw Error("Receipt unavailable");
            state.textContent = "Receipt verified · " + reply.id;
            state.className = "hash";
            return "The receiving server retained the notice.";
          }), state);
      }
      preview.append(card);
    }
    section.append(preview);
    if (row.next) section.append(button("More decisions", () => open(row.next, row.prior)));
    if (after) section.append(button("First decisions", () => open()));
    if (row.entries.length && row.prior) {
      const reason = element("textarea");
      reason.maxLength = 2048;
      reason.required = true;
      reason.rows = 3;
      section.append(element("p", row.anonymous ?
        "Target usernames are hidden across this case. Restoring them affects all eligible decisions." :
        "Anonymizing hides target usernames across this case. Public hashes remain visible."),
      labelled("Reason for privacy change", reason),
      button(row.anonymous ? "Restore target usernames" : "Anonymize target usernames", async () => {
        if (!reason.value.trim()) return "Give a reason for this privacy change.";
        await commit("moderate", "set-takedown-publicity", {
          caseId, prior: row.prior, mode: row.anonymous ? "restore-username" : "anonymize",
          reason: reason.value.trim(),
        });
        await open();
        return "Case privacy decision recorded.";
      }));
    }
    const exceptional = element("details");
    exceptional.append(element("summary", "Additional disclosure"),
      element("p", "Publishing reporter identities and target spellings is disabled by policy."));
    for (const text of ["Publish reporter identity", "Publish target spelling"]) {
      const disabled = element("button", text);
      disabled.type = "button";
      disabled.disabled = true;
      exceptional.append(disabled);
    }
    section.append(exceptional);
    requestAnimationFrame(() => heading.focus());
  }
  section.append(button("Review case log", () => open()));
  return section;
}
