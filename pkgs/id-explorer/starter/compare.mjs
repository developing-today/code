import { definition } from "./tools.mjs";

export const maxOptions = 8;
export function summary({data}) {
  const details = definition(data.app).fields.map(({label,name})=>label + " " + data[name]);
  if (data.items) details.push(...data.items.map(i=>i.amount+" "+i.label));
  return details.join(" · ");
}

// Quote every cell and prevent spreadsheet interpretation of text supplied
// by a user or a guest. Reopening editable inputs uses the JSON codec.
function cell(value) {
  const text = String(value);
  const literal = /^(?:[\t\r\n]|[\s\p{Cc}\p{Cf}]*[=+@\-＝＋＠－])/u.test(text) ? "'"+text : text;
  return '"' + literal.replaceAll('"','""') + '"';
}

export function comparisonCSV(id, options) {
  const tool = definition(id);
  if (!tool || !options.length || options.length > maxOptions || options.some(x=>x.data.app !== id))
    throw new Error("Choose results from one calculator.");
  const ingredients = id === "recipe-scaler";
  const rows = [["Option", ...tool.fields.map(f=>f.label), ...(ingredients ? ["Ingredients"] : []), "Result"]];
  for (const {label,data,lines} of options) {
    rows.push([label, ...tool.fields.map(f=>data[f.name]),
      ...(ingredients ? [data.items.map(i=>i.amount+" "+i.label).join("\n")] : []),
      lines.join("\n")]);
  }
  return rows.map(row=>row.map(cell).join(",")).join("\r\n")+"\r\n";
}
