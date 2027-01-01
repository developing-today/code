/**
 * Tests for the word wrap toggle plugin.
 */

import { EditorState } from "prosemirror-state";
import { describe, expect, it } from "vitest";
import { rawSchema } from "./editor";
import {
  createWrapPlugins,
  type MeasureResult,
  toggleWrap,
  type WrapState,
  wrapPluginKey,
} from "./wrap";

// ── Helper ─────────────────────────────────────────────────────────

/** Create an EditorState with wrap plugins for testing */
function createStateWithWrap(defaultEnabled = true): EditorState {
  const plugins = createWrapPlugins({ defaultEnabled });
  return EditorState.create({
    schema: rawSchema,
    plugins,
  });
}

// ── Plugin State ───────────────────────────────────────────────────

describe("createWrapPlugins", () => {
  it("returns an array of plugins", () => {
    const plugins = createWrapPlugins();
    expect(Array.isArray(plugins)).toBe(true);
    expect(plugins.length).toBe(2); // state plugin + keymap
  });

  it("all returned items are ProseMirror plugins", () => {
    const plugins = createWrapPlugins();
    for (const plugin of plugins) {
      // ProseMirror plugins have a spec property
      expect(plugin.spec).toBeDefined();
    }
  });
});

describe("wrap plugin state", () => {
  it("defaults to enabled (wrap ON)", () => {
    const state = createStateWithWrap();
    const wrapState = wrapPluginKey.getState(state);
    expect(wrapState).toBeDefined();
    expect(wrapState?.enabled).toBe(true);
  });

  it("respects defaultEnabled: false", () => {
    const state = createStateWithWrap(false);
    const wrapState = wrapPluginKey.getState(state);
    expect(wrapState).toBeDefined();
    expect(wrapState?.enabled).toBe(false);
  });

  it("respects defaultEnabled: true explicitly", () => {
    const state = createStateWithWrap(true);
    const wrapState = wrapPluginKey.getState(state);
    expect(wrapState?.enabled).toBe(true);
  });
});

// ── Toggle Command ─────────────────────────────────────────────────

describe("toggleWrap command", () => {
  it("returns true (command is always applicable)", () => {
    const state = createStateWithWrap();
    const result = toggleWrap(state, undefined);
    expect(result).toBe(true);
  });

  it("toggles from enabled to disabled", () => {
    let state = createStateWithWrap(true);

    // Dispatch the toggle
    toggleWrap(state, (tr) => {
      state = state.apply(tr);
    });

    const wrapState = wrapPluginKey.getState(state);
    expect(wrapState?.enabled).toBe(false);
  });

  it("toggles from disabled to enabled", () => {
    let state = createStateWithWrap(false);

    toggleWrap(state, (tr) => {
      state = state.apply(tr);
    });

    const wrapState = wrapPluginKey.getState(state);
    expect(wrapState?.enabled).toBe(true);
  });

  it("can toggle multiple times", () => {
    let state = createStateWithWrap(true);

    // Toggle 1: on -> off
    toggleWrap(state, (tr) => {
      state = state.apply(tr);
    });
    expect(wrapPluginKey.getState(state)?.enabled).toBe(false);

    // Toggle 2: off -> on
    toggleWrap(state, (tr) => {
      state = state.apply(tr);
    });
    expect(wrapPluginKey.getState(state)?.enabled).toBe(true);

    // Toggle 3: on -> off
    toggleWrap(state, (tr) => {
      state = state.apply(tr);
    });
    expect(wrapPluginKey.getState(state)?.enabled).toBe(false);
  });

  it("works without dispatch (dry run / applicability check)", () => {
    const state = createStateWithWrap(true);
    // No dispatch — just checking if command applies
    const result = toggleWrap(state, undefined);
    expect(result).toBe(true);
    // State should be unchanged
    expect(wrapPluginKey.getState(state)?.enabled).toBe(true);
  });

  it("does not affect document content", () => {
    let state = createStateWithWrap(true);
    const docBefore = state.doc.toJSON();

    toggleWrap(state, (tr) => {
      state = state.apply(tr);
    });

    expect(state.doc.toJSON()).toEqual(docBefore);
  });
});

// ── Plugin Key ─────────────────────────────────────────────────────

describe("wrapPluginKey", () => {
  it("returns undefined for state without wrap plugin", () => {
    const state = EditorState.create({ schema: rawSchema });
    const wrapState = wrapPluginKey.getState(state);
    expect(wrapState).toBeUndefined();
  });

  it("returns WrapState for state with wrap plugin", () => {
    const state = createStateWithWrap();
    const wrapState = wrapPluginKey.getState(state);
    expect(wrapState).toBeDefined();
    expect(typeof wrapState?.enabled).toBe("boolean");
  });
});

// measureContent uses real canvas metrics in e2e/tests/wrap-measurement.spec.ts.

// ── Type Exports ───────────────────────────────────────────────────

describe("type exports", () => {
  it("WrapState interface shape", () => {
    const state: WrapState = { enabled: true };
    expect(state.enabled).toBe(true);
  });

  it("MeasureResult interface shape", () => {
    const result: MeasureResult = { lineCount: 5, height: 90 };
    expect(result.lineCount).toBe(5);
    expect(result.height).toBe(90);
  });
});
