// The ID editor's ProseMirror block, list and inline commands work with
// both a selection and the insertion point. Keep the toolbar and keymap in sync.
import {baseKeymap, chainCommands, lift, setBlockType, toggleMark, wrapIn} from "prosemirror-commands";
import {history, redo, undo} from "prosemirror-history";
import {InputRule, inputRules, textblockTypeInputRule, undoInputRule, wrappingInputRule} from "prosemirror-inputrules";
import {keymap} from "prosemirror-keymap";
import {liftListItem, sinkListItem, splitListItem, wrapInList} from "prosemirror-schema-list";
import {schema, validLink} from "./schema.mjs";

const {nodes, marks} = schema;

function markdown(pattern, type) {
  return new InputRule(pattern, (state, match, from, to) => {
    const [, prefix, text, href] = match;
    if (href && !validLink(href)) return null;
    const mark = type.create(href ? {href} : null);
    const tr = state.tr.replaceWith(from + prefix.length, to, schema.text(text, [mark]));
    return tr.removeStoredMark(type);
  });
}

export function formattingPlugins(showLink) {
  return [
    inputRules({rules:[
      textblockTypeInputRule(/^(#{1,6})\s$/, nodes.heading, m => ({level:m[1].length})),
      textblockTypeInputRule(/^\x60\x60\x60\s$/, nodes.code_block),
      wrappingInputRule(/^\s*>\s$/, nodes.blockquote),
      wrappingInputRule(/^\s*[-+*]\s$/, nodes.bullet_list),
      wrappingInputRule(/^(\d{1,9})\.\s$/, nodes.ordered_list, m => ({order:Number(m[1])}),
        (m, node) => node.childCount + node.attrs.order === Number(m[1])),
      markdown(/(^|[\s(])\*\*([^*\n]+)\*\*$/, marks.strong),
      markdown(/(^|[\s(])\*([^*\n]+)\*$/, marks.em),
      markdown(/(^|[\s(])~~([^~\n]+)~~$/, marks.strikethrough),
      markdown(/(^|[\s(])\x60([^\x60\n]+)\x60$/, marks.code),
      markdown(/()\[([^\]\n]+)\]\(([^()\s]+)\)$/, marks.link),
    ]}),
    history(),
    keymap({
      "Mod-b":toggleMark(marks.strong), "Mod-i":toggleMark(marks.em),
      "Mod-Shift-s":toggleMark(marks.strikethrough), "Mod-k":showLink,
      "Mod-z":undo, "Shift-Mod-z":redo, "Mod-y":redo, Backspace:undoInputRule,
      Enter:splitListItem(nodes.list_item),
      "Shift-Enter":chainCommands((state, dispatch) => {
        if (!state.selection.$from.parent.type.spec.code) return false;
        if (dispatch) dispatch(state.tr.insertText("\n").scrollIntoView());
        return true;
      }, (state, dispatch) => {
        if (dispatch) dispatch(state.tr.replaceSelectionWith(nodes.hard_break.create()).scrollIntoView());
        return true;
      }),
      Tab:sinkListItem(nodes.list_item), "Shift-Tab":liftListItem(nodes.list_item),
    }),
    keymap(baseKeymap),
  ];
}

function block(state, type) {
  const {$from} = state.selection;
  for (let depth = $from.depth; depth; depth--) if ($from.node(depth).type === type) return true;
  return false;
}

function marked(state, type) {
  const {empty, from, to, $from} = state.selection;
  return empty ? !!type.isInSet(state.storedMarks || $from.marks()) : state.doc.rangeHasMark(from, to, type);
}

export function toolbar(root, view, insertImage) {
  const bar = document.createElement("div");
  bar.className = "page-tools";
  bar.setAttribute("role", "group");
  bar.setAttribute("aria-label", "Text formatting");
  const updates = [];
  function button(parent, label, text, click) {
    const b = document.createElement("button");
    b.type = "button";
    b.title = label;
    b.setAttribute("aria-label", label);
    b.textContent = text;
    b.addEventListener("mousedown", event => event.preventDefault());
    b.addEventListener("click", click);
    parent.append(b);
    return b;
  }
  function run(command) {
    if (!view.editable) return;
    command(view.state, view.dispatch, view);
    view.focus();
  }
  function tool(label, text, command, active) {
    const b = button(bar, label, text, () => run(command));
    updates.push(state => {
      b.disabled = !command(state);
      if (active) b.setAttribute("aria-pressed", String(active(state)));
    });
    return b;
  }
  const style = document.createElement("select");
  style.setAttribute("aria-label", "Paragraph style");
  const styles = ["Text", "Heading 1", "Heading 2", "Heading 3", "Heading 4", "Heading 5", "Heading 6", "Code block"];
  styles.forEach((name, index) => style.add(new Option(name, String(index))));
  style.addEventListener("change", () => {
    const index = style.selectedIndex;
    if (index === 0 || index === 7) run(setBlockType(index ? nodes.code_block : nodes.paragraph));
    else run(setBlockType(nodes.heading, {level:index}));
  });
  bar.append(style);
  updates.push(state => {
    const parent = state.selection.$from.parent;
    style.selectedIndex = parent.type === nodes.heading ? parent.attrs.level : parent.type === nodes.code_block ? 7 : 0;
  });
  for (const [label, text, mark] of [["Bold","B",marks.strong], ["Italic","I",marks.em],
      ["Strikethrough","S",marks.strikethrough], ["Inline code","<>",marks.code]]) {
    tool(label, text, toggleMark(mark), state => marked(state, mark)).className = "tool-" + mark.name;
  }
  const links = document.createElement("form");
  links.className = "page-link";
  links.hidden = true;
  const url = document.createElement("input");
  url.placeholder = "https://… or /try/…";
  url.inputMode = "url";
  url.maxLength = 2048;
  url.required = true;
  url.setAttribute("aria-label", "Link address");
  url.addEventListener("input", () => url.setCustomValidity(""));
  links.append(url);
  function close() { links.hidden = true; view.focus(); }
  function showLink() {
    if (!view.editable) return false;
    if (!links.hidden) close();
    else {
      url.value = "";
      url.setCustomValidity("");
      links.hidden = false;
      url.focus();
    }
    return true;
  }
  const insertLink = button(bar, "Insert link", "Link", showLink);
  updates.push(state => { insertLink.disabled = !state.selection.$from.parent.type.allowsMarkType(marks.link); });
  const remove = button(bar, "Remove link", "Unlink", () => {
    const {from, to} = view.state.selection;
    run((state, dispatch) => {
      let a = from, b = to;
      if (a === b) {
        const {$from} = state.selection;
        const mark = marks.link.isInSet($from.marks());
        if (!mark) return false;
        const {parent} = $from;
        let i = $from.index();
        while (i > 0 && mark.isInSet(parent.child(i - 1).marks)) i--;
        a = b = $from.posAtIndex(i);
        while (i < parent.childCount && mark.isInSet(parent.child(i).marks)) b += parent.child(i++).nodeSize;
      }
      dispatch(state.tr.removeMark(a, b, marks.link).removeStoredMark(marks.link));
      return true;
    });
  });
  updates.push(state => { remove.hidden = !marked(state, marks.link); });
  const add = document.createElement("button");
  add.type = "submit";
  add.textContent = "Apply";
  links.append(add);
  button(links, "Cancel link", "Cancel", close);
  links.addEventListener("keydown", event => { if (event.key === "Escape") close(); });
  links.addEventListener("submit", event => {
    event.preventDefault();
    const href = url.value.trim();
    if (!validLink(href)) {
      url.setCustomValidity("Use an http or https address, or a /try/ link.");
      url.reportValidity();
      return;
    }
    if (!view.editable) return;
    const {tr, selection} = view.state;
    const mark = marks.link.create({href});
    if (selection.empty) tr.replaceSelectionWith(schema.text(href, [mark]), false);
    else tr.addMark(selection.from, selection.to, mark);
    view.dispatch(tr.removeStoredMark(marks.link));
    close();
  });

  const picker = document.createElement("input");
  picker.type = "file";
  picker.accept = "image/png,image/jpeg,image/webp";
  picker.hidden = true;
  picker.addEventListener("change", () => {
    if (picker.files?.[0]) insertImage(picker.files[0]);
    picker.value = "";
  });
  const image = button(bar, "Insert image", "Image", () => picker.click());
  updates.push(state => { image.disabled = !!state.selection.$from.parent.type.spec.code; });
  for (const [label, text, type] of [["Bullet list","• List",nodes.bullet_list],
      ["Numbered list","1. List",nodes.ordered_list], ["Block quote","Quote",nodes.blockquote]]) {
    const list = type !== nodes.blockquote;
    const wrap = list ? wrapInList(type) : wrapIn(type);
    const unwrap = list ? liftListItem(nodes.list_item) : lift;
    tool(label, text, (state, dispatch) => (block(state, type) ? unwrap : wrap)(state, dispatch),
      state => block(state, type));
  }
  tool("Undo", "Undo", undo);
  tool("Redo", "Redo", redo);
  // Touch screens have no persistent indication that a toolbar can scroll.
  // Keep images in the first row and make the remaining commands discoverable.
  const extras = document.createElement("div");
  extras.className = "page-extra";
  const more = button(bar, "More formatting", "•••", () => {
    more.setAttribute("aria-expanded", String(more.getAttribute("aria-expanded") !== "true"));
  });
  more.className = "page-more";
  more.setAttribute("aria-expanded", "false");
  for (const control of [...bar.children]) {
    if (control !== style && control !== image && control !== more &&
        !control.matches(".tool-strong, .tool-em")) extras.append(control);
  }
  extras.addEventListener("click", () => more.setAttribute("aria-expanded", "false"));
  bar.append(extras);
  root.prepend(bar, links, picker);
  return {
    update() {
      bar.hidden = !view.editable;
      if (!view.editable) links.hidden = true;
      else for (const update of updates) update(view.state);
    },
    showLink,
  };
}
