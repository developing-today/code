import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { bindReplPanel, ReplSession } from "./repl-panel";
import { checkClientFrame, parseShellContract } from "./shell-contract";

/**
 * In-browser REPL panel for the shell contract (#26246): a submitted line
 * is one client frame as JSON, judged through the same checkClientFrame
 * path as any other shell-contract call, with per-session arrow-key
 * history and a hard allowlist — a frame type the contract does not name
 * is refused before the checker runs.
 */

const here = dirname(fileURLToPath(import.meta.url));
const contract = parseShellContract(
  JSON.parse(readFileSync(resolve(here, "../../contract/shell-contract.v1.json"), "utf8")),
);

const documents = '{"type":"documents","capability":"capability-token"}';

describe("ReplSession", () => {
  it("returns the same verdict as the equivalent shell-contract call", () => {
    const session = new ReplSession(contract);
    const entry = session.submit(documents);
    const direct = checkClientFrame(contract, JSON.parse(documents), "opening");
    expect(direct.ok).toBe(true);
    expect(entry?.ok).toBe(true);
    expect(entry?.output).toContain("ok: documents");
  });

  it("advances the session phase as frames open it", () => {
    const session = new ReplSession(contract);
    expect(session.phase).toBe("opening");
    session.submit(documents);
    expect(session.phase).toBe("query");
  });

  it("refuses a frame type outside the contract allowlist without checking", () => {
    const session = new ReplSession(contract);
    const entry = session.submit('{"type":"eval","code":"1+1"}');
    expect(entry?.ok).toBe(false);
    expect(entry?.output).toContain("not a contract client frame");
    expect(session.phase).toBe("opening");
  });

  it("reports contract violations and malformed JSON as errors, in order", () => {
    const session = new ReplSession(contract);
    session.submit(documents);
    const badField = session.submit('{"type":"documents","capability":7}');
    const notJson = session.submit("documents please");
    expect(badField?.ok).toBe(false);
    expect(notJson?.ok).toBe(false);
    expect(notJson?.output).toContain("not JSON");
    expect(session.entries.map((e) => e.ok)).toEqual([true, false, false]);
  });

  it("ignores blank lines", () => {
    const session = new ReplSession(contract);
    expect(session.submit("   ")).toBeNull();
    expect(session.entries).toEqual([]);
  });

  it("navigates history with the draft preserved", () => {
    const session = new ReplSession(contract);
    session.submit(documents);
    session.submit('{"type":"info","capability":"capability-token"}');
    expect(session.historyPrev("draft in progress")).toContain('"info"');
    expect(session.historyPrev("ignored")).toContain('"documents"');
    // Oldest entry: further ArrowUp stays put.
    expect(session.historyPrev("ignored")).toContain('"documents"');
    expect(session.historyNext()).toContain('"info"');
    expect(session.historyNext()).toBe("draft in progress");
  });

  it("exposes the contract client frames as the allowlist", () => {
    const session = new ReplSession(contract);
    expect(session.allowlist).toContain("documents");
    expect(session.allowlist).not.toContain("eval");
  });
});

describe("bindReplPanel", () => {
  it("renders submissions in order and navigates history from the input", () => {
    const host = document.createElement("section");
    document.body.append(host);
    const session = bindReplPanel(host, contract);
    const input = host.querySelector("input") as HTMLInputElement;

    input.value = documents;
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    input.value = '{"type":"eval"}';
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));

    const items = host.querySelectorAll("li");
    expect(items).toHaveLength(2);
    expect(items[0]?.textContent).toContain("ok: documents");
    expect(items[1]?.textContent).toContain("not a contract client frame");
    expect(session.entries).toHaveLength(2);
    expect(input.value).toBe("");

    input.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowUp" }));
    expect(input.value).toContain('"eval"');
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown" }));
    expect(input.value).toBe("");
  });

  it("is idempotent per host", () => {
    const host = document.createElement("section");
    const first = bindReplPanel(host, contract);
    expect(bindReplPanel(host, contract)).toBe(first);
    expect(host.querySelectorAll("input")).toHaveLength(1);
  });
});
