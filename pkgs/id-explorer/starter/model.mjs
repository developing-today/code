import { definition } from "./tools.mjs";

// Portable, versioned *inputs*. A file cannot select a module URL, supply
// commands or inject rendered results. Recompute everything with Roc.
const utf8 = new TextEncoder();
export const maxFileBytes = 16384;

function decimal(value, min, max, digits = 0) {
  if (typeof value !== "string" || !/^\d{1,6}(\.\d{1,3})?$/.test(value) ||
      (value.split(".")[1]?.length ?? 0) > digits || Number(value) < min || Number(value) > max) {
    throw new Error("Use numbers from " + min + " to " + max + (digits ? " with up to " + digits + " decimal places." : " with no decimals."));
  }
  return value;
}

export function validate(data) {
  if (data?.version !== 1) throw new Error("Choose a file downloaded from Everyday apps.");
  const { app } = data;
  const tool = definition(app);
  if (!tool) throw new Error("Choose a supported calculator.");
  const clean = {version:1, app};
  for (const field of tool.fields) {
    const value = data[field.name];
    if (field.type === "time") {
      if (typeof value !== "string" || !/^(?:[01][0-9]|2[0-3]):[0-5][0-9]$/.test(value)) {
        throw new Error("Enter a time in hours and minutes.");
      }
      clean[field.name] = value;
    } else {
      try { clean[field.name] = decimal(value, field.min, field.max, field.digits); }
      catch (error) { throw new Error(field.label + " — " + error.message); }
    }
  }
  if (app === "shift-hours") {
    // Refuse impossible shifts before replacing a form from a save.
    const minutes = t=>60*Number(t.slice(0,2))+Number(t.slice(3));
    const duration = (minutes(clean.end)-minutes(clean.start)+1440)%1440;
    if (!duration) throw new Error("Choose different start and end times.");
    if (Number(clean.unpaid) >= duration) throw new Error("The unpaid break must be shorter than the shift.");
  }
  if (app === "reading-pace" && Number(clean.done) > Number(clean.pages)) {
    throw new Error("Pages finished cannot exceed the book length.");
  }
  if (app !== "recipe-scaler") return clean;
  if (!Array.isArray(data.items) || data.items.length < 1 || data.items.length > 32) {
    throw new Error("Include between 1 and 32 ingredients.");
  }
  const seen = new Set();
  const items = data.items.map(item => {
    if (typeof item?.label !== "string" || /[\u0000-\u001f\u007f\u2028\u2029]/u.test(item.label) ||
        !item.label.trim() || utf8.encode(item.label).length > 60) {
      throw new Error("Give each ingredient a short name and unit, such as cups flour.");
    }
    const label = item.label.trim().replace(/ +/g, " ");
    if (seen.has(label)) throw new Error("Combine repeated ingredients or give them different names.");
    seen.add(label);
    return { amount: decimal(item.amount, 0.001, 999999.999, 3), label };
  });
  return {...clean,items};
}

export function parseFile(text) {
  if (utf8.encode(text).length > maxFileBytes) throw new Error("This file exceeds 16 KB.");
  try {
    return validate(JSON.parse(text));
  } catch {
    throw new Error("This isn’t a valid Everyday apps file. Your current inputs are unchanged.");
  }
}

export function calculate(module, input) {
  const data = validate(input);
  const {verb,fields} = definition(data.app);
  const args = [verb, ...fields.map(field=>data[field.name])];
  const commands = data.app === "recipe-scaler"
    ? data.items.map(({amount,label})=>[...args,amount,label]) : [args];
  let records;
  for (const fields of commands) {
    module.update(1, fields.join(" "));
    records = module.records();
    if (records?.app_id !== data.app || !Array.isArray(records.lines) || !records.lines.every(line => typeof line === "string")) {
      throw new Error("The app could not return a result. Reload and try again.");
    }
    if (records.ok !== true) throw new Error(records.message || "Please check these values.");
  }
  return records.lines;
}
