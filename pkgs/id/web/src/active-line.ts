/**
 * Active line highlight plugin for ProseMirror.
 *
 * Highlights the line containing the cursor with a subtle background color.
 * Uses node decorations that apply a CSS class to the active block node.
 */

import type { EditorState } from "prosemirror-state";
import { Plugin, PluginKey } from "prosemirror-state";
import { Decoration, DecorationSet } from "prosemirror-view";

export const activeLineKey = new PluginKey<DecorationSet>("activeLine");

/**
 * The document range of the innermost block node containing the cursor,
 * or null when the cursor is not inside a block.
 */
function getActiveBlockRange(state: EditorState): { from: number; to: number } | null {
  const { $head } = state.selection;

  // Walk up to find the innermost block node
  for (let depth = $head.depth; depth > 0; depth--) {
    const node = $head.node(depth);
    if (node.isBlock) {
      return { from: $head.before(depth), to: $head.after(depth) };
    }
  }
  return null;
}

/**
 * Get the line decoration for the current cursor position.
 * Applies a node decoration on the innermost block containing the cursor.
 */
function getActiveLineDecoration(state: EditorState): DecorationSet {
  const range = getActiveBlockRange(state);
  if (!range) return DecorationSet.empty;

  return DecorationSet.create(state.doc, [
    Decoration.node(range.from, range.to, {
      class: "id-active-line",
    }),
  ]);
}

/**
 * Create the active line highlight plugin.
 *
 * Adds a CSS class `id-active-line` to the block node containing the cursor.
 * Style this class in CSS for the visual effect.
 *
 * Recomputation is coalesced (#26211): the decoration depends only on
 * which block contains the cursor, so a transaction whose cursor is
 * still inside the previously decorated block (the common case during
 * held-key movement, where the cursor crosses many visual lines of one
 * code block) reuses the mapped decoration set instead of rebuilding
 * it. The set is rebuilt only when the active block's range actually
 * changes, so the final decoration after a burst is always exact.
 */
export function createActiveLinePlugin(): Plugin {
  return new Plugin({
    key: activeLineKey,
    state: {
      init(_, state) {
        return getActiveLineDecoration(state);
      },
      apply(tr, decorations, _oldState, newState) {
        // Only update when selection changes
        if (tr.selectionSet || tr.docChanged) {
          const mapped = decorations.map(tr.mapping, tr.doc);
          const range = getActiveBlockRange(newState);
          const existing = mapped.find();
          // Coalesce: the active block is unchanged, so the existing
          // decoration already highlights exactly the right node.
          if (
            (range === null && existing.length === 0) ||
            (range !== null &&
              existing.length === 1 &&
              existing[0].from === range.from &&
              existing[0].to === range.to)
          ) {
            // A selection-only transaction moves no positions, so the
            // previous set can be returned verbatim — the same instance,
            // which is what makes the coalescing observable (and free).
            return tr.docChanged ? mapped : decorations;
          }
          return getActiveLineDecoration(newState);
        }
        return decorations.map(tr.mapping, tr.doc);
      },
    },
    props: {
      decorations(state) {
        return activeLineKey.getState(state) ?? DecorationSet.empty;
      },
    },
  });
}
