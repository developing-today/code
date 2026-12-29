#!/usr/bin/env python3
"""Headless Chrome 158 zero-blank-surface check for all 161 semantic apps.

Serves `pkgs/id-explorer/` on an ephemeral localhost port, loads real
`community/appearance.css`, `player/player.css`, and `player/boards.css`,
mounts `createToolForm()` for every `default_surface = "semantic"` app under
`pkgs/id/apps/*/app.toml`, and verifies across 390x844 and 1440x900 in both
default dark and light (`paper`) themes:
  1. Non-null form with visible text and interactive controls (zero blank surfaces).
  2. Every button explicitly declares type="button" or type="submit".
  3. Zero horizontal overflow (scrollWidth <= clientWidth).
  4. Zero console errors or uncaught page errors.
  5. Interactive coffee-brew-ratio submit, validation error, and reset flow.
"""

from __future__ import annotations

import functools
import http.server
import json
import mimetypes
import pathlib
import re
import socketserver
import sys
import threading

from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parents[1]
APPS_DIR = ROOT.parent / "id" / "apps"
CHROME_BIN = "/usr/bin/google-chrome"

mimetypes.add_type("text/javascript", ".mjs")
mimetypes.add_type("text/css", ".css")


def load_semantic_apps() -> list[dict[str, str]]:
    apps: list[dict[str, str]] = []
    for entry in sorted(APPS_DIR.iterdir()):
        toml_path = entry / "app.toml"
        if not toml_path.is_file():
            continue
        text = toml_path.read_text(encoding="utf-8")
        surf = re.search(r'^\s*default_surface\s*=\s*"([^"]+)"', text, re.MULTILINE)
        if not surf or surf.group(1) != "semantic":
            continue
        name = re.search(r'^\s*name\s*=\s*"([^"]+)"', text, re.MULTILINE)
        apps.append({"id": entry.name, "title": name.group(1) if name else entry.name})
    return apps


TEST_PAGE_HTML = r"""<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Semantic Forms Browser Verification</title>
  <link rel="icon" href="data:,">
  <link rel="stylesheet" href="/community/appearance.css">
  <link rel="stylesheet" href="/player/player.css">
  <link rel="stylesheet" href="/player/boards.css">
  <style>
    body { margin: 0; background: var(--bg); color: var(--text); font-family: system-ui, sans-serif; }
  </style>
</head>
<body>
  <main id="host" style="padding: 12px; max-width: 100%; box-sizing: border-box;"></main>
  <script type="module">
    import { applyNativeAppearance, defaults } from "/community/appearance.mjs";
    import { createToolForm } from "/player/touch/tool-form.mjs";
    window.__applyTheme = (theme) => {
      applyNativeAppearance(theme && theme !== "dark" ? { ...defaults, theme } : { ...defaults, theme: "app" });
    };
    window.__createToolForm = createToolForm;
    window.__sent = [];
    window.__mountAll = (apps) => {
      const host = document.getElementById("host");
      host.replaceChildren();
      const results = [];
      for (const { id, title } of apps) {
        const card = document.createElement("div");
        card.dataset.appCard = id;
        card.style.marginBottom = "16px";
        card.style.maxWidth = "100%";
        card.style.boxSizing = "border-box";
        const form = createToolForm(id, (cmds) => {
          window.__sent.push({ id, cmds });
          return `Sent: ${cmds.join(" | ")}`;
        }, { title });
        if (!form) {
          results.push({ id, ok: false, reason: "createToolForm returned null" });
          continue;
        }
        card.append(form);
        host.append(card);
        const textLen = (form.textContent || "").trim().length;
        const buttons = [...form.querySelectorAll("button")];
        const controls = [...form.querySelectorAll("input, select, textarea, button")];
        const badButtons = buttons.filter(b => b.type !== "button" && b.type !== "submit").map(b => b.outerHTML);
        const formRect = form.getBoundingClientRect();
        const formOverflow = form.scrollWidth > form.clientWidth + 1;
        results.push({
          id,
          ok: formRect.height > 0 && textLen > 0 && controls.length >= 2 && badButtons.length === 0 && !formOverflow,
          source: form.dataset.toolSource,
          textLen,
          controlCount: controls.length,
          height: formRect.height,
          badButtons,
          scrollWidth: form.scrollWidth,
          clientWidth: form.clientWidth,
          formOverflow,
        });
      }
      return {
        results,
        docScrollWidth: document.documentElement.scrollWidth,
        docClientWidth: document.documentElement.clientWidth,
      };
    };
    window.__mountSingle = (id, title) => {
      const host = document.getElementById("host");
      host.replaceChildren();
      window.__sent = [];
      const form = createToolForm(id, (cmds) => {
        window.__sent.push(cmds);
        return `Calculated: ${cmds.join(" | ")}`;
      }, { title });
      if (!form) return { ok: false };
      host.append(form);
      return { ok: true, source: form.dataset.toolSource };
    };
    window.__checkContrast = (selector) => {
      const parse = (s) => {
        const m = s && s.match(/rgba?\(([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:[,\s/]+([\d.]+))?\)/);
        return m ? [+m[1], +m[2], +m[3], m[4] === undefined ? 1 : +m[4]] : null;
      };
      const lum = ([r, g, b]) => {
        const c = [r, g, b].map(v => { v /= 255; return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); });
        return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
      };
      const effBg = (el) => {
        let cur = el;
        while (cur && cur.nodeType === 1) {
          const c = parse(getComputedStyle(cur).backgroundColor);
          if (c && c[3] > 0.85) return c;
          cur = cur.parentElement;
        }
        return [255, 255, 255, 1];
      };
      const ratio = (a, b) => {
        const l1 = lum(a), l2 = lum(b);
        return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
      };
      return [...document.querySelectorAll(selector)].map(el => {
        const fg = parse(getComputedStyle(el).color);
        const bg = effBg(el);
        return { text: (el.textContent || el.value || el.tagName).trim().slice(0, 32), ratio: fg ? +ratio(fg, bg).toFixed(2) : 0 };
      });
    };
  </script>
</body>
</html>
"""


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def do_GET(self):  # noqa: N802
        if self.path == "/__semantic_forms_test.html":
            body = TEST_PAGE_HTML.encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        super().do_GET()

    def log_message(self, format, *args):  # noqa: A002
        pass


def start_server():
    handler = functools.partial(QuietHandler, directory=str(ROOT))
    httpd = socketserver.TCPServer(("127.0.0.1", 0), handler)
    port = httpd.server_address[1]
    thread = threading.Thread(target=httpd.serve_forever, daemon=True)
    thread.start()
    return httpd, f"http://127.0.0.1:{port}"


def main() -> int:
    apps = load_semantic_apps()
    if len(apps) < 161:
        print(f"FAIL: expected >= 161 semantic apps, got {len(apps)}", file=sys.stderr)
        return 1

    httpd, base_url = start_server()
    failures: list[str] = []
    console_errors: list[str] = []
    page_errors: list[str] = []
    matrix = [
        ("390x844-dark", 390, 844, None),
        ("390x844-paper", 390, 844, "paper"),
        ("1440x900-dark", 1440, 900, None),
        ("1440x900-paper", 1440, 900, "paper"),
    ]

    try:
        with sync_playwright() as p:
            browser = p.chromium.launch(executable_path=CHROME_BIN, headless=True)
            for label, width, height, theme in matrix:
                context = browser.new_context(
                    viewport={"width": width, "height": height}
                )
                page = context.new_page()
                page.on(
                    "console",
                    lambda msg, lbl=label: (
                        console_errors.append(f"[{lbl}] {msg.text}")
                        if msg.type == "error"
                        else None
                    ),
                )
                page.on(
                    "pageerror",
                    lambda err, lbl=label: page_errors.append(f"[{lbl}] {err}"),
                )
                page.goto(
                    f"{base_url}/__semantic_forms_test.html", wait_until="networkidle"
                )
                if theme:
                    page.evaluate(f"window.__applyTheme({json.dumps(theme)});")
                report = page.evaluate("(apps) => window.__mountAll(apps)", apps)
                bad = [r for r in report["results"] if not r["ok"]]
                if report["docScrollWidth"] > report["docClientWidth"] + 1:
                    failures.append(
                        f"[{label}] doc horizontal overflow: scrollWidth={report['docScrollWidth']} > clientWidth={report['docClientWidth']}"
                    )
                for r in bad:
                    failures.append(f"[{label}] {r['id']}: {json.dumps(r)}")
                print(
                    f"MATRIX {label}: {len(report['results']) - len(bad)}/{len(report['results'])} ok, "
                    f"doc={report['docScrollWidth']}/{report['docClientWidth']}px"
                )
                context.close()

            # Interactive coffee-brew-ratio check at 390x844 (dark + paper)
            for theme in (None, "paper"):
                label = f"interactive-coffee-brew-ratio-{theme or 'dark'}"
                context = browser.new_context(viewport={"width": 390, "height": 844})
                page = context.new_page()
                page.on(
                    "console",
                    lambda msg, lbl=label: (
                        console_errors.append(f"[{lbl}] {msg.text}")
                        if msg.type == "error"
                        else None
                    ),
                )
                page.on(
                    "pageerror",
                    lambda err, lbl=label: page_errors.append(f"[{lbl}] {err}"),
                )
                page.goto(
                    f"{base_url}/__semantic_forms_test.html", wait_until="networkidle"
                )
                if theme:
                    page.evaluate(f"window.__applyTheme({json.dumps(theme)});")
                mounted = page.evaluate(
                    "() => window.__mountSingle('coffee-brew-ratio', 'Coffee Brew Ratio')"
                )
                if not mounted.get("ok"):
                    failures.append(f"[{label}] failed to mount coffee-brew-ratio")
                    context.close()
                    continue

                # Check real WCAG AA contrast (>= 4.5:1) on form labels, inputs, and buttons
                contrasts = page.evaluate(
                    "() => window.__checkContrast('.tool-form label span, .tool-form input, .tool-form button')"
                )
                low_contrast = [c for c in contrasts if c["ratio"] < 4.5]
                if low_contrast:
                    failures.append(f"[{label}] low contrast (<4.5:1): {low_contrast}")

                # 1. Default submit produces output
                page.click('button[type="submit"]')
                sent_after_default = page.evaluate("() => window.__sent")
                out_text = page.locator(".tool-form-output").text_content() or ""
                if (
                    sent_after_default != [["brew 30 15"]]
                    or "brew 30 15" not in out_text
                ):
                    failures.append(
                        f"[{label}] default submit mismatch: sent={sent_after_default} out={out_text!r}"
                    )

                # 2. Blank required input shows alert & blocks send
                inputs = page.locator(".tool-form input")
                inputs.nth(0).fill("")
                page.click('button[type="submit"]')
                err_visible = page.locator(".tool-form-error").is_visible()
                invalid_attr = inputs.nth(0).get_attribute("aria-invalid")
                sent_after_invalid = page.evaluate("() => window.__sent")
                if (
                    not err_visible
                    or invalid_attr != "true"
                    or len(sent_after_invalid) != 1
                ):
                    failures.append(
                        f"[{label}] validation check failed: err_visible={err_visible} aria-invalid={invalid_attr} sent={sent_after_invalid}"
                    )

                # 3. Reset restores defaults and clears alert
                page.click("button.tool-reset")
                val0 = inputs.nth(0).input_value()
                val1 = inputs.nth(1).input_value()
                err_hidden = not page.locator(".tool-form-error").is_visible()
                if val0 != "30" or val1 != "15" or not err_hidden:
                    failures.append(
                        f"[{label}] reset failed: val0={val0!r} val1={val1!r} err_hidden={err_hidden}"
                    )

                # 4. Custom valid values submit cleanly
                inputs.nth(0).fill("18")
                inputs.nth(1).fill("16")
                page.click('button[type="submit"]')
                sent_final = page.evaluate("() => window.__sent")
                if sent_final[-1] != ["brew 18 16"]:
                    failures.append(
                        f"[{label}] custom submit mismatch: sent={sent_final}"
                    )

                print(
                    f"INTERACTIVE {label}: PASS (contrast={contrasts}, default, validation, reset, custom submit)"
                )
                context.close()

            # Multi-job contrast check across ALL 4 light themes + dark theme at 390x844 and 1440x900
            multi_job_apps = [
                ("media-viewer", "Media Viewer"),
                ("default-view", "Default View"),
                ("layout", "Layout"),
                ("aquarium-stocking", "Aquarium Stocking"),
                ("body-metrics-calc", "Body Metrics"),
            ]
            themes = ["dark", "paper", "meadow", "sky", "ink"]
            viewports = [(390, 844), (1440, 900)]
            for width, height in viewports:
                for theme in themes:
                    label = f"multijob-{width}x{height}-{theme}"
                    context = browser.new_context(
                        viewport={"width": width, "height": height}
                    )
                    page = context.new_page()
                    page.on(
                        "console",
                        lambda msg, lbl=label: (
                            console_errors.append(f"[{lbl}] {msg.text}")
                            if msg.type == "error"
                            else None
                        ),
                    )
                    page.on(
                        "pageerror",
                        lambda err, lbl=label: page_errors.append(f"[{lbl}] {err}"),
                    )
                    page.goto(
                        f"{base_url}/__semantic_forms_test.html",
                        wait_until="networkidle",
                    )
                    page.evaluate(f"window.__applyTheme({json.dumps(theme)});")
                    min_ratio = 999.0
                    checked_active_tabs = 0
                    for app_id, app_title in multi_job_apps:
                        mounted = page.evaluate(
                            "(args) => window.__mountSingle(args.id, args.title)",
                            {"id": app_id, "title": app_title},
                        )
                        if not mounted.get("ok"):
                            failures.append(f"[{label}] failed to mount {app_id}")
                            continue
                        overflow = page.evaluate(
                            "() => document.documentElement.scrollWidth > document.documentElement.clientWidth + 1"
                        )
                        if overflow:
                            failures.append(f"[{label}] {app_id}: horizontal overflow")
                        tabs_count = page.locator(
                            ".tool-form .tool-jobs button"
                        ).count()
                        if tabs_count < 2:
                            failures.append(
                                f"[{label}] {app_id}: expected >= 2 job tabs, got {tabs_count}"
                            )
                            continue
                        # Check active tab contrast before and after switching tabs
                        for tab_idx in (0, 1):
                            if tab_idx > 0:
                                page.locator(".tool-form .tool-jobs button").nth(
                                    tab_idx
                                ).click()
                            active_contrasts = page.evaluate(
                                "() => window.__checkContrast('.tool-form .tool-jobs button[aria-pressed=\"true\"]')"
                            )
                            if not active_contrasts:
                                failures.append(
                                    f"[{label}] {app_id}: no active tab button found"
                                )
                            for c in active_contrasts:
                                checked_active_tabs += 1
                                min_ratio = min(min_ratio, c["ratio"])
                                if c["ratio"] < 4.5:
                                    failures.append(
                                        f"[{label}] {app_id} active tab low contrast ({c['ratio']}:1 < 4.5:1): {c}"
                                    )
                            form_contrasts = page.evaluate(
                                "() => window.__checkContrast('.tool-form .tool-jobs button, .tool-form label span, .tool-form input, .tool-form select, .tool-form textarea, .tool-form form > button')"
                            )
                            for c in form_contrasts:
                                min_ratio = min(min_ratio, c["ratio"])
                                if c["ratio"] < 4.5:
                                    failures.append(
                                        f"[{label}] {app_id} control low contrast ({c['ratio']}:1 < 4.5:1): {c}"
                                    )
                    print(
                        f"MULTIJOB {label}: {len(multi_job_apps)} apps, {checked_active_tabs} active-tab checks, min_contrast={min_ratio:.2f}:1"
                    )
                    context.close()

            browser.close()
    finally:
        httpd.shutdown()
        httpd.server_close()

    if console_errors:
        failures.extend(f"console.error: {e}" for e in console_errors)
    if page_errors:
        failures.extend(f"pageerror: {e}" for e in page_errors)

    if failures:
        print("FAILURES:", file=sys.stderr)
        for f in failures[:40]:
            print("  " + f, file=sys.stderr)
        if len(failures) > 40:
            print(f"  ... and {len(failures) - 40} more", file=sys.stderr)
        return 1

    print(
        f"ALL CHECKS PASSED: {len(apps)}/{len(apps)} semantic apps x {len(matrix)} viewports/themes, 0 errors, 0 overflow."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
