// Direct readers for the Kaneo boards and Grist roadmap table.
import { readFile } from "node:fs/promises";
import type { Config } from "../config.ts";
import { applyBoardDonePolicy, isRetiredDoneTableTitle } from "../board-policy.ts";
import { gristDocUrl, kaneoTaskUrl } from "../service-links.ts";
import { isValidRef, refsInText } from "../model.ts";
import type { BoardItem, Link, RefKey, RoadmapRow } from "../model.ts";
import { validateRoadmapHorizon } from "../roadmap-horizon.ts";
import { mergeLinks, type ProjectorReader } from "./projector.ts";
import { getJson } from "./http.ts";

// --- Kaneo --------------------------------------------------------------

interface KaneoTask {
  id: string;
  number: number;
  title: string;
  status: string;
  priority?: string;
  createdAt?: string;
  updatedAt?: string;
  externalLinks?: {
    resourceType: string;
    externalId: string;
    url: string;
  }[];
}

interface KaneoColumn {
  id: string;
  name: string;
  tasks: KaneoTask[];
}

/** Kaneo project slug -> GitHub repo, read authoritatively from
 * pm-stack/kaneo-projects.json (#1201). Unknown slugs stay unmapped
 * (repo "") — never guessed — so no invented repo-based refs appear.
 * An unreadable registry degrades to the same empty map. */
async function kaneoProjectRepos(cfg: Config): Promise<Record<string, string>> {
  try {
    const raw = await readFile(cfg.kaneo.projectsFile, "utf8");
    const doc = JSON.parse(raw) as { projects?: { slug?: unknown; repository?: unknown }[] };
    const map: Record<string, string> = {};
    for (const p of doc.projects ?? []) {
      if (typeof p?.slug === "string" && typeof p?.repository === "string" && p.repository.includes("/")) {
        map[p.slug] = p.repository;
      }
    }
    return map;
  } catch {
    return {};
  }
}

async function kaneoProjects(
  cfg: Config,
  cookie: string,
): Promise<{ id: string; slug: string; name: string; repo: string; workspaceId: string }[]> {
  const ws = await getJson(`${cfg.kaneo.baseUrl}/api/workspace`, { Cookie: cookie });
  if (!ws.ok) throw new Error("kaneo workspace read failed");
  const workspaces = ws.json as { id: string }[];
  const workspaceId = workspaces[0]?.id;
  if (!workspaceId) throw new Error("kaneo workspace empty");
  const proj = await getJson(`${cfg.kaneo.baseUrl}/api/project?workspaceId=${workspaceId}`, { Cookie: cookie });
  if (!proj.ok) throw new Error("kaneo project read failed");
  // #1201: the registry is the only source of slug -> repo. Unknown
  // slugs stay unmapped (repo "") instead of guessing a repo name.
  const repos = await kaneoProjectRepos(cfg);
  return (proj.json as { id: string; slug: string; name: string }[]).map((p) => ({
    id: p.id,
    slug: p.slug,
    name: p.name,
    repo: repos[p.slug] ?? "",
    workspaceId,
  }));
}

export async function kaneoBoard(cfg: Config, cookie: string): Promise<{ items: BoardItem[]; complete: boolean }> {
  const projects = await kaneoProjects(cfg, cookie);
  const out: BoardItem[] = [];
  // #3321 (Codex P2, PR #5141): a poll is only `complete` when every
  // project page read succeeded. A failed page breaks that project's
  // loop and serves what was read, but the result is partial: cards
  // from the failed reads are missing, so the caller must not treat
  // the result as a full snapshot (activity diffing / baseline
  // replacement) until a complete poll lands.
  let complete = true;
  // A task read that fails on every project is a failed fetch, not a
  // successfully empty board (Codex review, PR #2430): board() must
  // reach its catch path and serve fixtures with that provenance,
  // while a successful read the done policy filters to empty stays
  // live. Partial data (at least one page read) is still served.
  let anyTaskPageRead = false;
  for (const p of projects) {
    const all: KaneoColumn[] = [];
    for (let page = 1; ; page++) {
      const r = await getJson(`${cfg.kaneo.baseUrl}/api/task/tasks/${p.id}?page=${page}`, { Cookie: cookie });
      if (!r.ok) {
        complete = false;
        break;
      }
      anyTaskPageRead = true;
      const body = r.json as { data?: { columns?: KaneoColumn[] }; pagination?: { totalPages: number } };
      const cols = body.data?.columns ?? [];
      all.push(...cols);
      const totalPages = body.pagination?.totalPages ?? 1;
      if (page >= totalPages || totalPages <= 1) break;
    }
    // The curated in-flight set, not every open issue: in-progress,
    // in-review, and done (recent) columns only. To-do is the backlog.
    // "Done (recent)" is enforced, not just commented (#1146): done
    // cards older than 7 days drop off below via applyBoardDonePolicy,
    // and the retired ROADMAP Done-table bookkeeping class is filtered
    // here at the aggregator (the board provenance states the filter).
    const wipStatuses = new Set(["in-progress", "in-review", "done"]);
    for (const col of all) {
      if (!wipStatuses.has(col.id)) continue;
      for (const t of col.tasks) {
        if (isRetiredDoneTableTitle(t.title)) continue;
        const links: Link[] = (t.externalLinks ?? [])
          .filter((l) => l.resourceType === "issue" || l.resourceType === "pull_request")
          .flatMap((l) => {
            // #1201: only a GitHub URL names a repo. A non-GitHub URL —
            // or an unmapped project — yields no repo-based ref at all;
            // refs are never invented from a guessed repo.
            const m = /github\.com\/([\w.-]+\/[\w.-]+)\//.exec(l.url);
            if (!m) return [];
            const ref = `${m[1]}#${l.externalId}` as RefKey;
            // #6243 (ref contract rule 3): a producer mints only valid
            // refs - an externalId parseRef would reject (unsafe integer,
            // non-numeric) must not become a board link renderers throw
            // on; the card survives, the drop is traced.
            if (!isValidRef(ref)) {
              console.error(
                `[board] WARNING: dropping Kaneo link with invalid ref ${JSON.stringify(ref)} for task ${t.id} (#6243)`,
              );
              return [];
            }
            return [{ ref, relation: "tracks" as const }];
          });
        out.push({
          // Registry subject: kaneo:<projectSlug>/<taskId> (Session J).
          id: `kaneo:${p.slug}/${t.id}`,
          title: t.title,
          repo: p.repo,
          source: "kaneo",
          status: col.id,
          priority: t.priority,
          // #1197: never present creation time as update time. When
          // Kaneo omits updatedAt the item stays undated: downstream
          // sorts treat missing as oldest and the done policy keeps
          // undated cards (age unproven), instead of freshness being
          // fabricated from createdAt.
          updatedAt: t.updatedAt,
          kaneoUrl: kaneoTaskUrl(p.workspaceId, p.id, t.id),
          links,
        });
      }
    }
  }
  if (projects.length > 0 && !anyTaskPageRead) throw new Error("kaneo task reads failed for every project");
  return { items: applyBoardDonePolicy(out), complete };
}

// --- Grist --------------------------------------------------------------

export interface GristRecord {
  id: number;
  fields: Record<string, unknown>;
}

/** Map a live Grist row without dropping or rewriting an invalid Horizon value. */
export function mapGristRoadmapRecord(docId: string, rec: GristRecord): RoadmapRow {
  const f = rec.fields;
  const str = (v: unknown) => (typeof v === "string" ? v : "");
  const source = str(f.Source);
  const notes = str(f.Notes);
  const horizon = str(f.Horizon);
  const horizonValidation = validateRoadmapHorizon(horizon);
  const links = refsInText(`${source} ${notes}`).map((ref) => ({ ref, relation: "tracks" as const }));
  return {
    id: rec.id,
    subject: `grist:${docId}/Roadmap/${rec.id}`,
    title: str(f.Title),
    area: str(f.Area),
    status: str(f.Status),
    horizon,
    ...(!horizonValidation.valid ? { horizonError: horizonValidation.error } : {}),
    source,
    notes,
    links,
    gristUrl: gristDocUrl(docId),
  };
}

export async function gristRoadmap(cfg: Config): Promise<RoadmapRow[]> {
  if (!cfg.grist.apiKey) throw new Error("GRIST_API_KEY not set");
  const r = await getJson(`${cfg.grist.baseUrl}/api/docs/${cfg.grist.docId}/tables/Roadmap/records`, {
    Authorization: `Bearer ${cfg.grist.apiKey}`,
  });
  if (!r.ok) throw new Error("grist roadmap read failed");
  const records = (r.json as { records?: GristRecord[] }).records ?? [];
  return records.map((rec) => mapGristRoadmapRecord(cfg.grist.docId, rec));
}

/**
 * Enrich board items / roadmap rows with their cross-repo registry links.
 * This is the first-class requirement Kaneo cannot provide: the registry is
 * where a `code` task's link to an `opencode` PR lives.
 *
 * A failed registry read never throws and never blocks the board: the
 * entry keeps its own links and the result reports `linksDegraded` so the
 * caller can say so in its provenance (#8570) instead of claiming links
 * it did not fetch.
 */
export async function enrichWithRegistryLinks<T extends { links: Link[] }>(
  reader: Pick<ProjectorReader, "links">,
  entries: T[],
  subjectOf: (entry: T) => string,
): Promise<{ entries: T[]; linksDegraded: boolean }> {
  let linksDegraded = false;
  const enriched = await Promise.all(
    entries.map(async (entry) => {
      const extra = await reader.links(subjectOf(entry));
      if (extra === null) {
        linksDegraded = true;
        return entry;
      }
      return extra.length ? { ...entry, links: mergeLinks(entry.links, extra) } : entry;
    }),
  );
  return { entries: enriched, linksDegraded };
}
