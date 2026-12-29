// Reusable behavioral Chromium exercise helpers and opaque-box control finders
// for Super Hotel mini-games (rally.mjs, backroom.mjs), Super HUD showPad toggle,
// Sprite Studio pixel-cursor D-pad/zoom, Live Races kart steering, Aurora Reach,
// and tool-form.mjs 1-tap quick-action buttons.

import assert from "node:assert/strict";

/**
 * Mount and genuinely play super/rally.mjs inside Chromium via /__e2e_harness__.
 * Discovers below-canvas steer stick (via aria-hidden="true") or steer buttons opaque-box,
 * exercises right and left steering, and checks decoded paddle movement.
 */
export async function exerciseRallyInPage(page) {
  return page.evaluate(async () => {
    const { rally, decode } = await import("/pkgs/id-explorer/super/rally.mjs");
    const host = document.getElementById("host") || document.body.appendChild(document.createElement("div"));
    host.innerHTML = "";
    const logs = [];
    const closers = [];
    rally({
      panel: () => host,
      player: { id: "u-" + "a".repeat(32), name: "Tester", game: "", view: "" },
      pose() {},
      read: (_k, f) => f,
      write: () => true,
      watch: () => () => {},
      online: () => true,
      people: () => [],
      log: (_topic, entry) => logs.push(entry),
      sound() {},
      say() {},
      local: (_k, f) => f,
      save() {},
      onClose: fn => closers.push(fn),
      place: "e2e",
    }, false, 7);

    const root = host.querySelector(".rally");
    const EXISTING_DATA = new Set(["play", "practice", "pause", "tick", "end", "replay", "personal", "clear", "restore", "delete", "withdraw"]);
    const isVisible = el => !el.hidden && !el.closest("[hidden]") && getComputedStyle(el).display !== "none";
    const labelOf = el => [el.getAttribute("aria-label"), el.title, el.textContent, ...Object.values(el.dataset)].filter(Boolean).join(" ");

    // Start practice run
    root.querySelector("[data-practice]").click();
    await new Promise(r => setTimeout(r, 60));

    const steerStick = [...root.querySelectorAll('[aria-hidden="true"]')].find(el => {
      const tag = el.tagName.toUpperCase();
      if (["SVG", "PATH", "CIRCLE", "RECT", "LINE", "G", "I", "CANVAS", "BUTTON"].includes(tag)) return false;
      if (el.closest("svg") || el.parentElement?.closest('[aria-hidden="true"]')) return false;
      return isVisible(el);
    }) || null;

    const steerButtons = [...root.querySelectorAll("button")].filter(b =>
      isVisible(b) &&
      !b.closest(".r-overview, details") &&
      !Object.keys(b.dataset).some(k => EXISTING_DATA.has(k)),
    );

    let exercisedControl = false;
    if (steerStick) {
      exercisedControl = true;
      const r = steerStick.getBoundingClientRect();
      const w = r.width || 100, h = r.height || 100, left = r.left, top = r.top;
      steerStick.dispatchEvent(new PointerEvent("pointerdown", {
        bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 11,
        clientX: left + w * 0.9, clientY: top + h * 0.5,
      }));
      await new Promise(r => setTimeout(r, 150));
      steerStick.dispatchEvent(new PointerEvent("pointermove", {
        bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 11,
        clientX: left + w * 0.1, clientY: top + h * 0.5,
      }));
      await new Promise(r => setTimeout(r, 200));
      steerStick.dispatchEvent(new PointerEvent("pointerup", {
        bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 11,
        clientX: left + w * 0.1, clientY: top + h * 0.5,
      }));
    } else if (steerButtons.length >= 2) {
      exercisedControl = true;
      const leftBtn = steerButtons.find(b => /left|←|◀|◄/i.test(labelOf(b))) ?? steerButtons[0];
      const rightBtn = steerButtons.find(b => /right|→|▶|►/i.test(labelOf(b))) ?? steerButtons[steerButtons.length - 1];
      rightBtn.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 12 }));
      await new Promise(r => setTimeout(r, 150));
      rightBtn.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 12 }));
      leftBtn.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 13 }));
      await new Promise(r => setTimeout(r, 200));
      leftBtn.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 13 }));
    }

    closers.forEach(fn => fn());

    const inputLogs = logs.filter(e => e.action === "input");
    const pads = logs
      .map(e => (typeof e.button === "string" ? decode("[" + e.button.replaceAll(":", ",") + "]")?.pad : null))
      .filter(Number.isFinite);
    const steeredRight = inputLogs.some(e => e.angle === 1 || (Number.isFinite(e.power) && e.power > 240));
    const steeredLeft = inputLogs.some(e => e.angle === -1 || (Number.isFinite(e.power) && e.power < 240));
    const paddleMoved = pads.length >= 2 && (Math.max(...pads) - Math.min(...pads) > 10);

    return {
      hasStick: Boolean(steerStick),
      steerButtonCount: steerButtons.length,
      exercisedControl,
      steeredRight,
      steeredLeft,
      paddleMoved,
      inputLogs,
    };
  });
}

export function assertRallyBehavior(rallyRes) {
  assert.equal(rallyRes.exercisedControl, true, "F20: super/rally.mjs must mount below-canvas steer buttons or virtual stick");
  assert.equal(rallyRes.steeredRight, true, `F20: steering right must emit positive direction/target (got ${JSON.stringify(rallyRes.inputLogs)})`);
  assert.equal(rallyRes.steeredLeft, true, `F20: steering left must emit negative direction/target (got ${JSON.stringify(rallyRes.inputLogs)})`);
  assert.equal(rallyRes.paddleMoved, true, "F20: below-canvas steer controls must actually move the Rally paddle");
}

/**
 * Mount and genuinely play super/backroom.mjs Pool (fine-aim + Strike, then Edit mode D-pad)
 * inside Chromium at landscape viewport.
 */
export async function exerciseBackroomPoolInPage(page) {
  return page.evaluate(async () => {
    const { backroom, rack } = await import("/pkgs/id-explorer/super/backroom.mjs");
    const isVisible = el => !el.hidden && !el.closest("[hidden]") && getComputedStyle(el).display !== "none";
    const isBaseBtn = b => b.hasAttribute("data-edit") || b.hasAttribute("data-rack") || b.hasAttribute("data-hit");
    const labelOf = b => [b.getAttribute("aria-label"), b.title, b.textContent, ...Object.values(b.dataset)].filter(Boolean).join(" ");

    // 1. Fine-aim + Strike
    const host1 = document.getElementById("host") || document.body.appendChild(document.createElement("div"));
    host1.innerHTML = "";
    let state1 = rack();
    const shotWrites = [];
    const closers1 = [];
    backroom("pool", {
      panel: () => host1,
      read: () => state1,
      write: (k, v) => { shotWrites.push({ key: k, val: structuredClone(v) }); state1 = v; return true; },
      watch() {},
      sound() {},
      onClose: fn => closers1.push(fn),
    });
    const root1 = host1.querySelector(".br-pool");
    const aimButtons = [...root1.querySelectorAll("button")].filter(b => isVisible(b) && !isBaseBtn(b));
    if (aimButtons.length >= 2) {
      const aimCw = aimButtons.find(b => /right|cw|clockwise|\+|→|▶|↻/i.test(labelOf(b))) ?? aimButtons[0];
      for (let i = 0; i < 3; i++) {
        aimCw.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 31 + i }));
        aimCw.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 31 + i }));
        aimCw.click();
      }
    }
    root1.querySelector("[data-hit]").click();
    closers1.forEach(fn => fn());

    // 2. Edit mode 4-way D-pad (fresh stationary mount)
    host1.innerHTML = "";
    let state2 = rack();
    const initialCue = [...state2.balls[0]];
    const editWrites = [];
    const closers2 = [];
    backroom("pool", {
      panel: () => host1,
      read: () => state2,
      write: (k, v) => { editWrites.push({ key: k, val: structuredClone(v) }); state2 = v; return true; },
      watch() {},
      sound() {},
      onClose: fn => closers2.push(fn),
    });
    const root2 = host1.querySelector(".br-pool");
    root2.querySelector("[data-edit]").click();
    const editBtns = [...root2.querySelectorAll("button")].filter(b => isVisible(b) && !isBaseBtn(b));
    const findDir = re => editBtns.find(b => re.test(labelOf(b)));
    const btnRight = findDir(/\bright\b|east|→|▶|►/i);
    const btnDown = findDir(/\bdown\b|south|↓|▼/i);
    const btnLeft = findDir(/\bleft\b|west|←|◀|◄/i);
    const btnUp = findDir(/\bup\b|north|↑|▲/i);

    const trigger = btn => {
      if (!btn) return;
      const before = editWrites.length;
      btn.click();
      if (editWrites.length === before) {
        btn.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 41 }));
        btn.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 41 }));
      }
    };
    trigger(btnRight);
    const afterRight = [...state2.balls[0]];
    trigger(btnDown);
    const afterDown = [...state2.balls[0]];
    closers2.forEach(fn => fn());

    return {
      aimButtonCount: aimButtons.length,
      shotCount: shotWrites.length,
      shotAngle: shotWrites[0]?.val?.shot?.angle ?? 0,
      editButtonCount: editBtns.length,
      hasAllFourDirs: Boolean(btnUp && btnDown && btnLeft && btnRight),
      editWriteCount: editWrites.length,
      initialCue,
      afterRight,
      afterDown,
    };
  });
}

export function assertBackroomPoolBehavior(poolRes) {
  assert.ok(poolRes.aimButtonCount >= 2, `F20: Pool must render >=2 fine-aim buttons (found ${poolRes.aimButtonCount})`);
  assert.ok(poolRes.shotCount >= 1 && Math.abs(poolRes.shotAngle) > 1e-4, `F20: fine-aim controls must rotate shot angle away from 0 before Strike (got ${poolRes.shotAngle})`);
  assert.equal(poolRes.hasAllFourDirs, true, `F20: Pool Edit mode must render 4-way D-pad buttons (found ${poolRes.editButtonCount})`);
  assert.ok(poolRes.editWriteCount >= 2, "F20: Pool Edit D-pad must emit ball relocation writes");
  assert.ok(
    poolRes.afterRight[0] > poolRes.initialCue[0] && poolRes.afterRight[1] === poolRes.initialCue[1],
    `landscape Edit Right must increase cue X (${JSON.stringify(poolRes.initialCue)} -> ${JSON.stringify(poolRes.afterRight)})`,
  );
  assert.ok(
    poolRes.afterDown[1] > poolRes.afterRight[1] && poolRes.afterDown[0] === poolRes.afterRight[0],
    `landscape Edit Down must increase cue Y (${JSON.stringify(poolRes.afterRight)} -> ${JSON.stringify(poolRes.afterDown)})`,
  );
}

/**
 * Behavioral Chromium check for super/index.html #hud quick showPad toggle button.
 */
export async function verifySuperHudShowPadToggle(browser, baseUrl) {
  const ctx = await browser.newContext({ viewport: { width: 420, height: 800 }, serviceWorkers: "block" });
  const page = await ctx.newPage();
  const pageErrors = [];
  page.on("pageerror", e => pageErrors.push(e.message));
  await page.goto(`${baseUrl}/pkgs/id-explorer/super/index.html`, { waitUntil: "domcontentloaded" });
  await page.waitForFunction(() => Boolean(document.getElementById("controls")?.dataset.pad), { timeout: 10000 });
  const hudRes = await page.evaluate(() => {
    const hud = document.getElementById("hud");
    const existing = new Set(["recover", "admin", "profile", "talk", "settings", "menu"]);
    const labelOf = b => [b.id, b.getAttribute("aria-label"), b.title, b.textContent, ...Object.values(b.dataset)].filter(Boolean).join(" ");
    const btn = [...(hud?.querySelectorAll("button") ?? [])].find(
      b => !existing.has(b.id) && /pad|stick|touch|controls|joystick|d-?pad|gamepad/i.test(labelOf(b)),
    );
    if (!btn) return { found: false };
    const controls = document.getElementById("controls");
    const before = controls?.dataset.pad || "";
    btn.click();
    const after1 = controls?.dataset.pad || "";
    btn.click();
    const after2 = controls?.dataset.pad || "";
    return { found: true, before, after1, after2 };
  });
  await ctx.close();
  assert.deepEqual(pageErrors, [], `super/index.html page errors: ${pageErrors.join("; ")}`);
  assert.equal(hudRes.found, true, "F20: super/index.html #hud must render a quick showPad toggle button");
  assert.notEqual(
    hudRes.after1,
    hudRes.before,
    `F20: clicking #hud showPad toggle must change #controls[data-pad] (stayed "${hudRes.before}")`,
  );
  assert.ok(["on", "off", "auto"].includes(hudRes.after1) && ["on", "off", "auto"].includes(hudRes.after2));
}

/**
 * Opaque-box 1-tap quick-action button helpers for player/touch/tool-form.mjs.
 * Works for BOTH persistent top quick bars AND per-tab 1-tap quick buttons without
 * overfitting to uncontracted CSS class/dataset names.
 */
export function findToolQuickButtons(section) {
  return section.querySelectorAll("button").filter(b =>
    !b.closest(".tool-jobs") &&
    b.type !== "submit" &&
    !b.classList.contains("tool-reset") &&
    !b.hidden,
  );
}

export function matchQuickButton(buttons, expectedCommand) {
  const wantFull = expectedCommand.trim().toLowerCase();
  const wantTail = wantFull.split(/\s+/).pop();
  return (
    buttons.find(b =>
      Object.values(b.dataset ?? {}).some(v => String(v).trim().toLowerCase() === wantFull) ||
      (b.getAttribute("aria-label") || "").trim().toLowerCase() === wantFull ||
      b.textContent.trim().toLowerCase() === wantFull,
    ) ??
    buttons.find(b => {
      const txt = b.textContent.trim().toLowerCase();
      const aria = (b.getAttribute("aria-label") || "").trim().toLowerCase();
      return txt === wantTail || aria === wantTail || aria.includes(wantFull) || txt.includes(wantFull);
    })
  );
}

export function locateQuickButtonsForCommand(section, expectedCommand) {
  let qbtns = findToolQuickButtons(section);
  let target = matchQuickButton(qbtns, expectedCommand);
  if (qbtns.length >= 2 && target) return { qbtns, target };
  for (const tab of section.querySelectorAll(".tool-jobs button")) {
    tab.click();
    qbtns = findToolQuickButtons(section);
    target = matchQuickButton(qbtns, expectedCommand);
    if (qbtns.length >= 2 && target) return { qbtns, target };
  }
  return { qbtns, target };
}

/**
 * Behavioral Chromium exercise for Live Races analog steer stick:
 * starts race, measures baseline #bfff79 player kart pixel centroid,
 * drags stick RIGHT for 350ms, asserts centroid shifted > +10px,
 * tests simultaneous multi-touch brake, and verifies blur pauses race.
 */
export async function exerciseLiveRacesInPage(page) {
  return page.evaluate(async () => {
    const main = document.querySelector("main") || document.body;
    const findSticks = root => [...(root?.querySelectorAll?.('[aria-hidden="true"]') ?? [])].filter(el => {
      const tag = String(el.tagName || "").toUpperCase();
      if (["SVG", "PATH", "CIRCLE", "RECT", "LINE", "G", "I", "CANVAS", "BUTTON"].includes(tag)) return false;
      if (el.closest("svg") || el.parentElement?.closest('[aria-hidden="true"]')) return false;
      return true;
    });

    const stick = findSticks(main)[0] || null;
    if (!stick) return { hasStick: false };

    const goBtn = document.getElementById("go");
    if (goBtn) goBtn.click();
    await new Promise(r => setTimeout(r, 80));

    const canvas = document.querySelector("canvas");
    const ctx = canvas?.getContext("2d");
    const measureKartCentroidX = () => {
      if (!canvas || !ctx || canvas.width <= 0 || canvas.height <= 0) return null;
      const y0 = Math.floor(canvas.height * 0.6);
      const y1 = Math.floor(canvas.height * 0.85);
      const data = ctx.getImageData(0, y0, canvas.width, Math.max(1, y1 - y0)).data;
      let sumX = 0;
      let count = 0;
      for (let py = 0; py < y1 - y0; py++) {
        for (let px = 0; px < canvas.width; px++) {
          const i = (py * canvas.width + px) * 4;
          const r = data[i], g = data[i + 1], b = data[i + 2];
          if (r > 160 && g > 220 && b < 150) {
            sumX += px;
            count++;
          }
        }
      }
      return count > 0 ? sumX / count : null;
    };

    const baselineAvgX = measureKartCentroidX();
    const rect = stick.getBoundingClientRect();
    const w = rect.width || 100;
    const h = rect.height || 100;

    stick.dispatchEvent(new PointerEvent("pointerdown", {
      bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 1,
      clientX: rect.left + w * 0.9, clientY: rect.top + h * 0.5,
    }));
    await new Promise(r => setTimeout(r, 350));
    const steeredAvgX = measureKartCentroidX();

    const brake = document.getElementById("brake");
    brake?.dispatchEvent(new PointerEvent("pointerdown", {
      bubbles: true, cancelable: true, isPrimary: false, button: 0, pointerId: 2,
    }));
    await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
    const brakeDown = Boolean(brake?.classList?.contains("down"));

    window.dispatchEvent(new Event("blur"));
    await new Promise(r => setTimeout(r, 30));
    const pausedDialogOpen = Boolean(document.querySelector("main dialog")?.open);
    const brakeClearedAfterBlur = !Boolean(brake?.classList?.contains("down"));
    const stickClearedAfterBlur = !stick.hasAttribute("data-held");

    stick.dispatchEvent(new PointerEvent("pointerup", {
      bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 1,
      clientX: rect.left + w * 0.9, clientY: rect.top + h * 0.5,
    }));
    brake?.dispatchEvent(new PointerEvent("pointerup", {
      bubbles: true, cancelable: true, isPrimary: false, button: 0, pointerId: 2,
    }));

    return {
      hasStick: true,
      baselineAvgX,
      steeredAvgX,
      brakeDown,
      brakeClearedAfterBlur,
      stickClearedAfterBlur,
      pausedDialogOpen,
    };
  });
}

/**
 * Behavioral Chromium exercise for Aurora Reach Free Sail joystick:
 * locates stick via contracted [aria-hidden="true"] (clicking a Stick toggle if needed),
 * drags right, and checks window.__reachStubMoves increments.
 */
export async function exerciseReachStickInPage(page, { testChartAndPagehide = false } = {}) {
  return page.evaluate(({ testChartAndPagehide: doExtras }) => {
    const sailing = document.getElementById("sailing") || document.body;
    const isVisible = el => !el.hidden && !el.closest("[hidden]") && getComputedStyle(el).display !== "none";
    const findSticks = root => [...(root?.querySelectorAll?.('[aria-hidden="true"]') ?? [])].filter(el => {
      const tag = String(el.tagName || "").toUpperCase();
      if (["SVG", "PATH", "CIRCLE", "RECT", "LINE", "G", "I", "CANVAS", "BUTTON"].includes(tag)) return false;
      if (el.closest("svg") || el.parentElement?.closest('[aria-hidden="true"]')) return false;
      return isVisible(el);
    });

    let stick = findSticks(sailing)[0] || null;
    if (!stick) {
      const labelOf = b => [b.id, b.getAttribute("aria-label"), b.title, b.textContent, ...Object.values(b.dataset)].filter(Boolean).join(" ");
      const toggle = [...sailing.querySelectorAll("button")].find(
        b => isVisible(b) && /stick|joystick|pad/i.test(labelOf(b)),
      );
      if (toggle) {
        toggle.click();
        stick = findSticks(sailing)[0] || null;
      }
    }

    const before = window.__reachStubMoves?.length ?? 0;
    if (stick) {
      const r = stick.getBoundingClientRect();
      const w = r.width || 100;
      const h = r.height || 100;
      stick.dispatchEvent(new PointerEvent("pointerdown", {
        bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 1,
        clientX: r.left + w * 0.9, clientY: r.top + h * 0.5,
      }));
      stick.dispatchEvent(new PointerEvent("pointerup", {
        bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 1,
        clientX: r.left + w * 0.9, clientY: r.top + h * 0.5,
      }));
    }

    let msg = "";
    if (doExtras) {
      const chart = document.getElementById("chart");
      if (chart) {
        chart.getBoundingClientRect = () => ({ left: 0, top: 0, width: 0, height: 0, right: 0, bottom: 0 });
        chart.click();
      }
      window.dispatchEvent(new Event("pagehide"));
      msg = document.getElementById("message")?.textContent || "";
    }

    return {
      hasStick: Boolean(stick),
      moved: (window.__reachStubMoves?.length ?? 0) > before,
      msg,
    };
  }, { testChartAndPagehide });
}

/**
 * Opaque-box semantic Sprite Studio control discovery & interaction in Chromium.
 * Excludes #bank, dialog, and pre-existing navigation/history buttons.
 */
export async function inspectSpriteStudioControlsInPage(page, { clampCheck = false, clickOnce = false } = {}) {
  return page.evaluate(({ clampCheck: doClamp, clickOnce: doClick }) => {
    const EXCLUDED_IDS = new Set(["catalogPrev", "catalogNext", "left", "right", "undo", "redo"]);
    const getVisibleCandidates = () => [...document.querySelectorAll("button")].filter(b =>
      !b.closest("#bank, dialog") &&
      !EXCLUDED_IDS.has(b.id) &&
      !b.hidden &&
      !b.closest("[hidden]"),
    );
    const labelOf = b => [b.id, b.getAttribute("aria-label"), b.title, b.textContent, ...Object.values(b.dataset)].filter(Boolean).join(" ");
    const groupLabelOf = b => {
      const g = b.closest("[role='group'], fieldset, section, div, nav");
      return g ? [g.id, g.className, g.getAttribute("aria-label")].filter(Boolean).join(" ") : "";
    };

    const findDir = (list, dirWord, arrows) => {
      const explicitRe = new RegExp(`(cursor|pixel|step|nudge|d-?pad|move).*\\b${dirWord}\\b|\\b${dirWord}\\b.*(cursor|pixel|step|nudge|d-?pad)`, "i");
      const arrowRe = new RegExp(arrows);
      const groupRe = /cursor|pixel|d-?pad|pad|nudge|move/i;
      return (
        list.find(b => explicitRe.test(labelOf(b))) ??
        list.find(b => arrowRe.test(b.textContent.trim()) && groupRe.test(groupLabelOf(b) + " " + labelOf(b))) ??
        null
      );
    };

    const scan = list => ({
      leftBtn: findDir(list, "left", "[←◀◄]"),
      rightBtn: findDir(list, "right", "[→▶►]"),
      upBtn: findDir(list, "up", "[↑▲]"),
      downBtn: findDir(list, "down", "[↓▼]"),
      zoomInBtn: list.find(b => /zoom\s*(in|\+)|magnify|\+\s*zoom/i.test(labelOf(b))) ?? null,
      zoomOutBtn: list.find(b => /zoom\s*(out|-|−)|shrink|-\s*zoom/i.test(labelOf(b))) ?? null,
    });

    let candidates = getVisibleCandidates();
    let found = scan(candidates);
    if (!(found.leftBtn && found.rightBtn && found.upBtn && found.downBtn)) {
      const toggleBtn = candidates.find(b => /cursor|pixel\s*pad|d-?pad/i.test(labelOf(b)));
      if (toggleBtn) {
        toggleBtn.click();
        candidates = getVisibleCandidates();
        found = scan(candidates);
      }
    }

    const { leftBtn, rightBtn, upBtn, downBtn, zoomInBtn, zoomOutBtn } = found;
    const hasDpad = Boolean(leftBtn && rightBtn && upBtn && downBtn);
    const hasZoom = Boolean(zoomInBtn && zoomOutBtn);

    if (doClick) {
      if (rightBtn) rightBtn.click();
      if (zoomInBtn) zoomInBtn.click();
    }

    if (doClamp) {
      if (!hasDpad) return { found: false, hasDpad, hasZoom };
      const canvas = document.getElementById("draw");
      const maxW = canvas.width;
      const maxH = canvas.height;
      for (let i = 0; i < 40; i++) { leftBtn.click(); upBtn.click(); }
      const minXY = document.getElementById("xy")?.textContent || "";
      for (let i = 0; i < 40; i++) { rightBtn.click(); downBtn.click(); }
      const maxXY = document.getElementById("xy")?.textContent || "";
      return { found: true, hasDpad, hasZoom, maxW, maxH, minXY, maxXY };
    }

    return { hasDpad, hasZoom };
  }, { clampCheck, clickOnce });
}
