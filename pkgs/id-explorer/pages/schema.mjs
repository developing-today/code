// The original ID editor uses ProseMirror's basic schema plus lists. Keep
// this hosted subset DOM-free so the Worker checks the exact same document.
import {Node, Schema} from "prosemirror-model";
import {schema as basic} from "prosemirror-schema-basic";
import {addListNodes} from "prosemirror-schema-list";
import {decodeRaster} from "../src/graph-media.mjs";

const invalid = () => { throw new RangeError("Invalid page content."); };
const object = value => value !== null && typeof value === "object" && !Array.isArray(value);
const label = s => s == null || (typeof s === "string" && s.length <= 512 && !/[\u0000-\u001f]/.test(s));
const checks = {
  heading: {level: n => Number.isInteger(n) && n >= 1 && n <= 6},
  ordered_list: {order: n => Number.isSafeInteger(n) && n >= 0 && n <= 999999999},
  link: {href: validLink, title: label},
  image: {src: safeImage, alt: label, title: label},
};

export function validLink(value) {
  if (typeof value !== "string" || value.length > 2048 || /[\s\\\u0000-\u001f\u007f]/.test(value)) return false;
  try {
    const url = new URL(value, "https://local.invalid/");
    return (value.startsWith("/try/") && url.pathname.startsWith("/try/") ||
      /^https?:\/\//i.test(value)) && !url.username && !url.password;
  } catch { return false; }
}

export const IMAGE_LIMIT = 140 * 1024;
function safeImage(value, verified) {
  if (typeof value !== "string" || value.length > 32 + 4 * Math.ceil(IMAGE_LIMIT / 3)) return false;
  if (verified?.has(value)) return true;
  const bytes = decodeRaster(value);
  if (!bytes || bytes.length > IMAGE_LIMIT) return false;
  verified?.add(value);
  return true;
}

export function allowedAttrs(type, attrs, verified) {
  if (attrs === undefined) return true;
  const rule = Object.hasOwn(checks, type) ? checks[type] : {};
  return object(attrs) && Object.keys(attrs).every(key =>
    Object.hasOwn(rule, key) && rule[key](attrs[key], verified));
}

// Keep the original editor's list-start rule. Non-decimal paste attributes
// must never turn into a different number when serialized.
function order(value) {
  const str = value?.trim();
  return /^\d{1,9}$/.test(str) ? Number(str) : 1;
}
const lists = addListNodes(basic.spec.nodes, "paragraph block*", "block");
const nodes = lists
  .update("ordered_list", {
    ...lists.get("ordered_list"),
    parseDOM: [{tag:"ol", getAttrs: el => ({order: order(el.getAttribute("start"))})}],
  })
  .update("image", {
    ...lists.get("image"),
    parseDOM: [{tag:"img[src]", getAttrs: el => {
      const attrs = {src:el.getAttribute("src"), alt:el.getAttribute("alt"), title:el.getAttribute("title")};
      return allowedAttrs("image", attrs) ? attrs : false;
    }}],
    toDOM(node) {
      const {src, alt, title} = node.attrs;
      return ["img", {src, alt:alt || "", title}];
    },
  });
const marks = basic.spec.marks
  .update("link", {
    ...basic.spec.marks.get("link"),
    parseDOM: [{tag:"a[href]", getAttrs: el => {
      const attrs = {href:el.getAttribute("href"), title:el.getAttribute("title")};
      return allowedAttrs("link", attrs) ? attrs : false;
    }}],
    toDOM(mark) {
      const {href, title} = mark.attrs;
      return ["a", {href, title, target:"_blank", rel:"noopener noreferrer"}, 0];
    },
  })
  .addToEnd("strikethrough", {
    parseDOM: [{tag:"s"}, {tag:"del"}, {tag:"strike"}],
    toDOM() { return ["s", 0]; },
  });

export const schema = new Schema({nodes, marks});
export const emptyDoc = {type:"doc", content:[{type:"paragraph"}]};

function checkShape(node, type) {
  if (!object(node) || typeof node.type !== "string" || !Object.hasOwn(type, node.type) ||
      !allowedAttrs(node.type, node.attrs)) invalid();
}

export function validateDoc(value, verified) {
  // Bound untrusted nesting *before* ProseMirror's recursive conversion.
  const parsed = value instanceof Node;
  const queue = [[value, 0]];
  let count = 0;
  while (queue.length) {
    const [node, depth] = queue.pop();
    if (++count > 20000 || depth > 40) invalid();
    if (parsed) {
      if (!allowedAttrs(node.type.name, node.attrs, verified)) invalid();
      for (const mark of node.marks) if (!allowedAttrs(mark.type.name, mark.attrs)) invalid();
      node.forEach(child => queue.push([child, depth + 1]));
    } else {
      checkShape(node, schema.nodes);
      if (Object.keys(node).some(k => !["type","attrs","marks","text","content"].includes(k))) invalid();
      if (node.type === "text" ? (typeof node.text !== "string" || !node.text || node.content !== undefined)
          : node.text !== undefined) invalid();
      if (node.marks !== undefined) {
        if (!Array.isArray(node.marks) || node.marks.length > 8) invalid();
        for (const mark of node.marks) {
          checkShape(mark, schema.marks);
          if (Object.keys(mark).some(k => !["type","attrs"].includes(k))) invalid();
        }
      }
      if (node.content !== undefined) {
        if (!Array.isArray(node.content) || node.content.length > 20000) invalid();
        for (const child of node.content) queue.push([child, depth + 1]);
      }
    }
  }
  const doc = parsed ? value : schema.nodeFromJSON(value);
  if (doc.type !== schema.topNodeType || doc.marks.length) invalid();
  doc.check();
  return doc;
}
