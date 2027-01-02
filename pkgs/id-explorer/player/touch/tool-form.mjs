// The form above a tool's result. tools.mjs says which fields each bespoke tool
// has, and semantic-fallback.mjs supplies verified fallback descriptors and
// safe schema-driven resolution for every remaining default_surface="semantic" app.
import { normalizeJobDescriptor, resolveToolDescriptor, schemaToJobs } from "./semantic-fallback.mjs";
import { jobCommands, safeText } from "./tools.mjs";
import { attachAutoHints } from "../auto-hints.mjs";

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
  if (Array.isArray(options) && options.length > 0) return "select";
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
// Contacts lowercases both tokens in App.roc. Keep the original command intact.
const contactAddRules = [
  {
    hint: "16–128 letters (A–Z) or digits, e.g. abcdefgh12345678.",
    pattern: /^[A-Za-z0-9]{16,128}$/,
    message: "Enter a key of 16–128 letters (A–Z) or digits without spaces or punctuation.",
  },
  {
    hint: "Local alias, e.g. sky-blue. Use 1–32 letters (A–Z), digits, hyphens, underscores or dots. No spaces. “all” is reserved.",
    pattern: /^(?!all$)[a-z0-9._-]{1,32}$/i,
    message: "Enter a valid local alias without spaces, e.g. sky-blue.",
  },
];

function fieldRule(id, job, index) {
  return id === "contacts" && job.name === "Add" ? contactAddRules[index] : null;
}

// Only exact built-in locations may flow from guest records into an Open
// command. Never copy a query, credentials or arbitrary page text.
const navigationFixtures = new Map([
  ["gemini-viewer", ["url", new Set(["", "about", "redirect", "target", "loop", "input", "secret",
    "temp-fail", "missing", "cert-required"].map(path => "gemini://capsule.local:1965/" + path))]],
  ["gopher-viewer", ["selector", new Set(["/", "/doc/1", "/dir/guides"])]],
  ["html-viewer", ["path", new Set(["/", "/sample", "/embed", "/xss", "/apps/docs-viewer",
    "/apps/graph-explorer", "/apps/qr", "/apps/gopher-viewer", "/apps/gemini-viewer"])]],
]);

function validateJob(id, job, values) {
  for (let i = 0; i < job.fields.length; i++) {
    const field = job.fields[i];
    if (field.optional || (Array.isArray(field.options) && field.options.length > 0)) continue;
    const raw = safeText(values[i]);
    const rule = fieldRule(id, job, i);
    if (rule && !rule.pattern.test(raw.trim())) return { index: i, message: rule.message };
    if (!raw.trim()) {
      return { index: i, message: `Enter ${field.label}.` };
    }
  }
  return null;
}

/**
 * Collect 1-tap quick-action buttons across all single-field enum jobs.
 */
export function collectQuickActions(jobs, source = "fallback") {
  if (!Array.isArray(jobs) || jobs.length === 0) return [];
  const actions = [];
  const seen = new Set();
  for (const job of jobs) {
    if (!job || !Array.isArray(job.fields) || job.fields.length !== 1) continue;
    const field = job.fields[0];
    if (!Array.isArray(field?.options) || field.options.length === 0) continue;
    const isBare =
      Array.isArray(job.commands) &&
      job.commands.length === 1 &&
      Array.isArray(job.commands[0]) &&
      job.commands[0].length === 1 &&
      job.commands[0][0] === 0;
    if (isBare) {
      if (field.options.length > 8) continue;
    } else if (source === "fallback") {
      if (field.options.length > 6) continue;
    } else {
      continue;
    }
    for (const opt of field.options) {
      const value = safeText(opt?.value).trim();
      if (!value) continue;
      const commands = jobCommands(job, [value]).filter(cmd => safeText(cmd).trim().length > 0);
      if (!commands.length) continue;
      const key = commands.join("\n");
      if (seen.has(key)) continue;
      seen.add(key);
      const rawName = (typeof opt?.name === "string" ? opt.name.trim() : "") || value;
      const pretty = rawName.replace(/^./, c => c.toUpperCase());
      const label = !isBare && /^\d+$/.test(rawName) && job.name
        ? `${job.name}: ${rawName}`
        : pretty;
      actions.push({ label, commands, command: commands[0] });
    }
  }
  return actions;
}

function escapeRegExp(text) {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/**
 * Recover the form job and values that reproduce a committed tool command.
 * The round-trip through jobCommands is the oracle; ambiguous or unsupported
 * command shapes leave the form at its documented starting values.
 */
// OHMS1 stores the committed calculator input even when older activity
// envelopes have no form metadata. LED count was optional in that guest
// command and defaults to one. Only hydrate the representable milliamp form;
// never replay the command or reinterpret an input in different units.
export function legacyLedFormCommand(snapshot) {
  if (snapshot?.v !== "OHMS1" || snapshot.game_on !== 0 || typeof snapshot.input !== "string" ||
      snapshot.input.length > 1024) return "";
  const led = /^led supply=([^\s=]+) vf=([^\s=]+) i=([^\s=]+)mA(?: count=([0-9]+))?$/.exec(snapshot.input);
  return led ? `led supply=${led[1]} vf=${led[2]} i=${led[3]}mA count=${led[4] ?? "1"}` : "";
}

// Aquarium snapshots contain the canonical current calculation, never a
// submitted-input log. ws1's state row is distinct from history and presets.
// Ignore active/completed Tank Rescue state and do not replay any command.
export function aquariumFormCommand(snapshot) {
  if (typeof snapshot !== "string" || snapshot.length > 131072) return "";
  // Panel.keep_status appends one escaped status line after the body.
  const lines = snapshot.replace(/\n#status [01] [^\n]*$/, "").split("\n");
  if (/^game[12] /.test(lines.at(-1))) {
    if (!/^game[12] 0 /.test(lines.pop())) return "";
  }
  const command = lines[0] === "ws1" && lines[1]?.startsWith("state\t")
    ? lines[1].slice(6) : lines.length === 1 ? lines[0] : "";
  const tank = "[0-9]+(?:[.][0-9]{1,2})?";
  const count = "[0-9]+";
  return new RegExp("^(?:change " + tank + " " + count + " " + count +
    "|mix " + tank + " " + count + " " + count + " " + count +
    "|series " + tank + " " + count + " " + count + " " + count +
    "|stock " + tank + " " + count + ")$").test(command) ? command : "";
}

// Read only the current calculator command from the restored guest.
// Panel status and idle campaign metadata are not form fields.
const formReaders = new Map([
  ["aquarium-stocking", aquariumFormCommand],
  ["shoe-size-convert", body => {
    // A nonzero seed retains an idle challenge tape even in calculator mode.
    const command = body.replace(/ #ch (?:\d+ ){6}0 (?:\d+ ){4}\d+ ~[^\n]*$/, "");
    return /^(?:shoe (?:women|men) \d+(?:\.[05])?|clothing (?:S|M|L|XL|XXL))$/.test(command) ? command : "";
  }],
  ["roof-pitch-calc", body => {
    const command = body.replace(/ meta [0-3] \d+ \d+$/, "");
    return /^(?:pitch \d+ \d+|rafter \d+ \d+ \d+|area \d+(?:\.\d{1,2})? \d+(?:\.\d)? \d+)$/.test(command) ? command : "";
  }],
]);

export function submittedFormCommand(id, snapshot) {
  const read = formReaders.get(id);
  if (!read || typeof snapshot !== "string" || snapshot.length > 131072) return "";
  return read(id === "aquarium-stocking" ? snapshot : snapshot.replace(/\n#status [01] [^\n]*$/, ""));
}

function restoredJob(jobs, command) {
  if (!Array.isArray(jobs) || typeof command !== "string" || !command) return null;
  for (let jobIndex = 0; jobIndex < jobs.length; jobIndex++) {
    const job = jobs[jobIndex];
    for (const pieces of Array.isArray(job?.commands) ? job.commands : []) {
      if (!Array.isArray(pieces)) continue;
      const seen = new Set();
      const pattern = [];
      let usable = true;
      let previousWasField = false;
      for (const piece of pieces) {
        if (typeof piece !== "number" || !Number.isInteger(piece)) {
          const literal = safeText(piece);
          pattern.push(escapeRegExp(literal));
          if (literal) previousWasField = false;
          continue;
        }
        const field = job.fields?.[piece];
        if (!field || field.lines || previousWasField) { usable = false; break; }
        if (seen.has(piece)) pattern.push(`\\k<f${piece}>`);
        else {
          seen.add(piece);
          pattern.push(`(?<f${piece}>[\\s\\S]*?)`);
        }
        previousWasField = true;
      }
      if (!usable || !seen.size) continue;
      let match;
      try { match = new RegExp(`^${pattern.join("")}$`).exec(command); }
      catch { continue; }
      if (!match) continue;
      const values = job.fields.map(field => safeText(field?.start));
      let valid = true;
      for (const index of seen) {
        const value = match.groups?.[`f${index}`];
        const options = job.fields[index]?.options;
        if (Array.isArray(options) && options.length &&
            !options.some(option => safeText(option?.value) === value)) {
          valid = false;
          break;
        }
        values[index] = value;
      }
      if (!valid) continue;
      const rebuilt = jobCommands(job, values);
      if (rebuilt.length === 1 && rebuilt[0] === command) return { index: jobIndex, values };
    }
  }
  return null;
}

/**
 * Build one tool's accessible, theme-aware form, or `null` when neither
 * `tools.mjs`, an explicit `options.schema`, nor `semantic-fallback.mjs`
 * describes `id`. `send` receives the generated list of command strings.
 */
export function createToolForm(id, send, options = {}) {
  const resolved = resolveToolDescriptor(id, { schema: options?.schema });
  if (!resolved) return null;

  const { jobs, source } = resolved;
  const filled = jobs.map(job => job.fields.map(field => field.start));
  const navigation = navigationFixtures.get(id);
  const restored = !navigation && restoredJob(jobs, options?.initialCommand);
  const initialIndex = restored?.index ?? 0;
  if (restored) filled[initialIndex] = [...restored.values];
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
      const hint = el.getAttribute("aria-describedby")?.split(" ").filter(id => id !== errorId).join(" ");
      if (hint) el.setAttribute("aria-describedby", hint);
      else el.removeAttribute("aria-describedby");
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
      const hint = invalidNode.getAttribute("aria-describedby");
      invalidNode.setAttribute("aria-describedby", hint ? errorId + " " + hint : errorId);
      invalidNode.focus?.();
    }
  }

  function setOutput(text) {
    const value = safeText(text);
    outputBox.textContent = value;
    outputBox.hidden = !value && !options?.showOutput;
  }

  let current = initialIndex;
  let submitSeq = 0;
  let fieldNodes = [];
  const tracksResult = formReaders.has(id);
  let submittedCommand = tracksResult && restored ? options.initialCommand : "";
  let submittedJob = tracksResult ? restored : null;
  const resultStatus = tracksResult ? document.createElement("p") : null;
  if (resultStatus) {
    resultStatus.className = "tool-result-status";
    resultStatus.setAttribute("role", "status");
    resultStatus.hidden = true;
  }
  function updateResultStatus() {
    if (!resultStatus) return;
    resultStatus.hidden = !submittedJob ||
      (current === submittedJob.index && jobCommands(jobs[current], filled[current]).join("\n") === submittedCommand);
    resultStatus.textContent = resultStatus.hidden ? "" :
      "Showing the last submitted result (" + jobs[submittedJob.index].name + "). Submit these inputs to update it.";
  }
  if (tracksResult) root.syncSubmittedForm = snapshot => {
    const command = submittedFormCommand(id, snapshot);
    if (command === submittedCommand) return;
    submittedCommand = command;
    submittedJob = restoredJob(jobs, command);
    if (submittedJob) {
      filled[submittedJob.index] = [...submittedJob.values];
      show(submittedJob.index);
    } else updateResultStatus();
  };

  // Only the first job of these viewers mirrors a guest parameter.
  // Keep other jobs (including Markdown drafts) independent of navigation.
  const hiddenLocation = "Current location hidden. Enter a fixture to open.";
  let committed;
  if (navigation || id === "decks" || id === "graph-explorer") {
    root.syncViewer = (records, preserve = false) => {
      if (records?.app_id !== id) return;
      const slide = id === "decks";
      let value;
      if (navigation) {
        const [key, fixtures] = navigation;
        value = fixtures.has(records[key]) ? records[key] : "";
      } else {
        value = slide ? records.clamped_index : records.radius;
        if (!Number.isSafeInteger(value) || (slide ? value < 0 : value < 1 || value > 4)) return;
      }
      if (preserve && committed === String(value)) return;
      committed = String(value);
      filled[0][0] = committed;
      if (current === 0) {
        fieldNodes[0].value = committed;
        if (navigation) fieldNodes[0].placeholder = committed ? "" : hiddenLocation;
        setError("");
      }
    };
  }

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
      if (navigation && index === 0 && committed === "") node.placeholder = hiddenLocation;
      label.htmlFor = inputId;
      name.textContent = field.label + (field.optional ? " (optional)" : "");
      if (field.large) label.className = "wide";
      const syncValue = () => {
        filled[index][i] = node.value;
        updateResultStatus();
        if (!errorBox.hidden) setError("");
      };
      node.addEventListener("input", syncValue);
      node.addEventListener("change", syncValue);
      fieldNodes.push(node);
      label.append(name, node);
      if (
        options?.autoHints !== false &&
        (node.tagName === "TEXTAREA" ||
          (node.tagName === "INPUT" && node.type === "text" && node.inputMode !== "decimal"))
      ) {
        attachAutoHints(node, {
          fetchHints: typeof options?.fetchHints === "function" ? options.fetchHints : () => [],
          useGraphClient: Boolean(options?.useGraphClient),
          graphClientOptions: options?.graphClientOptions,
          onSelect: () => syncValue(),
        });
      }
      const rule = fieldRule(resolved.id, job, i);
      if (rule) {
        const hint = document.createElement("small");
        hint.id = inputId + "-hint";
        hint.textContent = rule.hint;
        name.id = inputId + "-name";
        node.setAttribute("aria-labelledby", name.id);
        node.setAttribute("aria-describedby", hint.id);
        label.append(hint);
      }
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
      if (submittedJob) {
        filled[submittedJob.index] = [...submittedJob.values];
        show(submittedJob.index);
        return;
      }
      filled[current] = job.fields.map(field => field.start);
      if (current === 0 && committed !== undefined) filled[0][0] = committed;
      setError("");
      setOutput(options?.initialOutput ?? "");
      show(current);
      options?.onReset?.(job);
    });

    form.replaceChildren(...fieldsMarkup, go, reset);
    updateResultStatus();
  }

  jobs.forEach(({ name }, i) => {
    const tab = document.createElement("button");
    tab.type = "button";
    tab.textContent = name;
    tab.addEventListener("click", () => show(i));
    tabs.append(tab);
  });

  function dispatchCommands(commands) {
    const seq = ++submitSeq;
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
  }

  form.addEventListener("submit", event => {
    event.preventDefault();
    fieldNodes.forEach((node, i) => {
      if (node) filled[current][i] = node.value;
    });
    const job = jobs[current];
    const invalid = navigation && current === 0 && /[?@#]/.test(filled[0][0])
      ? { index: 0, message: "Enter a location without credentials, query or fragment." }
      : validateJob(resolved.id, job, filled[current]);
    if (invalid) {
      submitSeq++;
      if (current === 0 && committed !== undefined) fieldNodes[0].value = filled[0][0] = committed;
      setError(invalid.message, fieldNodes[invalid.index]);
      return;
    }
    const commands = jobCommands(job, filled[current]).filter(cmd => safeText(cmd).trim().length > 0);
    if (!commands.length) {
      submitSeq++;
      setError("Enter a value before submitting.", fieldNodes[0]);
      return;
    }
    dispatchCommands(commands);
  });

  const quickActions = collectQuickActions(jobs, source);
  if (quickActions.length > 0) {
    const quickBar = document.createElement("div");
    quickBar.className = "tool-quick-actions";
    quickBar.setAttribute("role", "group");
    quickBar.setAttribute("aria-label", "Quick actions");
    for (const action of quickActions) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.textContent = action.label;
      btn.dataset.quickCommand = action.command;
      btn.addEventListener("click", () => dispatchCommands(action.commands));
      quickBar.append(btn);
    }
    root.append(quickBar);
  }
  if (jobs.length > 1) root.append(tabs);
  root.append(form, errorBox, outputBox);
  if (resultStatus) root.append(resultStatus);
  show(initialIndex);

  root.setError = setError;
  root.clearError = () => setError("");
  root.setOutput = setOutput;
  return root;
}
