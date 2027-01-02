// Consent catalog + selection model for the mcpx authorize page (#36387).
//
// Drew's rule: consent must match tools. The page shows exactly what
// will be granted — grouped by namespace, with counts and expandable
// per-tool checkboxes — a choosable consent level (read-only /
// standard / full), and tool selection finer than a full namespace.
// The minted token's capabilities are exactly the ticked tools (plus
// any explicitly ticked wildcard/extra capability rows), and its
// scopes are exactly the scopes those tools require. No hidden
// narrowing, no scope-implies-tools legacy surprise: capabilities are
// never left empty while scopes are granted, so tools/list filtering
// (scope AND capability) returns precisely the consented set.
//
// Exact pairs (Launchpad catalog search, ID nav) are ordinary rows in
// this list; ticking one grants scope+tool together by construction.

import { AI_TOOL_DEFINITIONS, AI_TOOL_REQUIRED_SCOPES } from "./ai-mcp";
import { ATLAS_TOOL_DEFINITIONS, ATLAS_TOOL_REQUIRED_SCOPES } from "./atlas-mcp";
import { CF_TOOL_DEFINITIONS, CF_TOOL_REQUIRED_SCOPES } from "./cf-mcp";
import { capabilityCovers, parseScopeSet } from "./filter";
import { FLEET_TOOL_REQUIRED_SCOPES } from "./fleet-mcp";
import { FLEET_TOOL_DESCRIPTIONS } from "./fleet-tool-descriptions";
import { GIT_REPLICA_TOOL_DEFINITIONS, GIT_REPLICA_TOOL_REQUIRED_SCOPES } from "./git-replica-mcp";
import { ID_NAV_TOOL, ID_TOOL_DEFINITIONS, ID_TOOL_REQUIRED_SCOPES } from "./id-mcp";
import { LAUNCHPAD_CATALOG_TOOL, LAUNCHPAD_TOOL_DEFINITIONS, LAUNCHPAD_TOOL_REQUIRED_SCOPES } from "./launchpad-mcp";
import { PM_TOOL_DEFINITIONS, PM_TOOL_REQUIRED_SCOPES } from "./pm-mcp";
import { TURSO_TOOL_DEFINITIONS, TURSO_TOOL_REQUIRED_SCOPES } from "./turso-mcp";
import type { AdapterToolDefinition } from "./upstream-registry";

export type ConsentLevel = "readonly" | "standard" | "full";

export const CONSENT_LEVELS: ReadonlyArray<{
  id: ConsentLevel;
  label: string;
  definition: string;
}> = [
  {
    id: "readonly",
    label: "Read-only",
    definition: "Only tools that look things up and change nothing.",
  },
  {
    id: "standard",
    label: "Standard",
    definition:
      "Read-only tools plus everyday write tools. Excludes merging, deploying, running commands on hosts, writing secrets, and admin tools.",
  },
  {
    id: "full",
    label: "Full",
    definition: "Every tool the requested scopes cover, including merge, deploy, host commands, secrets, and admin.",
  },
];

export interface ConsentTool {
  /** Exact tool name; also the capability granted when ticked. */
  name: string;
  namespace: string;
  requiredScope: string;
  readOnly: boolean;
  /** Lowest consent level that pre-ticks this tool. */
  level: ConsentLevel;
  description: string;
  /** Plain-words label for special rows (exact pairs, bridge discovery). */
  plainLabel?: string;
}

const READ_SCOPES = new Set([
  "fleet:read",
  "hosts:read",
  "pools:read",
  "agents:read",
  "git:replica:read",
  "atlas:read",
  "cf:read",
  "turso:read",
  "launchpad:catalog:read",
  "launchpad:read",
  "id:nav:read",
  "id:read",
  "pm:read",
]);

// Scopes whose tools only the Full level pre-ticks: irreversible,
// privileged, or host-affecting actions.
const FULL_ONLY_SCOPES = new Set([
  "fleet:queue:admin",
  "fleet:pr:merge",
  "fleet:secrets:write",
  "fleet:oidc:admin",
  "fleet:github:admin",
  "fleet:dispatch",
  "fleet:deploy",
  "fleet:cert",
  "fleet:remote",
  "hosts:exec",
  "hosts:admin",
  "agents:run",
  "atlas:admin",
  "ai:admin",
]);

function levelFor(requiredScope: string, readOnly: boolean): ConsentLevel {
  if (FULL_ONLY_SCOPES.has(requiredScope)) return "full";
  if (readOnly) return "readonly";
  return "standard";
}

function namespaceOf(name: string): string {
  if (name.startsWith("git.replica.")) return "git.replica";
  const dot = name.indexOf(".");
  return dot >= 0 ? name.slice(0, dot) : name;
}

const PLAIN_LABELS: Record<string, string> = {
  [LAUNCHPAD_CATALOG_TOOL]: "Search the Launchpad app catalog as you",
  [ID_NAV_TOOL]: "Navigate the ID graph as you",
};

function adapterTools(
  definitions: ReadonlyArray<AdapterToolDefinition>,
  requiredScopes: Readonly<Record<string, string>>,
): ConsentTool[] {
  return definitions
    .filter((def) => Object.hasOwn(requiredScopes, def.name))
    .map((def) => {
      const requiredScope = requiredScopes[def.name]!;
      return {
        name: def.name,
        namespace: namespaceOf(def.name),
        requiredScope,
        readOnly: def.readOnly,
        level: levelFor(requiredScope, def.readOnly),
        description: def.description,
        ...(PLAIN_LABELS[def.name] ? { plainLabel: PLAIN_LABELS[def.name] } : {}),
      };
    });
}

function fleetTools(): ConsentTool[] {
  return Object.entries(FLEET_TOOL_REQUIRED_SCOPES).map(([name, requiredScope]) => {
    const readOnly = READ_SCOPES.has(requiredScope);
    return {
      name,
      namespace: namespaceOf(name),
      requiredScope,
      readOnly,
      level: levelFor(requiredScope, readOnly),
      description: FLEET_TOOL_DESCRIPTIONS[name] ?? "",
    };
  });
}

/** Bridge discovery pseudo-tool: capability `mcpx:discovery`, scope `mcpx`. */
export const BRIDGE_DISCOVERY_TOOL: ConsentTool = {
  name: "mcpx:discovery",
  namespace: "mcpx",
  requiredScope: "mcpx",
  readOnly: true,
  level: "readonly",
  description: "The 4 bridge discovery tools (list namespaces, catalog, types, search).",
  plainLabel: "Bridge discovery (find tools, call none)",
};

/** Every tool consent can grant, from the same definitions filtering uses. */
export const CONSENT_CATALOG: readonly ConsentTool[] = [
  BRIDGE_DISCOVERY_TOOL,
  ...fleetTools(),
  ...adapterTools(GIT_REPLICA_TOOL_DEFINITIONS, GIT_REPLICA_TOOL_REQUIRED_SCOPES),
  ...adapterTools(ATLAS_TOOL_DEFINITIONS, ATLAS_TOOL_REQUIRED_SCOPES),
  ...adapterTools(CF_TOOL_DEFINITIONS, CF_TOOL_REQUIRED_SCOPES),
  ...adapterTools(TURSO_TOOL_DEFINITIONS, TURSO_TOOL_REQUIRED_SCOPES),
  ...adapterTools(LAUNCHPAD_TOOL_DEFINITIONS, LAUNCHPAD_TOOL_REQUIRED_SCOPES),
  ...adapterTools(ID_TOOL_DEFINITIONS, ID_TOOL_REQUIRED_SCOPES),
  ...adapterTools(PM_TOOL_DEFINITIONS, PM_TOOL_REQUIRED_SCOPES),
  ...adapterTools(AI_TOOL_DEFINITIONS, AI_TOOL_REQUIRED_SCOPES),
];

const CATALOG_BY_NAME = new Map(CONSENT_CATALOG.map((tool) => [tool.name, tool]));

export interface ConsentOffer {
  /** Tools the owner may tick: covered by requested scopes or capabilities. */
  tools: ConsentTool[];
  /** Catalog tools the request does not cover; shown, never grantable here. */
  notOffered: ConsentTool[];
  /** Requested capabilities that are not exact catalog tools (wildcards etc.). */
  extraCapabilities: string[];
  /** Requested scopes no catalog tool requires (tenant scopes, orphans). */
  orphanScopes: string[];
}

/**
 * What a request offers on the consent page. A tool is offered when
 * its required scope was requested, or a requested capability covers
 * it (exact-pair completion generalized: ticking it grants both
 * halves). Nothing outside the request is ever offered, so consent
 * can only narrow or complete the request, never widen it.
 */
export function consentOffer(scope: string, capabilities: readonly string[]): ConsentOffer {
  const scopes = parseScopeSet(scope);
  const tools = CONSENT_CATALOG.filter(
    (tool) => scopes.has(tool.requiredScope) || capabilities.some((cap) => capabilityCovers(cap, tool.name)),
  );
  const offeredNames = new Set(tools.map((tool) => tool.name));
  const notOffered = CONSENT_CATALOG.filter((tool) => !offeredNames.has(tool.name));
  const extraCapabilities = capabilities.filter((cap) => !CATALOG_BY_NAME.has(cap));
  const toolScopes = new Set(CONSENT_CATALOG.map((tool) => tool.requiredScope));
  const orphanScopes = [...scopes].filter((s) => !toolScopes.has(s));
  return { tools, notOffered, extraCapabilities, orphanScopes };
}

const LEVEL_RANK: Record<ConsentLevel, number> = { readonly: 0, standard: 1, full: 2 };

/** Tools pre-ticked at a consent level. */
export function defaultSelection(offer: ConsentOffer, level: ConsentLevel): Set<string> {
  return new Set(offer.tools.filter((tool) => LEVEL_RANK[tool.level] <= LEVEL_RANK[level]).map((tool) => tool.name));
}

export interface ConsentSelection {
  /** Ticked exact tool names (validated against the offer). */
  tools: readonly string[];
  /** Ticked extra capabilities (validated against the request). */
  extraCapabilities: readonly string[];
  /** Ticked orphan scopes (validated against the request). */
  orphanScopes: readonly string[];
}

/**
 * The grant a selection mints: capabilities are exactly the ticked
 * tools plus ticked extras; scopes are exactly the scopes those
 * tools require plus ticked orphan scopes. Consent and tools/list
 * therefore agree 1:1.
 */
export function grantFromSelection(
  offer: ConsentOffer,
  selection: ConsentSelection,
): { scope: string; capabilities: string[] } {
  const offered = new Map(offer.tools.map((tool) => [tool.name, tool]));
  const tools = [...new Set(selection.tools)].filter((name) => offered.has(name));
  const capabilities = [
    ...tools,
    ...[...new Set(selection.extraCapabilities)].filter((cap) => offer.extraCapabilities.includes(cap)),
  ];
  const scopes = new Set<string>();
  for (const name of tools) scopes.add(offered.get(name)!.requiredScope);
  for (const scope of selection.orphanScopes) {
    if (offer.orphanScopes.includes(scope)) scopes.add(scope);
  }
  return { scope: [...scopes].join(" "), capabilities };
}

function escapeHtml(text: string): string {
  return text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

const NAMESPACE_LABELS: Record<string, string> = {
  mcpx: "Bridge discovery",
  fleet: "Fleet (repos, issues, PRs, queue)",
  host: "Hosts (machines)",
  pool: "Host pools",
  agent: "Coding agents",
  "git.replica": "Git replica (read-only)",
  atlas: "Atlas search",
  cf: "Cloudflare",
  turso: "Turso / databases",
  launchpad: "Launchpad",
  id: "ID graph",
  pm: "PM (read-only)",
  ai: "AI router (rerank, embed, decisions)",
};

/**
 * The consent form section: level choice, then per-namespace groups
 * with counts and expandable per-tool checkboxes. Pre-ticked at the
 * Standard level; Apply level re-renders server-side (no inline
 * script; the checkboxes are the source of truth the server reads).
 */
export function renderConsentHtml(offer: ConsentOffer, defaultLevel: ConsentLevel = "standard"): string {
  const preselected = defaultSelection(offer, defaultLevel);
  const levelHtml = CONSENT_LEVELS.map(
    (level) =>
      `<p><label><input type="radio" name="consent_level" value="${level.id}"${level.id === defaultLevel ? " checked" : ""}> ` +
      `<strong>${level.label}</strong> — ${escapeHtml(level.definition)}</label></p>`,
  ).join("");

  const groups = new Map<string, ConsentTool[]>();
  for (const tool of offer.tools) {
    const group = groups.get(tool.namespace) ?? [];
    group.push(tool);
    groups.set(tool.namespace, group);
  }
  const groupHtml = [...groups.entries()]
    .map(([namespace, tools]) => {
      const ticked = tools.filter((tool) => preselected.has(tool.name)).length;
      const rows = tools
        .map((tool) => {
          const label = tool.plainLabel ? `<strong>${escapeHtml(tool.plainLabel)}</strong> ` : "";
          const desc = tool.description ? ` <span style="color: #475569;">${escapeHtml(tool.description)}</span>` : "";
          return (
            `<p style="margin: 0.25rem 0 0.25rem 1.5rem;"><label>` +
            `<input type="checkbox" name="consent_tool" value="${escapeHtml(tool.name)}" data-level="${tool.level}"${preselected.has(tool.name) ? " checked" : ""}> ` +
            `${label}<code>${escapeHtml(tool.name)}</code> ` +
            `<span style="color: #475569;">(${tool.readOnly ? "read-only" : "can change things"}; scope <code>${escapeHtml(tool.requiredScope)}</code>)</span>${desc}` +
            `</label></p>`
          );
        })
        .join("");
      return (
        `<details${tools.length <= 8 ? " open" : ""}><summary><strong>${escapeHtml(NAMESPACE_LABELS[namespace] ?? namespace)}</strong> ` +
        `— ${ticked} of ${tools.length} tools ticked</summary>${rows}</details>`
      );
    })
    .join("");

  const extraHtml =
    offer.extraCapabilities.length > 0
      ? `<h2>Wildcard capabilities the client asked for</h2>` +
        offer.extraCapabilities
          .map(
            (cap) =>
              `<p><label><input type="checkbox" name="consent_cap" value="${escapeHtml(cap)}" checked> ` +
              `<code>${escapeHtml(cap)}</code> <span style="color: #9a3412;">(covers more than the ticked tools above, including future tools; untick to grant only the ticked tools)</span></label></p>`,
          )
          .join("")
      : "";

  const orphanHtml =
    offer.orphanScopes.length > 0
      ? `<h2>Scopes with no tools</h2>` +
        offer.orphanScopes
          .map(
            (scope) =>
              `<p><label><input type="checkbox" name="consent_scope" value="${escapeHtml(scope)}" checked> ` +
              `<code>${escapeHtml(scope)}</code> <span style="color: #475569;">(no catalog tools; may gate other doors)</span></label></p>`,
          )
          .join("")
      : "";

  // Tools the client never asked for are named, not silently omitted:
  // "Full" means every tool the requested scopes cover, and the owner
  // must be able to see what that leaves out (e.g. atlas when the
  // client did not request atlas:read / atlas:admin).
  const notOfferedGroups = new Map<string, ConsentTool[]>();
  for (const tool of offer.notOffered) {
    const group = notOfferedGroups.get(tool.namespace) ?? [];
    group.push(tool);
    notOfferedGroups.set(tool.namespace, group);
  }
  const notOfferedHtml =
    offer.notOffered.length > 0
      ? `<h2>Not included — this client didn't ask for these</h2>` +
        `<p>These tools can't be granted on this page because the client ` +
        `didn't request the scopes they need. No consent level, including ` +
        `Full, includes them. To include them, the client must connect ` +
        `again asking for those scopes.</p>` +
        [...notOfferedGroups.entries()]
          .map(([namespace, tools]) => {
            const missingScopes = [...new Set(tools.map((tool) => tool.requiredScope))];
            return (
              `<p style="margin: 0.25rem 0 0.25rem 1.5rem;"><strong>${escapeHtml(NAMESPACE_LABELS[namespace] ?? namespace)}</strong> ` +
              `<span style="color: #475569;">— ${tools.length} tool${tools.length === 1 ? "" : "s"} not included; ` +
              `missing scope${missingScopes.length === 1 ? "" : "s"} ` +
              `${missingScopes.map((s) => `<code>${escapeHtml(s)}</code>`).join(", ")}</span></p>`
            );
          })
          .join("")
      : "";

  const applyButton = `<p><button type="submit" name="decision" value="apply_level" style="padding: 0.5rem 1.25rem;">Apply level (re-ticks the tools below)</button></p>`;

  return (
    `<input type="hidden" name="consent_v" value="2">` +
    `<input type="hidden" name="consent_applied_level" value="${defaultLevel}">` +
    `<h2>Choose what this client can do</h2>` +
    `<p>What you tick is exactly what the client gets — the tool list it sees ` +
    `will match this page. Unticking a tool removes exactly that tool. ` +
    `Choosing a different level and pressing Approve applies that level; ` +
    `press Apply level first if you want to adjust individual ticks after.</p>` +
    `<fieldset><legend><strong>Consent level</strong> (pre-ticks the tools below; adjust any tick after)</legend>${levelHtml}</fieldset>` +
    applyButton +
    groupHtml +
    extraHtml +
    orphanHtml +
    notOfferedHtml +
    applyButton
  );
}
