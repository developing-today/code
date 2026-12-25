// C7 leaf 4 serving layer (#12351): wires the pure project-spaces +
// timeline module (src/project-spaces-timeline.ts, slice 1, PR #15887)
// into the aggregator's serving paths — the four project-space landings
// at /spaces (+ /api/spaces.json) and the quarter-first reports
// timeline at /timeline (+ /api/timeline.json), read from the stored
// C7 report records at request time.
//
// Ownership stays where the design puts it: this layer owns no report
// records, designs, search, mobile layout, or ingestion. The timeline
// view carries record ids and exports the C6/C8 reference entries
// (`timelineIndexEntries`) for the external index and ingestion to
// consume; it implements neither.
//
// Project-space prose only uses the cached Project #4 pool where the
// landing has an established mapping (PM stack's pm-dashboard area).
// Other content sections remain visibly unavailable rather than invented.

import { esc } from "./render-core.ts";
import {
  SPACES,
  buildProjectSpace,
  buildTimelineIndex,
  timelineIndexEntries,
  verifyTimelineLinks,
  type ProjectSpace,
  type ProjectSpaceInput,
  type TimelineIndex,
  type TimelineIndexEntry,
} from "./project-spaces-timeline.ts";
import type { ProjectPoolItem } from "./model.ts";
import type { ReportRecord } from "./report-records.ts";

const PROJECT_4_URL = "https://github.com/orgs/developing-today/projects/4";
const PM_STACK_AREA = "pm-dashboard";
const ACTIVE_PROJECT_STATUSES = new Set(["In Progress", "In Review"]);

/** The four stable landings; source-backed sections are added per request. */
export const SPACE_LANDINGS: ProjectSpaceInput[] = SPACES.map((key) => ({
  key,
  title: key,
  related: SPACES.filter((other) => other !== key),
}));

export function buildProjectSpaces(
  pool: readonly ProjectPoolItem[] = [],
  poolAvailable: boolean = pool.length > 0,
): ProjectSpace[] {
  return SPACE_LANDINGS.map((input) => {
    if (input.key !== "PM stack" || !poolAvailable) return buildProjectSpace(input);

    const activeItems = pool
      .filter(
        (item) =>
          item.projectUrl === PROJECT_4_URL &&
          item.area === PM_STACK_AREA &&
          item.status !== null &&
          ACTIVE_PROJECT_STATUSES.has(item.status),
      )
      .sort((a, b) => a.ref.localeCompare(b.ref));
    const inProgress =
      activeItems.length === 0
        ? "GitHub Project #4 · pm-dashboard\nNo items are currently In Progress or In Review."
        : `GitHub Project #4 · pm-dashboard\n${activeItems
            .map((item) => `- ${item.ref} — ${item.title} (${item.status})`)
            .join("\n")}`;

    return buildProjectSpace({ ...input, "in-progress": inProgress });
  });
}

export interface TimelineView {
  timeline: TimelineIndex;
  entries: TimelineIndexEntry[];
  missingLinks: string[];
}

/**
 * Build the served timeline over the current stored records. Link
 * verification runs at serving time so an unresolved reference is
 * surfaced on the page and in the JSON, never silently rendered:
 * record ids must resolve to the stored records the index was built
 * from, and design milestone refs must resolve to a known design —
 * no design source feeds the serving path yet, so any milestone that
 * appears without one is reported missing rather than trusted.
 */
export function buildTimelineView(records: readonly ReportRecord[], asOf: string): TimelineView {
  const timeline = buildTimelineIndex({ records, asOf });
  return {
    timeline,
    entries: timelineIndexEntries(timeline),
    missingLinks: verifyTimelineLinks(timeline, {
      recordIds: new Set(records.map((record) => record.id)),
      designRefs: new Set(),
    }),
  };
}

/** Render the four landings as one HTML fragment; unavailable sections are explicit. */
export function renderProjectSpaces(spaces: ProjectSpace[]): string {
  const rendered = spaces
    .map((space) => {
      const sections = space.sections
        .map((section) => {
          if (!section.available || section.text === null) {
            return `<h3>${esc(section.name)}</h3><p>not available</p>`;
          }
          if (section.name === "related") {
            const links = space.related.map((key) => `<a href="#space-${esc(key)}">${esc(key)}</a>`).join(", ");
            return `<h3>related</h3><p>${links}</p>`;
          }
          return `<h3>${esc(section.name)}</h3><p>${esc(section.text).replaceAll("\n", "<br>")}</p>`;
        })
        .join("");
      return `<section id="space-${esc(space.key)}"><h2>${esc(space.title)}</h2>${sections}</section>`;
    })
    .join("");
  return `<h1>Project spaces</h1>${rendered}`;
}

/**
 * Render the timeline overview-first with fold/unfold in place
 * (design S4.19): quarters are the top level, the current quarter is
 * open and marked, and months/weeks/days nest inside <details>.
 */
export function renderTimeline(view: TimelineView): string {
  const { timeline } = view;
  const quarters = timeline.quarters
    .map((quarter) => {
      const months = quarter.months
        .map((month) => {
          const weeks = month.weeks
            .map((week) => {
              const weeklyReports = week.reportBlocks
                .map(
                  (report) =>
                    `<li><strong>Weekly report</strong><ul>${report.blocks
                      .map((block) => `<li>${esc(block.text)}</li>`)
                      .join("")}</ul></li>`,
                )
                .join("");
              const days = week.days
                .map((day) => {
                  const bits = [`${day.recordIds.length} record(s)`];
                  if (day.designMilestones.length > 0) bits.push(`${day.designMilestones.length} design milestone(s)`);
                  if (day.specialReports.length > 0) bits.push(`${day.specialReports.length} special report(s)`);
                  const reportBlocks = day.reportBlocks
                    .map((report) => `<ul>${report.blocks.map((block) => `<li>${esc(block.text)}</li>`).join("")}</ul>`)
                    .join("");
                  return `<li><strong>${esc(day.day)}</strong>: ${esc(bits.join(", "))}${reportBlocks}</li>`;
                })
                .join("");
              return `<details><summary>Week of ${esc(week.week)}</summary>${weeklyReports ? `<ul>${weeklyReports}</ul>` : ""}<ul>${days}</ul></details>`;
            })
            .join("");
          return `<details><summary>Month ${esc(month.month)}</summary>${weeks || "<p>No day-level records.</p>"}</details>`;
        })
        .join("");
      const label = `Quarter ${quarter.quarter}${quarter.current ? " (current)" : ""}${
        quarter.empty ? " — no stored records" : ""
      }`;
      return `<details${quarter.current ? " open" : ""}><summary>${esc(label)}</summary>${
        months || "<p>No stored records in this quarter.</p>"
      }</details>`;
    })
    .join("");
  const missing =
    view.missingLinks.length > 0
      ? `<p class="missing-links">Unresolved links: ${view.missingLinks.map((link) => esc(link)).join(", ")}</p>`
      : "";
  return `<h1>Reports timeline</h1><p>Current quarter: ${esc(timeline.currentQuarter)}</p>${missing}${quarters}`;
}
