#!/usr/bin/env python3
"""Headless Chrome verification for cabinet play mode (Pass 5 M1).

Serves `pkgs/id-explorer/` on an ephemeral localhost port, loads the real
`community/appearance.css`, `player/player.css`, `player/boards.css`, and
`player/checklist.css`, and verifies across 390x844 (mobile) and 1440x900
(desktop) in both default dark and light themes:
  1. `.tool-form` (coffee-brew-ratio & race-pace-splits) is visible, interactive,
     non-overlapping with header/#surface/#controls, and passes WCAG AA contrast
     in BOTH standalone and `data-cabinet="play" data-state="ready"` modes.
  2. `#hold-mode-toggle` is visible, >= 44px on mobile, interactive, and
     non-overlapping in `data-cabinet="play" data-state="ready"` mode for
     arcade games (no `.tool-form`), while keeping the arcade grid layout intact.
  3. `checklist.css` light-theme contrast stays >= 4.5:1 for `.task-meter strong`,
     `.task-row`, and `.task-transfer-body textarea`.
  4. Zero horizontal overflow and zero console/page errors throughout.
"""

from __future__ import annotations

import functools
import http.server
import json
import mimetypes
import pathlib
import socketserver
import sys
import threading

from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parents[1]
CHROME_BIN = "/usr/bin/google-chrome"

mimetypes.add_type("text/javascript", ".mjs")
mimetypes.add_type("text/css", ".css")

TEST_HTML = r"""<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Cabinet Mode Browser Verification</title>
  <link rel="icon" href="data:,">
  <link rel="stylesheet" href="/community/appearance.css">
  <link rel="stylesheet" href="/player/player.css">
  <link rel="stylesheet" href="/player/boards.css">
  <link rel="stylesheet" href="/player/checklist.css">
</head>
<body>
  <main id="main-content" tabindex="-1">
    <header>
      <h1 id="title">Launchpad player</h1>
      <button type="button" id="cabinet-tools">Options</button>
    </header>
    <section id="surface" tabindex="0" aria-label="Running app">
      <pre class="plain-pre">Ready.</pre>
    </section>
    <section id="controls" aria-label="App controls">
      <div class="row" id="keys"></div>
      <form id="line">
        <input id="command" placeholder="Enter a command" aria-label="Command">
        <button class="primary" type="submit">Send</button>
      </form>
    </section>
  </main>
  <script type="module">
    import { applyNativeAppearance, defaults } from "/community/appearance.mjs";
    import { createToolForm } from "/player/touch/tool-form.mjs";

    window.__applyTheme = (theme) => {
      applyNativeAppearance(theme && theme !== "dark" ? { ...defaults, theme } : { ...defaults, theme: "app" });
    };

    window.__setupSemantic = ({ id, title, cabinet }) => {
      document.querySelectorAll(".tool-form, #hold-mode-toggle").forEach(el => el.remove());
      const main = document.getElementById("main-content");
      const surface = document.getElementById("surface");
      const keys = document.getElementById("keys");
      const line = document.getElementById("line");
      keys.replaceChildren();
      line.hidden = false;
      document.getElementById("title").textContent = title;
      if (cabinet) {
        document.body.dataset.cabinet = "play";
        document.body.dataset.state = "ready";
      } else {
        delete document.body.dataset.cabinet;
        delete document.body.dataset.state;
      }
      surface.replaceChildren(Object.assign(document.createElement("pre"), {
        className: "plain-pre",
        textContent: `${title}\nSample output ready.`,
      }));
      window.__sent = [];
      const form = createToolForm(id, (cmds) => {
        window.__sent.push(cmds);
        const pre = surface.querySelector("pre");
        if (pre) pre.textContent = `Ran: ${cmds.join(" | ")}`;
        return `Ran: ${cmds.join(" | ")}`;
      }, { title });
      if (!form) return { ok: false, reason: "createToolForm returned null" };
      surface.before(form);
      // Verify grid layout + overlap geometry.
      return {
        ok: true,
        source: form.dataset.toolSource,
        mainTemplateAreas: getComputedStyle(main).gridTemplateAreas,
      };
    };

    window.__setupArcade = ({ id, title }) => {
      document.querySelectorAll(".tool-form, #hold-mode-toggle").forEach(el => el.remove());
      const surface = document.getElementById("surface");
      const keys = document.getElementById("keys");
      const line = document.getElementById("line");
      document.getElementById("title").textContent = title;
      document.body.dataset.cabinet = "play";
      document.body.dataset.state = "ready";
      document.body.dataset.midway = id;
      line.hidden = true;
      keys.replaceChildren();
      for (const [k, label] of [["a", "Left"], ["d", "Right"], ["x", "Thrust"]]) {
        const b = document.createElement("button");
        b.type = "button";
        b.dataset.key = k;
        b.textContent = label;
        keys.append(b);
      }
      const modeBtn = document.createElement("button");
      modeBtn.type = "button";
      modeBtn.id = "hold-mode-toggle";
      let hold = true;
      const sync = () => {
        modeBtn.setAttribute("aria-pressed", String(hold));
        modeBtn.textContent = hold ? "Input: Hold to move" : "Input: Tap per step";
      };
      sync();
      modeBtn.onclick = () => { hold = !hold; sync(); };
      keys.after(modeBtn);
      surface.replaceChildren(Object.assign(document.createElement("pre"), {
        className: "plain-pre",
        textContent: "########################\n#..H...................#\n########################",
      }));
      return {
        ok: true,
        mainTemplateAreas: getComputedStyle(document.getElementById("main-content")).gridTemplateAreas,
      };
    };

    window.__setupChecklist = () => {
      document.querySelectorAll(".tool-form, #hold-mode-toggle").forEach(el => el.remove());
      delete document.body.dataset.cabinet;
      delete document.body.dataset.state;
      const surface = document.getElementById("surface");
      surface.innerHTML = `
        <div class="task-shell">
          <div class="task-summary">
            <div class="task-meter"><strong>75%</strong></div>
            <div><small>3 / 4</small><h2>Checklist</h2><span>On track</span></div>
          </div>
          <ul class="task-list">
            <li class="task-row">
              <button type="button" data-op="toggle" aria-checked="false">○</button>
              <div class="task-name"><span>Buy coffee beans</span></div>
              <button type="button" data-op="edit">Edit</button>
            </li>
          </ul>
          <div class="task-tools">
            <p class="task-warning">Conflict · sample warning</p>
            <button type="button" data-op="delete">Delete</button>
          </div>
          <div class="task-transfer-body">
            <textarea aria-label="Import">Sample line</textarea>
          </div>
        </div>`;
    };

    window.__geom = (selectors) => {
      const out = {};
      for (const sel of selectors) {
        const el = document.querySelector(sel);
        if (!el) { out[sel] = null; continue; }
        const r = el.getBoundingClientRect();
        const cs = getComputedStyle(el);
        out[sel] = {
          display: cs.display,
          visibility: cs.visibility,
          x: Math.round(r.x), y: Math.round(r.y),
          w: Math.round(r.width), h: Math.round(r.height),
          right: Math.round(r.right), bottom: Math.round(r.bottom),
        };
      }
      out.__docOverflow = document.documentElement.scrollWidth > document.documentElement.clientWidth + 1;
      out.__scrollW = document.documentElement.scrollWidth;
      out.__clientW = document.documentElement.clientWidth;
      return out;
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
        return [11, 17, 28, 1];
      };
      const ratio = (a, b) => {
        const l1 = lum(a), l2 = lum(b);
        return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
      };
      return [...document.querySelectorAll(selector)].map(el => {
        const fg = parse(getComputedStyle(el).color);
        const bg = effBg(el);
        return {
          text: (el.textContent || el.value || el.tagName).trim().slice(0, 32),
          ratio: fg ? +ratio(fg, bg).toFixed(2) : 0,
        };
      });
    };
  </script>
</body>
</html>
"""


def overlaps(a: dict, b: dict) -> bool:
    return (
        a["x"] < b["right"] - 1
        and a["right"] > b["x"] + 1
        and a["y"] < b["bottom"] - 1
        and a["bottom"] > b["y"] + 1
    )


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def do_GET(self):  # noqa: N802
        if self.path == "/__cabinet_mode_test.html":
            body = TEST_HTML.encode("utf-8")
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
    httpd, base_url = start_server()
    failures: list[str] = []
    console_errors: list[str] = []
    page_errors: list[str] = []
    checks = 0

    viewports = [(390, 844), (1440, 900)]
    themes = ["dark", "paper"]
    semantic_apps = [
        ("coffee-brew-ratio", "Coffee Brew Ratio"),
        ("race-pace-splits", "Race Pace & Split Calculator"),
    ]

    try:
        with sync_playwright() as p:
            browser = p.chromium.launch(executable_path=CHROME_BIN, headless=True)
            for width, height in viewports:
                for theme in themes:
                    label = f"{width}x{height}-{theme}"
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
                        f"{base_url}/__cabinet_mode_test.html", wait_until="networkidle"
                    )
                    page.evaluate(f"window.__applyTheme({json.dumps(theme)});")

                    # 1. Semantic apps in both standalone and ?cabinet=1 (data-cabinet="play")
                    for app_id, app_title in semantic_apps:
                        for cabinet in (False, True):
                            mode = "cabinet" if cabinet else "standalone"
                            res = page.evaluate(
                                "(args) => window.__setupSemantic(args)",
                                {"id": app_id, "title": app_title, "cabinet": cabinet},
                            )
                            checks += 1
                            if not res.get("ok"):
                                failures.append(
                                    f"[{label}/{app_id}/{mode}] setup failed: {res}"
                                )
                                continue
                            g = page.evaluate(
                                "() => window.__geom(['header', '.tool-form', '#surface', '#controls'])"
                            )
                            tf = g[".tool-form"]
                            hd = g["header"]
                            sf = g["#surface"]
                            ct = g["#controls"]
                            if (
                                not tf
                                or tf["display"] == "none"
                                or tf["h"] < 80
                                or tf["w"] < 200
                            ):
                                failures.append(
                                    f"[{label}/{app_id}/{mode}] .tool-form hidden or collapsed: {tf}"
                                )
                            if g["__docOverflow"]:
                                failures.append(
                                    f"[{label}/{app_id}/{mode}] horizontal overflow {g['__scrollW']}>{g['__clientW']}"
                                )
                            if cabinet:
                                for name, other in (
                                    ("header", hd),
                                    ("#surface", sf),
                                    ("#controls", ct),
                                ):
                                    if other and other["h"] > 0 and overlaps(tf, other):
                                        failures.append(
                                            f"[{label}/{app_id}/{mode}] .tool-form overlaps {name}: tf={tf} other={other}"
                                        )
                                if not sf or sf["h"] < 80:
                                    failures.append(
                                        f"[{label}/{app_id}/{mode}] #surface collapsed: {sf}"
                                    )
                                # Verify interactive submit in cabinet mode
                                page.click('.tool-form button[type="submit"]')
                                sent = page.evaluate("() => window.__sent")
                                if not sent:
                                    failures.append(
                                        f"[{label}/{app_id}/{mode}] submit produced no command"
                                    )
                            contrasts = page.evaluate(
                                "() => window.__checkContrast('.tool-form label span, .tool-form input, .tool-form button')"
                            )
                            low = [c for c in contrasts if c["ratio"] < 4.5]
                            if low:
                                failures.append(
                                    f"[{label}/{app_id}/{mode}] low contrast (<4.5:1): {low}"
                                )
                            print(
                                f"SEMANTIC {label} {app_id} ({mode}): tf={tf['w']}x{tf['h']} sf={sf['w']}x{sf['h']} overflow={g['__docOverflow']} minC={min(c['ratio'] for c in contrasts):.2f}:1"
                            )

                    # 2. Arcade game in cabinet play mode: #hold-mode-toggle visible, grid unaffected
                    res = page.evaluate(
                        "() => window.__setupArcade({ id: 'cave-copter', title: 'Cave Copter' })"
                    )
                    checks += 1
                    g = page.evaluate(
                        "() => window.__geom(['header', '#surface', '#controls', '#hold-mode-toggle'])"
                    )
                    hm = g["#hold-mode-toggle"]
                    sf = g["#surface"]
                    if not hm or hm["display"] == "none" or hm["w"] < 80:
                        failures.append(
                            f"[{label}/cave-copter] #hold-mode-toggle hidden: {hm}"
                        )
                    elif width <= 600 and hm["h"] < 44:
                        failures.append(
                            f"[{label}/cave-copter] #hold-mode-toggle touch target < 44px: {hm}"
                        )
                    if hm and sf and overlaps(hm, sf):
                        failures.append(
                            f"[{label}/cave-copter] #hold-mode-toggle overlaps #surface: hm={hm} sf={sf}"
                        )
                    if g["__docOverflow"]:
                        failures.append(
                            f"[{label}/cave-copter] horizontal overflow {g['__scrollW']}>{g['__clientW']}"
                        )
                    if "tool" in res.get("mainTemplateAreas", ""):
                        failures.append(
                            f"[{label}/cave-copter] arcade grid unexpectedly got tool area: {res['mainTemplateAreas']}"
                        )
                    before = page.locator("#hold-mode-toggle").get_attribute(
                        "aria-pressed"
                    )
                    page.click("#hold-mode-toggle")
                    after = page.locator("#hold-mode-toggle").get_attribute(
                        "aria-pressed"
                    )
                    if before == after:
                        failures.append(
                            f"[{label}/cave-copter] #hold-mode-toggle click did not toggle aria-pressed"
                        )
                    hm_contrast = page.evaluate(
                        "() => window.__checkContrast('#hold-mode-toggle')"
                    )
                    if any(c["ratio"] < 4.5 for c in hm_contrast):
                        failures.append(
                            f"[{label}/cave-copter] #hold-mode-toggle low contrast: {hm_contrast}"
                        )
                    print(
                        f"ARCADE   {label} cave-copter (cabinet): holdBtn={hm['w']}x{hm['h']} areas={res['mainTemplateAreas']!r} c={hm_contrast[0]['ratio']:.2f}:1"
                    )

                    # 3. Checklist contrast check across dark + all 4 light themes
                    for cl_theme in ("dark", "paper", "meadow", "sky", "ink"):
                        page.evaluate(f"window.__applyTheme({json.dumps(cl_theme)});")
                        page.evaluate("() => window.__setupChecklist()")
                        checks += 1
                        cl_contrast = page.evaluate(
                            "() => window.__checkContrast('.task-meter strong, .task-row .task-name span, .task-warning, .task-shell [data-op=\"delete\"], .task-transfer-body textarea')"
                        )
                        low_cl = [c for c in cl_contrast if c["ratio"] < 4.5]
                        if low_cl:
                            failures.append(
                                f"[{width}x{height}-{cl_theme}/checklist] low contrast (<4.5:1): {low_cl}"
                            )
                        print(
                            f"CHECKLIST {width}x{height}-{cl_theme}: min={min(c['ratio'] for c in cl_contrast):.2f}:1"
                        )
                    page.evaluate(f"window.__applyTheme({json.dumps(theme)});")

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
        for f in failures:
            print("  " + f, file=sys.stderr)
        return 1

    print(
        f"ALL CABINET-MODE BROWSER CHECKS PASSED ({checks} scenarios, 0 errors, 0 overflow, 0 overlaps)."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
