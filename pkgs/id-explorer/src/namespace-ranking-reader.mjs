// Private client of #32463. Never forward the decision, query, identities,
// cookies or referrer to the public vector endpoint.
import { readBoundedText } from "./bounded-body.mjs";
import { RANK_SIGNALS } from "./namespace-ranking.mjs";
import { stableId } from "./namespace-registry.mjs";
import { verifyPublishedWeights, weightsPath } from "./namespace-weights.mjs";

const graph = value => typeof value === "string" && stableId.test(value);
function check(ok) {
  if (!ok) throw Error("Unable to verify ranking");
}

export async function fetchPublishedWeights(origin, version, kind, { signal, fetcher = fetch } = {}) {
  check(new URL(origin).origin === origin && origin.startsWith("https://") && graph(version) && kind !== undefined);
  const url = origin + weightsPath + version;
  const response = await fetcher(new Request(url, {
    credentials: "omit", redirect: "error", referrerPolicy: "no-referrer", signal,
  }));
  check(response.status === 200 && !response.redirected && (!response.url || response.url === url) &&
    response.headers.get("content-type")?.split(";")[0] === "application/json");
  const text = await readBoundedText(response, 4096);
  signal?.throwIfAborted();
  return verifyPublishedWeights(text, version, kind);
}

function ordered(a, b) {
  if (a.score !== b.score) return a.score > b.score;
  for (const key of ["home", "namespace", "binding", "target"]) {
    if (a[key] !== b[key]) return a[key] < b[key];
  }
  return false;
}

// Check the arithmetic recorded by the private host. The public document
// cannot attest the reader's relationships, admission decisions or custody.
export async function verifyRanking(origin, query, decision, options) {
  const { kind = null, signature = null } = query;
  const { winner, ranked, trace } = structuredClone(decision);
  check(trace.schema === "id.namespace.ranking/v1" && trace.explicit === false &&
    trace.pin === false && graph(trace.policy) && Array.isArray(ranked) && ranked.length <= 1000);
  const first = ranked[0] ?? null;
  const canonical = trace.via === "server-canonical";
  check((first ? canonical || trace.via === "ranked" : trace.via === "missing") &&
    JSON.stringify(first) === JSON.stringify(winner) && trace.winner === (first?.binding ?? null) &&
    trace.target === (first?.target ?? null));
  const document = await fetchPublishedWeights(origin, trace.weights, kind, options);
  const seen = new Set();
  for (const [index, row] of ranked.entries()) {
    check(graph(row.binding) && graph(row.target) && graph(row.namespace) && typeof row.home === "string" &&
      /^[a-f0-9]{64}$/.test(row.home) && !seen.has(row.binding) && Array.isArray(row.contributions) &&
      (kind === null || row.kind === kind) && (signature === null || row.signature === signature));
    seen.add(row.binding);
    if (canonical && index === 0) {
      check(row.score === 0 && !row.contributions.length);
      continue;
    }
    check(row.contributions.length === RANK_SIGNALS.length);
    let score = 0;
    for (const [i, entry] of row.contributions.entries()) {
      const { signal, weight, value, points } = entry;
      check(signal === RANK_SIGNALS[i] && weight === document.values[signal] &&
        (value === null || (Number.isInteger(value) && value >= 0 && value <= 1000)) &&
        points === (value ?? 0) * weight);
      score += points;
    }
    check(score === row.score && (index <= (canonical ? 1 : 0) || ordered(ranked[index - 1], row)));
  }
  const tied = !canonical && ranked.length > 1 && ranked[0].score === ranked[1].score;
  check(trace.tied === tied && trace.tieBreak === (tied ? "ascii-home-namespace-binding-target" : null));
  return { winner, ranked, trace, document };
}
