// The form above a tool's result. tools.mjs says which fields each bespoke tool
// has, and semantic-fallback.mjs supplies verified fallback descriptors and
// safe schema-driven resolution for every remaining default_surface="semantic" app.
import { normalizeJobDescriptor, resolveToolDescriptor, schemaToJobs } from "./semantic-fallback.mjs";
import { jobCommands, safeText } from "./tools.mjs";

export { normalizeJobDescriptor, resolveToolDescriptor, schemaToJobs };

let formSeq = 0;

function safeErrorMessage(err, fallback = "Command failed.") {
  if (err === null || err === undefined) return fallback;
  try {
    if (typeof err === "string") return err.trim() || fallback;
    if (typeof err === "object") {
      const msg = safeText(err.message, "").trim();
      if (msg && msg !== "[object Object]") return msg;
    }
    const text = safeText(err, "").trim();
    return text && text !== "[object Object]" ? text : fallback;
  } catch {
    return fallback;
  }
}

function isCoarsePointer() {
  try {
    return Boolean(globalThis.matchMedia?.("(pointer: coarse)")?.matches);
  } catch {
    return false;
  }
}

/** The kind of input that suits a field's starting value. */
export function fieldType(field) {
  let start, colour, options, large;
  if (field && typeof field === "object") {
    try { start = field.start; } catch { start = undefined; }
    try { colour = field.colour; } catch { colour = false; }
    try { options = field.options; } catch { options = undefined; }
    try { large = field.large; } catch { large = false; }
  }
  const text = safeText(start);
  if (options) return "select";
  if (large) return "textarea";
  if (colour) return "color";
  if (/^\d{4}-\d\d-\d\d$/.test(text)) return "date";
  if (/^\d{4}-\d\d$/.test(text)) return "month";
  if (/^\d\d:\d\d$/.test(text) && Number(text.slice(0, 2)) < 24) return "time";
  return /^-?\d+(\.\d+)?$/.test(text) ? "number" : "text";
}

function control(field, value, inputId) {
  const type = fieldType(field);
  const tag = type === "select" ? "select" : type === "textarea" ? "textarea" : "input";
  const node = document.createElement(tag);
  node.id = inputId;
  node.name = field.name || inputId;
  if (type === "select") {
    node.replaceChildren(...field.options.map(({ value: option, name }) => new Option(name, option)));
  } else if (type === "textarea") {
    const startText = safeText(field.start);
    node.rows = Math.min(6, Math.max(2, startText.split("\n").length));
  } else if (type === "number") {
    // A number field drops what it cannot parse, so keep text and only ask for the number keys.
    const startText = safeText(field.start);
    node.type = "text";
    node.inputMode = startText.startsWith("-") ? "text" : "decimal";
  } else {
    node.type = type;
  }
  if (type !== "select" && type !== "color") {
    Object.assign(node, {
      autocomplete: "off",
      spellcheck: false,
      required: !field.optional,
    });
    if (field.placeholder) node.placeholder = field.placeholder;
  }
  if (!field.optional && type !== "select") node.setAttribute("aria-required", "true");
  node.setAttribute("autocapitalize", "off");
  node.value = safeText(value);
  return node;
}

/**
 * Validate filled values for `job`. Returns the first error message + index,
 * or `null` when all required fields are supplied.
 */
function validateJob(job, values) {
  for (let i = 0; i < job.fields.length; i++) {
    const field = job.fields[i];
    if (field.optional || field.options) continue;
    const raw = safeText(values[i]);
    if (!raw.trim()) {
      return { index: i, message: `Enter ${field.label}.` };
    }
  }
  return null;
}

function escapeRegex(text) {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/**
 * Recover a job's field values from one restored command string (the exact
 * text a previous submit sent). Returns `{ index, values }` for the first
 * template that matches whole, or `null`. Only templates naming distinct
 * fields once are considered, so a value is never guessed from a repeated
 * slot; a required field that comes back empty disqualifies the template.
 */
export function restoredJobValues(job, command) {
  const text = safeText(command).trim();
  if (!text) return null;
  const fields = Array.isArray(job?.fields) ? job.fields : [];
  const templates = Array.isArray(job?.commands) ? job.commands : [];
  for (const pieces of templates) {
    if (!Array.isArray(pieces) || !pieces.length) continue;
    const seen = [];
    let source = "^", literalLength = 0, usable = true;
    for (const piece of pieces) {
      if (typeof piece === "number") {
        if (!Number.isInteger(piece) || piece < 0 || piece >= fields.length || seen.includes(piece)) {
          usable = false;
          break;
        }
        seen.push(piece);
        source += "([\\s\\S]+?)";
      } else {
        const literal = safeText(piece);
        literalLength += literal.trim().length;
        source += escapeRegex(literal);
      }
    }
    if (!usable || !literalLength || !seen.length) continue;
    const match = new RegExp(source + "\\s*$", "s").exec(text);
    if (!match) continue;
    const values = fields.map(field => safeText(field?.start));
    seen.forEach((index, offset) => {
      values[index] = safeText(match[offset + 1]).trim();
    });
    if (values.some((value, index) => !safeText(value).trim() && !fields[index]?.optional)) continue;
    return { values };
  }
  return null;
}

/**
 * Build one tool's accessible, theme-aware form, or `null` when neither
 * `tools.mjs`, an explicit `options.schema`, nor `semantic-fallback.mjs`
 * describes `id`. `send` receives the generated list of command strings.
 * The returned root exposes `applyRestored({ command })` and
 * `clearRestored()` so the player can show a reopened calculation's inputs
 * instead of unrelated starter values.
 */
export function createToolForm(id, send, options = {}) {
  const resolved = resolveToolDescriptor(id, { schema: options?.schema });
  if (!resolved) return null;

  const { jobs, source } = resolved;
  const filled = jobs.map(job => job.fields.map(field => field.start));
  const instanceId = `tool-form-${++formSeq}`;
  const errorId = `${instanceId}-error`;
  const outputId = `${instanceId}-output`;

  const root = document.createElement("section");
  const tabs = document.createElement("div");
  const form = document.createElement("form");
  const errorBox = document.createElement("p");
  const outputBox = document.createElement("output");

  root.className = "tool-form";
  root.setAttribute("role", "region");
  root.setAttribute("aria-label", typeof options?.title === "string" && options.title.trim() ? `${options.title.trim()} inputs` : "Inputs");
  root.dataset.toolId = resolved.id;
  root.dataset.toolSource = source;

  tabs.className = "tool-jobs";
  tabs.setAttribute("role", "group");
  tabs.setAttribute("aria-label", "Actions");

  form.noValidate = true;

  errorBox.id = errorId;
  errorBox.className = "tool-form-error";
  errorBox.setAttribute("role", "alert");
  errorBox.hidden = true;

  outputBox.id = outputId;
  outputBox.className = "tool-form-output";
  outputBox.setAttribute("aria-live", "polite");
  outputBox.hidden = !options?.showOutput && !options?.initialOutput;
  if (options?.initialOutput) outputBox.textContent = safeText(options.initialOutput);

  function setError(message, invalidNode) {
    const text = typeof message === "string" ? message.trim() : "";
    for (const el of form.querySelectorAll("[aria-invalid]")) {
      el.removeAttribute("aria-invalid");
      if (el.getAttribute("aria-describedby") === errorId) el.removeAttribute("aria-describedby");
    }
    if (!text) {
      errorBox.textContent = "";
      errorBox.hidden = true;
      return;
    }
    errorBox.textContent = text;
    errorBox.hidden = false;
    if (invalidNode) {
      invalidNode.setAttribute("aria-invalid", "true");
      invalidNode.setAttribute("aria-describedby", errorId);
      invalidNode.focus?.();
    }
  }

  function setOutput(text) {
    const value = safeText(text);
    outputBox.textContent = value;
    outputBox.hidden = !value && !options?.showOutput;
  }

  let current = 0;
  let submitSeq = 0;
  let fieldNodes = [];

  function show(index) {
    submitSeq++;
    current = index;
    setError("");
    [...tabs.children].forEach((tab, i) => tab.setAttribute("aria-pressed", String(i === index)));
    const job = jobs[index];
    fieldNodes = [];

    const fieldsMarkup = job.fields.map((field, i) => {
      const label = document.createElement("label");
      const name = document.createElement("span");
      const inputId = `${instanceId}-j${index}-f${i}`;
      const node = control(field, filled[index][i], inputId);
      label.htmlFor = inputId;
      name.textContent = field.label + (field.optional ? " (optional)" : "");
      if (field.large) label.className = "wide";
      node.addEventListener("input", () => {
        filled[index][i] = node.value;
        if (!errorBox.hidden) setError("");
      });
      fieldNodes.push(node);
      label.append(name, node);
      return label;
    });

    const go = document.createElement("button");
    go.type = "submit";
    go.className = "primary";
    go.textContent = job.name;

    const reset = document.createElement("button");
    reset.type = "button";
    reset.className = "tool-reset";
    reset.textContent = "Reset";
    reset.addEventListener("click", () => {
      submitSeq++;
      filled[current] = job.fields.map(field => field.start);
      setError("");
      setOutput(options?.initialOutput ?? "");
      show(current);
      options?.onReset?.(job);
    });

    form.replaceChildren(...fieldsMarkup, go, reset);
  }

  jobs.forEach(({ name }, i) => {
    const tab = document.createElement("button");
    tab.type = "button";
    tab.textContent = name;
    tab.addEventListener("click", () => show(i));
    tabs.append(tab);
  });

  form.addEventListener("submit", event => {
    event.preventDefault();
    const seq = ++submitSeq;
    const job = jobs[current];
    const invalid = validateJob(job, filled[current]);
    if (invalid) {
      setError(invalid.message, fieldNodes[invalid.index]);
      return;
    }
    const commands = jobCommands(job, filled[current]).filter(cmd => safeText(cmd).trim().length > 0);
    if (!commands.length) {
      setError("Enter a value before submitting.", fieldNodes[0]);
      return;
    }
    setError("");
    if (isCoarsePointer()) document.activeElement?.blur?.();
    if (typeof send !== "function") return;
    try {
      const result = send(commands);
      if (result && typeof result.then === "function") {
        Promise.resolve(result).then(
          resolved => {
            if (seq !== submitSeq) return;
            if (resolved !== undefined && resolved !== null && typeof resolved !== "object") {
              setOutput(resolved);
            }
          },
          err => {
            if (seq !== submitSeq) return;
            setError(safeErrorMessage(err));
          },
        );
      } else if (seq === submitSeq && result !== undefined && result !== null && typeof result !== "object") {
        setOutput(result);
      }
    } catch (err) {
      if (seq === submitSeq) setError(safeErrorMessage(err));
    }
  });

  if (jobs.length > 1) root.append(tabs);
  root.append(form, errorBox, outputBox);
  show(0);

  root.setError = setError;
  root.clearError = () => setError("");
  root.setOutput = setOutput;
  root.applyRestored = command => {
    for (let index = 0; index < jobs.length; index++) {
      const restored = restoredJobValues(jobs[index], command);
      if (!restored) continue;
      filled[index] = restored.values;
      show(index);
      return true;
    }
    return false;
  };
  root.clearRestored = () => {
    filled.forEach((values, index) => {
      filled[index] = jobs[index].fields.map(field => field.start);
    });
    show(current);
  };
  return root;
}
