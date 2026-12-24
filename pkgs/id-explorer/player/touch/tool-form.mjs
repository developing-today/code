// The form above a tool's result. tools.mjs says which fields each tool has.
import { jobCommands, readJob, tools } from "./tools.mjs";

/** The kind of input that suits a field's starting value. */
export function fieldType({ start, colour, options, large }) {
  if (options) return "select";
  if (large) return "textarea";
  if (colour) return "color";
  if (/^\d{4}-\d\d-\d\d$/.test(start)) return "date";
  if (/^\d{4}-\d\d$/.test(start)) return "month";
  if (/^\d\d:\d\d$/.test(start) && Number(start.slice(0, 2)) < 24) return "time";
  return /^-?\d+(\.\d+)?$/.test(start) ? "number" : "text";
}

function control(field, value) {
  const type = fieldType(field), node = document.createElement({ select: "select", textarea: "textarea" }[type] ?? "input");
  if (type === "select") node.replaceChildren(...field.options.map(({ value: option, name }) => new Option(name, option)));
  else if (type === "textarea") node.rows = Math.min(6, Math.max(2, field.start.split("\n").length));
  // A number field drops what it cannot parse, so keep text and only ask for the number keys.
  else if (type === "number") { node.type = "text"; node.inputMode = field.start.startsWith("-") ? "text" : "decimal"; }
  else node.type = type;
  if (type !== "select" && type !== "color") Object.assign(node, { autocomplete: "off", spellcheck: false, required: !field.optional });
  node.setAttribute("autocapitalize", "off");
  node.value = value;
  return node;
}

/** One tool's form, or null when it has none. `send` takes the list of commands. */
export function createToolForm(id, send) {
  if (!Object.hasOwn(tools, id)) return null;
  const jobs = tools[id].map(readJob), filled = jobs.map(job => job.fields.map(field => field.start));
  const root = document.createElement("section"), tabs = document.createElement("div"), form = document.createElement("form");
  root.className = "tool-form";
  root.setAttribute("aria-label", "Inputs");
  tabs.className = "tool-jobs";
  let current = 0;
  function show(index) {
    current = index;
    [...tabs.children].forEach((tab, i) => tab.setAttribute("aria-pressed", String(i === index)));
    const go = document.createElement("button");
    go.type = "submit";
    go.className = "primary";
    go.textContent = jobs[index].name;
    form.replaceChildren(...jobs[index].fields.map((field, i) => {
      const label = document.createElement("label"), name = document.createElement("span"), node = control(field, filled[index][i]);
      name.textContent = field.label + (field.optional ? " (optional)" : "");
      if (field.large) label.className = "wide";
      node.addEventListener("input", () => { filled[index][i] = node.value; });
      label.append(name, node);
      return label;
    }), go);
  }
  jobs.forEach(({ name }, i) => {
    const tab = document.createElement("button");
    tab.type = "button";
    tab.textContent = name;
    tab.onclick = () => show(i);
    tabs.append(tab);
  });
  form.addEventListener("submit", event => {
    event.preventDefault();
    if (matchMedia("(pointer: coarse)").matches) document.activeElement?.blur();
    send(jobCommands(jobs[current], filled[current]));
  });
  if (jobs.length > 1) root.append(tabs);
  root.append(form);
  show(0);
  return root;
}
