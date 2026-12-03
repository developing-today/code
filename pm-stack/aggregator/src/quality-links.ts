export interface QualityLinks {
  contributingPrs: string[];
  revertedBy: string[];
  redoneBy: string[];
}

const OPEN_MARKER = "<!-- pm-quality-links:v1";
const CLOSE_MARKER = "-->";
const GITHUB_PR_REF = /^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+#[1-9][0-9]*$/;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function invalid(): never {
  throw new Error("quality-links block is invalid");
}

function parseRefs(value: unknown): string[] {
  if (value === undefined) return [];
  if (!Array.isArray(value)) return invalid();
  const seen = new Set<string>();
  return value.map((ref) => {
    if (typeof ref !== "string" || !GITHUB_PR_REF.test(ref) || seen.has(ref)) return invalid();
    seen.add(ref);
    return ref;
  });
}

/**
 * Reads one explicit quality marker and ignores ordinary prose. JSON lives
 * inside an HTML comment so GitHub stays the visible source of truth without
 * making the machine record a free-text search heuristic.
 */
export function parseQualityLinks(body: string): QualityLinks | null {
  const lines = body.split(/\r?\n/);
  let inFence = false;
  let block: string[] | undefined;
  let parsedBlock: string | undefined;
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]!.trim();
    if (/^(?:```|~~~)/.test(line)) {
      inFence = !inFence;
      continue;
    }
    if (inFence) continue;
    if (line === OPEN_MARKER) {
      if (block !== undefined || parsedBlock !== undefined) return invalid();
      block = [];
      continue;
    }
    if (block !== undefined && line === CLOSE_MARKER) {
      parsedBlock = block.join("\n").trim();
      block = undefined;
      continue;
    }
    if (block !== undefined) block.push(lines[i]!);
  }
  if (block !== undefined) return invalid();
  if (parsedBlock === undefined) return null;

  let value: unknown;
  try {
    value = JSON.parse(parsedBlock);
  } catch {
    return invalid();
  }
  if (!isRecord(value) || value.version !== 1) return invalid();
  const allowed = new Set(["version", "contributing_prs", "reverted_by", "redone_by"]);
  if (Object.keys(value).some((key) => !allowed.has(key))) return invalid();

  const contributingPrs = parseRefs(value.contributing_prs);
  const revertedBy = parseRefs(value.reverted_by);
  const redoneBy = parseRefs(value.redone_by);
  if (contributingPrs.length + revertedBy.length + redoneBy.length === 0) return invalid();
  return { contributingPrs, revertedBy, redoneBy };
}
