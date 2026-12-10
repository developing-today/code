/**
 * Per-agent query ceilings for the MCP surface (#8625 slice:
 * ceilings; corpus scoping landed as #16880).
 *
 * AGENT_POLICY is an optional JSON object mapping stable agent ids
 * (the same ids AGENT_TOKENS in mcp_auth.ts authenticates) to a
 * per-agent ceiling:
 *
 *   {"openclaw": {"ceiling": "shareable"}, "muse-lane": {"ceiling": "personal"}}
 *
 * The ceiling names the most sensitive tier the agent may receive.
 * Only ceilings at or below this surface's pin (space.ts CEILING,
 * `personal`) are accepted: a policy naming anything higher is
 * malformed and fails closed, because the service would clamp it
 * back to the pin and the verification in service.ts would then
 * refuse every answer. An agent with no entry defaults to the pin.
 *
 * An entry may also carry `corpora`: the corpus allowlist the
 * agent's searches are scoped to, enforced inside the search
 * service's branch queries (#16880 — at shard selection,
 * pre-ranking, from the `source_unit` each promoted shard's
 * manifest records):
 *
 *   {"muse-lane": {"ceiling": "personal", "corpora": ["agent-memory"]}}
 *
 * The allowlist is a non-empty array of corpus ids; anything else
 * (non-array, empty array, a malformed id) is malformed config
 * and fails closed, like a bad ceiling. An agent with no
 * `corpora` is unscoped. The scope travels with the request (key
 * material, DO body, service call) and the service's reported
 * `effective_corpora` is verified before an answer is served or
 * cached, exactly like the ceiling.
 */
import { CEILING, ceilingFromName, isCorpusId, normalizeCorpora, type Ceiling } from "./space";

export interface AgentPolicy {
  ceiling: Ceiling;
  /** The agent's corpus allowlist (#16880), canonical form.
   * Absent = unscoped. */
  corpora?: readonly string[];
}

export type AgentPolicyTable = Record<string, AgentPolicy>;

/** Ceilings this surface may serve, in increasing sensitivity. */
const POLICY_CEILINGS: readonly Ceiling[] = ["shareable", "personal"];

const AGENT_ID = /^[A-Za-z0-9._:-]{1,128}$/;

/** Parse and validate the policy table; malformed config fails closed. */
export function parseAgentPolicy(raw: string): AgentPolicyTable | null {
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) return null;
  const table: AgentPolicyTable = {};
  for (const [agentId, policy] of Object.entries(value as Record<string, unknown>)) {
    if (!AGENT_ID.test(agentId) || agentId === "__proto__") return null;
    if (typeof policy !== "object" || policy === null || Array.isArray(policy)) return null;
    const { ceiling, corpora } = policy as { ceiling?: unknown; corpora?: unknown };
    const parsedCeiling = ceilingFromName(ceiling);
    if (!parsedCeiling || !POLICY_CEILINGS.includes(parsedCeiling)) return null;
    const entry: AgentPolicy = { ceiling: parsedCeiling };
    if (corpora !== undefined) {
      // Fail closed on a malformed allowlist: not an array, an
      // empty array (a scope naming nothing is a config error,
      // not a lockdown — the parse failing closes the surface,
      // per this module's rule), or any entry that is not a
      // well-formed corpus id.
      if (!Array.isArray(corpora) || corpora.length === 0 || corpora.length > 64) return null;
      if (!corpora.every((c) => isCorpusId(c))) return null;
      entry.corpora = normalizeCorpora(corpora as string[]);
    }
    table[agentId] = entry;
  }
  return table;
}

/**
 * The ceiling one query runs under: the agent's policy ceiling, or
 * the surface pin when the agent has no entry. The ceiling travels
 * with the request (key material, DO body, service call) so the
 * branch queries enforce it and the cache can never serve a result
 * computed above it.
 */
export function ceilingForAgent(table: AgentPolicyTable, agentId: string): Ceiling {
  return table[agentId]?.ceiling ?? CEILING;
}

/**
 * The corpus scope one query runs under: the agent's policy
 * allowlist, or undefined when the agent has none (unscoped —
 * the pre-#16880 behavior). Like the ceiling, the scope travels
 * with the request so the branch queries enforce it and the
 * cache can never serve across scopes.
 */
export function corporaForAgent(table: AgentPolicyTable, agentId: string): readonly string[] | undefined {
  return table[agentId]?.corpora;
}
