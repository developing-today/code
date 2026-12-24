// #4825 closure census read: the GitHub issue read that records
// closure entries into the census store (COST-ANOMALY.md "Still
// needed"). For each epic scope in a rollup window, walk the epic
// issue's native sub-issue tree recursively and collect every
// descendant's `closedAt`; the census producer
// (cost-anomaly-census-producers.ts) counts those inside the window.
//
// Certification discipline (#4825 core rule): coverage is `ok` only
// when the read demonstrably exhausted pagination for every node in
// the tree and the node count reconciles with each connection's
// totalCount. Any failure — no token, HTTP/GraphQL error, malformed
// page, cursor loop, count mismatch, or a scope that does not name
// an issue (`owner/repo#n`, e.g. project scopes) — yields entries
// with `unknown` coverage for that scope, so the certified seam
// suppresses burn-without-progress instead of fabricating a zero.
// One scope's failure never downgrades another scope's complete
// read. This module never throws.
import {
  closureCensus,
  type CensusWindow,
  type ClosureObservation,
} from "./cost-anomaly-census-producers.ts";
import type { ClosureCensusEntry } from "./cost-anomaly-rollup-sources.ts";
import type { RollupScopeKind } from "./spend-rollups.ts";

export interface ClosureScope {
  scopeKind: RollupScopeKind;
  scopeId: string;
}

export type ClosureFetch = (url: string, init: RequestInit) => Promise<Response>;

/** Reads closure census entries for the given scopes/window. */
export type ClosureRead = (
  scopes: readonly ClosureScope[],
  window: CensusWindow,
) => Promise<ClosureCensusEntry[]>;

const SUBISSUES_QUERY = `query($owner: String!, $name: String!, $number: Int!, $after: String) {
  repository(owner: $owner, name: $name) {
    issue(number: $number) {
      subIssues(first: 100, after: $after) {
        totalCount
        pageInfo { hasNextPage endCursor }
        nodes { number state closedAt repository { nameWithOwner } }
      }
    }
  }
}`;

interface SubissuePage {
  data?: {
    repository?: {
      issue?: {
        subIssues?: {
          totalCount?: number;
          pageInfo?: { hasNextPage?: boolean; endCursor?: string | null };
          nodes?: Array<{
            number?: number;
            state?: string;
            closedAt?: string | null;
            repository?: { nameWithOwner?: string };
          } | null>;
        } | null;
      } | null;
    } | null;
  };
  errors?: unknown;
}

const ISSUE_REF = /^([^/\s]+\/[^#\s]+)#([1-9][0-9]*)$/;

/**
 * Every descendant closure timestamp of one epic issue, or null when
 * the read cannot certify completeness. Throws only internally;
 * callers convert to an uncertified entry.
 */
async function readDescendantClosures(
  rootRef: string,
  token: string,
  fetchFn: ClosureFetch,
): Promise<string[]> {
  const closedAt: string[] = [];
  const seen = new Set<string>([rootRef]);
  const queue: string[] = [rootRef];
  while (queue.length > 0) {
    const ref = queue.shift() as string;
    const match = ISSUE_REF.exec(ref);
    if (!match) throw new Error(`invalid issue ref: ${ref}`);
    const [, repo, numberText] = match;
    const [owner, name] = (repo as string).split("/");
    let after: string | null = null;
    const cursors = new Set<string>();
    let expectedTotal: number | undefined;
    let seenHere = 0;
    for (;;) {
      const response = await fetchFn("https://api.github.com/graphql", {
        method: "POST",
        headers: {
          Authorization: `Bearer ${token}`,
          "Content-Type": "application/json",
          "User-Agent": "pm-aggregator-cost-anomaly-closure-census",
        },
        body: JSON.stringify({
          query: SUBISSUES_QUERY,
          variables: { owner, name, number: Number(numberText), after },
        }),
        signal: AbortSignal.timeout(20_000),
      });
      if (!response.ok) throw new Error(`github GraphQL HTTP ${response.status} reading ${ref}`);
      const json = (await response.json()) as SubissuePage;
      if (json.errors) throw new Error(`github GraphQL returned errors reading ${ref}`);
      const connection = json.data?.repository?.issue?.subIssues;
      if (
        !connection?.pageInfo ||
        typeof connection.pageInfo.hasNextPage !== "boolean" ||
        !Number.isSafeInteger(connection.totalCount) ||
        (connection.totalCount as number) < 0 ||
        !Array.isArray(connection.nodes)
      )
        throw new Error(`github GraphQL omitted sub-issue connection for ${ref}`);
      if (expectedTotal === undefined) expectedTotal = connection.totalCount;
      else if (expectedTotal !== connection.totalCount)
        throw new Error(`sub-issue total changed mid-read for ${ref}`);
      for (const node of connection.nodes) {
        if (
          !node ||
          !Number.isSafeInteger(node.number) ||
          (node.number as number) < 1 ||
          typeof node.repository?.nameWithOwner !== "string" ||
          !ISSUE_REF.test(`${node.repository.nameWithOwner}#${node.number}`)
        )
          throw new Error(`malformed sub-issue node under ${ref}`);
        seenHere += 1;
        const childRef = `${node.repository.nameWithOwner}#${node.number}`;
        if (node.state === "CLOSED") {
          if (typeof node.closedAt !== "string" || !Number.isFinite(Date.parse(node.closedAt)))
            throw new Error(`closed sub-issue ${childRef} without a parseable closedAt`);
          closedAt.push(node.closedAt);
        } else if (node.state !== "OPEN") {
          throw new Error(`sub-issue ${childRef} with unknown state ${String(node.state)}`);
        }
        if (!seen.has(childRef)) {
          seen.add(childRef);
          queue.push(childRef);
        }
      }
      if (!connection.pageInfo.hasNextPage) break;
      const cursor = connection.pageInfo.endCursor;
      if (typeof cursor !== "string" || cursor.length === 0 || cursors.has(cursor))
        throw new Error(`sub-issue pagination cursor loop for ${ref}`);
      cursors.add(cursor);
      after = cursor;
    }
    if (seenHere !== expectedTotal)
      throw new Error(`sub-issue count mismatch for ${ref}: read ${seenHere}, total ${expectedTotal}`);
  }
  return closedAt;
}

/**
 * Closure census entries for one window's scopes. Epic scopes named
 * `owner/repo#n` are read from GitHub; every other scope (project,
 * unattributed, unparseable) is uncertified — the read that could
 * certify it does not exist yet, and an uncertified zero must never
 * be presented as a complete one.
 */
export async function readClosureCensus(
  scopes: readonly ClosureScope[],
  window: CensusWindow,
  deps: { token: string | null; fetchFn?: ClosureFetch },
): Promise<ClosureCensusEntry[]> {
  const fetchFn = deps.fetchFn ?? fetch;
  const entries: ClosureCensusEntry[] = [];
  for (const scope of scopes) {
    let observation: ClosureObservation = { ...scope, closedAt: [] };
    let complete = false;
    if (scope.scopeKind === "epic" && ISSUE_REF.test(scope.scopeId) && deps.token) {
      try {
        observation = {
          ...scope,
          closedAt: await readDescendantClosures(scope.scopeId, deps.token, fetchFn),
        };
        complete = true;
      } catch {
        observation = { ...scope, closedAt: [] };
        complete = false;
      }
    }
    entries.push(...closureCensus([observation], window, complete));
  }
  return entries.sort(
    (a, b) => a.scopeKind.localeCompare(b.scopeKind) || a.scopeId.localeCompare(b.scopeId),
  );
}

/**
 * The production closure read, or undefined when no GitHub token is
 * configured — undefined keeps spend ingestion recording no closure
 * entries at all (the pre-existing dormant state), rather than
 * recording uncertified zeros every tick.
 */
export function productionClosureRead(
  env: NodeJS.ProcessEnv,
  fetchFn?: ClosureFetch,
): ClosureRead | undefined {
  const token = env.PM_AGG_GITHUB_TOKEN?.trim() || env.GITHUB_TOKEN?.trim() || null;
  if (!token) return undefined;
  return (scopes, window) => readClosureCensus(scopes, window, { token, fetchFn });
}
