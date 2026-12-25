import { schema } from "prosemirror-schema-basic";
import { EditorState } from "prosemirror-state";
import { EditorView } from "prosemirror-view";
import { expect, it, vi } from "vitest";
import { createCursorPlugin, setConnectionState, updateCursor } from "./cursors";

it("slows and stops a rendered remote cursor and pauses it on disconnect", () => {
  vi.useFakeTimers({ now: new Date("2026-12-18T05:00:00Z") });
  const host = document.createElement("div");
  document.body.appendChild(host);
  const view = new EditorView(host, {
    state: EditorState.create({
      schema,
      doc: schema.node("doc", null, schema.node("paragraph", null, schema.text("A note"))),
      plugins: [createCursorPlugin("local", () => {})],
    }),
  });
  try {
    const cursor = () => {
      const element = host.querySelector<HTMLElement>('.collab-cursor[data-client-id="remote"]');
      expect(element).not.toBeNull();
      return element!.style;
    };
    setConnectionState(view, "connected");
    updateCursor(view, "remote", 3, 3, "Test reader");
    expect(cursor().getPropertyValue("--strobe-duration")).toBe("1000ms");
    expect(cursor().getPropertyValue("--strobe-state")).toBe("running");

    vi.advanceTimersByTime(45_000);
    expect(Number.parseFloat(cursor().getPropertyValue("--strobe-duration"))).toBeCloseTo(2000, 0);
    expect(cursor().getPropertyValue("--strobe-state")).toBe("running");
    vi.advanceTimersByTime(16_000);
    expect(cursor().getPropertyValue("--strobe-duration")).toBe("0ms");
    expect(cursor().getPropertyValue("--strobe-state")).toBe("paused");

    updateCursor(view, "remote", 3, 3, "Test reader");
    expect(cursor().getPropertyValue("--strobe-state")).toBe("running");
    setConnectionState(view, "disconnected");
    expect(cursor().getPropertyValue("--strobe-state")).toBe("paused");
    vi.advanceTimersByTime(45_000);
    expect(cursor().getPropertyValue("--strobe-state")).toBe("paused");
  } finally {
    view.destroy();
    host.remove();
    vi.useRealTimers();
  }
});
