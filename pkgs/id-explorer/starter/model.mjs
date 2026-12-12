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
  if (app === "bill-split") {
    return { version: 1, app, bill: decimal(data.bill, 0, 999999.99, 2),
      people: decimal(data.people, 1, 100), tip: decimal(data.tip, 0, 100) };
  }
  if (app !== "recipe-scaler" || !Array.isArray(data.items) || data.items.length < 1 || data.items.length > 32) {
    throw new Error("Choose a bill or a recipe with 1 to 32 ingredients.");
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
  return { version: 1, app, base: decimal(data.base, 1, 1000), target: decimal(data.target, 1, 1000), items };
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
  const commands = data.app === "bill-split"
    ? [["split", data.bill, data.people, data.tip]]
    : data.items.map(({ amount, label }) => ["scale", data.base, data.target, amount, label]);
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
