import { appendFile, mkdir, readFile } from "node:fs/promises";
import { dirname } from "node:path";

/** Explicit quality relationships for #2072 requirement 6. The GitHub
 *  hot-list projection deliberately does not infer causation from actors,
 *  branches, titles, or timestamps; each row is an evidence-backed link. */
export type OutcomeQualityLinkKind = "pr-reverted-by" | "pr-redone-by" | "issue-contributors";

export interface OutcomeQualityLink {
  /** Stable curator-assigned key; duplicate keys are a corrupt source. */
  id: string;
  kind: OutcomeQualityLinkKind;
  /** owner/repo#number for the original PR, or the affected issue. */
  subjectRef: string;
  /** One later PR for revert/redo links; two or more PRs for an issue. */
  relatedPullRequests: string[];
  /** GitHub issue/PR/comment URL that supports this relationship. */
  evidenceUrl: string;
}

const REF = /^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+#[1-9][0-9]*$/;
const ID = /^[a-z0-9][a-z0-9-]{0,99}$/;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isQualityLink(value: unknown): value is OutcomeQualityLink {
  if (!isRecord(value)) return false;
  if (Object.keys(value).sort().join(",") !== "evidenceUrl,id,kind,relatedPullRequests,subjectRef") return false;
  if (typeof value.id !== "string" || !ID.test(value.id)) return false;
  if (value.kind !== "pr-reverted-by" && value.kind !== "pr-redone-by" && value.kind !== "issue-contributors")
    return false;
  if (typeof value.subjectRef !== "string" || !REF.test(value.subjectRef)) return false;
  if (
    !Array.isArray(value.relatedPullRequests) ||
    !value.relatedPullRequests.every((ref) => typeof ref === "string" && REF.test(ref))
  )
    return false;
  const refs = value.relatedPullRequests as string[];
  if (value.kind === "issue-contributors" ? refs.length < 2 : refs.length !== 1) return false;
  if (new Set(refs).size !== refs.length || refs.includes(value.subjectRef)) return false;
  if (typeof value.evidenceUrl !== "string") return false;
  try {
    const url = new URL(value.evidenceUrl);
    if (url.protocol !== "https:" || url.hostname !== "github.com") return false;
    return /\/(issues|pull)\/[1-9][0-9]*(?:#.*)?$/.test(url.pathname + url.hash);
  } catch {
    return false;
  }
}

function sameQualityLink(left: OutcomeQualityLink, right: OutcomeQualityLink): boolean {
  return (
    left.id === right.id &&
    left.kind === right.kind &&
    left.subjectRef === right.subjectRef &&
    left.evidenceUrl === right.evidenceUrl &&
    left.relatedPullRequests.length === right.relatedPullRequests.length &&
    left.relatedPullRequests.every((ref, index) => ref === right.relatedPullRequests[index])
  );
}

/** Validates one record using the same schema as the read side. */
export function parseOutcomeQualityLink(value: unknown): OutcomeQualityLink {
  if (!isQualityLink(value)) throw new Error("outcome_quality_link_record_invalid");
  return { ...value, relatedPullRequests: [...value.relatedPullRequests] };
}

/** Reads the optional JSONL quality-link sidecar. Missing means there
 *  are no curated relationships; malformed evidence fails closed so a
 *  corrupt source can never appear as a successful empty view. */
export class FileOutcomeQualityLinkSource {
  constructor(private readonly file: string) {}

  async read(): Promise<OutcomeQualityLink[]> {
    let text: string;
    try {
      text = await readFile(this.file, "utf8");
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ENOENT") return [];
      throw error;
    }

    const links: OutcomeQualityLink[] = [];
    const ids = new Set<string>();
    for (const line of text.split("\n")) {
      if (!line.trim()) continue;
      let parsed: unknown;
      try {
        parsed = JSON.parse(line);
      } catch {
        throw new Error("outcome_quality_link_source_corrupt");
      }
      let link: OutcomeQualityLink;
      try {
        link = parseOutcomeQualityLink(parsed);
      } catch {
        throw new Error("outcome_quality_link_source_corrupt");
      }
      if (ids.has(link.id)) throw new Error("outcome_quality_link_source_corrupt");
      ids.add(link.id);
      links.push(link);
    }
    return links;
  }
}

export async function appendOutcomeQualityLink(
  file: string,
  value: unknown,
): Promise<"appended" | "already_present"> {
  const link = parseOutcomeQualityLink(value);
  const source = new FileOutcomeQualityLinkSource(file);
  const current = await source.read();
  const existing = current.find((entry) => entry.id === link.id);
  if (existing) {
    if (!sameQualityLink(existing, link)) throw new Error("outcome_quality_link_id_conflict");
    return "already_present";
  }

  let existingText = "";
  try {
    existingText = await readFile(file, "utf8");
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error;
  }
  await mkdir(dirname(file), { recursive: true });
  const separator = existingText.length > 0 && !existingText.endsWith("\n") ? "\n" : "";
  await appendFile(file, `${separator}${JSON.stringify(link)}\n`, "utf8");

  const after = await source.read();
  if (!after.some((entry) => sameQualityLink(entry, link))) {
    throw new Error("outcome_quality_link_write_readback_failed");
  }
  return "appended";
}
