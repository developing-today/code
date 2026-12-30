/**
 * Tests for editor mode functionality.
 * Tests the content mode types, schema selection, and editor initialization.
 */

import { redo, undo } from "prosemirror-history";
import { DOMParser as ProseMirrorDOMParser, DOMSerializer } from "prosemirror-model";
import type { EditorView } from "prosemirror-view";
import { afterEach, describe, expect, it } from "vitest";
import {
  getEditorState,
  getSchema,
  getSendableSteps,
  getVersion,
  hasToolbar,
  initEditor,
  isAtVisualLineStart,
  isEditable,
  parseImageDimension,
  parseOrderedListStart,
  rawSchema,
  richSchema,
  splitOversizedTextInsertion,
} from "./editor";
import { MAX_STEPS_MESSAGE_BYTES, stepWireSize } from "./collab-step-budget";

// ============================================================================
// Content Mode Type Tests
// ============================================================================

describe("ContentMode helpers", () => {
  describe("hasToolbar", () => {
    it("returns true for rich mode", () => {
      expect(hasToolbar("rich")).toBe(true);
    });

    it("returns true for markdown mode", () => {
      expect(hasToolbar("markdown")).toBe(true);
    });

    it("returns true for plain mode", () => {
      expect(hasToolbar("plain")).toBe(true);
    });

    it("returns false for raw mode", () => {
      expect(hasToolbar("raw")).toBe(false);
    });

    it("returns false for media mode", () => {
      expect(hasToolbar("media")).toBe(false);
    });

    it("returns false for binary mode", () => {
      expect(hasToolbar("binary")).toBe(false);
    });
  });

  describe("isEditable", () => {
    it("returns true for rich mode", () => {
      expect(isEditable("rich")).toBe(true);
    });

    it("returns true for markdown mode", () => {
      expect(isEditable("markdown")).toBe(true);
    });

    it("returns true for plain mode", () => {
      expect(isEditable("plain")).toBe(true);
    });

    it("returns true for raw mode", () => {
      expect(isEditable("raw")).toBe(true);
    });

    it("returns false for media mode", () => {
      expect(isEditable("media")).toBe(false);
    });

    it("returns false for binary mode", () => {
      expect(isEditable("binary")).toBe(false);
    });
  });
});

describe("isAtVisualLineStart", () => {
  // Oracle: the ArrowUp workaround should trigger at block start and
  // immediately after a newline, including a ProseMirror hard break.
  it("checks only the character before the cursor in long paragraphs", () => {
    const paragraph = richSchema.nodes.paragraph.create(null, richSchema.text(`${"a".repeat(100_000)}\nend`));

    expect(isAtVisualLineStart(paragraph, 0)).toBe(true);
    expect(isAtVisualLineStart(paragraph, 100_000)).toBe(false);
    expect(isAtVisualLineStart(paragraph, 100_001)).toBe(true);
  });

  it("recognizes hard breaks at the cursor boundary", () => {
    const paragraph = richSchema.nodes.paragraph.create(null, [
      richSchema.text("before"),
      richSchema.nodes.hard_break.create(),
      richSchema.text("after"),
    ]);

    expect(isAtVisualLineStart(paragraph, 7)).toBe(true);
    expect(isAtVisualLineStart(paragraph, 8)).toBe(false);
  });
});

// ============================================================================
// Schema Selection Tests
// ============================================================================

describe("inline HTML mark provenance", () => {
  it("preserves known-empty marks through ProseMirror JSON serialization", () => {
    // Oracle: schema Node.fromJSON/toJSON round trip; PM omits empty marks.
    const atom = richSchema.nodeFromJSON({
      type: "html_inline",
      attrs: { html: "<span>", markdownMarksKnown: true },
    });
    expect(atom.toJSON().attrs.markdownMarksKnown).toBe(true);
    expect(atom.toJSON().marks).toBeUndefined();
    expect(richSchema.nodeFromJSON(atom.toJSON()).attrs.markdownMarksKnown).toBe(true);
  });

  it("keeps native Rich-mode mark changes authoritative", () => {
    // Oracle: native Node.mark replaces membership without stale mark attrs.
    const atom = richSchema.nodes.html_inline.create({
      html: "<span>",
      markdownMarksKnown: true,
    });
    const marked = atom.mark([richSchema.marks.em.create()]);
    expect(marked.toJSON().marks).toEqual([{ type: "em" }]);
    expect(marked.mark([]).toJSON().marks).toBeUndefined();
    expect(marked.mark([]).toJSON().attrs.markdownMarksKnown).toBe(true);
  });

  it("preserves known-empty provenance through clipboard DOM", () => {
    // Oracle: schema DOMSerializer/DOMParser round trip keeps native membership.
    const atom = richSchema.nodes.html_inline.create({
      html: "<span>",
      markdownMarksKnown: true,
    });
    const host = document.createElement("div");
    host.append(DOMSerializer.fromSchema(richSchema).serializeNode(atom));
    const parsed = ProseMirrorDOMParser.fromSchema(richSchema).parse(host);
    const restored = parsed.firstChild?.firstChild;
    expect(restored?.type.name).toBe("html_inline");
    expect(restored?.attrs.markdownMarksKnown).toBe(true);
    expect(restored?.marks).toEqual([]);
  });

  it("retains the legacy default for pre-provenance documents", () => {
    // Oracle: schema default distinguishes legacy unknown from known-empty.
    const atom = richSchema.nodeFromJSON({ type: "html_inline", attrs: { html: "<b>" } });
    expect(atom.attrs.markdownMarksKnown).toBe(false);
  });
});

describe("getSchema", () => {
  it("returns rawSchema for raw mode", () => {
    expect(getSchema("raw")).toBe(rawSchema);
  });

  it("returns richSchema for rich mode", () => {
    expect(getSchema("rich")).toBe(richSchema);
  });

  it("returns richSchema for markdown mode", () => {
    expect(getSchema("markdown")).toBe(richSchema);
  });

  it("returns richSchema for plain mode", () => {
    expect(getSchema("plain")).toBe(richSchema);
  });

  it("returns richSchema for media mode", () => {
    expect(getSchema("media")).toBe(richSchema);
  });

  it("returns richSchema for binary mode", () => {
    expect(getSchema("binary")).toBe(richSchema);
  });
});

// ============================================================================
// Schema Structure Tests
// ============================================================================

describe("richSchema", () => {
  it("has doc node type", () => {
    expect(richSchema.nodes.doc).toBeDefined();
  });

  it("has paragraph node type", () => {
    expect(richSchema.nodes.paragraph).toBeDefined();
  });

  it("has heading node type", () => {
    expect(richSchema.nodes.heading).toBeDefined();
  });

  it("has code_block node type", () => {
    expect(richSchema.nodes.code_block).toBeDefined();
  });

  it("has list nodes", () => {
    expect(richSchema.nodes.bullet_list).toBeDefined();
    expect(richSchema.nodes.ordered_list).toBeDefined();
    expect(richSchema.nodes.list_item).toBeDefined();
  });

  it("has inline nodes", () => {
    expect(richSchema.nodes.text).toBeDefined();
    expect(richSchema.nodes.hard_break).toBeDefined();
    expect(richSchema.nodes.image).toBeDefined();
  });

  it("has formatting marks", () => {
    expect(richSchema.marks.strong).toBeDefined();
    expect(richSchema.marks.em).toBeDefined();
    expect(richSchema.marks.code).toBeDefined();
    expect(richSchema.marks.link).toBeDefined();
  });
});

// ============================================================================
// #1436: code_block attrs round-trip (markdown codec mirror)
// ============================================================================

describe("richSchema code_block attrs (#1436)", () => {
  it("declares params and htmlBlock attrs defaulting to null", () => {
    const spec = richSchema.nodes.code_block.spec;
    expect(spec.attrs?.params).toEqual({ default: null });
    expect(spec.attrs?.htmlBlock).toEqual({ default: null });
    // Inherited basic-schema fields are preserved.
    expect(spec.content).toBe("text*");
    expect(spec.marks).toBe("");
    expect(spec.group).toBe("block");
    expect(spec.code).toBe(true);
    expect(spec.defining).toBe(true);
  });

  it("preserves {params: html, htmlBlock: true} through fromJSON -> toJSON", () => {
    const json = {
      type: "doc",
      content: [
        {
          type: "code_block",
          attrs: { params: "html", htmlBlock: true },
          content: [{ type: "text", text: "<p>hi</p>" }],
        },
      ],
    };
    const doc = richSchema.nodeFromJSON(json);
    const out = doc.toJSON();
    expect(out.content[0].attrs).toEqual({ params: "html", htmlBlock: true });
    expect(out.content[0].content).toEqual([{ type: "text", text: "<p>hi</p>" }]);
  });

  it("preserves an authored fence {params: rust} (no htmlBlock) through fromJSON -> toJSON", () => {
    const json = {
      type: "doc",
      content: [
        {
          type: "code_block",
          attrs: { params: "rust" },
          content: [{ type: "text", text: "fn main() {}" }],
        },
      ],
    };
    const doc = richSchema.nodeFromJSON(json);
    const out = doc.toJSON();
    expect(out.content[0].attrs.params).toBe("rust");
    expect(out.content[0].attrs.htmlBlock ?? null).toBeNull();
  });
});

// ============================================================================
// #1469: bullet_list / ordered_list tight attrs round-trip (codec mirror)
// ============================================================================

describe("richSchema list tight attrs (#1469)", () => {
  const item = (text: string) => ({
    type: "list_item",
    content: [{ type: "paragraph", content: [{ type: "text", text }] }],
  });

  it("declares tight on bullet_list, preserving the inherited spec", () => {
    const spec = richSchema.nodes.bullet_list.spec;
    expect(spec.attrs?.tight).toEqual({ default: true });
    // Inherited prosemirror-schema-list fields are preserved.
    expect(spec.content).toBe("list_item+");
    expect(spec.group).toBe("block");
    expect(spec.parseDOM?.[0].tag).toBe("ul");
  });

  it("declares tight and order on ordered_list, preserving the inherited spec", () => {
    const spec = richSchema.nodes.ordered_list.spec;
    expect(spec.attrs?.tight).toEqual({ default: true });
    expect(spec.attrs?.order).toEqual({ default: 1, validate: "number" });
    // Inherited prosemirror-schema-list fields are preserved.
    expect(spec.content).toBe("list_item+");
    expect(spec.group).toBe("block");
    expect(spec.parseDOM?.[0].tag).toBe("ol");
  });

  it.each([true, false])("preserves bullet_list tight=%s through fromJSON -> toJSON", (tight) => {
    const json = {
      type: "doc",
      content: [{ type: "bullet_list", attrs: { tight }, content: [item("a"), item("b")] }],
    };
    const out = richSchema.nodeFromJSON(json).toJSON();
    expect(out.content[0].attrs).toEqual({ tight });
    expect(out.content[0].content).toEqual([item("a"), item("b")]);
  });

  it.each([true, false])("preserves ordered_list {order: 3, tight: %s} through fromJSON -> toJSON", (tight) => {
    const json = {
      type: "doc",
      content: [{ type: "ordered_list", attrs: { order: 3, tight }, content: [item("a"), item("b")] }],
    };
    const out = richSchema.nodeFromJSON(json).toJSON();
    // #1380: the schema fills the delimiter default ("period") when the
    // input omits it, so the round-tripped attrs carry it explicitly.
    expect(out.content[0].attrs).toEqual({ order: 3, tight, delimiter: "period" });
    expect(out.content[0].content).toEqual([item("a"), item("b")]);
  });

  it.each([
    ["tight unordered", "<ul><li>one</li><li>two</li></ul>", "bullet_list", true],
    ["loose unordered", "<ul><li><p>one</p></li><li><p>two</p></li></ul>", "bullet_list", false],
    ["tight ordered", '<ol start="3"><li>one</li><li>two</li></ol>', "ordered_list", true],
    ["loose ordered", '<ol start="3"><li><p>one</p></li><li><p>two</p></li></ol>', "ordered_list", false],
  ] as const)("infers tightness from external %s HTML", (_name, html, nodeName, tight) => {
    const container = document.createElement("div");
    container.innerHTML = html;
    const list = ProseMirrorDOMParser.fromSchema(richSchema).parse(container).firstChild;

    expect(list?.type.name).toBe(nodeName);
    expect(list?.attrs.tight).toBe(tight);
    if (nodeName === "ordered_list") expect(list?.attrs.order).toBe(3);
  });

  it.each([
    ["bullet_list", "ul"],
    ["ordered_list", "ol"],
  ] as const)("serializes and parses explicit %s tight markers", (nodeName, tagName) => {
    for (const tight of [true, false]) {
      const attrs = nodeName === "ordered_list" ? { tight, order: 3 } : { tight };
      const node = richSchema.nodes[nodeName].create(attrs, [
        richSchema.nodes.list_item.create(null, [richSchema.nodes.paragraph.create(null, [richSchema.text("one")])]),
      ]);
      const dom = DOMSerializer.fromSchema(richSchema).serializeNode(node) as HTMLElement;
      const container = document.createElement("div");
      container.append(dom);
      const roundTrip = ProseMirrorDOMParser.fromSchema(richSchema).parse(container).firstChild;

      expect(dom.tagName.toLowerCase()).toBe(tagName);
      expect(dom.getAttribute("data-tight")).toBe(String(tight));
      expect(roundTrip?.attrs.tight).toBe(tight);
      if (nodeName === "ordered_list") {
        expect(dom.getAttribute("start")).toBe("3");
        expect(roundTrip?.attrs.order).toBe(3);
      }
    }
  });
});

// ============================================================================
// #1347: footnote_reference / footnote_definition round-trip (codec mirror)
// ============================================================================

describe("richSchema footnote nodes (#1347)", () => {
  it("declares footnote_reference as an inline atom with a label attr", () => {
    const spec = richSchema.nodes.footnote_reference.spec;
    expect(spec.inline).toBe(true);
    expect(spec.atom).toBe(true);
    expect(spec.attrs?.label).toEqual({ default: "" });
  });

  it("declares footnote_definition as a block with a label attr and block content", () => {
    const spec = richSchema.nodes.footnote_definition.spec;
    expect(spec.group).toBe("block");
    expect(spec.content).toBe("block+");
    expect(spec.attrs?.label).toEqual({ default: "" });
  });

  it("parses a codec footnote doc through Node.fromJSON without throwing", () => {
    const json = {
      type: "doc",
      content: [
        {
          type: "paragraph",
          content: [
            { type: "text", text: "Text." },
            { type: "footnote_reference", attrs: { label: "1" } },
          ],
        },
        {
          type: "footnote_definition",
          attrs: { label: "1" },
          content: [{ type: "paragraph", content: [{ type: "text", text: "Body." }] }],
        },
      ],
    };
    const doc = richSchema.nodeFromJSON(json);
    const out = doc.toJSON();
    expect(out.content[1].type).toBe("footnote_definition");
    expect(out.content[1].attrs).toEqual({ label: "1" });
    expect(out.content[1].content).toEqual([{ type: "paragraph", content: [{ type: "text", text: "Body." }] }]);
    const paragraph = out.content[0];
    const reference = paragraph.content.find((n: { type: string }) => n.type === "footnote_reference");
    expect(reference?.attrs).toEqual({ label: "1" });
  });
});

// ============================================================================
// #2005: ordered_list parseDOM start parsing — only non-negative safe
// integers survive; everything else falls back to 1 (no reinterpretation)
// ============================================================================

describe("ordered_list start parsing (#2005)", () => {
  it.each([
    ["5", 5],
    ["0", 0],
    ["42", 42],
  ])("preserves valid start=%s as order %i", (raw, expected) => {
    expect(parseOrderedListStart(raw)).toBe(expected);
  });

  it.each(["abc", "2.5", "0x10", "1e3", "", "-3", "9007199254740993"])(
    "falls back to 1 for invalid start=%s",
    (raw) => {
      expect(parseOrderedListStart(raw)).toBe(1);
    },
  );

  it("falls back to 1 when the start attribute is absent", () => {
    expect(parseOrderedListStart(null)).toBe(1);
  });

  it.each([
    ["5", 5],
    ["0", 0],
    ["abc", 1],
    ["2.5", 1],
    ["0x10", 1],
    ["", 1],
    ["-3", 1],
  ])("parseDOM getAttrs maps start=%s to order %i", (raw, expected) => {
    const rule = richSchema.nodes.ordered_list.spec.parseDOM?.[0];
    if (!rule || !("getAttrs" in rule) || typeof rule.getAttrs !== "function") {
      throw new Error("ordered_list parseDOM rule has no getAttrs");
    }
    const el = document.createElement("ol");
    el.setAttribute("start", raw);
    expect(rule.getAttrs(el)).toEqual({ order: expected, tight: true });
  });

  it("parseDOM getAttrs defaults order to 1 without a start attribute", () => {
    const rule = richSchema.nodes.ordered_list.spec.parseDOM?.[0];
    if (!rule || !("getAttrs" in rule) || typeof rule.getAttrs !== "function") {
      throw new Error("ordered_list parseDOM rule has no getAttrs");
    }
    expect(rule.getAttrs(document.createElement("ol"))).toEqual({ order: 1, tight: true });
  });
});

// ============================================================================
// #4100: task_list parseDOM start parsing -- the <ol> rule reads its start
// through parseOrderedListStart, like ordered_list (#2005): only plain
// non-negative safe integers survive; everything else falls back to 1
// instead of reaching the u64 markdown codec as a fraction/negative or a
// reinterpreted hex/scientific value.
// ============================================================================

describe("task_list start parsing (#4100)", () => {
  const olGetAttrs = () => {
    const rules = richSchema.nodes.task_list.spec.parseDOM ?? [];
    const rule = rules.find((r) => r.tag === "ol");
    if (!rule || !("getAttrs" in rule) || typeof rule.getAttrs !== "function") {
      throw new Error("task_list parseDOM has no ol getAttrs rule");
    }
    return rule.getAttrs;
  };

  it.each([
    ["5", 5],
    ["0", 0],
    ["42", 42],
  ])("preserves valid start=%s as order %i", (raw, expected) => {
    const el = document.createElement("ol");
    el.classList.add("contains-task-list");
    el.setAttribute("start", raw);
    expect(olGetAttrs()(el)).toEqual({ order: expected });
  });

  it.each(["abc", "2.5", "0x10", "1e3", "", "-3", "9007199254740993"])(
    "falls back to 1 for invalid start=%s",
    (raw) => {
      const el = document.createElement("ol");
      el.classList.add("contains-task-list");
      el.setAttribute("start", raw);
      expect(olGetAttrs()(el)).toEqual({ order: 1 });
    },
  );

  it("defaults order to 1 without a start attribute", () => {
    const el = document.createElement("ol");
    el.classList.add("contains-task-list");
    expect(olGetAttrs()(el)).toEqual({ order: 1 });
  });

  it("validates the start of a checkbox-detected ordered task list too", () => {
    const el = document.createElement("ol");
    el.setAttribute("start", "2.5");
    const li = document.createElement("li");
    const checkbox = document.createElement("input");
    checkbox.setAttribute("type", "checkbox");
    li.appendChild(checkbox);
    el.appendChild(li);
    expect(olGetAttrs()(el)).toEqual({ order: 1 });
  });
});

describe("rawSchema", () => {
  it("has doc node type", () => {
    expect(rawSchema.nodes.doc).toBeDefined();
  });

  it("has code_block node type", () => {
    expect(rawSchema.nodes.code_block).toBeDefined();
  });

  it("has text node type", () => {
    expect(rawSchema.nodes.text).toBeDefined();
  });

  it("does NOT have paragraph node type", () => {
    expect(rawSchema.nodes.paragraph).toBeUndefined();
  });

  it("does NOT have heading node type", () => {
    expect(rawSchema.nodes.heading).toBeUndefined();
  });

  it("does NOT have list nodes", () => {
    expect(rawSchema.nodes.bullet_list).toBeUndefined();
    expect(rawSchema.nodes.ordered_list).toBeUndefined();
    expect(rawSchema.nodes.list_item).toBeUndefined();
  });

  it("has NO marks (empty marks object)", () => {
    // rawSchema.marks should be empty
    const markNames = Object.keys(rawSchema.marks);
    expect(markNames).toHaveLength(0);
  });

  it("doc content allows only code_block+", () => {
    const docSpec = rawSchema.nodes.doc.spec;
    expect(docSpec.content).toBe("code_block+");
  });

  it("code_block disallows marks", () => {
    const codeBlockSpec = rawSchema.nodes.code_block.spec;
    expect(codeBlockSpec.marks).toBe("");
  });

  it("code_block has code flag set", () => {
    const codeBlockSpec = rawSchema.nodes.code_block.spec;
    expect(codeBlockSpec.code).toBe(true);
  });

  it("code_block has language attribute defaulting to null", () => {
    const codeBlockSpec = rawSchema.nodes.code_block.spec;
    expect(codeBlockSpec.attrs).toBeDefined();
    expect(codeBlockSpec.attrs?.language).toBeDefined();
    expect(codeBlockSpec.attrs?.language.default).toBeNull();
  });
});

// ============================================================================
// Schema Compatibility Tests
// ============================================================================

describe("schema compatibility", () => {
  it("rawSchema can create empty doc", () => {
    const doc = rawSchema.topNodeType.createAndFill();
    expect(doc).toBeDefined();
    expect(doc?.type.name).toBe("doc");
  });

  it("richSchema can create empty doc", () => {
    const doc = richSchema.topNodeType.createAndFill();
    expect(doc).toBeDefined();
    expect(doc?.type.name).toBe("doc");
  });

  it("rawSchema empty doc has code_block child", () => {
    const doc = rawSchema.topNodeType.createAndFill();
    expect(doc?.content.childCount).toBeGreaterThan(0);
    expect(doc?.content.child(0).type.name).toBe("code_block");
  });

  it("richSchema empty doc has paragraph child", () => {
    const doc = richSchema.topNodeType.createAndFill();
    expect(doc?.content.childCount).toBeGreaterThan(0);
    expect(doc?.content.child(0).type.name).toBe("paragraph");
  });
});

// ============================================================================
// initEditor Integration Tests
// ============================================================================
// Note: Visual rendering tests (CSS classes, layout) are covered by E2E tests

describe("initEditor", () => {
  const views: EditorView[] = [];

  afterEach(() => {
    for (const view of views) {
      view.destroy();
    }
    views.length = 0;
  });

  it("creates an editor in raw mode with empty doc", () => {
    const container = document.createElement("div");
    const result = initEditor(container);
    views.push(result.view);

    expect(result.view).toBeDefined();
    expect(result.schema).toBeDefined();
    expect(result.clientID).toBeTypeOf("number");
    expect(result.mode).toBe("raw");
  });

  it("returns rawSchema for raw mode", () => {
    const container = document.createElement("div");
    const result = initEditor(container);
    views.push(result.view);

    expect(result.schema).toBe(rawSchema);
  });

  it("returns richSchema for rich mode", () => {
    const container = document.createElement("div");
    const result = initEditor(container, undefined, 0, "rich");
    views.push(result.view);

    expect(result.schema).toBe(richSchema);
  });

  it("generates unique clientIDs", () => {
    const container1 = document.createElement("div");
    const container2 = document.createElement("div");
    const e1 = initEditor(container1);
    const e2 = initEditor(container2);
    views.push(e1.view, e2.view);

    expect(e1.clientID).not.toBe(e2.clientID);
  });

  it("parses initial doc from JSON", () => {
    const container = document.createElement("div");
    const initialDoc = {
      type: "doc",
      content: [
        {
          type: "code_block",
          content: [{ type: "text", text: "hello" }],
        },
      ],
    };
    const result = initEditor(container, initialDoc);
    views.push(result.view);

    expect(result.view.state.doc.textContent).toContain("hello");
  });

  it("falls back to empty doc on invalid JSON", () => {
    const container = document.createElement("div");
    const result = initEditor(container, { type: "invalid" });
    views.push(result.view);

    expect(result.view.state.doc).toBeDefined();
    expect(result.view.state.doc.type.name).toBe("doc");
  });

  it("uses collabVersion for collab plugin", () => {
    const container = document.createElement("div");
    const result = initEditor(container, undefined, 5);
    views.push(result.view);

    expect(getVersion(result.view.state)).toBe(5);
  });

  it("adds id-editor-raw class for raw mode", () => {
    const container = document.createElement("div");
    const result = initEditor(container);
    views.push(result.view);

    expect(result.view.dom.classList.contains("id-editor-raw")).toBe(true);
  });

  it("adds id-editor-rich class for rich mode", () => {
    const container = document.createElement("div");
    const result = initEditor(container, undefined, 0, "rich");
    views.push(result.view);

    expect(result.view.dom.classList.contains("id-editor-rich")).toBe(true);
  });

  it("sets spellcheck to false", () => {
    const container = document.createElement("div");
    const result = initEditor(container);
    views.push(result.view);

    expect(result.view.dom.getAttribute("spellcheck")).toBe("false");
  });

  it("can be destroyed without error", () => {
    const container = document.createElement("div");
    const result = initEditor(container);

    expect(() => result.view.destroy()).not.toThrow();
    // Don't push to views since it's already destroyed
  });
});

// ============================================================================
// getEditorState Tests
// ============================================================================

describe("getEditorState", () => {
  const views: EditorView[] = [];

  afterEach(() => {
    for (const view of views) {
      view.destroy();
    }
    views.length = 0;
  });

  it("returns version, doc, and steps fields", () => {
    const container = document.createElement("div");
    const { view } = initEditor(container);
    views.push(view);

    const state = getEditorState(view);
    expect(state).toHaveProperty("version");
    expect(state).toHaveProperty("doc");
    expect(state).toHaveProperty("steps");
  });

  it("returns initial collab version", () => {
    const container = document.createElement("div");
    const { view } = initEditor(container, undefined, 0);
    views.push(view);

    const state = getEditorState(view);
    expect(state.version).toBe(0);
  });

  it("returns doc as JSON", () => {
    const container = document.createElement("div");
    const { view } = initEditor(container);
    views.push(view);

    const state = getEditorState(view);
    expect(state.doc).toBeTypeOf("object");
    expect((state.doc as Record<string, unknown>).type).toBe("doc");
  });

  it("returns null steps when no local changes", () => {
    const container = document.createElement("div");
    const { view } = initEditor(container);
    views.push(view);

    const state = getEditorState(view);
    expect(state.steps).toBeNull();
  });
});

// ============================================================================
// getSendableSteps Tests
// ============================================================================

describe("getSendableSteps", () => {
  const views: EditorView[] = [];

  afterEach(() => {
    for (const view of views) {
      view.destroy();
    }
    views.length = 0;
  });

  it("returns null when no pending steps", () => {
    const container = document.createElement("div");
    const { view } = initEditor(container);
    views.push(view);

    const result = getSendableSteps(view);
    expect(result).toBeNull();
  });

  it("returns steps after local change", () => {
    const container = document.createElement("div");
    const { view } = initEditor(container);
    views.push(view);

    // Insert text at the beginning of the document
    const tr = view.state.tr.insertText("test text", 1);
    view.dispatch(tr);

    const result = getSendableSteps(view);
    expect(result).not.toBeNull();
    expect(result).toHaveProperty("version");
    expect(result).toHaveProperty("steps");
    expect(result).toHaveProperty("clientID");
    expect(Array.isArray(result!.steps)).toBe(true);
    expect(result!.steps.length).toBeGreaterThan(0);
  });
});

describe("oversized text insertion dispatch (#4119)", () => {
  const views: EditorView[] = [];

  afterEach(() => {
    for (const view of views) view.destroy();
    views.length = 0;
  });

  it("leaves an under-budget insertion on the original transaction path", () => {
    const container = document.createElement("div");
    const { view } = initEditor(container, undefined, 0, "raw");
    views.push(view);
    const transaction = view.state.tr.insertText("small paste", 1);

    expect(stepWireSize(transaction.steps[0])).toBeLessThanOrEqual(MAX_STEPS_MESSAGE_BYTES);
    expect(splitOversizedTextInsertion(view.state, transaction)).toBe(transaction);
  });

  it("splits a large text insertion into bounded steps in one undoable transaction", () => {
    const container = document.createElement("div");
    const { view } = initEditor(container, undefined, 0, "raw");
    views.push(view);
    const text = "a😀".repeat(250_000);
    const transaction = view.state.tr.insertText(text, 1);
    const rewritten = splitOversizedTextInsertion(view.state, transaction);

    expect(rewritten).not.toBe(transaction);
    expect(rewritten.steps.length).toBeGreaterThan(1);
    expect(rewritten.steps.every((step) => stepWireSize(step) <= MAX_STEPS_MESSAGE_BYTES)).toBe(true);
    expect(rewritten.doc.eq(transaction.doc)).toBe(true);

    view.dispatch(transaction);
    expect(view.state.doc.textContent).toBe(text);
    expect(view.state.selection.head).toBe(text.length + 1);

    expect(undo(view.state, (tr) => view.dispatch(tr))).toBe(true);
    expect(view.state.doc.textContent).toBe("");
    expect(redo(view.state, (tr) => view.dispatch(tr))).toBe(true);
    expect(view.state.doc.textContent).toBe(text);
  });
});

// ============================================================================
// #2010: image parseDOM width/height parsing — only plain non-negative
// safe integers survive; everything else is dropped to null at parse time
// (no NaN, fractions, negatives, or reinterpreted hex/scientific values)
// ============================================================================

describe("image dimension parsing (#2010)", () => {
  it.each([
    ["200", 200],
    ["0", 0],
    ["42", 42],
  ])("preserves valid dimension=%s as %i", (raw, expected) => {
    expect(parseImageDimension(raw)).toBe(expected);
  });

  it.each(["200px", "50%", "2.5", "-5", "abc", "0x10", "1e3", "", "9007199254740993"])(
    "drops invalid dimension=%s to null",
    (raw) => {
      expect(parseImageDimension(raw)).toBeNull();
    },
  );

  it("drops an absent dimension to null", () => {
    expect(parseImageDimension(null)).toBeNull();
  });

  const imgGetAttrs = () => {
    const rule = richSchema.nodes.image.spec.parseDOM?.[0];
    if (!rule || !("getAttrs" in rule) || typeof rule.getAttrs !== "function") {
      throw new Error("image parseDOM rule has no getAttrs");
    }
    return rule.getAttrs;
  };

  it.each([
    ["200", 200],
    ["200px", null],
    ["50%", null],
    ["2.5", null],
    ["-5", null],
    ["0x10", null],
  ])("parseDOM getAttrs maps width=%s to %s", (raw, expected) => {
    const el = document.createElement("img");
    el.setAttribute("src", "x.png");
    el.setAttribute("width", raw);
    el.setAttribute("height", raw);
    const attrs = imgGetAttrs()(el) as { width: unknown; height: unknown };
    expect(attrs.width).toBe(expected);
    expect(attrs.height).toBe(expected);
  });

  it("parseDOM getAttrs defaults dimensions to null when absent", () => {
    const el = document.createElement("img");
    el.setAttribute("src", "x.png");
    const attrs = imgGetAttrs()(el) as { width: unknown; height: unknown };
    expect(attrs.width).toBeNull();
    expect(attrs.height).toBeNull();
  });
});
