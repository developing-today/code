// Metadata webhook wiring, split out of server.ts (#23798) when the
// file regrew past the 2500 production-line limit after the #13052
// split. Owns the fleet subprocess runner, the temp-file helper, the
// metadata store open, and the createMetadataWebhookHandler assembly;
// server.ts keeps only the route dispatch to metadataWebhookHandler.
import { execFile } from "node:child_process";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Database } from "bun:sqlite";
import { resolveBwsSecret } from "./secrets.ts";
import {
  buildEpicSlugMap,
  isConfirmedParentAbsent,
  openMetadataStore,
  parseNativeParentResponse,
  type EpicSlugMap,
  type IngestionItem,
  type NativeParentLookup,
} from "./metadata-ingestion.ts";
import { fleetMetadataDbPath } from "./metadata-db.ts";
import { createMetadataWebhookHandler } from "./webhook-listener.ts";

function runMetadataFleet(args: string[], input?: string): Promise<string> {
  const fleetBin = process.env.FLEET_BIN ?? "fleet";
  return new Promise((resolve, reject) => {
    const child = execFile(fleetBin, args, { maxBuffer: 64 * 1024 * 1024, timeout: 60_000 }, (error, stdout) =>
      error ? reject(new Error(`fleet ${args[0]} failed: ${(error as Error).message}`)) : resolve(stdout),
    );
    if (input !== undefined && child.stdin) {
      child.stdin.write(input);
      child.stdin.end();
    }
  });
}

async function withMetadataTempFile<T>(prefix: string, content: string, run: (path: string) => Promise<T>): Promise<T> {
  const directory = await mkdtemp(join(tmpdir(), prefix));
  const path = join(directory, "payload.json");
  try {
    await writeFile(path, content, { mode: 0o600 });
    return await run(path);
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
}

const metadataDbPath = fleetMetadataDbPath();
const metadataDb = openMetadataStore(metadataDbPath, (path) => new Database(path));
export const metadataWebhookHandler = createMetadataWebhookHandler({
  secret: () => resolveBwsSecret("pm-aggregator.github-webhook-secret"),
  db: metadataDb,
  epicSlugs: async (item: IngestionItem): Promise<EpicSlugMap> => {
    // #16011: server-side kind/epic filtering, so the catalog covers all
    // matching epics instead of filtering after an unfiltered 1000-item
    // scan window.
    const output = await runMetadataFleet([
      "gh",
      "issue",
      "list",
      "--repo",
      item.repo,
      "--state",
      "all",
      "--label",
      "kind/epic",
      "--limit",
      "1000",
      "--json",
      "number,labels",
    ]);
    const rows: unknown = JSON.parse(output);
    if (!Array.isArray(rows)) throw new Error(`unexpected epic list shape for ${item.repo}`);
    return buildEpicSlugMap(rows as { number?: unknown; labels?: ({ name?: unknown } | string)[] }[], item.repo);
  },
  resolveNativeParent: async (item: { repo: string; number: number }): Promise<NativeParentLookup> => {
    // #16011: same authoritative contract as the sweeper — a confirmed
    // 404 means no native parent (null); anything else is retryable
    // (undefined) and the handler answers non-2xx without writes.
    let stdout: string;
    try {
      stdout = await runMetadataFleet([
        "gh",
        "api",
        `repos/${item.repo}/issues/${item.number}/parent`,
        "--jq",
        "{number: .number, repo_url: .repository_url}",
      ]);
    } catch (error) {
      return isConfirmedParentAbsent(error) ? null : undefined;
    }
    return parseNativeParentResponse(stdout);
  },
  writeBack: async (item, body) => {
    await withMetadataTempFile("pm-metadata-webhook-", body, async (path) => {
      await runMetadataFleet([
        "gh",
        item.kind === "issue" ? "issue" : "pr",
        "edit",
        String(item.number),
        "--repo",
        item.repo,
        "--body-file",
        path,
      ]);
    });
  },
  readCurrent: async (item) => {
    // Stale-snapshot protection (issue #16012): re-read the live item
    // the snapshot check ran on, mapped like the sweeper's fetchOne so
    // the recompute sees the same shape. Null (fetch failure or
    // unparseable shape) skips the write-back; the stored row stands
    // and the sweeper converges on its next pass. The native parent is
    // carried over: the webhook path never resolves it (the sweeper's
    // native-parent lookup covers that on its pass).
    const command = item.kind === "issue" ? "issue" : "pr";
    const fields =
      item.kind === "issue"
        ? "number,title,body,labels,milestone,state,author,createdAt,updatedAt,closedAt"
        : "number,title,body,labels,milestone,state,author,createdAt,updatedAt,closedAt,mergedAt";
    let raw: unknown;
    try {
      const output = await runMetadataFleet([
        "gh",
        command,
        "view",
        String(item.number),
        "--repo",
        item.repo,
        "--json",
        fields,
      ]);
      raw = JSON.parse(output) as unknown;
    } catch {
      return null;
    }
    if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
    const viewed = raw as {
      number?: unknown;
      title?: unknown;
      body?: unknown;
      labels?: (string | { name?: unknown })[];
      milestone?: { title?: unknown; dueOn?: unknown } | null;
      state?: unknown;
      author?: { login?: unknown } | null;
      createdAt?: unknown;
      updatedAt?: unknown;
      closedAt?: unknown;
      mergedAt?: unknown;
    };
    if (!Number.isSafeInteger(viewed.number) || (viewed.number as number) !== item.number) return null;
    if (
      typeof viewed.title !== "string" ||
      typeof viewed.createdAt !== "string" ||
      typeof viewed.updatedAt !== "string"
    ) {
      return null;
    }
    return {
      repo: item.repo,
      number: item.number,
      kind: item.kind,
      title: viewed.title,
      body: typeof viewed.body === "string" ? viewed.body : null,
      labels: (viewed.labels ?? [])
        .map((label) => (typeof label === "string" ? label : String(label.name ?? "")))
        .filter(Boolean),
      milestoneTitle: typeof viewed.milestone?.title === "string" ? viewed.milestone.title : null,
      milestoneDueOn: typeof viewed.milestone?.dueOn === "string" ? viewed.milestone.dueOn : null,
      state: String(viewed.state ?? "OPEN").toUpperCase(),
      author: typeof viewed.author?.login === "string" ? viewed.author.login : "unknown",
      createdAt: viewed.createdAt,
      updatedAt: viewed.updatedAt,
      closedAt:
        typeof viewed.closedAt === "string"
          ? viewed.closedAt
          : typeof viewed.mergedAt === "string"
            ? viewed.mergedAt
            : null,
      nativeParent: item.nativeParent ?? null,
    };
  },
  enqueueTriage: async (packet) => {
    await withMetadataTempFile("pm-metadata-triage-", JSON.stringify(packet, null, 2), async (path) => {
      await runMetadataFleet(["queue", "enqueue", path, "--queue", "repo-health-code-pilot"]);
    });
  },
});
