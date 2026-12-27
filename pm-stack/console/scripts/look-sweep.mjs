// The look sweep (#14433): every route of the app, at 412 and 1280 wide,
// in Black, High contrast dark, Paper and Slate, at the smallest text
// with the tightest spacing and the largest text with the airiest.
// Measured, not eyeballed. Each render is checked for:
//   page-overflow  the page is wider than the window
//   past-edge      an element runs past the right edge
//   clipped        text cut off by its box
//   contrast       text below WCAG AA against what it sits on
//   scrolls        a row that scrolls sideways, and what is out of sight in it
//   overlap        a control in view whose centre something else covers
//   console        errors the page logs (a refused read, a policy block)
//
//   node scripts/look-sweep.mjs http://127.0.0.1:4950 [route-regex]
// against `bun run scripts/demo.ts 4950`. It needs Playwright (found
// through PLAYWRIGHT_FROM, a node_modules folder) and Chrome (CHROME).
// Findings go to look-sweep.json in the working folder.
//
// Two planted runs show the checks can fail: PLANT=1 adds one of each
// defect to a screen, OLDSEG=1 puts back rows that scroll sideways.
import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";
const require = createRequire(process.env.PLAYWRIGHT_FROM ?? "/opt/node-tools/node_modules/");
const { chromium } = require("playwright");
const base = process.argv[2];
const only = process.argv[3] ? new RegExp(process.argv[3]) : null;
const WIDTHS = (process.env.PLANT || process.env.OLDSEG) ? [412] : [412, 1280];
const THEMES = (process.env.PLANT || process.env.OLDSEG) ? ["paper"] : ["black", "contrast-dark", "paper", "slate"];
const EXTREMES = process.env.OLDSEG ? [["xxxl", "airy"]] : process.env.PLANT ? [["m", "regular"]] : [["xs", "tight"], ["xxxl", "airy"]];
const browser = await chromium.launch({ executablePath: process.env.CHROME ?? "/usr/bin/google-chrome", args: ["--no-sandbox"] });
const findings = [];
let renders = 0;
for (const width of WIDTHS) for (const theme of THEMES) for (const [size, space] of EXTREMES) {
  const ctx = await browser.newContext({ viewport: { width, height: width < 600 ? 915 : 900 }, isMobile: width < 600, hasTouch: width < 600 });
  await ctx.addInitScript((look) => localStorage.setItem("pm.look", JSON.stringify(look)),
    { follow: false, theme, size, space, font: "system", corners: "regular", motion: "less" });
  const page = await ctx.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(`${base}/console/#now`);
  await page.waitForTimeout(1200);
  const routes = await page.evaluate(async () => (await import("/console/app.js")).routesKnown());
  for (const route of routes) {
    if (only && !only.test(route)) continue;
    errors.length = 0;
    await page.evaluate((r) => { location.hash = r; }, route);
    await page.waitForTimeout(700);
    if (process.env.OLDSEG) await page.evaluate(() => { for (const el of document.querySelectorAll(".seg")) { el.style.flexWrap = "nowrap"; el.style.overflowX = "auto"; } });
    if (process.env.PLANT) await page.evaluate(() => {
      const m = document.querySelector("main");
      const wide = document.createElement("div"); wide.textContent = "planted wide"; wide.style.width = "3000px"; m.append(wide);
      const pale = document.createElement("p"); pale.textContent = "planted pale"; pale.style.color = "color-mix(in srgb, white 90%, #ccc)"; pale.style.background = "white"; m.prepend(pale);
      const clip = document.createElement("span"); clip.textContent = "planted clipped text that is long"; clip.style.cssText = "display:block;width:40px;overflow:hidden;white-space:nowrap"; m.prepend(clip);
      const btn = document.createElement("button"); btn.textContent = "planted button"; m.prepend(btn);
      const cover = document.createElement("div"); const r = btn.getBoundingClientRect(); cover.style.cssText = `position:fixed;left:${r.left}px;top:${r.top}px;width:${r.width}px;height:${r.height}px;background:red;z-index:5`; cover.className = "planted-cover"; document.body.append(cover);
    });
    const got = await page.evaluate(() => {
      const out = [];
      const W = document.documentElement.clientWidth;
      if (document.documentElement.scrollWidth > W + 1) out.push(["page-overflow", `scrollWidth ${document.documentElement.scrollWidth} > ${W}`]);
      const scrolls = (el) => { for (let p = el.parentElement; p; p = p.parentElement) { const s = getComputedStyle(p); if (/(auto|scroll)/.test(s.overflowX)) return true; } return false; };
      const name = (el) => el.tagName.toLowerCase() + (el.id ? "#" + el.id : "") + (el.className && typeof el.className === "string" ? "." + el.className.trim().split(/\s+/).slice(0, 2).join(".") : "");
      const said = (el) => (el.innerText || el.value || "").trim().replace(/\s+/g, " ").slice(0, 40);
      // rgb()/rgba() are 0-255; color(srgb ...) (what color-mix() computes to) is 0-1, alpha after a slash.
      const lum = (c) => {
        let ch, a = 1;
        const srgb = /^color\(srgb\s+([\d.e-]+)\s+([\d.e-]+)\s+([\d.e-]+)(?:\s*\/\s*([\d.]+))?\)/.exec(c);
        if (srgb) { ch = srgb.slice(1, 4).map(Number); if (srgb[4] !== undefined) a = +srgb[4]; }
        else { const m = c.match(/[\d.]+/g); if (!m || !/^rgba?\(/.test(c)) return null; ch = m.slice(0, 3).map((v) => +v / 255); if (m[3] !== undefined) a = +m[3]; }
        const [r, g, b] = ch.map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
        return { L: 0.2126 * r + 0.7152 * g + 0.0722 * b, a };
      };
      const bgOf = (el) => { for (let p = el; p; p = p.parentElement) { const c = getComputedStyle(p).backgroundColor; const l = lum(c); if (l && l.a > 0.9) return l; } return lum(getComputedStyle(document.body).backgroundColor); };
      for (const el of document.querySelectorAll("main *, header *, nav *, .sheet *")) {
        const r = el.getBoundingClientRect();
        if (!r.width || !r.height) continue;
        const s = getComputedStyle(el);
        if (s.visibility === "hidden" || s.display === "none" || +s.opacity === 0) continue;
        if (r.right > W + 1 && !scrolls(el)) out.push(["past-edge", `${name(el)} right ${Math.round(r.right)} > ${W} “${said(el)}”`]);
        if ((s.overflow === "hidden" || s.overflowX === "hidden") && s.textOverflow !== "ellipsis" && el.scrollWidth > el.clientWidth + 2 && el.children.length === 0 && said(el)) out.push(["clipped", `${name(el)} ${el.scrollWidth}>${el.clientWidth} “${said(el)}”`]);
        const own = [...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim());
        if (own) {
          const fg = lum(s.color), bg = bgOf(el);
          if (fg && bg && fg.a > 0.9) {
            const ratio = (Math.max(fg.L, bg.L) + 0.05) / (Math.min(fg.L, bg.L) + 0.05);
            const big = parseFloat(s.fontSize) >= 24 || (parseFloat(s.fontSize) >= 18.66 && +s.fontWeight >= 700);
            if (ratio < (big ? 3 : 4.5) && !el.closest("[disabled],[aria-disabled=true]")) out.push(["contrast", `${name(el)} ${ratio.toFixed(2)}:1 “${said(el)}”`]);
          }
        }
      }
      // Hidden in a sideways scroll: a row that scrolls with things you cannot see in it.
      for (const el of document.querySelectorAll("main *")) {
        const s = getComputedStyle(el);
        if (!/(auto|scroll)/.test(s.overflowX) || el.scrollWidth <= el.clientWidth + 2) continue;
        const box = el.getBoundingClientRect();
        const hidden = [...el.querySelectorAll("button, a[href], input, select")].filter((c) => { const r = c.getBoundingClientRect(); return r.width && (r.left >= box.right - 1 || r.right <= box.left + 1); });
        out.push(["scrolls", `${name(el)} ${el.scrollWidth}>${el.clientWidth}, ${hidden.length} control(s) out of sight${hidden.length ? ": “" + hidden.map(said).join("”, “").slice(0, 60) + "”" : ""}`]);
      }
      // Overlap: a control in the visible band whose centre is covered by something else.
      const top = document.querySelector("header")?.getBoundingClientRect().bottom ?? 0;
      const bottom = document.querySelector("nav.tabs")?.getBoundingClientRect().top ?? innerHeight;
      for (const el of document.querySelectorAll("main button, main a[href], main input, main select, main textarea, main summary")) {
        const r = el.getBoundingClientRect();
        if (!r.width || !r.height || r.top < top + 1 || r.bottom > bottom - 1 || r.left < 0 || r.right > W) continue;
        const s = getComputedStyle(el);
        if (s.visibility === "hidden" || +s.opacity === 0 || el.closest("details:not([open]) > :not(summary)")) continue;
        const x = r.left + r.width / 2, y = r.top + r.height / 2;
        const hit = document.elementFromPoint(x, y);
        if (hit && hit !== el && !el.contains(hit) && !hit.contains(el) && !(el.tagName === "INPUT" && hit.tagName === "LABEL" && hit.control === el)) out.push(["overlap", `${name(el)} “${said(el)}” under ${name(hit)}`]);
      }
      return [...new Map(out.map((f) => [f.join("|"), f])).values()];
    });
    for (const e of errors) got.push(["console", e.slice(0, 160)]);
    renders++;
    for (const [kind, what] of got) findings.push({ route, width, theme, size, space, kind, what });
  }
  await ctx.close();
}
await browser.close();
writeFileSync("look-sweep.json", JSON.stringify(findings, null, 1));
console.log("renders", renders, "findings", findings.length);
