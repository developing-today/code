import { describe, expect, it } from "vitest";
import {
  capabilityRefusalMessage,
  formatGrantHistoryLabel,
  hasMissingCapability,
  parseMissingCapabilities,
  renderCapabilityGrants,
} from "./capability-grants";

describe("parseMissingCapabilities (#26198)", () => {
  // The server's real refusal shape (crates/id-web runs loader):
  const namedBody = JSON.stringify({
    error: 'app "notes" requires capabilities the client does not grant: net',
  });

  it("names the missing capability from the server's JSON 403 body", () => {
    expect(parseMissingCapabilities(namedBody)).toEqual(["net"]);
    expect(parseMissingCapabilities(JSON.parse(namedBody))).toEqual(["net"]);
  });

  it("names every missing capability when several are refused", () => {
    const body = JSON.stringify({
      error: 'app "notes" requires capabilities the client does not grant: net, fs.write',
    });
    expect(parseMissingCapabilities(body)).toEqual(["net", "fs.write"]);
  });

  it("parses a plain-text 403 body", () => {
    expect(parseMissingCapabilities("requires capabilities the client does not grant: net")).toEqual(["net"]);
  });

  it("parses an explicit missing-capabilities list", () => {
    expect(parseMissingCapabilities({ missing_capabilities: ["net", "fs.write"] })).toEqual(["net", "fs.write"]);
  });

  it("returns no names for an unnamed 403 body", () => {
    expect(parseMissingCapabilities(JSON.stringify({ error: "forbidden" }))).toEqual([]);
    expect(parseMissingCapabilities("Permission denied.")).toEqual([]);
  });

  it("returns no names for malformed bodies and never throws", () => {
    for (const body of ["{not json", "", "  ", null, undefined, 403, [], { error: 42 }, { missing: "net" }]) {
      expect(parseMissingCapabilities(body)).toEqual([]);
    }
  });

  it("does not invent names from trailing prose after the list", () => {
    expect(parseMissingCapabilities("does not grant: net.")).toEqual(["net"]);
  });
});

describe("capabilityRefusalMessage (#26198)", () => {
  it("renders the exact missing capability with grant guidance", () => {
    const message = capabilityRefusalMessage(
      JSON.stringify({ error: 'app "notes" requires capabilities the client does not grant: net' }),
    );
    expect(message).toContain('"net"');
    expect(message).toContain("Request a grant");
  });

  it("falls back to a generic refusal for unnamed or malformed bodies", () => {
    for (const body of [JSON.stringify({ error: "forbidden" }), "{oops", null]) {
      const message = capabilityRefusalMessage(body);
      expect(message).toContain("Run refused");
      expect(message).not.toContain('"');
    }
  });
});

describe("renderCapabilityGrants", () => {
  it("renders fixed permission text and the baseline timeline without raw keys", () => {
    const root = document.createElement("div");
    renderCapabilityGrants(root, [
      {
        world_id: "arena",
        current: [
          {
            class: "device.location",
            message: "Use this device's location.",
            deniable: true,
            load_bearing: false,
          },
        ],
        history: [
          { at: "2026-11-25T08:00:00Z", kind: "accept", message_set: ["device.location"] },
          { at: "2026-11-25T09:00:00Z", kind: "narrow", message_set: [] },
        ],
      },
    ]);

    expect(root.textContent).toContain("arena");
    expect(root.textContent).toContain("Use this device's location.");
    expect(root.textContent).toContain("Remembered after connecting");
    expect(root.textContent).toContain("Narrowed after a permission was removed");
    expect(root.textContent).not.toContain("baseline_key");
    expect(root.textContent).not.toContain("release_identity");
  });

  it("renders untrusted permission copy as text rather than markup", () => {
    const root = document.createElement("div");
    renderCapabilityGrants(root, [
      {
        world_id: "arena",
        current: [
          { class: "device.location", message: "<img src=x onerror=alert(1)>", deniable: true, load_bearing: false },
        ],
        history: [],
      },
    ]);

    expect(root.querySelector("img")).toBeNull();
    expect(root.textContent).toContain("<img src=x onerror=alert(1)>");
  });

  it("shows an explicit empty state", () => {
    const root = document.createElement("div");
    renderCapabilityGrants(root, []);
    expect(root.textContent).toBe("No remembered permission decisions yet.");
  });
});

describe("deduplication, capability lookup, and history label fallback", () => {
  it("deduplicates repeated capability names while preserving first-seen order", () => {
    expect(parseMissingCapabilities({ missing_capabilities: ["net", "fs.write", "net"] })).toEqual([
      "net",
      "fs.write",
    ]);
    expect(parseMissingCapabilities("does not grant: net, fs.write, net")).toEqual(["net", "fs.write"]);
    expect(capabilityRefusalMessage({ missing: ["net", "net"] })).toContain('missing capability "net"');
  });

  it("checks whether a refusal body names a specific capability", () => {
    const body = { error: 'app "notes" requires capabilities the client does not grant: net, fs.write' };
    expect(hasMissingCapability(body, "net")).toBe(true);
    expect(hasMissingCapability(body, " fs.write ")).toBe(true);
    expect(hasMissingCapability(body, "clipboard")).toBe(false);
    expect(hasMissingCapability(body, "   ")).toBe(false);
  });

  it("falls back safely for unknown or prototype history transition kinds", () => {
    expect(formatGrantHistoryLabel("accept")).toBe("Remembered after connecting");
    expect(formatGrantHistoryLabel("future-transition")).toBe("Permission decision updated");
    expect(formatGrantHistoryLabel("toString")).toBe("Permission decision updated");

    const root = document.createElement("div");
    renderCapabilityGrants(root, [
      {
        world_id: "arena",
        current: [],
        history: [{ at: "2026-12-23T00:00:00Z", kind: "future-transition" as never, message_set: [] }],
      },
    ]);
    expect(root.textContent).toContain("Permission decision updated");
    expect(root.textContent).not.toContain("undefined");
  });
});
