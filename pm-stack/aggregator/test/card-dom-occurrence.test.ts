import { describe, expect, test } from "bun:test";
import { cardDomId } from "../src/render-core.ts";
import { occurrenceHtml, session } from "./card-dom-occurrence-fixture.ts";

describe("occurrence-scoped card DOM ids", () => {
  test("keeps object refs intact while distinguishing sections and ancestors", () => {
    const a = session("runtime/session:A");
    const b = session("runtime/session:B");
    const rendered = occurrenceHtml([a, b], [a, b]);
    const drewId = cardDomId("session:runtime/session:A", ["attention", "drew", "session"]);
    const allId = cardDomId("session:runtime/session:A", ["attention", "sessions", "session"]);
    expect(drewId).not.toBe(allId);
    expect(rendered.queues).toContain(`id="${drewId}"`);
    expect(rendered.sessions).toContain(`id="${allId}"`);
    expect(rendered.queues).toContain('name="objectRef" value="session:runtime/session:A"');
    expect(rendered.sessions).toContain("session:runtime/session:A");
  });

  test("encodes punctuation without lossy collisions and is stable across reorder", () => {
    const a = cardDomId("session:a/b", ["attention", "sessions"]);
    const b = cardDomId("session:a-b", ["attention", "sessions"]);
    expect(a).not.toBe(b);
    const before = occurrenceHtml([session("A"), session("B")], [session("A"), session("B")]);
    const after = occurrenceHtml([session("B"), session("A")], [session("A"), session("B")]);
    expect(before.sessions.match(/id="card-[^"]+"/g)).toEqual(after.sessions.match(/id="card-[^"]+"/g));
  });

  test("recursive child occurrences differ from standalone session roots", () => {
    const parent = session("parent");
    const child = session("child", "parent");
    const rendered = occurrenceHtml([parent, child], [child]);
    const queueId = cardDomId("session:child", ["attention", "drew", "session"]);
    const nestedId = cardDomId("session:child", ["attention", "sessions", "session", "session:parent", "children"]);
    expect(queueId).not.toBe(nestedId);
    expect(rendered.queues).toContain(`id="${queueId}"`);
    expect(rendered.sessions).toContain(`id="${nestedId}"`);
  });
});
