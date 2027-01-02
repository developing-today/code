import { describe, expect, it } from "vitest";
import {
  CONSENT_CATALOG,
  consentOffer,
  defaultSelection,
  grantFromSelection,
  renderConsentHtml,
  type ConsentLevel,
} from "../src/consent";
import { capabilityCovers, parseScopeSet } from "../src/filter";
import { isFleetToolPermitted } from "../src/fleet-mcp";
import type { TokenRecord } from "../src/oauth";
import { ALL_CANONICAL_SCOPES } from "../src/upstream-registry";

// #36387: consent must match tools. Oracle: for any selection, the
// tools a token can see/call (required scope granted AND capability
// covers the tool — the tools/list + dispatch rule) are exactly the
// ticked tools, no more and no fewer.

const ALL_SCOPES = ALL_CANONICAL_SCOPES.join(" ");

function tokenFor(scope: string, capabilities: string[]): TokenRecord {
  return {
    client_id: "consent-test",
    agent_id: "agt_consent",
    seat: "consent-test",
    resource: "https://mcpx.security.cab/mcp",
    scope,
    repos: [],
    installations: [],
    capabilities,
    family_id: "fam_consent",
    issued_at: 0,
    expires_at: Number.MAX_SAFE_INTEGER,
  };
}

/** Tools visible under the grant, by the same rule filtering applies. */
function visibleTools(scope: string, capabilities: string[]): Set<string> {
  const scopes = parseScopeSet(scope);
  const token = tokenFor(scope, capabilities);
  const visible = new Set<string>();
  for (const tool of CONSENT_CATALOG) {
    if (
      tool.namespace === "fleet" ||
      tool.namespace === "host" ||
      tool.namespace === "pool" ||
      tool.namespace === "agent"
    ) {
      if (isFleetToolPermitted(token, tool.name)) visible.add(tool.name);
    } else if (
      scopes.has(tool.requiredScope) &&
      capabilities.length > 0 &&
      capabilities.some((cap) => capabilityCovers(cap, tool.name))
    ) {
      visible.add(tool.name);
    }
  }
  return visible;
}

describe("consent catalog", () => {
  it("covers every canonical scope's tools and both exact pairs as ordinary rows", () => {
    const names = new Set(CONSENT_CATALOG.map((t) => t.name));
    expect(names.has("launchpad.catalog.search")).toBe(true);
    expect(names.has("id.nav")).toBe(true);
    expect(names.size).toBe(CONSENT_CATALOG.length);
    expect(CONSENT_CATALOG.length).toBeGreaterThan(240);
  });

  it("offers only what the request covers — consent never widens", () => {
    const offer = consentOffer("mcpx cf:read", []);
    expect(offer.tools.every((t) => t.requiredScope === "mcpx" || t.requiredScope === "cf:read")).toBe(true);
    expect(offer.tools.length).toBeGreaterThan(1);
    // A capability alone offers its tool (pair completion generalized).
    const pairOffer = consentOffer("mcpx", ["launchpad.catalog.search"]);
    expect(pairOffer.tools.map((t) => t.name)).toContain("launchpad.catalog.search");
    expect(pairOffer.extraCapabilities).toEqual([]);
  });
});

describe("consent selection equals tools/list", () => {
  const offer = consentOffer(ALL_SCOPES, []);

  for (const level of ["readonly", "standard", "full"] as ConsentLevel[]) {
    it(`${level} level: grant shows exactly the pre-ticked tools`, () => {
      const selected = defaultSelection(offer, level);
      const grant = grantFromSelection(offer, { tools: [...selected], extraCapabilities: [], orphanScopes: [] });
      expect(visibleTools(grant.scope, grant.capabilities)).toEqual(selected);
      // Capabilities are never empty while scopes are granted: no
      // scope-implies-tools legacy surprise.
      expect(grant.capabilities.length).toBe(selected.size);
    });
  }

  it("levels nest: readonly < standard < full, full is everything offered", () => {
    const readonly = defaultSelection(offer, "readonly");
    const standard = defaultSelection(offer, "standard");
    const full = defaultSelection(offer, "full");
    expect([...readonly].every((t) => standard.has(t))).toBe(true);
    expect([...standard].every((t) => full.has(t))).toBe(true);
    expect(full.size).toBe(offer.tools.length);
    expect(readonly.size).toBeLessThan(standard.size);
    expect(standard.size).toBeLessThan(full.size);
    // Dangerous tools are full-only.
    expect(standard.has("host.exec")).toBe(false);
    expect(full.has("host.exec")).toBe(true);
  });

  it("single-tool selection grants exactly that tool, less than a namespace", () => {
    const grant = grantFromSelection(offer, {
      tools: ["cf.zones.list"],
      extraCapabilities: [],
      orphanScopes: [],
    });
    expect(visibleTools(grant.scope, grant.capabilities)).toEqual(new Set(["cf.zones.list"]));
    expect(grant.scope).toBe("cf:read");
  });

  it("exact pairs only: both pair tools, nothing else", () => {
    const grant = grantFromSelection(offer, {
      tools: ["launchpad.catalog.search", "id.nav"],
      extraCapabilities: [],
      orphanScopes: [],
    });
    expect(visibleTools(grant.scope, grant.capabilities)).toEqual(new Set(["launchpad.catalog.search", "id.nav"]));
    expect(parseScopeSet(grant.scope)).toEqual(new Set(["launchpad:catalog:read", "id:nav:read"]));
  });

  it("unticking removes exactly that tool; forged selections are dropped", () => {
    const selected = defaultSelection(offer, "standard");
    selected.delete("pm.search");
    const grant = grantFromSelection(offer, {
      tools: [...selected, "host.exec", "not.a.tool"],
      extraCapabilities: ["fleet.*"],
      orphanScopes: ["tenant:evil"],
    });
    // host.exec was offered (full level) but not ticked at standard;
    // it is in the posted list here, so it IS granted — the checkbox
    // is the choice. Forged extras/orphans not in the request drop.
    expect(grant.capabilities).not.toContain("fleet.*");
    expect(grant.scope).not.toContain("tenant:evil");
    expect(visibleTools(grant.scope, grant.capabilities).has("pm.search")).toBe(false);
  });

  it("empty selection grants nothing", () => {
    const grant = grantFromSelection(offer, { tools: [], extraCapabilities: [], orphanScopes: [] });
    expect(grant).toEqual({ scope: "", capabilities: [] });
    expect(visibleTools(grant.scope, grant.capabilities).size).toBe(0);
  });
});

describe("level completeness per namespace", () => {
  it("full pre-ticks every offered tool in every namespace, atlas included", () => {
    const offer = consentOffer(ALL_SCOPES, []);
    const full = defaultSelection(offer, "full");
    const namespaces = new Set(offer.tools.map((t) => t.namespace));
    expect(namespaces.has("atlas")).toBe(true);
    for (const namespace of namespaces) {
      const offered = offer.tools.filter((t) => t.namespace === namespace);
      const ticked = offered.filter((t) => full.has(t.name));
      expect(ticked.length, `namespace ${namespace}`).toBe(offered.length);
    }
    // The reported case: atlas admin tools are full-only, so Standard
    // leaves them unchecked and Full must check every one.
    const atlasTools = offer.tools.filter((t) => t.namespace === "atlas");
    expect(atlasTools.length).toBeGreaterThan(1);
    const standard = defaultSelection(offer, "standard");
    expect(atlasTools.some((t) => !standard.has(t.name))).toBe(true);
    expect(atlasTools.every((t) => full.has(t.name))).toBe(true);
    const html = renderConsentHtml(offer, "full");
    for (const tool of atlasTools) {
      expect(html).toMatch(new RegExp(`value="${tool.name.replaceAll(".", "\\.")}"[^>]*checked`));
    }
    expect(html).toContain(`Atlas search</strong> — ${atlasTools.length} of ${atlasTools.length} tools ticked`);
  });

  it("unrequested namespaces are named as not included, with missing scopes", () => {
    const offer = consentOffer("mcpx cf:read", []);
    expect(offer.tools.some((t) => t.namespace === "atlas")).toBe(false);
    expect(offer.notOffered.some((t) => t.namespace === "atlas")).toBe(true);
    const html = renderConsentHtml(offer, "full");
    expect(html).toContain("Not included — this client didn't ask for these");
    expect(html).toContain("Atlas search");
    expect(html).toContain("<code>atlas:read</code>");
    expect(html).toContain("<code>atlas:admin</code>");
    expect(html).toContain("No consent level, including Full, includes them");
    // Full still checks everything that was offered.
    const full = defaultSelection(offer, "full");
    expect(full.size).toBe(offer.tools.length);
  });
});

describe("consent page render", () => {
  it("shows levels with definitions, grouped counts, and per-tool checkboxes", () => {
    const html = renderConsentHtml(consentOffer(ALL_SCOPES, []));
    expect(html).toContain('name="consent_v" value="2"');
    expect(html).toContain("Read-only");
    expect(html).toContain("Standard");
    expect(html).toContain("Full");
    expect(html).toContain("tools ticked");
    expect(html).toContain('name="consent_tool" value="launchpad.catalog.search"');
    expect(html).toContain("Search the Launchpad app catalog as you");
    expect(html).toContain('name="consent_tool" value="id.nav"');
    // Standard pre-ticks: a read tool checked, host.exec not.
    expect(html).toMatch(/value="cf\.zones\.list"[^>]*checked/);
    expect(html).not.toMatch(/value="host\.exec"[^>]*checked/);
  });
});
