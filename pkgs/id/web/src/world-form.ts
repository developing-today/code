/**
 * Safe browser presenter for a presented world form (#8938).
 *
 * The wire document is the versioned `FormSurface` from
 * `pkgs/id/crates/id-core/src/world_presentation.rs`. Guest input is data
 * only: there are no HTML, CSS, or executable-validation fields, so every
 * widget built here comes from this client's own input manifest plus the
 * closed field/action model — never from the presenting program.
 *
 * The reference presenter is the SSH terminal
 * (`pkgs/id/crates/id-worlds/src/world_ssh.rs`): it renders only when the
 * form carries a presentation token AND this presenter's manifest can
 * collect every field, sends `form_result` with the view's `form_id` and
 * `presentation_token`, and re-presents with the host-issued token when a
 * `form_result_status` rejection arrives.
 */

export type FormField =
  | { kind: "text"; id: string; label: string; required: boolean; max_length: number }
  | { kind: "choice"; id: string; label: string; required: boolean; options: string[] }
  | { kind: "number"; id: string; label: string; required: boolean; min: number; max: number }
  | { kind: "date"; id: string; label: string; required: boolean; min?: string | null; max?: string | null }
  | { kind: "confirm"; id: string; label: string; required: boolean };

export type FormActionKind = "submit" | "cancel";

export type FormAction = { id: string; label: string; kind?: FormActionKind };

export type FormBranch = {
  field_id: string;
  depends_on: string;
  equals: string | number | boolean | null;
};

export type FormSurface = {
  kind?: "form";
  version: number;
  /** Form definition revision; absent legacy documents are revision 1. */
  revision?: number;
  form_id: string;
  presentation_token?: string | null;
  title: string;
  fields: FormField[];
  branches?: FormBranch[];
  actions: FormAction[];
};

/** The `form_result` client frame the contract names (shell-contract.v1). */
export type FormResultFrame = {
  type: "form_result";
  form_id: string;
  /** Form revision pinned by the host presentation token. */
  revision: number;
  /** Stable identity reused after a lost acknowledgement and presenter reload. */
  attempt_id?: string;
  /** Host token binds this answer to the exact form revision. */
  presentation_token: string;
  action: string;
  values: Record<string, string | number | boolean | null>;
};

/** This presenter's own input affordances (`DeviceManifest.input`). */
export const BROWSER_FORM_INPUT_MANIFEST = {
  keys: 128,
  encoder: false,
  pointer: true,
  text_entry: "keyboard",
} as const;

export type FormInputManifest = {
  keys?: number;
  encoder?: boolean;
  pointer?: boolean;
  text_entry?: string;
};

export const MAX_FORM_ITEMS = 64;
export const MAX_FORM_BYTES = 8 * 1024;
/** `MAX_EVENT_BYTES`: one form answer is one capability event. */
export const MAX_FORM_RESPONSE_BYTES = 1024 * 1024;
/** Keep a single browser draft small enough for synchronous local storage. */
export const MAX_FORM_DRAFT_BYTES = 16 * 1024;
const FORM_DRAFT_PREFIX = "id-world-form-draft:v1:";

function safeFormText(value: string): boolean {
  // Mirrors Rust `safe_form_text`: non-blank and free of control characters.
  if (typeof value !== "string" || value.trim() === "") return false;
  for (let index = 0; index < value.length; index++) {
    const code = value.charCodeAt(index);
    if (code <= 0x1f || (code >= 0x7f && code <= 0x9f)) return false;
  }
  return true;
}

function safeFormId(value: string): boolean {
  return typeof value === "string" && value.length > 0 && value.length <= 64 && /^[A-Za-z0-9_-]+$/.test(value);
}

function safeFormToken(value: string): boolean {
  return typeof value === "string" && value.length === 32 && /^[0-9a-fA-F]{32}$/.test(value);
}

const FORM_DATE = /^(\d{4})-(\d{2})-(\d{2})$/;

function validFormDate(value: string): boolean {
  const match = FORM_DATE.exec(value);
  if (!match) return false;
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  if (month < 1 || month > 12 || day < 1) return false;
  const leap = year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0);
  const days = [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month - 1];
  return day <= (days ?? 0);
}

/**
 * Validate the closed field/action model, mirroring Rust
 * `FormSurface::validate`. Returns a defect string or null when valid.
 */
export function validateFormSurface(form: unknown): string | null {
  if (!form || typeof form !== "object") return "form must be an object";
  const surface = form as FormSurface;
  if (surface.version !== 1) return "unsupported world form version";
  const revision = surface.revision ?? 1;
  if (!Number.isInteger(revision) || revision < 1 || revision > 0xffff_ffff) return "form revision must be positive";
  if (!safeFormId(surface.form_id) || !safeFormText(surface.title)) return "invalid form id or title";
  if (!Array.isArray(surface.fields) || surface.fields.length === 0 || surface.fields.length > MAX_FORM_ITEMS)
    return "invalid form field count";
  if (!Array.isArray(surface.actions) || surface.actions.length === 0 || surface.actions.length > MAX_FORM_ITEMS)
    return "invalid form action count";

  const ids = new Set<string>();
  for (const field of surface.fields) {
    if (!field || typeof field !== "object") return "invalid form field";
    const id = (field as { id?: unknown }).id;
    const label = (field as { label?: unknown }).label;
    if (typeof id !== "string" || typeof label !== "string") return "invalid form field";
    if (!safeFormId(id) || !safeFormText(label)) return "invalid form field id or label";
    if (ids.has(id)) return "duplicate form id";
    ids.add(id);
    switch (field.kind) {
      case "text": {
        if (!Number.isInteger(field.max_length) || (field.max_length as number) <= 0)
          return "text field max_length must be positive";
        break;
      }
      case "choice": {
        const options = field.options;
        if (!Array.isArray(options) || options.length === 0 || options.length > MAX_FORM_ITEMS)
          return "invalid choice option count";
        if (!options.every((option) => typeof option === "string" && safeFormText(option)))
          return "invalid choice option";
        break;
      }
      case "number": {
        if (!Number.isFinite(field.min) || !Number.isFinite(field.max)) return "invalid number bounds";
        if (field.min > field.max) return "number field min exceeds max";
        break;
      }
      case "date": {
        const min = field.min ?? null;
        const max = field.max ?? null;
        if (
          (min !== null && (typeof min !== "string" || !validFormDate(min))) ||
          (max !== null && (typeof max !== "string" || !validFormDate(max)))
        )
          return "invalid date bound";
        if (typeof min === "string" && typeof max === "string" && min > max) return "date field min exceeds max";
        break;
      }
      case "confirm":
        break;
      default:
        return "unsupported form field kind";
    }
  }
  for (const action of surface.actions) {
    if (!action || typeof action !== "object") return "invalid form action";
    if (!safeFormId(action.id) || !safeFormText(action.label)) return "invalid form action id or label";
    if (ids.has(action.id)) return "duplicate form id";
    ids.add(action.id);
    const kind = action.kind ?? "submit";
    if (kind !== "submit" && kind !== "cancel") return "unsupported form action kind";
  }
  const branches = surface.branches ?? [];
  if (!Array.isArray(branches) || branches.length > MAX_FORM_ITEMS) return "invalid form branch count";
  const fieldPositions = new Map(surface.fields.map((field, index) => [field.id, index]));
  const branchTargets = new Set<string>();
  for (const branch of branches) {
    if (!branch || typeof branch !== "object") return "invalid form branch";
    if (!safeFormId(branch.field_id) || !safeFormId(branch.depends_on)) return "invalid form branch field id";
    if (branchTargets.has(branch.field_id)) return "duplicate form branch target";
    branchTargets.add(branch.field_id);
    const targetIndex = fieldPositions.get(branch.field_id);
    const sourceIndex = fieldPositions.get(branch.depends_on);
    if (targetIndex === undefined) return "form branch target is not declared";
    if (sourceIndex === undefined) return "form branch source is not declared";
    if (sourceIndex >= targetIndex) return "form branch source must precede target";
    const source = surface.fields[sourceIndex];
    if (!source || !validFieldValue(source, branch.equals)) return "invalid form branch comparison value";
  }
  const token = surface.presentation_token ?? null;
  if (token !== null && (typeof token !== "string" || !safeFormToken(token))) return "invalid form presentation token";
  let bytes = 0;
  try {
    bytes = new TextEncoder().encode(JSON.stringify(form)).length;
  } catch {
    return "form is not serializable";
  }
  if (bytes > MAX_FORM_BYTES) return `form exceeds ${MAX_FORM_BYTES} bytes`;
  return null;
}

function validFieldValue(field: FormField, value: unknown): boolean {
  if (value === null) return false;
  switch (field.kind) {
    case "text":
      return (
        typeof value === "string" &&
        (!field.required || value.trim() !== "") &&
        [...new Intl.Segmenter(undefined, { granularity: "grapheme" }).segment(value)].length <= field.max_length
      );
    case "choice":
      return typeof value === "string" && field.options.includes(value);
    case "number":
      return typeof value === "number" && Number.isInteger(value) && value >= field.min && value <= field.max;
    case "date":
      return (
        typeof value === "string" &&
        validFormDate(value) &&
        (field.min == null || value >= field.min) &&
        (field.max == null || value <= field.max)
      );
    case "confirm":
      return typeof value === "boolean";
  }
}

/** One field's validation failure, keyed by field id (#26229). */
export type FormFieldError = { fieldId: string; message: string };

function fieldErrorMessage(field: FormField): string {
  switch (field.kind) {
    case "text":
      return `${field.label} must be at most ${field.max_length} characters.`;
    case "choice":
      return `${field.label} must be one of the listed options.`;
    case "number":
      return `${field.label} must be a whole number between ${field.min} and ${field.max}.`;
    case "date":
      return `${field.label} must be a valid date${field.min ? ` from ${field.min}` : ""}${field.max ? ` to ${field.max}` : ""}.`;
    case "confirm":
      return `${field.label} must be answered Yes or No.`;
  }
}

/**
 * Per-field validation of collected answers (#26229).
 *
 * Until this existed the presenter had no per-field errors at all: a
 * submit with a missing required field or an out-of-range value was
 * sent (or silently dropped downstream) with nothing linking a
 * problem to its input. Returns one error per invalid field, in field
 * order; a field the caller reports as not visible (branch-hidden) is
 * skipped, mirroring how `collect` omits hidden fields. An answer that
 * is absent, null, or an empty string counts as unanswered: an error
 * only when the field is required.
 */
export function validateWorldFormFields(
  form: FormSurface,
  values: Record<string, string | number | boolean | null>,
  isVisible?: (field: FormField) => boolean,
): FormFieldError[] {
  const errors: FormFieldError[] = [];
  for (const field of form.fields) {
    if (isVisible && !isVisible(field)) continue;
    const value = values[field.id];
    const answered = Object.hasOwn(values, field.id) && value !== null && value !== "";
    if (!answered) {
      if (field.required) errors.push({ fieldId: field.id, message: `${field.label} is required.` });
      continue;
    }
    if (!validFieldValue(field, value)) {
      errors.push({ fieldId: field.id, message: fieldErrorMessage(field) });
    }
  }
  return errors;
}

/**
 * Check that THIS presenter's manifest can collect every field, mirroring
 * Rust `FormSurface::validate_device_input`. The hosting server's manifest
 * is irrelevant here: the browser has its own affordances.
 */
export function validateFormForPresenter(form: FormSurface, manifest: FormInputManifest): string | null {
  const defect = validateFormSurface(form);
  if (defect) return defect;
  const canEnterText = typeof manifest.text_entry === "string" && manifest.text_entry !== "none";
  const hasDiscreteControl = (manifest.keys ?? 0) > 0 || manifest.encoder === true || manifest.pointer === true;
  for (const field of form.fields) {
    if ((field.kind === "text" || field.kind === "date") && !canEnterText)
      return `text entry unavailable for form field ${field.id}`;
    if ((field.kind === "choice" || field.kind === "confirm") && !hasDiscreteControl)
      return `selectable input unavailable for form field ${field.id}`;
    if (field.kind === "number" && !canEnterText && !hasDiscreteControl)
      return `numeric input unavailable for form field ${field.id}`;
  }
  return null;
}

/** Build the `form_result` frame for one action, or null when the form cannot answer. */
export function formResultFrame(
  form: FormSurface,
  actionId: string,
  values: Record<string, string | number | boolean | null>,
  attemptId?: string,
): FormResultFrame | null {
  const token = form.presentation_token;
  if (!token || !safeFormToken(token)) return null;
  const action = form.actions.find((candidate) => candidate.id === actionId);
  if (!action) return null;
  const frame: FormResultFrame = {
    type: "form_result",
    form_id: form.form_id,
    revision: form.revision ?? 1,
    ...(attemptId ? { attempt_id: attemptId } : {}),
    presentation_token: token,
    action: action.id,
    // A cancel abandons the form: the reference presenter sends no values.
    values: (action.kind ?? "submit") === "cancel" ? {} : values,
  };
  if (JSON.stringify(frame).length > MAX_FORM_RESPONSE_BYTES) return null;
  return frame;
}

/** Terminal projection for a form this presenter cannot safely render. */
export function formTextProjection(form: FormSurface): string {
  const lines = [String(form.title ?? "")];
  const fields = Array.isArray(form.fields) ? form.fields : [];
  fields.forEach((field, index) => {
    const detail =
      field.kind === "text"
        ? `text, max ${field.max_length}`
        : field.kind === "choice"
          ? `choice: ${(field.options ?? []).join(", ")}`
          : field.kind === "number"
            ? `number: ${field.min}..${field.max}`
            : field.kind === "date"
              ? `date${field.min ? ` from ${field.min}` : ""}${field.max ? ` to ${field.max}` : ""}`
              : "yes/no";
    lines.push(`${index + 1}. ${String(field.label)} — ${detail}${field.required ? " (required)" : ""}`);
  });
  const actions = Array.isArray(form.actions) ? form.actions : [];
  actions.forEach((action, index) => {
    lines.push(`- ${String(action.label)}${(action.kind ?? "submit") === "cancel" ? " (cancel)" : ""}`);
    void index;
  });
  return lines.join("\n");
}

export type FormPresenterOptions = {
  /** This presenter's input affordances; defaults to the browser manifest. */
  manifest?: FormInputManifest;
  /** Deliver one validated frame; returns false when the socket is not open. */
  send: (frame: FormResultFrame) => boolean;
  /** Override the browser's localStorage (or pass null to disable persistence). */
  storage?: Pick<Storage, "getItem" | "setItem" | "removeItem"> | null;
  /** Test seam for the random ID of a new submission attempt. */
  createAttemptId?: () => string;
};

export type FormPresenter = {
  /** The form currently rendered, or null when none is trusted. */
  active: FormSurface | null;
  /** Render a presented surface; returns true when actionable widgets were built. */
  present: (surface: unknown) => boolean;
  /** Apply a `form_result_status` reply; returns the frame to re-present, if any. */
  settle: (status: unknown) => { accepted: boolean; rejected: boolean; closed: boolean };
  /** The presentation token currently in force for the rendered form. */
  token: () => string | null;
};

type NormalizedStatus = {
  form_id: string;
  ok: boolean;
  attempt_id: string | null;
  revision: number | null;
  presentation_token: string | null;
  error: string;
  reason: string;
};

function parseStatus(status: unknown): NormalizedStatus | null {
  if (!status || typeof status !== "object") return null;
  const value = status as Record<string, unknown>;
  if (typeof value.form_id !== "string") return null;
  const token =
    typeof value.presentation_token === "string" && safeFormToken(value.presentation_token)
      ? value.presentation_token
      : null;
  return {
    form_id: value.form_id,
    ok: value.ok === true,
    attempt_id: typeof value.attempt_id === "string" ? value.attempt_id : null,
    revision: Number.isInteger(value.revision) && Number(value.revision) > 0 ? Number(value.revision) : null,
    presentation_token: token,
    error: typeof value.error === "string" ? value.error : "form_unavailable",
    reason: typeof value.reason === "string" ? value.reason : "unknown",
  };
}

/**
 * Build a presenter bound to one container. Widgets are constructed with
 * `createElement` and `textContent` only — no markup is ever parsed.
 */
export function createFormPresenter(root: HTMLElement, options: FormPresenterOptions): FormPresenter {
  const manifest = options.manifest ?? BROWSER_FORM_INPUT_MANIFEST;
  const storage = options.storage === undefined ? browserLocalStorage() : options.storage;
  let active: FormSurface | null = null;
  let restoredValues: Record<string, string | number | boolean | null> = {};
  let pendingAttempt: StoredSubmissionAttempt | null = null;
  let storedMismatch: FormSurface | null = null;
  let pendingRevision: {
    previous: FormSurface;
    next: FormSurface;
    draft: Record<string, string | number | boolean | null>;
  } | null = null;
  /** The token the guest's view renders, paired with the host's current token. */
  let retryAlias: { formId: string; viewToken: string; currentToken: string } | null = null;

  const clear = () => {
    root.replaceChildren();
  };

  const presenter: FormPresenter = {
    get active() {
      return active;
    },
    present(surface: unknown) {
      if (surface === null || surface === undefined) {
        // A non-form view replaced the form; clear only if we were rendering
        // one, so an ordinary screen/text redraw is left untouched.
        if (active === null && pendingRevision === null && storedMismatch === null && pendingAttempt === null)
          return false;
        active = null;
        restoredValues = {};
        pendingAttempt = null;
        storedMismatch = null;
        pendingRevision = null;
        retryAlias = null;
        clear();
        return false;
      }
      if (validateFormForPresenter(surface as FormSurface, manifest) !== null) {
        // Untrusted manifest or invalid document: render no actionable
        // widget, only the escape-free text projection.
        active = null;
        restoredValues = {};
        pendingAttempt = null;
        storedMismatch = null;
        retryAlias = null;
        clear();
        if (surface && typeof surface === "object") {
          const fallback = document.createElement("pre");
          fallback.className = "id-world-form-fallback";
          fallback.textContent = formTextProjection(surface as FormSurface);
          root.append(fallback);
        }
        return false;
      }
      let form = surface as FormSurface;
      if (storedMismatch?.form_id === form.form_id) {
        storedMismatch = form;
        renderStoredDraftWarning(form);
        return false;
      }
      if (storedMismatch) storedMismatch = null;
      if (pendingRevision && pendingRevision.next.form_id === form.form_id) {
        if (formRevision(form) > formRevision(pendingRevision.next)) pendingRevision.next = form;
        renderRevisionWarning();
        return false;
      }
      if (pendingRevision && pendingRevision.next.form_id !== form.form_id) pendingRevision = null;
      // A redraw may still carry the program's pre-rejection token while a
      // retry token is in force; keep the host-issued token active.
      if (retryAlias && retryAlias.formId === form.form_id) {
        if (form.presentation_token === retryAlias.viewToken) {
          form = { ...form, presentation_token: retryAlias.currentToken };
        } else {
          retryAlias = null;
        }
      }
      if (active && active.form_id === form.form_id) {
        if (formDefinitionKey(active) !== formDefinitionKey(form)) {
          pendingRevision = { previous: active, next: form, draft: collect(active) };
          active = null;
          retryAlias = null;
          renderRevisionWarning();
          return false;
        }
        // A token may rotate while the active draft still belongs to the
        // same definition. Keep its values and bind them to the new token.
        active = { ...active, presentation_token: form.presentation_token };
        return true;
      }
      const saved = readStoredDraft(form);
      if (saved.kind === "mismatch") {
        active = null;
        pendingAttempt = null;
        retryAlias = null;
        storedMismatch = form;
        renderStoredDraftWarning(form);
        return false;
      }
      active = form;
      storedMismatch = null;
      restoredValues = saved.kind === "match" ? saved.values : {};
      pendingAttempt = saved.kind === "match" ? saved.attempt : null;
      render();
      return true;
    },
    settle(status: unknown) {
      const parsed = parseStatus(status);
      const accepted = { accepted: false, rejected: false, closed: false };
      if (!parsed || !active || active.form_id !== parsed.form_id) {
        return { ...accepted, closed: true };
      }
      if (
        (pendingAttempt &&
          (parsed.attempt_id !== pendingAttempt.attempt_id || parsed.revision !== pendingAttempt.revision)) ||
        (!pendingAttempt && parsed.attempt_id !== null)
      ) {
        return { ...accepted, closed: false };
      }
      if (parsed.ok) {
        clearStoredDraft(active);
        active = null;
        restoredValues = {};
        pendingAttempt = null;
        retryAlias = null;
        clear();
        return { accepted: true, rejected: false, closed: true };
      }
      if (parsed.presentation_token) {
        restoredValues = collect(active);
        const previous = active.presentation_token ?? null;
        if (previous !== null) {
          const viewToken =
            retryAlias && retryAlias.formId === parsed.form_id && retryAlias.currentToken === previous
              ? retryAlias.viewToken
              : previous;
          retryAlias = { formId: parsed.form_id, viewToken, currentToken: parsed.presentation_token };
        }
        active = { ...active, presentation_token: parsed.presentation_token };
        pendingAttempt = null;
        writeStoredDraft(active, restoredValues, null);
        render();
        return { accepted: false, rejected: true, closed: false };
      }
      active = null;
      restoredValues = {};
      pendingAttempt = null;
      retryAlias = null;
      clear();
      return { accepted: false, rejected: false, closed: true };
    },
    token() {
      return active?.presentation_token ?? null;
    },
  };

  function collect(form: FormSurface): Record<string, string | number | boolean | null> {
    const values: Record<string, string | number | boolean | null> = {};
    for (const field of form.fields) {
      if (!fieldVisible(form, field.id, values)) continue;
      const input = root.querySelector<HTMLInputElement | HTMLSelectElement>(`[data-world-form-field="${field.id}"]`);
      if (!input) {
        if (!field.required) values[field.id] = null;
        continue;
      }
      const raw = input.value;
      if (raw === "") {
        if (!field.required) values[field.id] = null;
        continue;
      }
      if (field.kind === "number") {
        const parsed = Number(raw);
        if (Number.isFinite(parsed)) values[field.id] = parsed;
      } else if (field.kind === "confirm") {
        values[field.id] = raw === "true";
      } else {
        values[field.id] = raw;
      }
    }
    return values;
  }

  function render(): void {
    const currentForm = active;
    if (!currentForm) return;
    const form: FormSurface = currentForm;
    const container = document.createElement("form");
    container.className = "id-world-form";
    container.setAttribute("data-world-form", form.form_id);
    container.addEventListener("submit", (event) => event.preventDefault());

    const heading = document.createElement("h3");
    heading.textContent = form.title;
    container.append(heading);

    const rows = new Map<string, HTMLLabelElement>();
    for (const field of form.fields) {
      const row = document.createElement("label");
      row.className = "id-world-form-field";
      row.setAttribute("data-world-form-row", field.id);
      rows.set(field.id, row);
      const caption = document.createElement("span");
      caption.textContent = `${field.label}${field.required ? " *" : ""}`;
      row.append(caption);
      let control: HTMLInputElement | HTMLSelectElement;
      if (field.kind === "choice") {
        const select = document.createElement("select");
        // The empty option keeps an optional choice unanswered.
        const blank = document.createElement("option");
        blank.value = "";
        blank.textContent = "—";
        select.append(blank);
        for (const option of field.options) {
          const element = document.createElement("option");
          element.value = option;
          element.textContent = option;
          select.append(element);
        }
        control = select;
      } else if (field.kind === "confirm") {
        const select = document.createElement("select");
        for (const [value, text] of [
          ["", "—"],
          ["true", "Yes"],
          ["false", "No"],
        ] as const) {
          const element = document.createElement("option");
          element.value = value;
          element.textContent = text;
          select.append(element);
        }
        control = select;
      } else {
        const input = document.createElement("input");
        if (field.kind === "text") {
          input.type = "text";
          input.maxLength = field.max_length;
        } else if (field.kind === "number") {
          input.type = "number";
          input.min = String(field.min);
          input.max = String(field.max);
          input.step = "1";
        } else {
          input.type = "date";
          if (field.min) input.min = field.min;
          if (field.max) input.max = field.max;
        }
        input.required = field.required;
        control = input;
      }
      control.setAttribute("data-world-form-field", field.id);
      const saved = restoredValues[field.id];
      if (saved !== undefined) control.value = saved === null ? "" : String(saved);
      control.disabled = pendingAttempt !== null;
      control.addEventListener("input", saveCurrentDraft);
      control.addEventListener("change", saveCurrentDraft);
      control.addEventListener("change", updateBranchVisibility);
      // Per-field error slot (#26229): empty until a submit names this
      // field; the control points at it with aria-describedby only
      // while an error is showing.
      const errorSlot = document.createElement("span");
      errorSlot.className = "id-world-form-field-error";
      errorSlot.id = `world-form-error-${field.id}`;
      errorSlot.setAttribute("data-world-form-error", field.id);
      const clearFieldError = () => {
        if (errorSlot.textContent === "") return;
        errorSlot.textContent = "";
        control.removeAttribute("aria-invalid");
        control.removeAttribute("aria-describedby");
      };
      control.addEventListener("input", clearFieldError);
      control.addEventListener("change", clearFieldError);
      row.append(control);
      row.append(errorSlot);
      container.append(row);
    }

    // Show each invalid field's error on its own control and move focus
    // to the first one, so the failure is announced per field instead of
    // the submit silently going nowhere (#26229).
    function showFieldErrors(errors: FormFieldError[]): void {
      let firstInvalid: HTMLElement | null = null;
      for (const error of errors) {
        const control = root.querySelector<HTMLElement>(`[data-world-form-field="${error.fieldId}"]`);
        const slot = root.querySelector<HTMLElement>(`[data-world-form-error="${error.fieldId}"]`);
        if (!control || !slot) continue;
        slot.textContent = error.message;
        control.setAttribute("aria-invalid", "true");
        control.setAttribute("aria-describedby", slot.id);
        firstInvalid ??= control;
      }
      firstInvalid?.focus();
    }

    const actions = document.createElement("div");
    actions.className = "id-world-form-actions";
    for (const action of form.actions) {
      const kind = action.kind ?? "submit";
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = pendingAttempt?.action === action.id ? "Retry submission" : action.label;
      button.disabled = pendingAttempt !== null && pendingAttempt.action !== action.id;
      button.setAttribute("data-world-form-action", action.id);
      if (kind === "cancel") button.className = "id-world-form-cancel";
      button.addEventListener("click", () => {
        const current: FormSurface = active && active.form_id === form.form_id ? active : form;
        if (kind === "cancel") {
          const frame = formResultFrame(current, action.id, collect(current));
          if (frame && options.send(frame)) clearStoredDraft(current);
          return;
        }
        const existing = pendingAttempt;
        const values = existing ? existing.values : collect(current);
        if (!existing) {
          // Per-field validation gate (#26229): a fresh submit with an
          // invalid field goes nowhere — no attempt is persisted and no
          // frame is sent — until every field validates. A retry of a
          // persisted attempt skips this gate: its values were already
          // accepted for delivery by the first attempt.
          const errors = validateWorldFormFields(current, values, (field) =>
            fieldVisible(current, field.id, values),
          );
          if (errors.length > 0) {
            showFieldErrors(errors);
            return;
          }
        }
        const attempt = existing ?? {
          attempt_id: (options.createAttemptId ?? randomSubmissionAttemptId)(),
          revision: formRevision(current),
          action: action.id,
          values,
        };
        // Persist identity and exact answer bytes before the transport can
        // deliver the request. A lost acknowledgement therefore retries this
        // same event rather than creating a new response.
        pendingAttempt = attempt;
        restoredValues = attempt.values;
        if (!writeStoredDraft(current, restoredValues, attempt)) {
          pendingAttempt = null;
          render();
          const warning = document.createElement("p");
          warning.setAttribute("data-world-form-persistence-error", "true");
          warning.textContent = "This browser could not save the submission retry state. The form was not sent.";
          root.prepend(warning);
          return;
        }
        const frame = formResultFrame(current, action.id, attempt.values, attempt.attempt_id);
        if (frame) options.send(frame);
        render();
      });
      actions.append(button);
    }
    container.append(actions);
    root.replaceChildren(container);
    saveCurrentDraft();
    updateBranchVisibility();

    function saveCurrentDraft(): void {
      if (active?.form_id !== form.form_id || storedMismatch || pendingAttempt) return;
      restoredValues = collect(form);
      writeStoredDraft(form, restoredValues, null);
    }

    function updateBranchVisibility(): void {
      const answers = collect(form);
      for (const field of form.fields) {
        const row = rows.get(field.id);
        if (row) row.hidden = !fieldVisible(form, field.id, answers);
      }
    }
  }

  function renderRevisionWarning(): void {
    const pending = pendingRevision;
    if (!pending) return;
    const warning = document.createElement("section");
    warning.setAttribute("data-world-form-revision-warning", "true");
    const message = document.createElement("p");
    const sameRevision = formRevision(pending.previous) === formRevision(pending.next);
    message.textContent = sameRevision
      ? `This form definition changed without a revision increase (revision ${formRevision(pending.next)}). Your current answers stay with the earlier definition and will not be sent under this one.`
      : `This form changed from revision ${formRevision(pending.previous)} to revision ${formRevision(pending.next)}. Your current answers stay with the older revision and will not be sent under the new one.`;
    const restart = document.createElement("button");
    restart.type = "button";
    restart.setAttribute("data-world-form-restart", "true");
    restart.textContent = `Discard draft and restart with revision ${formRevision(pending.next)}`;
    restart.addEventListener("click", () => {
      const previous = pendingRevision?.previous;
      const next = pendingRevision?.next;
      pendingRevision = null;
      pendingAttempt = null;
      restoredValues = {};
      clearStoredDraft(previous ?? null);
      if (!next) return;
      active = next;
      render();
    });
    warning.append(message, restart);
    root.replaceChildren(warning);
  }

  function renderStoredDraftWarning(form: FormSurface): void {
    const draft = readRawStoredDraft(storage, formDraftStorageKey(form.form_id));
    if (!draft) {
      storedMismatch = null;
      active = form;
      restoredValues = {};
      pendingAttempt = null;
      render();
      return;
    }
    const warning = document.createElement("section");
    warning.setAttribute("data-world-form-revision-warning", "true");
    const message = document.createElement("p");
    message.textContent = `A saved draft belongs to form revision ${draft.revision}. This form is revision ${formRevision(form)}. The saved answers will not be used with this definition.`;
    const restart = document.createElement("button");
    restart.type = "button";
    restart.setAttribute("data-world-form-restart", "true");
    restart.textContent = `Discard saved draft and restart with revision ${formRevision(form)}`;
    restart.addEventListener("click", () => {
      clearStoredDraft(form);
      storedMismatch = null;
      restoredValues = {};
      pendingAttempt = null;
      active = form;
      render();
    });
    warning.append(message, restart);
    root.replaceChildren(warning);
  }

  function writeStoredDraft(
    form: FormSurface,
    values: Record<string, string | number | boolean | null>,
    attempt: StoredSubmissionAttempt | null,
  ): boolean {
    if (!storage) return false;
    const record = {
      version: 1,
      form_id: form.form_id,
      revision: formRevision(form),
      definition: formDefinitionKey(form),
      values: attempt?.values ?? values,
      ...(attempt ? { attempt } : {}),
    };
    try {
      const encoded = JSON.stringify(record);
      if (new TextEncoder().encode(encoded).length > MAX_FORM_DRAFT_BYTES) {
        clearStoredDraft(form);
        return false;
      }
      storage.setItem(formDraftStorageKey(form.form_id), encoded);
      return true;
    } catch {
      // Storage can be disabled or full; a submission attempt must not be sent.
      return false;
    }
  }

  function readStoredDraft(form: FormSurface):
    | { kind: "none" }
    | { kind: "mismatch" }
    | {
        kind: "match";
        values: Record<string, string | number | boolean | null>;
        attempt: StoredSubmissionAttempt | null;
      } {
    const record = readRawStoredDraft(storage, formDraftStorageKey(form.form_id));
    if (!record) return { kind: "none" };
    if (record.revision !== formRevision(form) || record.definition !== formDefinitionKey(form))
      return { kind: "mismatch" };
    const values: Record<string, string | number | boolean | null> = {};
    for (const field of form.fields) {
      if (!fieldVisible(form, field.id, values) || !Object.hasOwn(record.values, field.id)) continue;
      const value = record.values[field.id];
      if (value === null && !field.required) values[field.id] = null;
      else if (validFieldValue(field, value)) values[field.id] = value as string | number | boolean;
    }
    let attempt: StoredSubmissionAttempt | null = null;
    if (record.attempt !== undefined) {
      if (
        !validStoredSubmissionAttempt(record.attempt, form) ||
        JSON.stringify(record.attempt.values) !== JSON.stringify(record.values)
      ) {
        return { kind: "mismatch" };
      }
      attempt = record.attempt;
      return { kind: "match", values: attempt.values, attempt };
    }
    return { kind: "match", values, attempt };
  }

  function clearStoredDraft(form: FormSurface | null): void {
    if (!form || !storage) return;
    try {
      storage.removeItem(formDraftStorageKey(form.form_id));
    } catch {
      // Storage can be disabled; clearing the in-memory state still works.
    }
  }

  function fieldVisible(
    form: FormSurface,
    fieldId: string,
    answers: Record<string, string | number | boolean | null>,
  ): boolean {
    const branch = (form.branches ?? []).find((candidate) => candidate.field_id === fieldId);
    return (
      !branch ||
      (Object.hasOwn(answers, branch.depends_on) &&
        answers[branch.depends_on] !== null &&
        answers[branch.depends_on] === branch.equals)
    );
  }

  function formRevision(form: FormSurface): number {
    return form.revision ?? 1;
  }

  function formDefinitionKey(form: FormSurface): string {
    return JSON.stringify({
      version: form.version,
      revision: formRevision(form),
      form_id: form.form_id,
      title: form.title,
      fields: form.fields,
      branches: form.branches ?? [],
      actions: form.actions,
    });
  }

  function formDraftStorageKey(formId: string): string {
    return `${FORM_DRAFT_PREFIX}${formId}`;
  }

  return presenter;
}

type StoredSubmissionAttempt = {
  attempt_id: string;
  revision: number;
  action: string;
  values: Record<string, string | number | boolean | null>;
};

type RawFormDraft = {
  revision: number;
  definition: string;
  values: Record<string, unknown>;
  attempt?: unknown;
};

function validStoredSubmissionAttempt(value: unknown, form: FormSurface): value is StoredSubmissionAttempt {
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  const attempt = value as Record<string, unknown>;
  if (
    typeof attempt.attempt_id !== "string" ||
    attempt.attempt_id.length === 0 ||
    attempt.attempt_id.length > 64 ||
    !/^[A-Za-z0-9_-]+$/.test(attempt.attempt_id) ||
    attempt.revision !== (form.revision ?? 1) ||
    typeof attempt.action !== "string" ||
    !form.actions.some((action) => action.id === attempt.action && (action.kind ?? "submit") === "submit") ||
    !attempt.values ||
    typeof attempt.values !== "object" ||
    Array.isArray(attempt.values)
  )
    return false;
  for (const [fieldId, answer] of Object.entries(attempt.values as Record<string, unknown>)) {
    const field = form.fields.find((candidate) => candidate.id === fieldId);
    if (!field || (answer === null ? field.required : !validFieldValue(field, answer))) return false;
  }
  return true;
}

function readRawStoredDraft(storage: Pick<Storage, "getItem"> | null, key: string): RawFormDraft | null {
  if (!storage) return null;
  try {
    const encoded = storage.getItem(key);
    if (!encoded || new TextEncoder().encode(encoded).length > MAX_FORM_DRAFT_BYTES) return null;
    const raw: unknown = JSON.parse(encoded);
    if (!raw || typeof raw !== "object") return null;
    const value = raw as Record<string, unknown>;
    if (
      value.version !== 1 ||
      typeof value.form_id !== "string" ||
      key !== `${FORM_DRAFT_PREFIX}${value.form_id}` ||
      !Number.isInteger(value.revision) ||
      (value.revision as number) < 1 ||
      typeof value.definition !== "string" ||
      !value.values ||
      typeof value.values !== "object" ||
      Array.isArray(value.values)
    )
      return null;
    return {
      revision: value.revision as number,
      definition: value.definition,
      values: value.values as Record<string, unknown>,
      ...(Object.hasOwn(value, "attempt") ? { attempt: value.attempt } : {}),
    };
  } catch {
    return null;
  }
}

function randomSubmissionAttemptId(): string {
  if (typeof globalThis.crypto?.randomUUID === "function") return globalThis.crypto.randomUUID();
  const bytes = new Uint8Array(16);
  globalThis.crypto.getRandomValues(bytes);
  return [...bytes].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

function browserLocalStorage(): Pick<Storage, "getItem" | "setItem" | "removeItem"> | null {
  try {
    return typeof window === "undefined" ? null : window.localStorage;
  } catch {
    return null;
  }
}
