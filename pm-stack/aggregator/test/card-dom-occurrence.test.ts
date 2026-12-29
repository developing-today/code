import { describe, expect, test } from "bun:test";
import { cardDomId } from "../src/render-core.ts";
import { actionSurface, attentionView, occurrenceHtml, session } from "./card-dom-occurrence-fixture.ts";
import { attentionSections } from "../src/render.ts";
import type { DashAction } from "../src/actions.ts";
import type { TierItem } from "../src/model.ts";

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
    expect(rendered.queues).toContain('data-object="session:runtime/session:A"');
    expect(rendered.sessions).toContain("session:runtime/session:A");
  });

  test("encodes punctuation without lossy collisions and is stable across reorder", () => {
    const a = cardDomId("session:a/b", ["attention", "sessions"]);
    const b = cardDomId("session:a-b", ["attention", "sessions"]);
    expect(a).not.toBe(b);
    const before = occurrenceHtml([session("A"), session("B")], [session("A"), session("B")]);
    const after = occurrenceHtml([session("B"), session("A")], [session("A"), session("B")]);
    // Oracle: semantic identity follows the object, not its sorted index.
    const beforeIds = before.sessions.match(/id="card-[^"]+"/g)!;
    const afterIds = after.sessions.match(/id="card-[^"]+"/g)!;
    expect([...afterIds]).toEqual([...beforeIds].reverse());
    for (const [index, ref] of ["session:A", "session:B"].entries()) {
      const id = `id="${cardDomId(ref, ["attention", "sessions", "session"])}"`;
      expect(beforeIds[index]).toBe(id);
      expect(afterIds[1 - index]).toBe(id);
    }
  });

  test("tier-item occurrences differ between queues without changing action refs", () => {
    const item: TierItem = {
      id: "goal:A/B",
      kind: "task",
      title: "Shared item",
      source: "tracked",
      reason: "Needs attention",
      since: "2026-12-12T12:00:00Z",
      lastSeenAt: "2026-12-12T12:00:00Z",
    };
    const view = attentionView([], []);
    view.drewExtra = [item];
    view.orchestratorExtra = [item];
    const { queues } = attentionSections(view, [], undefined, actionSurface);
    // Oracle: each semantic queue has a unique occurrence of the same object.
    const ids = queues.match(/id="card-[^"]+"/g)!;
    expect(ids).toHaveLength(2);
    expect(new Set(ids).size).toBe(2);
    expect(queues).toContain('data-object="orch:goal:A/B"');
  });

  for (const verb of ["snooze", "dismiss"] as const) {
    test(`${verb} strips deduplicate repeated logical refs`, () => {
      const entry = session("A");
      const view = attentionView([entry], [entry, entry]);
      view.orchestrator = [entry];
      const action: DashAction = {
        id: "action:A",
        clientToken: "token:A",
        kind: "triage",
        verb,
        objectRef: "session:A",
        state: "new",
        createdAt: new Date().toISOString(),
        author: { kind: "drew", id: "drew", label: "Drew" },
        payload:
          verb === "snooze" ? { until: new Date(Date.now() + 86_400_000).toISOString() } : { reason: "Duplicate" },
      };
      const { queues } = attentionSections(view, [], undefined, {
        ...actionSurface,
        actionsByObject: new Map([[action.objectRef, [action]]]),
      });
      // Oracle: one strip occurrence per suppressed object, not per queue entry.
      expect(queues.match(/class="card stripcard"/g)).toHaveLength(1);
      expect(queues).toContain(verb === "snooze" ? "Snoozed by you (1)" : "Dismissed / done by you (1)");
      expect(queues).toContain('data-object="session:A"');
    });
  }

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
