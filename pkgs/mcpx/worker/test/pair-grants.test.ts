import { describe, expect, it } from "vitest";
import {
  EXACT_GRANT_PAIRS,
  completeExactGrantPairs,
  exactPairRequested,
  stripExactGrantPair,
} from "../src/oauth";

// Regression: standard OAuth/MCP clients (e.g. Claude) request scopes from
// discovery metadata and never send mcpx's custom `capabilities`
// parameter. Requesting `launchpad:catalog:read` alone used to dead-end
// the authorize page with "Launchpad requires both its exact catalog
// scope and tool capability." and no way to choose on the page.
describe("completeExactGrantPairs", () => {
  it("adds the exact tool when only the catalog scope is requested", () => {
    expect(completeExactGrantPairs("mcpx launchpad:catalog:read", [])).toEqual({
      scope: "mcpx launchpad:catalog:read",
      capabilities: ["launchpad.catalog.search"],
    });
  });

  it("adds the exact scope when only the tool capability is requested", () => {
    expect(completeExactGrantPairs("mcpx", ["launchpad.catalog.search"])).toEqual({
      scope: "mcpx launchpad:catalog:read",
      capabilities: ["launchpad.catalog.search"],
    });
  });

  it("pairs the ID nav grant the same way", () => {
    expect(completeExactGrantPairs("id:nav:read", [])).toEqual({
      scope: "id:nav:read",
      capabilities: ["id.nav"],
    });
    expect(completeExactGrantPairs("mcpx", ["id.nav"])).toEqual({
      scope: "mcpx id:nav:read",
      capabilities: ["id.nav"],
    });
  });

  it("leaves already-paired and unrelated grants untouched", () => {
    expect(
      completeExactGrantPairs("launchpad:catalog:read fleet:read", ["launchpad.catalog.search", "fleet.*"]),
    ).toEqual({
      scope: "launchpad:catalog:read fleet:read",
      capabilities: ["launchpad.catalog.search", "fleet.*"],
    });
    expect(completeExactGrantPairs("fleet:read", ["fleet.*"])).toEqual({
      scope: "fleet:read",
      capabilities: ["fleet.*"],
    });
  });

  it("does not treat namespace wildcards as the exact tool", () => {
    expect(completeExactGrantPairs("launchpad:catalog:read", ["launchpad.*"])).toEqual({
      scope: "launchpad:catalog:read",
      capabilities: ["launchpad.*", "launchpad.catalog.search"],
    });
  });
});

describe("stripExactGrantPair / exactPairRequested", () => {
  const [launchpad, idNav] = EXACT_GRANT_PAIRS;

  it("strips both halves when the owner unticks the choice", () => {
    expect(
      stripExactGrantPair("mcpx launchpad:catalog:read fleet:read", ["launchpad.catalog.search", "fleet.*"], launchpad),
    ).toEqual({ scope: "mcpx fleet:read", capabilities: ["fleet.*"] });
  });

  it("detects a request carrying either half", () => {
    expect(exactPairRequested("launchpad:catalog:read", [], launchpad)).toBe(true);
    expect(exactPairRequested("mcpx", ["launchpad.catalog.search"], launchpad)).toBe(true);
    expect(exactPairRequested("mcpx fleet:read", ["fleet.*"], launchpad)).toBe(false);
    expect(exactPairRequested("id:nav:read", [], idNav)).toBe(true);
  });
});
