import type { OutcomeView } from "./outcome-view.ts";
import type { OutcomeQualityLink, OutcomeQualityLinkKind } from "./outcome-quality-links.ts";

/** The outcomes UI page for #2072 (slice 3 of the quality-link
 *  thread): the HTML twin of /api/outcomes.json. The API already
 *  carries the rollup plus the explicit quality links (PR #18901);
 *  this render is the human surface for the same view object, so
 *  the page can never disagree with the JSON.
 *
 *  The quality-link section renders each curated link with its
 *  relation kind, its subject, the related PRs, and the evidence
 *  URL — the four fields the sidecar record carries. No link is
 *  inferred here: the section shows exactly `view.qualityLinks`,
 *  in the view's order. An empty list renders an explicit empty
 *  state, never a silent gap; a corrupt sidecar never reaches
 *  this module at all (the route fails closed with the API's
 *  error, like the JSON twin). */

const esc = (value: unknown): string =>
  String(value ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");

const KIND_LABEL: Record<OutcomeQualityLinkKind, string> = {
  "pr-reverted-by": "PR reverted by",
  "pr-redone-by": "PR redone by",
  "issue-contributors": "Issue contributors",
};

/** GitHub web URL for an `owner/repo#number` ref. The link kind
 *  decides the noun: revert/redo subjects and every related ref
 *  are pull requests; an issue-contributors subject is the issue. */
function refUrl(ref: string, noun: "pull" | "issues"): string {
  const hash = ref.lastIndexOf("#");
  if (hash < 0) return `https://github.com/${ref}`;
  return `https://github.com/${ref.slice(0, hash)}/${noun}/${ref.slice(hash + 1)}`;
}

function renderQualityLink(link: OutcomeQualityLink): string {
  const subjectNoun = link.kind === "issue-contributors" ? "issues" : "pull";
  const related = link.relatedPullRequests
    .map((ref) => `<a href="${esc(refUrl(ref, "pull"))}">${esc(ref)}</a>`)
    .join(", ");
  return (
    `<li class="quality-link" data-quality-link-id="${esc(link.id)}" data-quality-link-kind="${esc(link.kind)}">` +
    `<strong>${esc(KIND_LABEL[link.kind])}:</strong> ` +
    `<a href="${esc(refUrl(link.subjectRef, subjectNoun))}">${esc(link.subjectRef)}</a>` +
    ` — related PRs: ${related}` +
    ` — <a href="${esc(link.evidenceUrl)}">evidence</a></li>`
  );
}

export function renderQualityLinksSection(view: OutcomeView): string {
  if (view.qualityLinks.length === 0) {
    return (
      `<section id="quality-links"><h2>Quality links</h2>` +
      `<p class="empty">No curated quality links recorded.</p></section>`
    );
  }
  const items = view.qualityLinks.map(renderQualityLink).join("");
  return (
    `<section id="quality-links"><h2>Quality links</h2>` +
    `<p>${view.qualityLinks.length} explicit, evidence-backed relationship(s); ` +
    `none are inferred from activity metadata.</p><ul>${items}</ul></section>`
  );
}

export function renderOutcomesPage(view: OutcomeView, generatedAt: string): string {
  const stateLine =
    view.state === "ok"
      ? `${view.totalFacts} outcome fact(s) counted.`
      : view.state === "empty"
        ? "The outcome ledger is empty: no facts recorded yet. That is absence, not zero activity."
        : "The outcome ledger has source gaps: some sweeps failed or are absent, so counts are incomplete.";
  const totals =
    view.totalByKind === null
      ? `<p class="empty">No totals: the view state is ${esc(view.state)}.</p>`
      : `<p>By kind: ` +
        Object.entries(view.totalByKind)
          .map(([kind, count]) => `${esc(kind)} ${count}`)
          .join(" · ") +
        `</p>`;
  return (
    `<h1>Outcomes</h1>` +
    `<p class="freshness">As of ${esc(generatedAt)} · attribution ${esc(view.attributionVersion)} · ` +
    `state ${esc(view.state)}</p>` +
    `<p>${esc(stateLine)}</p>${totals}` +
    renderQualityLinksSection(view) +
    `<p>JSON twin: <a href="/api/outcomes.json">/api/outcomes.json</a></p>`
  );
}
