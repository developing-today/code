import { EditorState } from "prosemirror-state";
import { EditorView } from "prosemirror-view";
import { expect, it, vi } from "vitest";
import { rawSchema } from "./editor";
import { createSyntaxHighlightPlugin } from "./highlight";

// Count calls at the real tokenizer boundary without replacing Shiki or the
// dependency's decoration/cache management.
const calls = vi.hoisted(() => ({ count: 0 }));
vi.mock("prosemirror-highlight/shiki", async (importOriginal) => {
  const actual = await importOriginal<typeof import("prosemirror-highlight/shiki")>();
  return {
    ...actual,
    createParser: (...args: Parameters<typeof actual.createParser>) => {
      const real = actual.createParser(...args);
      return (...input: Parameters<typeof real>) => {
        calls.count++;
        return real(...input);
      };
    },
  };
});

it("re-tokenizes only the edited code block in a warm 10,000-line document", async () => {
  const blocks = Array.from({ length: 40 }, (_, block) =>
    rawSchema.node("code_block", null, [rawSchema.text(
      Array.from({ length: 250 }, (_, line) => `const value_${block}_${line} = "hello";`).join("\n"),
    )]),
  );
  const plugin = createSyntaxHighlightPlugin({ filename: "large.js", lineNumbers: false });
  const doc = rawSchema.node("doc", null, blocks);
  const mount = document.createElement("div");
  document.body.append(mount);
  const view = new EditorView(mount, {
    state: EditorState.create({ schema: rawSchema, doc, plugins: [plugin] }),
  });
  const decoratedBlocks = () => [...view.dom.querySelectorAll("pre")]
    .filter((pre) => pre.querySelector("span[style]")).length;
  try {
    await vi.waitFor(() => expect(decoratedBlocks()).toBe(blocks.length), {
      timeout: 15_000,
    });
    const before = calls.count;
    expect(before).toBeGreaterThanOrEqual(blocks.length);
    const blockIndex = 20;
    const start = 1 + blocks.slice(0, blockIndex).reduce((sum, node) => sum + node.nodeSize, 0);
    view.dispatch(view.state.tr.insertText("// edited\n", start));
    expect(view.state.doc.child(blockIndex).textContent).toMatch(/^\/\/ edited/);
    expect(view.state.doc.lastChild?.textContent).toBe(blocks.at(-1)?.textContent);
    expect(decoratedBlocks()).toBe(blocks.length);
    expect(calls.count - before).toBe(1);
  } finally {
    view.destroy();
    mount.remove();
  }
}, 25_000);
