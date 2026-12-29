import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, expect, it } from "vitest";
import { bindServerOpener, serverOrigin } from "./server-opener";

afterEach(() => {
  document.body.replaceChildren();
});

it("normalizes a server origin and allows only explicit loopback over HTTP", () => {
  expect(serverOrigin("  https://Example.test:8443/ ")).toBe("https://example.test:8443");
  expect(serverOrigin("http://localhost:4173")).toBe("http://localhost:4173");
  expect(serverOrigin("http://127.0.0.1")).toBe("http://127.0.0.1");
  expect(serverOrigin("http://[::1]:4173")).toBe("http://[::1]:4173");
  for (const value of [
    "http://192.168.0.1",
    "http://127.1",
    "http://localhost.evil.test",
    "//b.test",
    "https://one.test/path",
    "https://one.test/..",
    "https://one.test?draft=x",
    "https://one.test#",
    "https://user@one.test",
    "https://one.test\\private",
    "javascript:alert(1)",
    "https://one.\ntest",
    "https://one.test:99999",
  ])
    expect(serverOrigin(value), value).toBeNull();
});

it("previews without navigation and keeps a new-tab action only for that destination", () => {
  const source = readFileSync(
    resolve(dirname(fileURLToPath(import.meta.url)), "../../crates/id-web/src/templates.rs"),
    "utf8",
  );
  const markup = source.match(/<form data-server-opener[\s\S]*?<\/form>/)?.[0];
  expect(markup).toBeDefined();
  bindServerOpener();
  // Simulate settings inserted by the existing SPA navigation.
  document.body.innerHTML = markup!;
  const form = document.querySelector<HTMLFormElement>("form[data-server-opener]")!;
  const field = form.querySelector<HTMLInputElement>("[data-server-origin]")!;
  const link = form.querySelector<HTMLAnchorElement>("[data-server-open]")!;
  const status = form.querySelector("[data-server-status]")!;
  const before = location.href;
  field.value = "https://next.test:8443";
  const submit = new Event("submit", { bubbles: true, cancelable: true });
  expect(form.dispatchEvent(submit)).toBe(false);
  expect(location.href).toBe(before);
  expect(link.getAttribute("href")).toBe("https://next.test:8443");
  expect(link.target).toBe("_blank");
  expect(link.rel.split(" ").sort()).toEqual(["noopener", "noreferrer"]);
  expect(link.getAttribute("referrerpolicy")).toBe("no-referrer");
  expect(status.textContent).toContain("This tab and its drafts stay here");
  field.value = "https://other.test";
  // Even if an autofill change did not dispatch an input event, the old link is inert.
  expect(link.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }))).toBe(false);
  expect(link.hidden).toBe(true);
  expect(link.getAttribute("href")).toBeNull();
  field.value = "https://other.test?capability=private";
  form.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
  expect(link.getAttribute("href")).toBeNull();
  expect(location.href).toBe(before);
});
