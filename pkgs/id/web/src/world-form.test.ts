import { describe, expect, it, vi } from "vitest";
import {
  BROWSER_FORM_INPUT_MANIFEST,
  createFormPresenter,
  MAX_FORM_DRAFT_BYTES,
  type FormResultFrame,
  type FormSurface,
  formResultFrame,
  formTextProjection,
  validateFormForPresenter,
  validateWorldFormFields,
  validateFormSurface,
} from "./world-form";

const TOKEN = "0123456789abcdef0123456789abcdef";
const NEXT_TOKEN = "fedcba9876543210fedcba9876543210";

function signupForm(overrides: Partial<FormSurface> = {}): FormSurface {
  return {
    version: 1,
    form_id: "signup",
    presentation_token: TOKEN,
    title: "Sign up",
    fields: [
      { kind: "text", id: "name", label: "Name", required: true, max_length: 40 },
      { kind: "choice", id: "plan", label: "Plan", required: false, options: ["free", "pro"] },
      { kind: "confirm", id: "terms", label: "Accept terms", required: true },
    ],
    actions: [
      { id: "submit", label: "Send" },
      { id: "cancel", label: "Cancel", kind: "cancel" },
    ],
    ...overrides,
  };
}

describe("world form validation", () => {
  it("accepts the reference form shape", () => {
    expect(validateFormSurface(signupForm())).toBeNull();
  });

  it("rejects an unknown version, a bad id, and a control character in the title", () => {
    expect(validateFormSurface(signupForm({ version: 2 }))).toBe("unsupported world form version");
    expect(validateFormSurface(signupForm({ form_id: "bad id!" }))).toBe("invalid form id or title");
    expect(validateFormSurface(signupForm({ title: "a\u0007b" }))).toBe("invalid form id or title");
  });

  it("rejects duplicate ids across fields and actions", () => {
    const duplicate = signupForm({
      fields: [
        { kind: "text", id: "same", label: "A", required: false, max_length: 4 },
        { kind: "text", id: "same", label: "B", required: false, max_length: 4 },
      ],
    });
    expect(validateFormSurface(duplicate)).toBe("duplicate form id");
  });

  it("rejects a malformed presentation token", () => {
    expect(validateFormSurface(signupForm({ presentation_token: "short" }))).toBe("invalid form presentation token");
  });

  it("rejects an inverted number range and a bad date bound", () => {
    expect(
      validateFormSurface(
        signupForm({
          fields: [{ kind: "number", id: "n", label: "N", required: false, min: 10, max: 1 }],
        }),
      ),
    ).toBe("number field min exceeds max");
    expect(
      validateFormSurface(
        signupForm({
          fields: [{ kind: "date", id: "d", label: "D", required: false, min: "2024-02-30" }],
        }),
      ),
    ).toBe("invalid date bound");
  });
});

describe("presenter manifest gating", () => {
  it("passes with the browser manifest, which has text entry and pointer input", () => {
    expect(validateFormForPresenter(signupForm(), BROWSER_FORM_INPUT_MANIFEST)).toBeNull();
  });

  it("refuses a text field when the presenter has no text entry", () => {
    expect(validateFormForPresenter(signupForm(), { keys: 8, text_entry: "none" })).toMatch(
      /text entry unavailable for form field name/,
    );
  });

  it("refuses a selectable field when the presenter has no discrete control", () => {
    expect(validateFormForPresenter(signupForm(), { keys: 0, text_entry: "keyboard" })).toMatch(
      /selectable input unavailable for form field plan/,
    );
  });
});

describe("form result frames", () => {
  it("carries the view's form_id and presentation_token on a submit", () => {
    const frame = formResultFrame(signupForm(), "submit", { name: "Ada", plan: "pro", terms: true });
    expect(frame).toEqual({
      type: "form_result",
      form_id: "signup",
      revision: 1,
      presentation_token: TOKEN,
      action: "submit",
      values: { name: "Ada", plan: "pro", terms: true },
    });
  });

  it("sends no values on cancel, mirroring the SSH presenter", () => {
    const frame = formResultFrame(signupForm(), "cancel", { name: "ignored" });
    expect(frame?.action).toBe("cancel");
    expect(frame?.values).toEqual({});
  });

  it("refuses to build a frame for an unknown action or a tokenless form", () => {
    expect(formResultFrame(signupForm(), "nope", {})).toBeNull();
    expect(formResultFrame(signupForm({ presentation_token: null }), "submit", {})).toBeNull();
  });
});

describe("form presenter", () => {
  function mounted(clearStorage = true) {
    if (clearStorage) localStorage.clear();
    const root = document.createElement("div");
    document.body.append(root);
    const sent: FormResultFrame[] = [];
    const presenter = createFormPresenter(root, {
      send: (frame) => {
        sent.push(frame);
        return true;
      },
    });
    return { root, sent, presenter };
  }

  it("renders one action control per form action, and no markup from the program", () => {
    const { root, presenter } = mounted();
    expect(presenter.present(signupForm())).toBe(true);
    const buttons = [...root.querySelectorAll("[data-world-form-action]")].map((node) => node.textContent);
    expect(buttons).toEqual(["Send", "Cancel"]);
    const input = root.querySelector<HTMLInputElement>('[data-world-form-field="name"]');
    expect(input?.type).toBe("text");
    // The title is textContent, never parsed markup.
    expect(root.querySelector("h3")?.textContent).toBe("Sign up");
    expect(root.innerHTML).not.toContain("<script");
  });

  it("submits collected field values in a form_result frame", () => {
    const { root, sent, presenter } = mounted();
    presenter.present(signupForm());
    root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')!.value = "Ada";
    root.querySelector<HTMLSelectElement>('[data-world-form-field="plan"]')!.value = "pro";
    root.querySelector<HTMLSelectElement>('[data-world-form-field="terms"]')!.value = "true";
    root.querySelector<HTMLButtonElement>('[data-world-form-action="submit"]')!.click();
    expect(sent).toHaveLength(1);
    expect(sent[0]).toMatchObject({
      type: "form_result",
      form_id: "signup",
      presentation_token: TOKEN,
      action: "submit",
      values: { name: "Ada", plan: "pro", terms: true },
    });
  });

  it("represents an unanswered optional field as an explicit skip", () => {
    const { root, sent, presenter } = mounted();
    presenter.present(signupForm());
    root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')!.value = "Ada";
    root.querySelector<HTMLSelectElement>('[data-world-form-field="terms"]')!.value = "true";
    root.querySelector<HTMLButtonElement>('[data-world-form-action="submit"]')!.click();
    expect(sent[0]?.values).toEqual({ name: "Ada", plan: null, terms: true });
  });

  it("shows branch fields only when the earlier answer matches and omits hidden values", () => {
    const { root, sent, presenter } = mounted();
    const form = signupForm({
      fields: [
        { kind: "confirm", id: "needs_details", label: "Add details?", required: true },
        { kind: "text", id: "details", label: "Details", required: true, max_length: 40 },
      ],
      branches: [{ field_id: "details", depends_on: "needs_details", equals: true }],
    });

    expect(presenter.present(form)).toBe(true);
    const details = root.querySelector<HTMLElement>('[data-world-form-row="details"]')!;
    const needsDetails = root.querySelector<HTMLSelectElement>('[data-world-form-field="needs_details"]')!;
    expect(details.hidden).toBe(true);
    needsDetails.value = "true";
    needsDetails.dispatchEvent(new Event("change", { bubbles: true }));
    expect(details.hidden).toBe(false);
    root.querySelector<HTMLInputElement>('[data-world-form-field="details"]')!.value = "bridge is out";
    needsDetails.value = "false";
    needsDetails.dispatchEvent(new Event("change", { bubbles: true }));
    expect(details.hidden).toBe(true);
    root.querySelector<HTMLButtonElement>('[data-world-form-action="submit"]')!.click();
    expect(sent[0]?.values).toEqual({ needs_details: false });
  });

  it("requires explicit discard before opening a changed revision over an active draft", () => {
    const { root, presenter } = mounted();
    const first = signupForm({ revision: 1 });
    expect(presenter.present(first)).toBe(true);
    root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')!.value = "Ada";

    const revised = signupForm({ revision: 2, presentation_token: NEXT_TOKEN });
    expect(presenter.present(revised)).toBe(false);
    expect(root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')).toBeNull();
    expect(root.querySelector("[data-world-form-revision-warning]")?.textContent).toContain("revision 1");
    expect(presenter.present(first)).toBe(false);
    expect(root.querySelector("[data-world-form-revision-warning]")?.textContent).toContain("revision 2");

    root.querySelector<HTMLButtonElement>("[data-world-form-restart]")!.click();
    expect(presenter.active).toMatchObject({ revision: 2 });
    expect(root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')?.value).toBe("");

    const changedWithoutRevision = signupForm({
      revision: 2,
      presentation_token: TOKEN,
      title: "Changed without a revision bump",
    });
    expect(presenter.present(changedWithoutRevision)).toBe(false);
    expect(root.querySelector("[data-world-form-revision-warning]")?.textContent).toContain(
      "without a revision increase",
    );
  });

  it("keeps an active draft when only the host presentation token rotates", () => {
    const { root, sent, presenter } = mounted();
    const first = signupForm({ revision: 1 });
    expect(presenter.present(first)).toBe(true);
    root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')!.value = "Ada";

    expect(presenter.present(signupForm({ revision: 1, presentation_token: NEXT_TOKEN }))).toBe(true);
    expect(root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')?.value).toBe("Ada");
    // #26229: a fresh submit is now gated on per-field validation, so the
    // required confirm must be answered before the frame can be sent.
    // (This test's oracle is the rotated token on the sent frame, not
    // required-field laxity.)
    root.querySelector<HTMLSelectElement>('[data-world-form-field="terms"]')!.value = "true";
    root.querySelector<HTMLButtonElement>('[data-world-form-action="submit"]')!.click();
    expect(sent[0]?.presentation_token).toBe(NEXT_TOKEN);
    expect(sent[0]?.values).toMatchObject({ name: "Ada" });
  });

  it("recovers bounded answers and explicit optional skips after a presenter reload", () => {
    // Oracle: a fresh presenter over the same localStorage recovers only the
    // answer values pinned to the same form revision and submits the skip as null.
    const first = mounted();
    expect(first.presenter.present(signupForm({ revision: 4 }))).toBe(true);
    first.root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')!.value = "Ada Lovelace";
    first.root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')!.dispatchEvent(
      new Event("input", { bubbles: true }),
    );
    expect([...Array(localStorage.length)].map((_, index) => localStorage.key(index)))
      .toHaveLength(1);
    const key = localStorage.key(0)!;
    expect(new TextEncoder().encode(localStorage.getItem(key) ?? "").length).toBeLessThanOrEqual(
      MAX_FORM_DRAFT_BYTES,
    );

    const reloaded = mounted(false);
    expect(reloaded.presenter.present(signupForm({ revision: 4, presentation_token: NEXT_TOKEN }))).toBe(true);
    expect(reloaded.root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')?.value).toBe(
      "Ada Lovelace",
    );
    reloaded.root.querySelector<HTMLSelectElement>('[data-world-form-field="terms"]')!.value = "true";
    reloaded.root.querySelector<HTMLSelectElement>('[data-world-form-field="terms"]')!.dispatchEvent(
      new Event("change", { bubbles: true }),
    );
    reloaded.root.querySelector<HTMLButtonElement>('[data-world-form-action="submit"]')!.click();
    expect(reloaded.sent[0]?.values).toEqual({ name: "Ada Lovelace", plan: null, terms: true });
  });

  it("retries one persisted submission attempt after a presenter reload", () => {
    // Oracle: a lost acknowledgement followed by a fresh presenter must send
    // the same attempt ID, form ID, revision, action, and answer bytes.
    const first = mounted();
    first.presenter.present(signupForm({ revision: 4 }));
    first.root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')!.value = "Ada";
    first.root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')!.dispatchEvent(
      new Event("input", { bubbles: true }),
    );
    first.root.querySelector<HTMLSelectElement>('[data-world-form-field="terms"]')!.value = "true";
    first.root.querySelector<HTMLSelectElement>('[data-world-form-field="terms"]')!.dispatchEvent(
      new Event("change", { bubbles: true }),
    );
    first.root.querySelector<HTMLButtonElement>('[data-world-form-action="submit"]')!.click();
    const original = first.sent[0] as unknown as Record<string, unknown>;

    const reloaded = mounted(false);
    expect(reloaded.presenter.present(signupForm({ revision: 4, presentation_token: NEXT_TOKEN }))).toBe(true);
    reloaded.root.querySelector<HTMLButtonElement>('[data-world-form-action="submit"]')!.click();
    const retried = reloaded.sent[0] as unknown as Record<string, unknown>;

    expect(original.attempt_id).toBeTypeOf("string");
    expect(retried).toMatchObject({
      attempt_id: original.attempt_id,
      form_id: "signup",
      revision: 4,
      action: "submit",
      values: { name: "Ada", plan: null, terms: true },
    });

    const changed = mounted(false);
    expect(changed.presenter.present(signupForm({ revision: 5, presentation_token: TOKEN }))).toBe(false);
    expect(changed.root.querySelector("[data-world-form-revision-warning]")?.textContent).toContain("revision 4");
    expect(changed.sent).toHaveLength(0);
    changed.root.querySelector<HTMLButtonElement>("[data-world-form-restart]")!.click();
    changed.root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')!.value = "Ada";
    changed.root.querySelector<HTMLSelectElement>('[data-world-form-field="terms"]')!.value = "true";
    changed.root.querySelector<HTMLButtonElement>('[data-world-form-action="submit"]')!.click();
    const restarted = changed.sent[0] as unknown as Record<string, unknown>;
    expect(restarted.revision).toBe(5);
    expect(restarted.attempt_id).not.toBe(original.attempt_id);
  });

  it("requires an explicit discard when a saved draft belongs to another revision", () => {
    // Oracle: revision equality gates restoration; the old answer is absent
    // until the user explicitly discards the stale draft and restarts.
    const first = mounted();
    first.presenter.present(signupForm({ revision: 1 }));
    const name = first.root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')!;
    name.value = "Ada";
    name.dispatchEvent(new Event("input", { bubbles: true }));

    const reloaded = mounted(false);
    expect(reloaded.presenter.present(signupForm({ revision: 2 }))).toBe(false);
    expect(reloaded.root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')).toBeNull();
    expect(reloaded.root.querySelector("[data-world-form-revision-warning]")?.textContent).toContain(
      "revision 1",
    );
    reloaded.root.querySelector<HTMLButtonElement>("[data-world-form-restart]")!.click();
    expect(reloaded.presenter.active).toMatchObject({ revision: 2 });
    expect(reloaded.root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')?.value).toBe("");
  });

  it("drops a draft that exceeds the local byte budget without disabling the form", () => {
    // Oracle: serialized browser storage never exceeds MAX_FORM_DRAFT_BYTES;
    // an oversized answer leaves the live presenter usable and unsaved.
    const { root, presenter } = mounted();
    const form = signupForm({
      fields: [{ kind: "text", id: "notes", label: "Notes", required: false, max_length: 20_000 }],
    });
    expect(presenter.present(form)).toBe(true);
    const notes = root.querySelector<HTMLInputElement>('[data-world-form-field="notes"]')!;
    notes.value = "x".repeat(MAX_FORM_DRAFT_BYTES);
    notes.dispatchEvent(new Event("input", { bubbles: true }));
    expect(presenter.active?.form_id).toBe("signup");
    expect(localStorage.length).toBe(0);
  });

  it("sends a cancel frame with the view token and no values", () => {
    const { root, sent, presenter } = mounted();
    presenter.present(signupForm());
    root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')!.value = "ignored";
    root.querySelector<HTMLButtonElement>('[data-world-form-action="cancel"]')!.click();
    expect(sent).toEqual([
      { type: "form_result", form_id: "signup", revision: 1, presentation_token: TOKEN, action: "cancel", values: {} },
    ]);
  });

  it("renders no actionable widget for a form its manifest cannot collect", () => {
    const root = document.createElement("div");
    const send = vi.fn(() => true);
    const presenter = createFormPresenter(root, { manifest: { keys: 0, text_entry: "none" }, send });
    expect(presenter.present(signupForm())).toBe(false);
    expect(root.querySelectorAll("[data-world-form-field]")).toHaveLength(0);
    expect(root.querySelectorAll("[data-world-form-action]")).toHaveLength(0);
    expect(root.querySelector("pre")?.textContent).toContain("Sign up");
    expect(presenter.active).toBeNull();
  });

  it("re-presents with the returned token after a rejected answer", () => {
    const { presenter } = mounted();
    presenter.present(signupForm());
    const outcome = presenter.settle({
      type: "form_result_status",
      form_id: "signup",
      ok: false,
      presentation_token: NEXT_TOKEN,
      error: "invalid_values",
      reason: "name required",
    });
    expect(outcome.rejected).toBe(true);
    expect(presenter.token()).toBe(NEXT_TOKEN);
  });

  it("keeps the host token when a redraw still carries the program's old token", () => {
    const { presenter } = mounted();
    presenter.present(signupForm());
    presenter.settle({ type: "form_result_status", form_id: "signup", ok: false, presentation_token: NEXT_TOKEN });
    // The guest program redraws with the token it still has.
    expect(presenter.present(signupForm())).toBe(true);
    expect(presenter.token()).toBe(NEXT_TOKEN);
  });

  it("clears the form once the host accepts the answer", () => {
    const { root, presenter } = mounted();
    presenter.present(signupForm());
    const outcome = presenter.settle({ type: "form_result_status", form_id: "signup", ok: true });
    expect(outcome).toEqual({ accepted: true, rejected: false, closed: true });
    expect(presenter.active).toBeNull();
    expect(root.querySelector("[data-world-form]")).toBeNull();
  });

  it("closes the form when a rejection carries no retry token", () => {
    const { presenter } = mounted();
    presenter.present(signupForm());
    const outcome = presenter.settle({
      type: "form_result_status",
      form_id: "signup",
      ok: false,
      error: "form_closed",
      reason: "program reformatted",
    });
    expect(outcome.closed).toBe(true);
    expect(presenter.active).toBeNull();
  });

  it("ignores a status for a form that is no longer active", () => {
    const { presenter } = mounted();
    expect(presenter.settle({ form_id: "signup", ok: true })).toEqual({
      accepted: false,
      rejected: false,
      closed: true,
    });
  });

  it("renders an escape-free text projection for a rejected form", () => {
    const projection = formTextProjection(signupForm());
    expect(projection.split("\n")[0]).toBe("Sign up");
    expect(projection).toContain("1. Name — text, max 40 (required)");
    expect(projection).not.toContain("\u001b");
  });
});

describe("per-field validation errors (#26229)", () => {
  function mounted() {
    localStorage.clear();
    const root = document.createElement("div");
    document.body.append(root);
    const sent: FormResultFrame[] = [];
    const presenter = createFormPresenter(root, {
      send: (frame) => {
        sent.push(frame);
        return true;
      },
    });
    return { root, sent, presenter };
  }

  it("validateWorldFormFields reports required and out-of-range fields in field order", () => {
    const form = signupForm({
      fields: [
        { kind: "text", id: "name", label: "Name", required: true, max_length: 40 },
        { kind: "number", id: "age", label: "Age", required: true, min: 0, max: 120 },
        { kind: "choice", id: "plan", label: "Plan", required: false, options: ["free", "pro"] },
      ],
    });
    expect(validateWorldFormFields(form, { age: 900, plan: null })).toEqual([
      { fieldId: "name", message: "Name is required." },
      { fieldId: "age", message: "Age must be a whole number between 0 and 120." },
    ]);
    expect(validateWorldFormFields(form, { name: "Ada", age: 36, plan: "pro" })).toEqual([]);
  });

  it("blocks the submit, wires aria-describedby/aria-invalid per field, and focuses the first invalid field", () => {
    const { root, sent, presenter } = mounted();
    presenter.present(signupForm());
    root.querySelector<HTMLButtonElement>('[data-world-form-action="submit"]')!.click();

    // Nothing was sent and no attempt frame exists.
    expect(sent).toHaveLength(0);

    const name = root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')!;
    const terms = root.querySelector<HTMLSelectElement>('[data-world-form-field="terms"]')!;
    const nameError = root.querySelector<HTMLElement>('[data-world-form-error="name"]')!;
    const termsError = root.querySelector<HTMLElement>('[data-world-form-error="terms"]')!;
    expect(nameError.textContent).toBe("Name is required.");
    expect(termsError.textContent).toBe("Accept terms is required.");
    expect(name.getAttribute("aria-invalid")).toBe("true");
    expect(name.getAttribute("aria-describedby")).toBe(nameError.id);
    expect(terms.getAttribute("aria-invalid")).toBe("true");
    expect(terms.getAttribute("aria-describedby")).toBe(termsError.id);
    // The optional field carries no error.
    const plan = root.querySelector<HTMLSelectElement>('[data-world-form-field="plan"]')!;
    expect(plan.hasAttribute("aria-invalid")).toBe(false);
    // Focus lands on the first invalid field.
    expect(document.activeElement).toBe(name);
  });

  it("clears a field's error when it is corrected, and a fixed form submits", () => {
    const { root, sent, presenter } = mounted();
    presenter.present(signupForm());
    root.querySelector<HTMLButtonElement>('[data-world-form-action="submit"]')!.click();
    expect(sent).toHaveLength(0);

    const name = root.querySelector<HTMLInputElement>('[data-world-form-field="name"]')!;
    name.value = "Ada";
    name.dispatchEvent(new Event("input", { bubbles: true }));
    expect(root.querySelector<HTMLElement>('[data-world-form-error="name"]')!.textContent).toBe("");
    expect(name.hasAttribute("aria-invalid")).toBe(false);
    expect(name.hasAttribute("aria-describedby")).toBe(false);

    root.querySelector<HTMLSelectElement>('[data-world-form-field="terms"]')!.value = "true";
    root.querySelector<HTMLButtonElement>('[data-world-form-action="submit"]')!.click();
    expect(sent).toHaveLength(1);
    expect(sent[0]?.values).toMatchObject({ name: "Ada", terms: true });
  });

  it("does not flag a branch-hidden required field", () => {
    const { root, sent, presenter } = mounted();
    const form = signupForm({
      fields: [
        { kind: "confirm", id: "needs_details", label: "Add details?", required: true },
        { kind: "text", id: "details", label: "Details", required: true, max_length: 40 },
      ],
      branches: [{ field_id: "details", depends_on: "needs_details", equals: true }],
    });
    presenter.present(form);
    root.querySelector<HTMLSelectElement>('[data-world-form-field="needs_details"]')!.value = "false";
    root.querySelector<HTMLButtonElement>('[data-world-form-action="submit"]')!.click();
    expect(sent).toHaveLength(1);
    expect(root.querySelector<HTMLElement>('[data-world-form-error="details"]')!.textContent).toBe("");
  });
});
