import { validate } from "./model.mjs";
import { definition } from "./tools.mjs";

export const maxOptions = 8;
export function summary({data}) {
  const details = definition(data.app).fields.map(({label,name})=>label + " " + data[name]);
  if (data.items) details.push(...data.items.map(i=>i.amount+" "+i.label));
  return details.join(" · ");
}

export function comparisonTable(id, options) {
  const tool = definition(id);
  if (!tool || !options.length || options.length > maxOptions || options.some(x=>x.data.app !== id))
    throw new Error("Choose results from one calculator.");
  const ingredients = id === "recipe-scaler";
  const headers = ["Option", ...tool.fields.map(f=>f.label), ...(ingredients ? ["Ingredients"] : []), "Result"];
  const rows = [];
  for (const {label,data,lines} of options) {
    rows.push([label, ...tool.fields.map(f=>data[f.name]),
      ...(ingredients ? [data.items.map(i=>i.amount+" "+i.label).join("\n")] : []),
      lines.join("\n")]);
  }
  return {headers,rows};
}

// A workspace contains an unfinished form and up to eight completed inputs.
// Never trust stored result lines. The guest recreates them on every load.
export const workspaceFormat = "id.everyday.workspace/v1";
export const maxWorkspaceBytes = 128 * 1024;
const utf8 = new TextEncoder();

function requireField(ok) {
  if (!ok) throw new Error("Invalid calculator workspace.");
}
function numeric(value) {
  // Number inputs can hold empty, negative or out-of-range drafts.
  requireField(typeof value === "string" && value.length<=128 &&
    (!value || (/^-?(?:\d+|\d*\.\d+)(?:[eE][+-]?\d+)?$/.test(value) && Number.isFinite(Number(value)))));
  return value;
}
function draftFields(draft) {
  const tool = definition(draft?.app);
  requireField(tool && draft.version===1);
  const clean = {version:1,app:tool.id};
  for (const field of tool.fields) {
    const value = draft[field.name];
    if (field.type==="time") {
      requireField(typeof value==="string" && (!value || /^(?:[01]\d|2[0-3]):[0-5]\d$/.test(value)));
      clean[field.name] = value;
    } else clean[field.name] = numeric(value);
  }
  if (tool.id==="recipe-scaler") {
    requireField(Array.isArray(draft.items) && draft.items.length>0 && draft.items.length<=32);
    clean.items = draft.items.map(item=>{
      requireField(typeof item?.label==="string" && item.label.length<=60 && !/[\r\n]/.test(item.label));
      return {amount:numeric(item.amount),label:item.label};
    });
  }
  return clean;
}
function workspace(draft,pins) {
  const clean = draftFields(draft);
  requireField(Array.isArray(pins) && pins.length<=maxOptions);
  const names = new Set();
  const options = pins.map(({label,data})=>{
    requireField(typeof label==="string" && /^Option [1-8]$/.test(label) && !names.has(label));
    names.add(label);
    requireField(data?.app===clean.app);
    return {label,data:validate(data)};
  });
  return {format:workspaceFormat,draft:clean,pins:options};
}
export function workspaceText(draft,pins) {
  const text = JSON.stringify(workspace(draft,pins));
  requireField(utf8.encode(text).length<=maxWorkspaceBytes);
  return text;
}
export function readWorkspace(text,expectedApp) {
  try {
    requireField(typeof text==="string" && utf8.encode(text).length<=maxWorkspaceBytes);
    const doc = JSON.parse(text);
    requireField(doc.format===workspaceFormat && (!expectedApp || doc.draft.app===expectedApp));
    return workspace(doc.draft,doc.pins);
  } catch {
    throw new Error("Invalid calculator workspace. Your current inputs are unchanged.");
  }
}
