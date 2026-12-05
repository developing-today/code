import { describe, expect, test } from "bun:test";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import * as render from "../src/render.ts";

const ROOT = join(import.meta.dir, "..");
const CSS = readFileSync(join(ROOT, "src/ui.css"), "utf8");
const DOCS_PATH = join(ROOT, "docs/mobile-accessibility.md");
const DOCS = existsSync(DOCS_PATH) ? readFileSync(DOCS_PATH, "utf8") : "";
const UI = render as unknown as Record<string, unknown>;
type UiHelper = (options?: Record<string, unknown>) => string;

function renderUi(name: string, options?: Record<string, unknown>): string {
  const helper = UI[name];
  expect(typeof helper, `${name} is exported from render.ts`).toBe("function");
  return (helper as UiHelper)(options);
}

function tokenValues(block: string): Record<string, string> {
  return Object.fromEntries(
    [...block.matchAll(/--([a-z-]+)\s*:\s*(#[0-9a-f]{6})\s*;/gi)].map((match) => [match[1], match[2]]),
  );
}

function contrastRatio(foreground: string, background: string): number {
  const luminance = (hex: string): number => {
    const channels = hex.match(/[0-9a-f]{2}/gi)?.map((value) => Number.parseInt(value, 16) / 255) ?? [];
    const linear = channels.map((value) => (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4));
    return linear[0] * 0.2126 + linear[1] * 0.7152 + linear[2] * 0.0722;
  };
  const a = luminance(foreground);
  const b = luminance(background);
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
}

function palette(selector: string): Record<string, string> {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const block = CSS.match(new RegExp(`${escaped}\\s*\\{([^}]*)\\}`))?.[1];
  expect(block, `${selector} token block exists`).toBeTruthy();
  return tokenValues(block ?? "");
}

function generatedMarkupPayloads(): string[] {
  const alphabet = ["<", ">", "&", '"', "'", "/", "x", "0"];
  let state = 0x4d4f4234;
  return Array.from({ length: 128 }, (_, index) => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    const length = (state % 24) + 1;
    let value = "";
    for (let offset = 0; offset < length; offset += 1) {
      state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
      value += alphabet[state % alphabet.length];
    }
    return index % 2 === 0 ? `<${value}` : value;
  });
}

describe("MOB-04 shared accessible interaction components", () => {
  test("mobile_primary_controls_are_keyboard_and_target_sized", () => {
    // Oracle: the MOB-04 D2 contract requires native named controls and a 44px primary target.
    const button = renderUi("uiButton", { label: "Apply filter", primary: true });
    const operation = renderUi("uiOperationForm", {
      action: "/api/operations",
      operationKey: "op-mobile-1",
      buttonLabel: "Send update",
      primary: true,
    });
    const confirm = renderUi("uiConfirmDialog", {
      id: "confirm-key-1",
      triggerLabel: "Review key removal",
      confirmHref: "/work/keys/key-1/confirm",
      action: "/api/operations",
      operationKey: "remove-key-1",
      target: "Project key key-1",
      effect: "Remove this key from the project",
      confirmLabel: "Remove key",
    });

    expect(button).toContain('<button type="submit"');
    expect(button).toContain("ui-button-primary");
    expect(button).toContain("Apply filter");
    expect(operation).toContain('name="operation_key" value="op-mobile-1"');
    expect(operation).toContain("data-once");
    expect(operation).toContain("data-once-submit");
    expect(operation).toContain("ui-button-primary");
    expect(confirm).toContain('aria-haspopup="dialog"');
    expect(confirm).toContain('aria-labelledby="confirm-key-1-title"');
    expect(confirm).toContain("ui-button-primary");
    expect(CSS).toContain(".ui-button-primary");
    expect(CSS).toMatch(/\.ui-button-primary\s*\{[^}]*min-height:\s*44px/s);
    expect(CSS).toMatch(/\.ui-button-primary\s*\{[^}]*min-width:\s*44px/s);
  });

  test("mobile_component_helpers_have_native_names_and_safe_fallbacks", () => {
    // Oracle: the rendered HTML must expose native form semantics, labels and text states.
    const card = renderUi("uiCard", {
      href: "/work/item-1",
      title: "Review deployment",
      bodyHtml: "<p>Owner: operations</p>",
    });
    const filter = renderUi("uiFilter", {
      action: "/work",
      id: "work-filter",
      name: "view",
      label: "Work view",
      value: "ready",
      options: [
        { value: "all", label: "All work" },
        { value: "ready", label: "Ready" },
      ],
      submitLabel: "Apply",
    });
    const iconButton = renderUi("uiButton", { label: "Open filters", icon: "☰", iconOnly: true });
    const forbidden = renderUi("uiButton", {
      label: "Delete key",
      disabledReason: "Your role cannot delete project keys.",
    });
    const status = renderUi("uiStatusRegion");
    const alert = (UI.uiAlertRegion as (message?: string) => string)("Update failed");
    const result = renderUi("uiResult", {
      stages: [
        { label: "Comment", status: "delivered" },
        { label: "Project update", status: "pending" },
        { label: "Cleanup", status: "partial" },
      ],
    });
    const skip = renderUi("uiSkipLink");

    expect(card.indexOf("<h2><a ")).toBeGreaterThanOrEqual(0);
    expect(card.indexOf("<h2><a ")).toBeLessThan(card.indexOf("Owner: operations"));
    expect(card).toContain('href="/work/item-1"');
    expect(filter).toMatch(/<form[^>]*method="get"/);
    expect(filter).toContain('<label for="work-filter">Work view</label>');
    expect(filter).toContain('<select id="work-filter" name="view"');
    expect(filter).toContain('<option value="ready" selected>Ready</option>');
    expect(iconButton).toContain('aria-label="Open filters"');
    expect(iconButton).toContain('type="submit"');
    expect(forbidden).toContain('aria-describedby="ui-disabled-reason-delete-key"');
    expect(forbidden).toContain("disabled");
    expect(forbidden).toContain("Your role cannot delete project keys.");
    expect(status).toContain('role="status"');
    expect(status).toContain('aria-live="polite"');
    expect(alert).toContain('role="alert"');
    expect(alert).toContain('aria-live="assertive"');
    expect(alert).toContain("Update failed");
    expect(result).toContain("Delivered");
    expect(result).toContain("Pending");
    expect(result).toContain("Partial");
    expect(result).not.toContain("Done");
    expect(result).toContain("<ol");
    expect(skip).toContain('href="#main"');
    expect(skip).toContain("Skip to main content");
  });

  test("mobile_tokens_meet_contrast_pairs", () => {
    // Oracle: relative luminance contrast ratios from the WCAG formula meet D1 thresholds.
    const dark = palette(":root");
    const light = palette('html[data-theme="light"]');
    for (const colors of [dark, light]) {
      for (const background of [colors.bg, colors.surface]) {
        for (const foreground of [colors.text, colors["text-muted"], colors.link]) {
          expect(contrastRatio(foreground, background)).toBeGreaterThanOrEqual(4.5);
        }
      }
      expect(contrastRatio(colors.focus, colors.bg)).toBeGreaterThanOrEqual(3);
      expect(contrastRatio(colors.focus, colors.surface)).toBeGreaterThanOrEqual(3);
      expect(contrastRatio(colors.border, colors.bg)).toBeGreaterThanOrEqual(3);
      for (const foreground of [colors.ok, colors.warn, colors.danger]) {
        expect(contrastRatio(foreground, colors.bg)).toBeGreaterThanOrEqual(4.5);
      }
    }
  });

  test("mobile_css_never_removes_focus_without_replacement", () => {
    // Oracle: the global focus-visible rule exists and no outline is removed.
    expect(CSS).toMatch(/:focus-visible\s*\{[^}]*outline:\s*2px solid var\(--focus\)/s);
    expect(CSS).not.toMatch(/outline\s*:\s*(?:none|0)\s*;/i);
  });

  test("mobile_css_has_reduced_motion_rule", () => {
    // Oracle: the reduced-motion media rule disables animation/transition and smooth scroll.
    const reduced = CSS.match(/@media\s*\(prefers-reduced-motion:\s*reduce\)\s*\{([^]*?)\n\}/)?.[1] ?? "";
    expect(reduced).toContain("transition: none");
    expect(reduced).toContain("animation: none");
    expect(reduced).toContain("scroll-behavior: auto");
  });

  test("mobile_exception_register_names_live_classes", () => {
    // Oracle: every registered selector remains in the stylesheet or renderer.
    expect(DOCS).toContain("## Manual review checklist");
    expect(DOCS).toContain("VoiceOver");
    expect(DOCS).toContain("TalkBack");
    expect(DOCS).toContain("200% zoom");
    expect(DOCS).toContain("## Exception register");
    for (const match of DOCS.matchAll(/^\|\s*`?\.([a-z0-9_-]+)`?\s*\|/gim)) {
      expect(`${CSS}\n${readFileSync(join(ROOT, "src/render.ts"), "utf8")}`).toContain(`.${match[1]}`);
    }
  });

  test("mobile_confirm_dialog_names_target_and_effect", () => {
    // Oracle: the native dialog heading and description identify the exact target and effect.
    const dialog = renderUi("uiConfirmDialog", {
      id: "confirm-key-2",
      triggerLabel: "Review removal",
      confirmHref: "/work/keys/public-7/confirm",
      action: "/api/operations",
      operationKey: "remove-public-7",
      target: "Project key public-7",
      effect: "Remove this key from the project",
      confirmLabel: "Remove key",
    });
    expect(dialog).toContain("Project key public-7");
    expect(dialog).toContain("Remove this key from the project");
    expect(dialog).toContain('data-ui-dialog-open="confirm-key-2"');
    expect(dialog).toContain("data-ui-dialog-cancel");
    expect(dialog).toContain("Remove key");
  });

  test("mobile_render_helpers_escape_generated_text", () => {
    // Property oracle: untrusted text must remain text in title/body labels for every generated metacharacter string.
    for (const value of generatedMarkupPayloads()) {
      const card = renderUi("uiCard", { href: `/work/${value}`, title: value, bodyHtml: "<p>trusted fixture</p>" });
      const title = card.match(/<h2><a[^>]*>([\s\S]*?)<\/a><\/h2>/)?.[1] ?? "";
      expect(title).not.toContain("<");
      expect(card).toContain("<p>trusted fixture</p>");
      const button = renderUi("uiButton", { label: value });
      expect(button.match(/<button[^>]*>([\s\S]*?)<\/button>/)?.[1] ?? "").not.toContain("<");
    }
  });
});
