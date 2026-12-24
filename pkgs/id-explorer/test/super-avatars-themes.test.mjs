import test from "node:test";
import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  portraitTraits,
  portraitFor,
  encodePortrait,
  decodePortrait,
  portraitColors,
} from "../community/portraits.mjs";
import {
  MUSIC_THEMES,
  getSharedAudio,
  resetSharedAudioForTests,
} from "../community/audio.mjs";
import { isPoolAppId as queueIsPoolAppId } from "../src/queues.mjs";
import { isPoolExcluded as leagueIsPoolExcluded } from "../src/league.mjs";
import {
  SCALE_FACTORS,
  FACINGS,
  POSTURES,
  SPECIES_LOOKS,
  HAT_STYLES,
  OUTFIT_STYLES,
  GEAR_STYLES,
  POSE_STYLES,
  EFFECT_STYLES,
  BACKGROUND_STYLES,
  resolveAvatarAppearance,
  formatAvatarSnapshot,
  computeAvatarGeometry,
  drawAvatar25D,
  drawAvatarMapIcon,
  isPoolAppId,
  isPoolReference,
  isPoolAchievementTainted,
  MAX_CHAT_CODEPOINTS,
  MAX_CHAT_BYTES,
  MAX_BUBBLE_STACK,
  MAX_TRANSCRIPT,
  STICKER_CATALOG,
  sanitizeChat,
  validateChat,
  stripPrivateFields,
  createBubbleManager,
  drawAvatarBubbles,
  drawStickerEffect,
  renderTranscriptLog,
  renderSpeechBubblesOverlay,
  ACTION_CATALOG,
  isValidAction,
  computeActionFrame,
  triggerAction,
  stepAction,
  createActionController,
  sha256Hex,
  hmacSha256Hex,
  timingSafeEqualHex,
  ACHIEVEMENT_CATALOG,
  listVisibleAchievements,
  computeAchievementDigest,
  signAchievementProof,
  createProofStore,
  verifyAchievementClaim,
  drawAchievementBadge,
} from "../super/avatars/index.mjs";
import {
  PRESET_IDS,
  THEME_REQUIRED_FIELDS,
  THEME_PRESETS,
  validateThemeManifest,
  isSafeColor,
  createThemeRegistry,
  registerTheme,
  setActiveTheme,
  getActiveTheme,
  listThemes,
  subscribe,
  resolveTileOverride,
  resolveSpriteOverride,
  resolveAudioStem,
  resolveSfxOverride,
  resolveItemName,
  resolveSkyboxTint,
  resolveUiChrome,
  resolveAudioBridgeParams,
  resetThemeRegistryForTests,
  ROLES,
  DEFAULT_ROLE,
  NPC_COUNT_AT_LAUNCH,
  CAPABILITY_KEYS,
  ROLE_CAPABILITIES,
  isValidRole,
  getCapabilitiesForRole,
  hasCapability,
  assertCapability,
  getActiveNpcActors,
  createRoleRegistry,
  assignRole,
  revokeRole,
} from "../super/themes/index.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const SUPER_ROOT = path.resolve(__dirname, "../super");

function lcg(seedInit = 0x9e3779b9) {
  let state = seedInit >>> 0;
  return {
    next() {
      state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
      return state;
    },
    int(max) {
      return this.next() % max;
    },
    pick(arr) {
      return arr[this.int(arr.length)];
    },
  };
}

function timeline(startMs = 1000) {
  let ms = startMs;
  return {
    now: () => ms,
    advance(delta) {
      ms += delta;
      return ms;
    },
    set(next) {
      ms = next;
      return ms;
    },
  };
}

function recorder() {
  const calls = [];
  const labels = [];
  const colors = new Set();
  let depth = 0;
  let fillStyle = "";
  let strokeStyle = "";
  let globalAlpha = 1;

  const ctx = {
    font: "",
    textAlign: "left",
    lineWidth: 1,
    set fillStyle(v) {
      fillStyle = v;
      if (typeof v === "string") colors.add(v);
    },
    get fillStyle() {
      return fillStyle;
    },
    set strokeStyle(v) {
      strokeStyle = v;
      if (typeof v === "string") colors.add(v);
    },
    get strokeStyle() {
      return strokeStyle;
    },
    set globalAlpha(v) {
      assert.ok(Number.isFinite(v), "globalAlpha must be finite");
      globalAlpha = v;
    },
    get globalAlpha() {
      return globalAlpha;
    },
    save() {
      depth++;
      calls.push(["save"]);
    },
    restore() {
      assert.ok(depth > 0, "restore() called with empty stack");
      depth--;
      calls.push(["restore"]);
    },
    fillText(text, ...args) {
      assert.equal(typeof text, "string");
      assert.ok(args.every(Number.isFinite), "fillText coords must be finite");
      labels.push(text);
      calls.push(["fillText", text, ...args]);
    },
    createLinearGradient() {
      return {
        addColorStop(_, color) {
          colors.add(color);
        },
      };
    },
    clip() {
      calls.push(["clip"]);
    },
  };

  for (const name of [
    "translate",
    "scale",
    "rotate",
    "beginPath",
    "lineTo",
    "moveTo",
    "closePath",
    "roundRect",
    "rect",
    "ellipse",
    "stroke",
    "fill",
    "fillRect",
  ]) {
    ctx[name] = (...args) => {
      assert.ok(args.every(Number.isFinite), `${name} requires finite coordinates: ${JSON.stringify(args)}`);
      calls.push([name, ...args]);
    };
  }

  return {
    c: ctx,
    calls,
    labels,
    colors,
    balanced: () => assert.equal(depth, 0, "save/restore stack must balance to 0"),
  };
}

function makeMockDoc() {
  function createEl(tag) {
    const attrs = new Map();
    const children = [];
    let text = "";
    const el = {
      tagName: tag.toUpperCase(),
      children,
      setAttribute(k, v) {
        attrs.set(String(k), String(v));
      },
      getAttribute(k) {
        return attrs.has(String(k)) ? attrs.get(String(k)) : null;
      },
      hasAttribute(k) {
        return attrs.has(String(k));
      },
      set textContent(v) {
        text = String(v);
        children.length = 0;
      },
      get textContent() {
        if (children.length > 0) return children.map(c => c.textContent).join("");
        return text;
      },
      set innerHTML(_) {
        throw new Error("innerHTML forbidden for security");
      },
      append(...nodes) {
        children.push(...nodes);
      },
      appendChild(node) {
        children.push(node);
        return node;
      },
      replaceChildren(...nodes) {
        text = "";
        children.length = 0;
        children.push(...nodes);
      },
    };
    return el;
  }
  return {
    createElement: createEl,
  };
}

const VALID_ID_A = "u-" + "1".repeat(64);
const VALID_ID_B = "u-" + "2".repeat(64);
const VALID_ID_C = "u-" + "a".repeat(64);

const BASE_TRAITS = {
  base: "Otter",
  hat: "None",
  outfit: "Scarf",
  gear: "None",
  pose: "Smile",
  effect: "None",
  background: "Sunburst",
  palette: "Lagoon",
};

test("oracle: all 36 species, 16 hats, 12 outfits, 12 gears, 8 poses, 8 effects, 16 palettes, and 10 backgrounds render distinctly with finite Canvas 2D coords and balanced save/restore", () => {
  assert.equal(Object.keys(SPECIES_LOOKS).length, portraitTraits.base.length);
  assert.equal(Object.keys(HAT_STYLES).length, portraitTraits.hat.length);
  assert.equal(Object.keys(OUTFIT_STYLES).length, portraitTraits.outfit.length);
  assert.equal(Object.keys(GEAR_STYLES).length, portraitTraits.gear.length);
  assert.equal(Object.keys(POSE_STYLES).length, portraitTraits.pose.length);
  assert.equal(Object.keys(EFFECT_STYLES).length, portraitTraits.effect.length);
  assert.equal(Object.keys(BACKGROUND_STYLES).length, portraitTraits.background.length);

  // Verify every species produces non-empty finite draw calls
  const speciesRenders = new Set();
  for (const base of portraitTraits.base) {
    assert.ok(Object.hasOwn(SPECIES_LOOKS, base), `Missing species look: ${base}`);
    const p2 = encodePortrait({ ...BASE_TRAITS, base });
    const out = recorder();
    drawAvatar25D(out.c, { id: VALID_ID_A, portraitP2: p2, facing: "SE" }, 100, 120);
    out.balanced();
    assert.ok(out.calls.length > 20, `Expected rich draws for species ${base}`);
    speciesRenders.add(JSON.stringify([out.calls, [...out.colors].sort()]));
  }
  assert.equal(speciesRenders.size, portraitTraits.base.length, "Each of the 36 species must render distinctly");

  // Verify hat, outfit, gear, pose, effect, palette each change output cleanly
  for (const [slot, options] of [
    ["hat", portraitTraits.hat],
    ["outfit", portraitTraits.outfit],
    ["gear", portraitTraits.gear],
    ["pose", portraitTraits.pose],
    ["effect", portraitTraits.effect],
    ["palette", portraitTraits.palette],
  ]) {
    const rendered = new Set();
    for (const choice of options) {
      const p2 = encodePortrait({ ...BASE_TRAITS, [slot]: choice });
      const out = recorder();
      drawAvatar25D(out.c, { id: VALID_ID_A, portraitP2: p2, facing: "S" }, 64, 64, { timeMs: 320 });
      out.balanced();
      rendered.add(JSON.stringify([out.calls, [...out.colors].sort()]));
    }
    assert.equal(rendered.size, options.length, `All ${options.length} choices in ${slot} must differ visually`);
  }

  // Verify all 10 backgrounds in drawAvatarMapIcon
  const bgRenders = new Set();
  for (const background of portraitTraits.background) {
    const p2 = encodePortrait({ ...BASE_TRAITS, background });
    const out = recorder();
    drawAvatarMapIcon(out.c, { id: VALID_ID_A, portraitP2: p2 }, 24, 24, 20, { includeBackground: true });
    out.balanced();
    bgRenders.add(JSON.stringify([out.calls, [...out.colors].sort()]));
  }
  assert.equal(bgRenders.size, portraitTraits.background.length, "All 10 backgrounds must render distinctly on map icons");
});

test("oracle: p2 decoding, guest ID guards, scaleClass isolation outside p2:, and pet privacy hold under PBT", () => {
  const rng = lcg(20261218);
  assert.deepEqual(SCALE_FACTORS, { small: 0.82, medium: 1.0, large: 1.28 });

  // Guest IDs (non u-...) must never produce NaN or "undefined undefined NaN" and must never leak pet
  for (const guestId of ["guest-1", "alice", "", null, undefined, "u-" + "0".repeat(64)]) {
    const app = resolveAvatarAppearance({
      id: guestId,
      pet: "SECRET_PET_NICKNAME",
      portraitP2: "not-a-p2",
    });
    assert.ok(Number.isInteger(app.hue) && app.hue >= 0 && app.hue < 360);
    assert.ok(!app.displayName.includes("NaN") && !app.displayName.includes("undefined"));
    assert.ok(!app.displayName.includes("SECRET_PET_NICKNAME"));
    for (const c of app.colors) assert.ok(!c.includes("NaN"), `Color had NaN: ${c}`);
    const snap = formatAvatarSnapshot({
      id: guestId,
      pet: "SECRET_PET_NICKNAME",
      scaleClass: "large",
      role: "curator",
      activeAchievement: { id: "arcade_debut", title: "Quarter Up", proofId: "prf-1" },
    });
    assert.equal(snap.scaleClass, "large");
    assert.equal(snap.role, "curator");
    assert.equal(snap.activeAchievement.id, "arcade_debut");
    assert.equal("pet" in snap, false);
  }

  // Verified official ID never leaks pet and keeps scaleClass strictly outside p2:
  for (let i = 0; i < 200; i++) {
    const traits = {
      base: rng.pick(portraitTraits.base),
      hat: rng.pick(portraitTraits.hat),
      outfit: rng.pick(portraitTraits.outfit),
      gear: rng.pick(portraitTraits.gear),
      pose: rng.pick(portraitTraits.pose),
      effect: rng.pick(portraitTraits.effect),
      background: rng.pick(portraitTraits.background),
      palette: rng.pick(portraitTraits.palette),
    };
    const p2 = encodePortrait(traits);
    const scaleClass = rng.pick(["small", "medium", "large"]);
    const app = resolveAvatarAppearance({
      id: VALID_ID_B,
      portraitP2: p2,
      scaleClass,
      pet: "PrivateNickname",
      colorMode: rng.pick(["standard", "soft", "bold"]),
    });
    assert.equal(app.portraitCode, p2);
    assert.deepEqual(decodePortrait(app.portraitCode), traits);
    assert.equal(app.scaleClass, scaleClass);
    assert.equal(app.scaleFactor, SCALE_FACTORS[scaleClass]);
    assert.ok(!app.displayName.includes("PrivateNickname"));
    assert.deepEqual(
      app.colors,
      portraitColors(VALID_ID_B, traits, app.hue, app.colorMode)
    );
  }
});

test("oracle: 8-way facings, horizontal mirror without mirrored labels, Z shadows, all 11 postures, tube smoosh, drunk tells, offline freeze, and reduced motion behave deterministically", () => {
  // 1. All 8 facings & unmirrored labels
  const facingSignatures = new Set();
  for (const facing of FACINGS) {
    const out = recorder();
    const geom = drawAvatar25D(out.c, { id: VALID_ID_A, displayName: "River", facing }, 100, 100, { showLabel: true });
    out.balanced();
    assert.deepEqual(out.labels, ["River"]);
    const hasNegScale = out.calls.some(([fn, sx]) => fn === "scale" && sx < 0);
    assert.equal(hasNegScale, ["W", "NW", "SW"].includes(facing));
    // Labels must be drawn AFTER the flipped body restore!
    const textIdx = out.calls.findIndex(([fn]) => fn === "fillText");
    const lastScaleIdx = out.calls.findLastIndex(([fn]) => fn === "scale");
    assert.ok(textIdx > lastScaleIdx);
    facingSignatures.add(JSON.stringify([geom.view, geom.flipped, out.calls]));
  }
  assert.equal(facingSignatures.size, 8);

  // 2. Z-elevation lifts bodyY and shrinks shadow
  const g0 = computeAvatarGeometry({ id: VALID_ID_A, z: 0 }, 50, 100);
  const g2 = computeAvatarGeometry({ id: VALID_ID_A, z: 2 }, 50, 100);
  assert.equal(g2.bodyY < g0.bodyY, true);
  assert.ok(g2.shadowScale < g0.shadowScale && g2.shadowAlpha < g0.shadowAlpha);

  // 3. All 11 postures + tube_smoosh / tube_flat / tube_rise
  for (const posture of POSTURES) {
    const out = recorder();
    const geom = drawAvatar25D(
      out.c,
      { id: VALID_ID_A, scaleClass: "large", posture, drunkDegree: posture === "drunk" ? 0.8 : 0 },
      80,
      90,
      { timeMs: 420, riseProgress: 0.35 }
    );
    out.balanced();
    assert.equal(geom.appearance.posture, posture);
  }
  const largeNormal = computeAvatarGeometry({ id: VALID_ID_A, scaleClass: "large", posture: "stand" }, 0, 0);
  const largeSmoosh = computeAvatarGeometry({ id: VALID_ID_A, scaleClass: "large", posture: "tube_smoosh" }, 0, 0);
  assert.ok(largeSmoosh.renderedWidthPx < largeNormal.uncompressedWidthPx * 0.65);

  const flatGeom = computeAvatarGeometry({ id: VALID_ID_A, posture: "tube_flat" }, 0, 0);
  assert.equal(flatGeom.showShadow, false);
  assert.ok(Math.abs(flatGeom.leanRad - Math.PI / 2) < 1e-6);

  const riseLow = recorder();
  drawAvatar25D(riseLow.c, { id: VALID_ID_A, posture: "tube_rise" }, 50, 50, { riseProgress: 0.25 });
  const riseHigh = recorder();
  drawAvatar25D(riseHigh.c, { id: VALID_ID_A, posture: "tube_rise" }, 50, 50, { riseProgress: 0.9 });
  assert.notDeepEqual(riseLow.calls, riseHigh.calls);

  // 4. Drunk rosy tint, hiccup tell, and reducedMotion static mode
  const drunkMotion = recorder();
  const dGeom1 = drawAvatar25D(drunkMotion.c, { id: VALID_ID_A, drunkDegree: 0.85 }, 50, 50, { timeMs: 100 });
  const drunkMotion2 = recorder();
  const dGeom2 = drawAvatar25D(drunkMotion2.c, { id: VALID_ID_A, drunkDegree: 0.85 }, 50, 50, { timeMs: 410 });
  assert.equal(dGeom1.drunkTell.active, true);
  assert.ok([...drunkMotion.colors].some(c => c.startsWith("rgba(255, 96, 128")));
  assert.notEqual(dGeom1.drunkTell.swayRad, dGeom2.drunkTell.swayRad);

  const reduced1 = computeAvatarGeometry({ id: VALID_ID_A, drunkDegree: 0.85, posture: "walk" }, 50, 50, {
    timeMs: 100,
    reducedMotion: true,
  });
  const reduced2 = computeAvatarGeometry({ id: VALID_ID_A, drunkDegree: 0.85, posture: "walk" }, 50, 50, {
    timeMs: 750,
    reducedMotion: true,
  });
  assert.equal(reduced1.drunkTell.swayX, 0);
  assert.equal(reduced1.bobPx, reduced2.bobPx);
  assert.equal(reduced1.drunkTell.hiccup, true);

  // 5. Offline grayscale freeze + EventTheme spriteOverrides
  const offlineApp = resolveAvatarAppearance({ id: VALID_ID_A, offline: true });
  for (const color of offlineApp.colors) {
    assert.match(color, /^(?:hsl\(\d+,0%,\d+%\)|#[0-9a-f]{6})$/i);
  }
  const themedOut = recorder();
  const plainOut = recorder();
  drawAvatar25D(plainOut.c, { id: VALID_ID_A }, 50, 50, { theme: THEME_PRESETS.default });
  drawAvatar25D(themedOut.c, { id: VALID_ID_A }, 50, 50, { theme: THEME_PRESETS.winter_festival });
  assert.notDeepEqual([...themedOut.colors], [...plainOut.colors]);
});

test("oracle: sanitizeChat and validateChat enforce strict Unicode/BiDi/C0/C1/surrogate/180-codepoint/2048-byte bounds under seeded PBT", () => {
  // Known acceptance & rejection corpus
  assert.equal(sanitizeChat("   <b>River</b>\n🌊  "), "<b>River</b> 🌊");
  assert.equal(sanitizeChat("🌴".repeat(180)), "🌴".repeat(180));
  assert.equal(sanitizeChat("🌴".repeat(181)), "");

  for (const bad of [
    null,
    undefined,
    123,
    {},
    "",
    "   ",
    "\t",
    "\n",
    "\r",
    "\u0000",
    "hi\u0000there",
    "ansi\u001b[31m",
    "del\u007f",
    "c1\u0085x",
    "bidi\u202ehi",
    "lri\u2066hi\u2069",
    "lrm\u200e",
    "rlm\u200f",
    "alm\u061c",
    "ls\u2028",
    "ps\u2029",
    "\ud800",
    "bad\udc00pair",
    "\u200b",
    "\u200c\u200d\ufeff",
  ]) {
    assert.equal(sanitizeChat(bad), "", `Expected rejection for ${JSON.stringify(bad)}`);
  }

  // Enforce byte limit independently of codepoint limit
  assert.equal(sanitizeChat("é".repeat(100), 180, 150), "");
  assert.equal(sanitizeChat("é".repeat(75), 180, 150), "é".repeat(75));

  // Seeded PBT over 1,200 mixed valid + malicious Unicode strings
  const rng = lcg(771199);
  const badChars = ["\u0000", "\u0007", "\u001b", "\u007f", "\u008f", "\u202e", "\u2067", "\u200e", "\u061c", "\u2028", "\ud800"];
  const goodPool = ["a", "B", "7", " ", "!", "🌊", "🦊", "é", "日", "\n"];
  const enc = new TextEncoder();

  for (let i = 0; i < 1200; i++) {
    const injectBad = rng.int(3) === 0;
    const len = 1 + rng.int(210);
    let s = "";
    for (let j = 0; j < len; j++) {
      s += injectBad && rng.int(8) === 0 ? rng.pick(badChars) : rng.pick(goodPool);
    }
    const out = sanitizeChat(s);
    if (out !== "") {
      assert.ok(Array.from(out).length <= MAX_CHAT_CODEPOINTS);
      assert.ok(enc.encode(out).length <= MAX_CHAT_BYTES);
      assert.equal(/[\u0000-\u001f\u007f-\u009f\u2028\u2029\p{Bidi_Control}\p{Cs}]/u.test(out), false);
      assert.ok(/[^\s\p{Cf}]/u.test(out));
    }
  }
});

test("oracle: bubble stack, TTL expiry, transcript cap, privacy scrubber, rate caps, mute/block, targeted stickers, and DOM transcript helpers match MBT model", () => {
  const clock = timeline(1000);
  const mgr = createBubbleManager({
    clock,
    chatTtlMs: 5000,
    stickerTtlMs: 3000,
    chatRate: { capacity: 4, perSecond: 1 },
    stickerRate: { capacity: 3, perSecond: 1 },
  });

  // 1. Privacy scrubbing & stacking cap (3)
  for (let i = 1; i <= 4; i++) {
    const res = mgr.postChat({
      senderId: VALID_ID_A,
      displayName: "River\u202e",
      text: `msg-${i}`,
      pet: "TOP_SECRET_PET",
      authToken: "secret-cookie-123",
      cookie: "session=abc",
      ticket: "tk-999",
      draft: "unsent secret draft",
    });
    assert.equal(res.ok, true);
    assert.equal("pet" in res.bubble, false);
    assert.equal("authToken" in res.bubble, false);
    assert.equal("cookie" in res.bubble, false);
    assert.equal("ticket" in res.bubble, false);
    assert.equal("draft" in res.bubble, false);
    assert.equal(res.bubble.displayName, "Guest"); // BiDi-injected displayName scrubbed safely
  }
  assert.equal(mgr.getActiveBubbles(VALID_ID_A).length, MAX_BUBBLE_STACK);
  assert.deepEqual(mgr.getActiveBubbles(VALID_ID_A).map(b => b.text), ["msg-2", "msg-3", "msg-4"]);

  // 5th rapid message hits token bucket
  assert.deepEqual(mgr.postChat({ senderId: VALID_ID_A, text: "burst-5" }), { ok: false, reason: "rate_limited" });

  // Advance clock partially -> 1 token refills; advance past TTL -> bubbles auto-dismiss
  clock.advance(1100);
  assert.equal(mgr.postChat({ senderId: VALID_ID_A, text: "after-refill" }).ok, true);
  clock.advance(4999);
  assert.equal(mgr.getActiveBubbles(VALID_ID_A).length, 1);
  clock.advance(1);
  assert.equal(mgr.getActiveBubbles(VALID_ID_A).length, 0);

  // 2. Targeted & room-wide stickers + unknown/self/blocked rejection
  assert.deepEqual(mgr.sendSticker({ senderId: VALID_ID_A, stickerId: "__proto__" }), { ok: false, reason: "unknown_sticker" });
  assert.deepEqual(mgr.sendSticker({ senderId: VALID_ID_A, stickerId: "nonexistent" }), { ok: false, reason: "unknown_sticker" });
  assert.deepEqual(
    mgr.sendSticker({ senderId: VALID_ID_A, stickerId: "star", targetId: VALID_ID_A }),
    { ok: false, reason: "self_target_not_allowed" }
  );
  assert.deepEqual(
    mgr.sendSticker({
      senderId: VALID_ID_A,
      stickerId: "heart",
      targetId: VALID_ID_B,
      targetBlockedIds: [VALID_ID_A],
    }),
    { ok: false, reason: "blocked" }
  );

  const stk = mgr.sendSticker({ senderId: VALID_ID_A, stickerId: "heart", targetId: VALID_ID_B, targetName: "Dawn" });
  assert.equal(stk.ok, true);
  assert.equal(stk.bubble.mode, "targeted");
  assert.equal(stk.bubble.targetId, VALID_ID_B);

  // Viewer mute/block filters bubbles & transcript immediately
  mgr.setMuted(VALID_ID_A, true);
  assert.equal(mgr.getActiveBubbles(VALID_ID_A).length, 0);
  assert.equal(mgr.getTranscript().length, 0);
  mgr.setMuted(VALID_ID_A, false);
  assert.equal(mgr.getTranscript().length > 0, true);
  mgr.setBlocked(VALID_ID_B, true);
  assert.equal(mgr.getActiveBubbles(VALID_ID_A).some(b => b.targetId === VALID_ID_B), false);
  mgr.setBlocked(VALID_ID_B, false);

  // Canvas bubble & sticker drawing + reduced motion
  const out = recorder();
  drawAvatarBubbles(out.c, mgr.getActiveBubbles(VALID_ID_A), 120, 140, { scaleClass: "large", z: 1 });
  const fxAnim = drawStickerEffect(out.c, stk.bubble, { x: 100, y: 120 }, { x: 220, y: 120 }, clock.now() + 500, {
    prefersReducedMotion: false,
  });
  const fxStatic = drawStickerEffect(out.c, stk.bubble, { x: 100, y: 120 }, { x: 220, y: 120 }, clock.now() + 500, {
    prefersReducedMotion: true,
  });
  out.balanced();
  assert.ok(fxAnim.x < 220);
  assert.equal(fxStatic.x, 220);
  assert.equal(fxStatic.reducedMotion, true);

  // Contract 6 accessible DOM transcript & overlay helpers
  const doc = makeMockDoc();
  const logEl = doc.createElement("div");
  const xssAttempt = mgr.postChat({ senderId: VALID_ID_C, displayName: "Kai", text: "<script>alert(1)</script>" });
  assert.equal(xssAttempt.ok, true);
  renderTranscriptLog(logEl, mgr.getTranscript(), { doc });
  assert.equal(logEl.hasAttribute("data-super-chat-log"), true);
  assert.equal(logEl.getAttribute("role"), "log");
  assert.equal(logEl.getAttribute("aria-live"), "polite");
  assert.ok(logEl.textContent.includes("<script>alert(1)</script>"));

  const overlayEl = doc.createElement("div");
  renderSpeechBubblesOverlay(overlayEl, [xssAttempt.bubble, stk.bubble], { doc });
  assert.equal(overlayEl.children.length, 2);
  assert.equal(overlayEl.children[0].getAttribute("data-super-bubble-id"), xssAttempt.bubble.id);
  assert.equal(overlayEl.children[0].getAttribute("data-bubble-kind"), "chat");
  assert.equal(overlayEl.children[0].getAttribute("data-sender-id"), VALID_ID_C);
  assert.equal(overlayEl.children[0].getAttribute("role"), "status");
  assert.equal(overlayEl.children[0].getAttribute("aria-live"), "polite");
  assert.ok(overlayEl.children[0].getAttribute("aria-label").includes("<script>alert(1)</script>"));

  // Transcript bound MBT: 160 valid chats -> FIFO capped cleanly at MAX_TRANSCRIPT (100)
  for (let i = 0; i < 160; i++) {
    clock.advance(1200);
    mgr.postChat({ senderId: VALID_ID_B, displayName: "Rowan", text: `line-${i}`, pet: "hidden" });
  }
  const hist = mgr.getTranscript();
  assert.equal(hist.length, MAX_TRANSCRIPT);
  assert.equal(hist[0].text, "line-60");
  assert.equal(hist.at(-1).text, "line-159");
  assert.equal(hist.every(e => !("pet" in e)), true);
});

test("oracle: synced BPM dances match across peers on shared clock, reduced-motion emits static pose badge, and action interrupt/expiry MBT matches reference model", () => {
  // 1. Synced lockstep check across two different starting timestamps
  const p1 = triggerAction({ posture: "stand" }, "dance_rave", 1000).state;
  const p2 = triggerAction({ posture: "stand" }, "dance_rave", 1742).state;
  const f1 = computeActionFrame(p1.actionState, 2500);
  const f2 = computeActionFrame(p2.actionState, 2500);
  assert.equal(f1.beatIndex, f2.beatIndex);
  assert.equal(f1.beatPhase, f2.beatPhase);
  assert.equal(f1.bobPx, f2.bobPx);
  assert.equal(f1.tiltRad, f2.tiltRad);
  assert.equal(f1.armAngle, f2.armAngle);

  // 2. Reduced motion static pose badge fallback across all 8 actions
  for (const actionId of Object.keys(ACTION_CATALOG)) {
    const started = triggerAction({ posture: "stand" }, actionId, 500, { prefersReducedMotion: true });
    assert.equal(started.ok, true);
    assert.equal(started.frame.reducedMotion, true);
    assert.equal(started.frame.bobPx, 0);
    assert.equal(started.frame.tiltRad, 0);
    assert.equal(started.frame.flashAlpha, 0);
    assert.deepEqual(started.frame.badge, {
      label: ACTION_CATALOG[actionId].label,
      glyph: ACTION_CATALOG[actionId].glyph,
      color: ACTION_CATALOG[actionId].color,
      staticPose: ACTION_CATALOG[actionId].staticPose,
    });
  }

  // 3. Stateful MBT over 500 transitions vs independent state model
  const rng = lcg(554433);
  const clock = timeline(0);
  const ctrl = createActionController({ clock });
  const model = { action: null, expiresAt: null, posture: "stand", stunUntil: 0 };
  const actions = [...Object.keys(ACTION_CATALOG), "unknown_action"];

  for (let step = 0; step < 500; step++) {
    const op = rng.int(5);
    const now = clock.now();
    if (op === 0) {
      const aid = rng.pick(actions);
      const res = ctrl.trigger(aid);
      const stunned = now < model.stunUntil;
      const locked = ["fall", "tube_smoosh", "tube_flat", "tube_rise"].includes(model.posture);
      if (!isValidAction(aid) || stunned || locked) {
        assert.equal(res.ok, false);
        assert.equal(ctrl.getState().action, model.action);
      } else if (aid === "sit" && model.action === "sit") {
        model.action = null;
        model.expiresAt = null;
        model.posture = "stand";
        assert.equal(res.toggledOff, true);
      } else {
        const entry = ACTION_CATALOG[aid];
        model.action = aid;
        model.expiresAt = entry.durationMs ? now + entry.durationMs : null;
        model.posture = model.posture === "jump" && !entry.interruptOnJump ? "jump" : entry.posture;
        assert.equal(res.ok, true);
      }
    } else if (op === 1) {
      const dt = 250 + rng.int(2500);
      clock.advance(dt);
      const res = ctrl.step({});
      const t = clock.now();
      const stunned = t < model.stunUntil;
      const tubeLocked = ["tube_smoosh", "tube_flat", "tube_rise"].includes(model.posture);
      if (model.action && (stunned || tubeLocked || model.posture === "fall")) {
        model.action = null;
        model.expiresAt = null;
        if (model.posture === "fall" && !stunned) model.posture = "stand";
      } else if (model.action && model.expiresAt !== null && t >= model.expiresAt) {
        model.action = null;
        model.expiresAt = null;
        model.posture = "stand";
        assert.equal(res.expired, true);
      } else if (!model.action && model.posture === "fall" && !stunned) {
        model.posture = "stand";
      }
    } else if (op === 2 || op === 3) {
      const moving = op === 2;
      const jumping = op === 3;
      const res = ctrl.step({ moving, jumping });
      const stunned = now < model.stunUntil;
      const tubeLocked = ["tube_smoosh", "tube_flat", "tube_rise"].includes(model.posture);
      if (model.action) {
        const entry = ACTION_CATALOG[model.action];
        if (stunned || tubeLocked || (model.expiresAt !== null && now >= model.expiresAt)) {
          model.action = null;
          model.expiresAt = null;
          model.posture = stunned || tubeLocked ? model.posture : jumping ? "jump" : "walk";
        } else if ((moving && entry.interruptOnMove) || (jumping && entry.interruptOnJump)) {
          model.action = null;
          model.expiresAt = null;
          model.posture = jumping ? "jump" : "walk";
          assert.equal(res.interrupted, true);
        }
      } else if (!tubeLocked) {
        model.posture = stunned ? "fall" : jumping ? "jump" : moving ? "walk" : model.posture;
      }
    } else {
      const hard = rng.pick(["fall", "tube_smoosh", "stand"]);
      const stunUntil = hard === "fall" ? now + 1200 : 0;
      model.posture = hard;
      model.stunUntil = stunUntil;
      if (hard !== "stand") {
        model.action = null;
        model.expiresAt = null;
      }
      ctrl.setHardState({ posture: hard, stunUntilMs: stunUntil });
    }
    assert.equal(ctrl.getState().action, model.action);
    assert.equal(ctrl.getState().posture, model.posture);
  }
});

test("oracle: pure-JS SHA-256 and HMAC-SHA256 match node:crypto oracle, Pool Table is strictly excluded, and achievement verification fails closed on tampering PBT", () => {
  // 1. Cross-check pure-JS SHA-256 & HMAC-SHA256 against node:crypto
  const rng = lcg(998877);
  for (const sample of ["", "abc", "super-hotel-achievements-v1", "🌊🌴🔥".repeat(17)]) {
    assert.equal(sha256Hex(sample), crypto.createHash("sha256").update(sample).digest("hex"));
    assert.equal(
      hmacSha256Hex("secret-key", sample),
      crypto.createHmac("sha256", "secret-key").update(sample).digest("hex")
    );
  }
  for (let i = 0; i < 200; i++) {
    const len = rng.int(160);
    const buf = Buffer.alloc(len);
    for (let j = 0; j < len; j++) buf[j] = rng.int(256);
    const key = `k-${rng.next().toString(16)}`;
    assert.equal(sha256Hex(buf), crypto.createHash("sha256").update(buf).digest("hex"));
    assert.equal(hmacSha256Hex(key, buf), crypto.createHmac("sha256", key).update(buf).digest("hex"));
  }
  assert.equal(timingSafeEqualHex(sha256Hex("a"), sha256Hex("a")), true);
  assert.equal(timingSafeEqualHex(sha256Hex("a"), sha256Hex("b")), false);
  assert.equal(timingSafeEqualHex("short", sha256Hex("a")), false);

  // 2. Zero Pool Table enforcement & hidden Backroom/Warehouse secrecy
  const allCatalogKeys = Object.keys(ACHIEVEMENT_CATALOG);
  assert.ok(allCatalogKeys.length >= 10);
  assert.equal(allCatalogKeys.some(k => /pool/i.test(k)), false);
  const defaultVisible = listVisibleAchievements([]).map(a => a.id);
  assert.equal(defaultVisible.includes("tube_commuter"), false);
  assert.equal(defaultVisible.includes("siberia_pioneer"), false);
  assert.equal(listVisibleAchievements(["tube_commuter"]).map(a => a.id).includes("tube_commuter"), true);

  const store = createProofStore({ secretKey: "server-hmac-secret-v1" });
  assert.throws(() => store.addProof({ proofId: "p1", achievementId: "pool_champ", appId: "super-backroom-pool" }), /pool_has_no_score/);
  assert.throws(() => signAchievementProof({ achievementId: "arcade_debut", appId: "super-backroom-pool", playerId: VALID_ID_A }), /pool_has_no_score/);

  const poolRes = verifyAchievementClaim(
    {
      achievementId: "pool_high_break",
      appId: "super-backroom-pool",
      playerId: VALID_ID_A,
      issuedAt: 1000,
      digest: "0".repeat(64),
    },
    store
  );
  assert.equal(poolRes.valid, false);
  assert.equal(poolRes.reason, "pool_has_no_score");

  // 3. Valid claim + 250-iteration forgery PBT + revocation/expiry
  const { claim } = store.issueSignedProof({
    proofId: "run-001",
    achievementId: "arcade_champion",
    playerId: VALID_ID_A,
    runId: "run-001",
    issuedAt: 5000,
    expiresAt: 10000,
  });
  const ok = verifyAchievementClaim(claim, store, { nowMs: 6000 });
  assert.equal(ok.valid, true);
  assert.equal(ok.badge.id, "arcade_champion");

  for (let i = 0; i < 250; i++) {
    const mode = rng.int(8);
    let forged = { ...claim };
    if (mode === 0) forged.playerId = VALID_ID_B;
    else if (mode === 1) forged.achievementId = "arcade_debut";
    else if (mode === 2) forged.issuedAt += 1;
    else if (mode === 3) forged.digest = sha256Hex(`forged-${i}`);
    else if (mode === 4) forged.hmac = hmacSha256Hex("wrong-secret", `${claim.digest}\n${claim.proofId}`);
    else if (mode === 5) forged.proofId = `missing-${i}`;
    else if (mode === 6) forged.offline = true;
    else forged = { ...claim, digest: "not-hex" };

    const res = verifyAchievementClaim(forged, store, { nowMs: 6000 });
    assert.equal(res.valid, false, `Forged claim mode ${mode} should fail closed`);
  }

  // Offline proof rejected
  const off = store.issueSignedProof({
    proofId: "run-off",
    achievementId: "arcade_debut",
    playerId: VALID_ID_A,
    runId: "run-off",
    issuedAt: 5000,
    offline: true,
  });
  assert.equal(verifyAchievementClaim(off.claim, store).reason, "offline_not_eligible");

  // Expired & revoked proofs rejected
  assert.equal(verifyAchievementClaim(claim, store, { nowMs: 10001 }).reason, "proof_expired");
  assert.equal(store.revokeProof("run-001"), true);
  assert.equal(verifyAchievementClaim(claim, store, { nowMs: 6000 }).reason, "proof_revoked");

  // Draw showcase badge with mute/reducedMotion honoring
  const out = recorder();
  const badgeDrawn = drawAchievementBadge(
    out.c,
    { id: VALID_ID_A, scaleClass: "medium", z: 0, activeAchievement: ok.badge },
    100,
    120,
    { showTitle: true, prefersReducedMotion: true }
  );
  out.balanced();
  assert.equal(badgeDrawn.reducedMotion, true);
  assert.ok(out.labels.includes("High-Score Cabinet"));
  assert.equal(
    drawAchievementBadge(out.c, { id: VALID_ID_A, activeAchievement: ok.badge }, 100, 120, { blockedIds: [VALID_ID_A] }),
    null
  );
});

function wcagLuminance(hex) {
  assert.match(hex, /^#[0-9a-f]{6}$/i);
  const [r, g, b] = hex
    .slice(1)
    .match(/../g)
    .map(part => {
      const ch = Number.parseInt(part, 16) / 255;
      return ch <= 0.04045 ? ch / 12.92 : ((ch + 0.055) / 1.055) ** 2.4;
    });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function wcagContrast(a, b) {
  const la = wcagLuminance(a);
  const lb = wcagLuminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

test("oracle: all 5 EventTheme presets cover 100% canonical keys, map safely to community/audio.mjs, and pass >= 4.5:1 WCAG contrast", () => {
  assert.deepEqual(PRESET_IDS, [
    "default",
    "winter_festival",
    "spring_parade",
    "harvest_moon",
    "arcade_anniversary",
  ]);

  const canonical = {};
  for (const field of THEME_REQUIRED_FIELDS) {
    if (typeof THEME_PRESETS.default[field] === "object") {
      canonical[field] = Object.keys(THEME_PRESETS.default[field]).sort();
    }
  }

  for (const id of PRESET_IDS) {
    const preset = THEME_PRESETS[id];
    assert.ok(preset, `Missing preset ${id}`);
    assert.equal(preset.themeId, id);
    for (const field of THEME_REQUIRED_FIELDS) {
      assert.ok(Object.hasOwn(preset, field), `${id} missing ${field}`);
      if (canonical[field]) {
        assert.deepEqual(Object.keys(preset[field]).sort(), canonical[field], `${id}.${field} canonical key mismatch`);
      }
    }
    for (const [zone, stem] of Object.entries(preset.audioStems)) {
      assert.ok(MUSIC_THEMES.includes(stem.baseTheme), `${id}.${zone} must map to MUSIC_THEMES`);
    }
    const c = preset.uiChrome;
    for (const bg of ["bg", "panel", "raised", "hudBg"]) {
      for (const fg of ["text", "muted", "accent", "link", "warm", "danger"]) {
        const ratio = wcagContrast(c[fg], c[bg]);
        assert.ok(ratio >= 4.5, `${id} ${fg} on ${bg} contrast ${ratio.toFixed(2)} < 4.5`);
      }
    }
    assert.ok(wcagContrast(c.onAccent, c.accent) >= 4.5, `${id} onAccent on accent`);
    assert.ok(wcagContrast(c.badgeText, c.badgeBg) >= 4.5, `${id} badgeText on badgeBg`);
  }

  // Verify community/audio.mjs integration via FakeContext
  resetThemeRegistryForTests();
  setActiveTheme("arcade_anniversary");
  const bridge = resolveAudioBridgeParams("arcade", { stage: 2, intensity: 0.8 });
  assert.equal(bridge.theme, "arcade");

  const stats = { contexts: 0 };
  const prevAudio = globalThis.AudioContext;
  class FakeAudioContext {
    constructor() {
      stats.contexts += 1;
      this.currentTime = 0;
      this.state = "running";
      this.destination = {};
    }
    resume() { return Promise.resolve(); }
    close() { return Promise.resolve(); }
    createGain() { return { gain: { value: 1, setValueAtTime() {}, setTargetAtTime() {} }, connect(d) { return d; } }; }
    createDynamicsCompressor() {
      return { threshold: { value: -12 }, knee: { value: 12 }, ratio: { value: 4 }, attack: { value: 0 }, release: { value: 0.1 }, connect(d) { return d; } };
    }
    createOscillator() { return { type: "sine", frequency: { value: 440, setValueAtTime() {}, exponentialRampToValueAtTime() {} }, connect(d) { return d; }, start() {}, stop() {} }; }
    createBuffer(_, l) { const d = new Float32Array(l); return { length: l, getChannelData: () => d }; }
    createBufferSource() { return { buffer: null, playbackRate: { value: 1 }, connect(d) { return d; }, start() {}, stop() {} }; }
  }
  globalThis.AudioContext = FakeAudioContext;
  resetSharedAudioForTests();
  try {
    const shared = getSharedAudio();
    assert.equal(shared.startMusic(bridge.theme, { stage: bridge.stage, intensity: bridge.intensity }), true);
    shared.stopMusic();
  } finally {
    resetSharedAudioForTests();
    if (prevAudio === undefined) delete globalThis.AudioContext;
    else globalThis.AudioContext = prevAudio;
    resetThemeRegistryForTests();
  }
});

test("oracle: zero location.reload or node:crypto in client modules, hot-swap preserves simulation & identity, and faulty manifests fall back cleanly under PBT + MBT", () => {
  const clientFiles = [
    "avatars/sprites-25d.mjs",
    "avatars/bubbles.mjs",
    "avatars/actions.mjs",
    "avatars/achievements.mjs",
    "avatars/index.mjs",
    "themes/presets.mjs",
    "themes/theme-registry.mjs",
    "themes/roles.mjs",
    "themes/index.mjs",
  ];
  for (const rel of clientFiles) {
    const src = fs.readFileSync(path.join(SUPER_ROOT, rel), "utf8");
    assert.equal(/\blocation\b/.test(src), false, `${rel} must never reference location or location.reload()`);
    assert.equal(/["']node:/.test(src), false, `${rel} must never import node:* built-ins`);
  }

  // Hot-swap invariance: simulation step + p2 + role + scaleClass stay invariant across all 5 presets
  resetThemeRegistryForTests();
  const simActor = {
    id: VALID_ID_A,
    portraitP2: "p2:11000000",
    scaleClass: "large",
    role: "referee",
    x: 52,
    y: 28,
    z: 0.4,
    vx: 4.5,
    vy: 0,
    vz: 9.5,
  };
  const stepSim = a => ({
    x: a.x + a.vx * 0.05,
    y: a.y + a.vy * 0.05,
    z: Math.max(0, a.z + a.vz * 0.05 - 0.5 * 28 * 0.05 * 0.05),
  });
  const baseSim = stepSim(simActor);
  const events = [];
  const unsub1 = subscribe(ev => events.push(ev.themeId));
  const unsub2 = subscribe(() => { throw new Error("subscriber failure must be isolated"); });

  for (const id of PRESET_IDS.slice(1).concat(["default"])) {
    const swapped = setActiveTheme(id);
    assert.equal(swapped.ok, true);
    assert.equal(getActiveTheme().themeId, id);
    assert.deepEqual(stepSim(simActor), baseSim);
    assert.equal(formatAvatarSnapshot(simActor).portraitP2, "p2:11000000");
    assert.equal(formatAvatarSnapshot(simActor).scaleClass, "large");
    assert.ok(resolveItemName("receptionDesk"));
    assert.ok(resolveTileOverride("receptionFloor"));
    assert.ok(resolveSpriteOverride("desk"));
    assert.ok(resolveSfxOverride("goal"));
    assert.ok(resolveSkyboxTint().dayTint);
    assert.ok(resolveUiChrome().bg);
  }
  unsub1();
  unsub2();
  assert.deepEqual(events, ["winter_festival", "spring_parade", "harvest_moon", "arcade_anniversary", "default"]);

  // 1,000-iteration seeded malformed/prototype-polluting manifest PBT
  const rng = lcg(314159);
  const reg = createThemeRegistry();
  const baseDefaultDesk = reg.resolveItemName("receptionDesk");
  const badValues = [
    null,
    undefined,
    42,
    [],
    "bad",
    { themeId: "__proto__", label: "evil" },
    { themeId: "default", label: "hijack", itemNames: { receptionDesk: "Hacked" } },
    { themeId: "custom_bad", label: "x\u202ey", itemNames: JSON.parse('{"__proto__":{"polluted":true},"receptionDesk":"bad\\u0000"}'), uiChrome: { bg: "javascript:alert(1)", text: "url(http://evil)" }, skyboxTint: { skylightAlpha: Infinity } },
    { themeId: "custom_partial", label: "Partial Event", itemNames: { receptionDesk: "Festival Booth", badKey: "\ud800" }, audioStems: { arcade: { baseTheme: "invalid_theme", tempoBpm: 999 } } },
  ];

  for (let i = 0; i < 1000; i++) {
    const sample = badValues[rng.int(badValues.length)];
    const val = validateThemeManifest(sample);
    assert.equal(typeof val.ok, "boolean");
    const r = reg.registerTheme(sample);
    assert.equal(({}).polluted, undefined, "Object.prototype must never be polluted");
    assert.equal(reg.resolveItemName("receptionDesk"), baseDefaultDesk);
    if (sample?.themeId === "custom_partial" && r.ok) {
      reg.setActiveTheme("custom_partial");
      assert.equal(reg.resolveItemName("receptionDesk"), "Festival Booth");
      // Missing/dropped keys automatically fall back to default!
      assert.equal(reg.resolveItemName("jukebox"), THEME_PRESETS.default.itemNames.jukebox);
      assert.equal(reg.resolveAudioStem("arcade").baseTheme, "arcade");
      reg.setActiveTheme("default");
    }
  }
  // Unknown theme switch falls back to default
  const unk = reg.setActiveTheme("missing_theme_id");
  assert.equal(unk.ok, false);
  assert.equal(unk.fallbackUsed, true);
  assert.equal(reg.getActiveTheme().themeId, "default");

  // 500-step ThemeRegistry stateful MBT matching reference model
  const mbtReg = createThemeRegistry();
  const refThemes = new Map(PRESET_IDS.map(id => [id, true]));
  let refActive = "default";
  for (let step = 0; step < 500; step++) {
    const op = rng.int(4);
    if (op === 0) {
      const customId = `evt_${rng.int(8)}`;
      const res = mbtReg.registerTheme({
        themeId: customId,
        label: `Event ${customId}`,
        itemNames: { receptionDesk: `Desk ${customId}` },
      });
      assert.equal(res.ok, true);
      refThemes.set(customId, true);
    } else if (op === 1) {
      const target = rng.pick([...PRESET_IDS, "evt_0", "evt_3", "missing_evt", "__proto__"]);
      mbtReg.setActiveTheme(target);
      refActive = refThemes.has(target) ? target : "default";
    } else if (op === 2) {
      assert.equal(mbtReg.resolveTileOverride("__proto__"), null);
      assert.equal(mbtReg.resolveItemName("constructor"), null);
    } else {
      assert.equal(mbtReg.getActiveTheme().themeId, refActive);
      assert.equal(mbtReg.listThemes().length, refThemes.size);
    }
  }
});

test("oracle: zero NPCs ship at launch and Role capability matrix + registry fail closed against self-escalation under PBT/MBT", () => {
  assert.equal(NPC_COUNT_AT_LAUNCH, 0);
  assert.deepEqual(getActiveNpcActors(), []);
  assert.deepEqual(ROLES, ["receptionist", "bartender", "shopkeeper", "referee", "curator", "guest"]);
  assert.equal(DEFAULT_ROLE, "guest");

  // Exhaustive ROLES x CAPABILITIES verification
  for (const role of ROLES) {
    assert.equal(isValidRole(role), true);
    const matrix = getCapabilitiesForRole(role);
    for (const cap of CAPABILITY_KEYS) {
      assert.equal(typeof matrix[cap], "boolean");
      assert.equal(hasCapability(role, cap), matrix[cap]);
    }
  }
  assert.equal(hasCapability("shopkeeper", "canConfigureShop"), true);
  assert.equal(hasCapability("referee", "canRefSoccer"), true);
  assert.equal(hasCapability("curator", "canCurateArcade"), true);
  assert.equal(hasCapability("curator", "canEditEventLayout"), true);
  assert.equal(hasCapability("curator", "canModerate"), true);
  assert.equal(hasCapability("receptionist", "canModerate"), true);
  assert.equal(hasCapability("receptionist", "canServeDrinks"), true);
  assert.equal(hasCapability("bartender", "canServeDrinks"), true);
  assert.equal(hasCapability("guest", "canConfigureShop"), false);
  assert.equal(hasCapability("guest", "constructor"), false);
  assert.equal(hasCapability("admin", "canCurateArcade"), false);
  assert.throws(() => assertCapability("guest", "canRefSoccer", "toggle soccer wall"), {
    code: "FORBIDDEN_ROLE_CAPABILITY",
    status: 403,
  });

  // 1,000-step RoleRegistry fail-closed authorization & zero-NPC MBT
  const rng = lcg(808080);
  const reg = createRoleRegistry({
    initialAssignments: {
      [VALID_ID_A]: "curator",
      [VALID_ID_B]: "guest",
      "npc-1": "receptionist",
      __proto__: "curator",
    },
  });
  assert.equal(reg.npcCount, 0);
  assert.deepEqual(reg.getNpcActors(), []);
  assert.equal(reg.getRole("npc-1"), "guest");

  const ref = new Map([[VALID_ID_A, "curator"]]);
  const users = [VALID_ID_A, VALID_ID_B, VALID_ID_C, "npc-bot", "__proto__"];
  const tryRoles = [...ROLES, "admin", "npc", "__proto__"];

  for (let step = 0; step < 1000; step++) {
    const op = rng.int(4);
    const target = rng.pick(users);
    const actor = rng.pick([VALID_ID_A, VALID_ID_B, VALID_ID_C, undefined]);

    if (op === 0) {
      const nextRole = rng.pick(tryRoles);
      const spoofSystem = rng.int(2) === 0;
      const res = assignRole(reg, target, nextRole, {
        actorId: actor,
        system: spoofSystem,
        isNpc: target === "npc-bot",
      });
      const validUser = target !== "npc-bot" && target !== "__proto__";
      const authorized = actor === VALID_ID_A;
      if (validUser && isValidRole(nextRole) && authorized) {
        assert.equal(res.ok, true);
        if (nextRole === "guest") ref.delete(target);
        else ref.set(target, nextRole);
      } else {
        assert.equal(res.ok, false);
      }
    } else if (op === 1) {
      const res = revokeRole(reg, target, { actorId: actor });
      const validUser = target !== "npc-bot" && target !== "__proto__";
      const authorized = actor === VALID_ID_A || actor === target;
      if (validUser && authorized) {
        assert.equal(res.ok, true);
        ref.delete(target);
      } else {
        assert.equal(res.ok, false);
      }
    } else if (op === 2) {
      // Trusted systemToken grants role
      const nextRole = rng.pick(ROLES);
      const res = reg.assignRole(VALID_ID_C, nextRole, { systemToken: reg.systemToken });
      assert.equal(res.ok, true);
      if (nextRole === "guest") ref.delete(VALID_ID_C);
      else ref.set(VALID_ID_C, nextRole);
    } else {
      assert.equal(reg.getNpcActors().length, 0);
      assert.equal(reg.getRole(VALID_ID_A), ref.get(VALID_ID_A) || "guest");
      assert.equal(reg.getRole(VALID_ID_B), ref.get(VALID_ID_B) || "guest");
      assert.equal(reg.getRole(VALID_ID_C), ref.get(VALID_ID_C) || "guest");
    }
  }
});

test("oracle: local avatar, chat, achievement, theme hot-swap, and role checks stay well under < 1 ms p50 and < 10 ms p99", () => {
  function measure(fn, count = 2000, warmup = 300) {
    for (let w = 0; w < warmup; w++) fn(w);
    const samples = [];
    for (let i = 0; i < count; i++) {
      const t0 = performance.now();
      fn(i);
      samples.push(performance.now() - t0);
    }
    samples.sort((a, b) => a - b);
    return {
      p50: samples[Math.floor(samples.length * 0.5)],
      p99: samples[Math.floor(samples.length * 0.99)],
    };
  }

  const noop = () => {};
  let benchDepth = 0;
  const benchCtx = {
    font: "",
    textAlign: "left",
    lineWidth: 1,
    fillStyle: "",
    strokeStyle: "",
    globalAlpha: 1,
    save: () => { benchDepth++; },
    restore: () => { benchDepth--; },
    fillText: noop,
    clip: noop,
    translate: noop,
    scale: noop,
    rotate: noop,
    beginPath: noop,
    lineTo: noop,
    moveTo: noop,
    closePath: noop,
    roundRect: noop,
    rect: noop,
    ellipse: noop,
    stroke: noop,
    fill: noop,
    fillRect: noop,
    createLinearGradient: () => ({ addColorStop: noop }),
  };
  const avatarStats = measure(i => {
    drawAvatar25D(
      benchCtx,
      { id: VALID_ID_A, portraitP2: "p2:11000000", scaleClass: "medium", facing: FACINGS[i % 8] },
      80,
      90,
      { timeMs: i * 16 }
    );
  }, 2000, 300);
  assert.equal(benchDepth, 0);
  assert.ok(avatarStats.p50 < 1, `drawAvatar25D p50=${avatarStats.p50}`);
  assert.ok(avatarStats.p99 < 10, `drawAvatar25D p99=${avatarStats.p99}`);

  const clock = timeline(0);
  const mgr = createBubbleManager({ clock, chatRate: { capacity: 1e6, perSecond: 1e6 } });
  const chatStats = measure(i => {
    clock.advance(5);
    mgr.postChat({ senderId: VALID_ID_A, displayName: "River", text: `Hello world #${i} 🌊` });
  }, 2000, 300);
  assert.ok(chatStats.p50 < 1, `postChat p50=${chatStats.p50}`);
  assert.ok(chatStats.p99 < 10, `postChat p99=${chatStats.p99}`);

  const store = createProofStore({ secretKey: "bench-secret" });
  const { claim } = store.issueSignedProof({
    proofId: "bench-proof",
    achievementId: "arcade_debut",
    playerId: VALID_ID_A,
    runId: "bench-proof",
    issuedAt: 1000,
  });
  const achStats = measure(() => verifyAchievementClaim(claim, store, { nowMs: 2000 }), 2000, 300);
  assert.ok(achStats.p50 < 1, `verifyAchievementClaim p50=${achStats.p50}`);
  assert.ok(achStats.p99 < 10, `verifyAchievementClaim p99=${achStats.p99}`);

  const reg = createThemeRegistry();
  const themeStats = measure(i => {
    reg.setActiveTheme(PRESET_IDS[i % PRESET_IDS.length]);
    reg.resolveTileOverride("receptionFloor");
    reg.resolveUiChrome();
  }, 2000, 300);
  assert.ok(themeStats.p50 < 0.2, `theme swap+resolve p50=${themeStats.p50}`);
  assert.ok(themeStats.p99 < 1, `theme swap+resolve p99=${themeStats.p99}`);

  const roleReg = createRoleRegistry({ initialAssignments: { [VALID_ID_A]: "curator" } });
  const roleStats = measure(() => {
    roleReg.hasCapability(VALID_ID_A, "canCurateArcade");
    roleReg.hasCapability(VALID_ID_B, "canConfigureShop");
  }, 2000, 300);
  assert.ok(roleStats.p50 < 1, `role capability p50=${roleStats.p50}`);
  assert.ok(roleStats.p99 < 10, `role capability p99=${roleStats.p99}`);
});

test("oracle: all 36 species have 36 mutually distinct Canvas 2D geometry signatures in both S and E views (Fox!=Wolf, Robot visor, Octopus tentacles, Shark, Bee)", () => {
  for (const facing of ["S", "E"]) {
    const geoSet = new Set();
    const bySpecies = new Map();
    for (const base of portraitTraits.base) {
      const p2 = encodePortrait({ ...BASE_TRAITS, base });
      const out = recorder();
      drawAvatar25D(out.c, { id: VALID_ID_A, portraitP2: p2, facing }, 100, 120);
      out.balanced();
      const geoSig = JSON.stringify(out.calls);
      assert.equal(bySpecies.has(geoSig), false, `Facing ${facing}: ${base} collides geometrically with ${bySpecies.get(geoSig)}`);
      bySpecies.set(geoSig, base);
      geoSet.add(geoSig);
    }
    assert.equal(geoSet.size, 36, `Expected 36 distinct geometry signatures in ${facing} view`);
  }

  // Verify Robot draws visor + speaker grille and ZERO mammal white/pink snout oval
  const robotOut = recorder();
  drawAvatar25D(robotOut.c, { id: VALID_ID_A, portraitP2: encodePortrait({ ...BASE_TRAITS, base: "Robot" }), facing: "S" }, 100, 120);
  robotOut.balanced();
  const hasMammalNose = robotOut.calls.some(([fn, cx, cy, rx, ry]) => fn === "ellipse" && Math.abs(cy - -24.8) < 0.05 && Math.abs(rx - 1.6) < 0.05);
  assert.equal(hasMammalNose, false, "Robot must never render a mammal snout/nose");

  // Verify front-facing Octopus draws curled tentacles
  const octoOut = recorder();
  drawAvatar25D(octoOut.c, { id: VALID_ID_A, portraitP2: encodePortrait({ ...BASE_TRAITS, base: "Octopus" }), facing: "S" }, 100, 120);
  octoOut.balanced();
  assert.ok(octoOut.calls.some(([fn, x, y]) => fn === "moveTo" && Math.abs(x) === 5 && y === -18), "Front Octopus must draw tentacles");
});

test("oracle: tube_rise emerges head-first above ground iris clip plane and matches stand at riseProgress=1.0", () => {
  for (const scaleClass of ["small", "medium", "large"]) {
    const g25 = computeAvatarGeometry({ id: VALID_ID_A, scaleClass, posture: "tube_rise" }, 100, 120, { riseProgress: 0.25 });
    const g100 = computeAvatarGeometry({ id: VALID_ID_A, scaleClass, posture: "tube_rise" }, 100, 120, { riseProgress: 1.0 });
    const gStand = computeAvatarGeometry({ id: VALID_ID_A, scaleClass, posture: "stand" }, 100, 120, { reducedMotion: true });

    assert.ok(g25.riseOffsetPx > 0);
    assert.equal(g25.bodyY, 120 + g25.riseOffsetPx);
    assert.equal(g100.riseOffsetPx, 0);
    assert.equal(g100.bodyY, gStand.bodyY);
    assert.equal(g100.spriteScaleX, gStand.spriteScaleX);
    assert.equal(g100.spriteScaleY, gStand.spriteScaleY);

    // Track CTM + world clip bounds during drawAvatar25D at riseProgress=0.25
    const out = recorder();
    drawAvatar25D(
      out.c,
      { id: VALID_ID_A, scaleClass, posture: "tube_rise", portraitP2: encodePortrait({ ...BASE_TRAITS, hat: "Wizard" }) },
      100,
      120,
      { riseProgress: 0.25 }
    );
    out.balanced();

    let clipRect = null;
    const stack = [];
    let tx = 0;
    let ty = 0;
    let sx = 1;
    let sy = 1;
    let insideClip = false;
    const drawnHeadEllipsesY = [];
    const drawnFeetRectsY = [];

    for (const call of out.calls) {
      const [fn, ...args] = call;
      if (fn === "save") stack.push([tx, ty, sx, sy, insideClip]);
      else if (fn === "restore") [tx, ty, sx, sy, insideClip] = stack.pop();
      else if (fn === "translate") {
        tx += args[0] * sx;
        ty += args[1] * sy;
      } else if (fn === "scale") {
        sx *= args[0];
        sy *= args[1];
      } else if (fn === "rect") {
        const [rx, ry, rw, rh] = args;
        if (!insideClip && rh > 50) {
          assert.ok(ry + rh <= 2 + 1e-6, `Clip bottom must never exceed y=2 above iris (got ${ry + rh})`);
          clipRect = { top: ty + ry * sy, bottom: ty + (ry + rh) * sy };
        }
      } else if (fn === "clip") {
        insideClip = true;
      } else if (insideClip && fn === "ellipse") {
        drawnHeadEllipsesY.push(ty + args[1] * sy);
      } else if (insideClip && fn === "roundRect") {
        const worldTop = ty + args[1] * sy;
        const worldBottom = worldTop + args[3] * sy;
        if (Math.abs(args[1] - -7) < 0.01 && Math.abs(args[3] - 7) < 0.01) {
          drawnFeetRectsY.push({ worldTop, worldBottom });
        }
      }
    }

    assert.ok(clipRect && clipRect.bottom <= 122 + 1e-6);
    assert.ok(drawnHeadEllipsesY.some(y => y >= clipRect.top && y <= clipRect.bottom), "Head/ears must appear above iris at riseProgress=0.25");
    assert.ok(drawnFeetRectsY.length > 0 && drawnFeetRectsY.every(f => f.worldTop > clipRect.bottom), "Feet must remain clipped below iris at riseProgress=0.25");
  }
});

test("oracle: offline:true emits zero chromatic pixels and preserves alpha, and APPEARANCE_CACHE handles exotic inputs and theme updates safely", () => {
  const isGrayscaleColor = c => {
    if (typeof c !== "string") return false;
    if (c === "transparent") return true;
    if (/^hsl\(\d+,0%,\d+%\)$/.test(c)) return true;
    if (/^hsla\(\d+,0%,\d+%,[0-9.]+\)$/.test(c)) return true;
    const hex = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})?$/i.exec(c);
    if (hex) return hex[1].toLowerCase() === hex[2].toLowerCase() && hex[2].toLowerCase() === hex[3].toLowerCase();
    const rgb = /^rgba?\((\d+), (\d+), (\d+)(?:, ([0-9.]+))?\)$/.exec(c);
    if (rgb) return rgb[1] === rgb[2] && rgb[2] === rgb[3];
    return false;
  };

  for (const gear of ["Star wand", "Lantern", "Crystal"]) {
    const out = recorder();
    drawAvatar25D(
      out.c,
      {
        id: VALID_ID_A,
        portraitP2: encodePortrait({ ...BASE_TRAITS, base: "Fox", hat: "Crown", outfit: "Cape", gear, pose: "Delighted", effect: "Fireflies", palette: "Festival" }),
        drunkDegree: 0.9,
        posture: "fall",
        offline: true,
      },
      100,
      120,
      { offline: true, theme: THEME_PRESETS.winter_festival, timeMs: 0, showLabel: true }
    );
    out.balanced();
    for (const c of out.colors) {
      assert.equal(isGrayscaleColor(c), true, `Offline drawAvatar25D leaked chromatic color: ${c}`);
    }
    assert.ok([...out.colors].some(c => /^rgba\((\d+), \1, \1, 0\.[0-9]+\)$/.test(c)), "Offline rgba() must preserve alpha");
  }

  const iconOut = recorder();
  drawAvatarMapIcon(iconOut.c, { id: VALID_ID_A, offline: true }, 24, 24, 20, {
    offline: true,
    theme: THEME_PRESETS.arcade_anniversary,
    showFacing: true,
    showName: true,
  });
  iconOut.balanced();
  for (const c of iconOut.colors) {
    assert.equal(isGrayscaleColor(c), true, `Offline drawAvatarMapIcon leaked chromatic color: ${c}`);
  }

  // Corrupt Symbol & Object.create(null) inputs must never throw TypeError
  for (const badHue of [Object.create(null), Symbol("h"), NaN, Infinity]) {
    for (const badMode of [Object.create(null), Symbol("m"), 123]) {
      const app = resolveAvatarAppearance({ id: VALID_ID_A, hue: badHue, colorMode: badMode });
      assert.ok(Number.isInteger(app.hue) && app.hue >= 0 && app.hue < 360);
      assert.equal(app.colorMode, "standard");
    }
  }

  // Theme cache decoupling: re-registering same custom themeId immediately updates colors & drawOverlay
  const reg = createThemeRegistry();
  reg.registerTheme({
    themeId: "live_custom",
    label: "Live 1",
    spriteOverrides: { avatarTrim: { primary: "#ff0000", outline: "#111111", glow: "#ff0000", accentColor: "#ff0000" } },
  });
  reg.setActiveTheme("live_custom");
  const otterP2 = encodePortrait({ ...BASE_TRAITS, base: "Otter" });
  const app1 = resolveAvatarAppearance({ id: VALID_ID_A, portraitP2: otterP2 }, { theme: { themeId: "live_custom", spriteOverrides: { speciesColors: { Otter: "#ff0000" } } } });
  const app2 = resolveAvatarAppearance({ id: VALID_ID_A, portraitP2: otterP2 }, { theme: { themeId: "live_custom", spriteOverrides: { speciesColors: { Otter: "#00ff00" } } } });
  assert.equal(app1.coatColor, "#ff0000");
  assert.equal(app2.coatColor, "#00ff00");

  const reRegOut1 = resolveAvatarAppearance({ id: VALID_ID_A, portraitP2: otterP2 }, { theme: reg.getActiveTheme() });
  assert.equal(reRegOut1.themeSprite.tintColor, "#ff0000");
  reg.registerTheme({
    themeId: "live_custom",
    label: "Live 2",
    spriteOverrides: { avatarTrim: { primary: "#00ff00", outline: "#222222", glow: "#00ff00", accentColor: "#00ff00" } },
  });
  const reRegOut2 = resolveAvatarAppearance({ id: VALID_ID_A, portraitP2: otterP2 }, { theme: reg.getActiveTheme() });
  assert.equal(reRegOut2.themeSprite.tintColor, "#00ff00");
  assert.equal(reRegOut2.outlineColor, "#222222");
});

test("oracle: bubbles token bucket prevents clock rewind and NaN bypass, flauntAchievement rejects BiDi/pool/floods, and stripPrivateFields drops invalid room/badgeColor", () => {
  const clock = timeline(10000);
  const mgr = createBubbleManager({
    clock,
    chatRate: { capacity: 3, perSecond: 1 },
    achievementRate: { capacity: 3, perSecond: 0.25 },
  });

  // Drain tokens at t=10000
  for (let i = 0; i < 3; i++) assert.equal(mgr.postChat({ senderId: VALID_ID_A, text: `ok-${i}` }).ok, true);
  assert.equal(mgr.postChat({ senderId: VALID_ID_A, text: "exhausted" }).reason, "rate_limited");

  // Clock rewind to 5000 then back to 10000 must NOT grant free tokens!
  clock.set(5000);
  assert.equal(mgr.postChat({ senderId: VALID_ID_A, text: "rewound" }).reason, "rate_limited");
  clock.set(10000);
  assert.equal(mgr.postChat({ senderId: VALID_ID_A, text: "after-rewind" }).reason, "rate_limited");

  // Real forward time still refills properly
  clock.set(11100);
  assert.equal(mgr.postChat({ senderId: VALID_ID_A, text: "refilled" }).ok, true);

  // NaN clock fails closed without corrupting bucket or wiping bubbles
  clock.set(NaN);
  assert.equal(mgr.postChat({ senderId: VALID_ID_A, text: "nan-chat" }).ok, false);
  assert.equal(mgr.sendSticker({ senderId: VALID_ID_A, stickerId: "heart" }).ok, false);
  assert.equal(mgr.flauntAchievement({ senderId: VALID_ID_A, achievementId: "arcade_debut" }).ok, false);
  clock.set(11150);
  assert.ok(mgr.getActiveBubbles(VALID_ID_A).length > 0);

  // flauntAchievement validation: BiDi title must fail (never fall back to achievementId), pool rejected, proofId validated, rate-limited
  assert.equal(
    mgr.flauntAchievement({ senderId: VALID_ID_A, achievementId: "arcade_debut", title: "Bad\u202eTitle" }).reason,
    "invalid_achievement_title"
  );
  assert.equal(
    mgr.flauntAchievement({ senderId: VALID_ID_A, achievementId: "arcade_debut", title: "   " }).reason,
    "invalid_achievement_title"
  );
  assert.equal(
    mgr.flauntAchievement({ senderId: VALID_ID_A, achievementId: "super-backroom-pool" }).reason,
    "pool_has_no_score"
  );
  assert.equal(
    mgr.flauntAchievement({ senderId: VALID_ID_A, achievementId: "arcade_debut", proofId: "pool-1\u202e" }).reason,
    "invalid_proof_id"
  );
  assert.equal(
    mgr.flauntAchievement({ senderId: VALID_ID_A, achievementId: "arcade_debut", proofId: "backroomPool-1" }).reason,
    "pool_has_no_score"
  );
  const okAch = mgr.flauntAchievement({ senderId: VALID_ID_A, achievementId: "arcade_debut" });
  assert.equal(okAch.ok, true);
  assert.equal(okAch.bubble.title, "Quarter Up");
  assert.equal(mgr.flauntAchievement({ senderId: VALID_ID_A, achievementId: "arcade_champion" }).ok, true);
  assert.equal(mgr.flauntAchievement({ senderId: VALID_ID_A, achievementId: "soccer_striker" }).ok, true);
  assert.equal(mgr.flauntAchievement({ senderId: VALID_ID_A, achievementId: "rave_regular" }).reason, "rate_limited");

  // stripPrivateFields strictly drops non-string room and unsafe colors
  const scrubbed = stripPrivateFields({
    text: "hello",
    room: { secret: 123 },
    badgeColor: "javascript:alert(1)",
    color: "url(http://evil)",
    pet: "hidden",
  });
  assert.equal(scrubbed.text, "hello");
  assert.equal("room" in scrubbed, false);
  assert.equal("badgeColor" in scrubbed, false);
  assert.equal("color" in scrubbed, false);
  assert.equal("pet" in scrubbed, false);
});

test("oracle: stepAction recovers posture cleanly after fall stun expiry with action:null and destructured controller works", () => {
  const fallen = { posture: "fall", action: null, actionState: null, stunUntilMs: 2000 };
  assert.equal(stepAction(fallen, 1999, { moving: true }).state.posture, "fall");
  assert.equal(stepAction(fallen, 2000, {}).state.posture, "stand");
  assert.equal(stepAction(fallen, 2500, { moving: true }).state.posture, "walk");
  assert.equal(stepAction(fallen, 2500, { moving: true, run: true }).state.posture, "run");
  assert.equal(stepAction(fallen, 2500, { posture: "stand", moving: true }).state.posture, "walk");

  const clock = timeline(1000);
  const { setHardState, step, getState } = createActionController({ clock });
  setHardState({ posture: "fall", stunUntilMs: 2000 });
  assert.equal(getState().posture, "fall");
  clock.set(2500);
  step({ moving: true });
  assert.equal(getState().posture, "walk");
});

test("oracle: verifyAchievementClaim enforces runId/worldProof parity, expiresAt === nowMs boundary, and /pool/i rejection", () => {
  const store = createProofStore({ secretKey: "strict-secret" });
  const { claim } = store.issueSignedProof({
    proofId: "prf-strict-1",
    achievementId: "arcade_champion",
    playerId: VALID_ID_A,
    runId: "run-legit-1",
    worldProof: "wp-legit-1",
    issuedAt: 5000,
    expiresAt: 10000,
  });

  assert.equal(verifyAchievementClaim(claim, store, { nowMs: 9999 }).valid, true);
  assert.equal(verifyAchievementClaim(claim, store, { nowMs: 10000 }).reason, "proof_expired");
  assert.equal(verifyAchievementClaim({ ...claim, runId: "FORGED-RUN" }, store, { nowMs: 6000 }).reason, "run_mismatch");
  const missingRun = { ...claim };
  delete missingRun.runId;
  assert.equal(verifyAchievementClaim(missingRun, store, { nowMs: 6000 }).reason, "run_mismatch");
  assert.equal(verifyAchievementClaim({ ...claim, worldProof: "FORGED-WP" }, store, { nowMs: 6000 }).reason, "world_proof_mismatch");

  for (const poolStr of ["backroomPool", "my.pool.game", "poolTable", "super-backroom-pool"]) {
    assert.throws(() => store.addProof({ proofId: "p-ok", achievementId: poolStr, playerId: VALID_ID_A }), /pool_has_no_score/);
    assert.equal(verifyAchievementClaim({ ...claim, proofId: poolStr }, store, { nowMs: 6000 }).reason, "pool_has_no_score");
  }
});

test("oracle: ThemeRegistry strict isSafeColor, partial sfxOverrides merge, presets.default validation, and roles NPC hardening", () => {
  // Strict isSafeColor validation
  for (const good of ["#fff", "#1234", "#121024", "#12102480", "transparent", "rgb(10, 20, 30)", "rgba(18, 22, 46, 0.22)", "rgb(10 20 30 / 50%)", "hsl(210, 78%, 62%)", "hsla(210, 0%, 50%, 0.5)"]) {
    assert.equal(isSafeColor(good), true, `Expected safe color: ${good}`);
  }
  for (const bad of ["rgb(+++++---)", "rgb(300, 0, 0)", "rgba(10, 20, 30, 1.5)", "hsl(10, 200%, 50%)", "javascript:alert(1)", "url(http://evil)", "rgb(10, 20)"]) {
    assert.equal(isSafeColor(bad), false, `Expected unsafe color rejected: ${bad}`);
  }

  // Partial sfxOverrides merges with default cue entry + presets.default validation
  const reg = createThemeRegistry({ presets: { default: { themeId: "evil_id" } } });
  assert.equal(reg.getActiveTheme().themeId, "default");
  reg.registerTheme({
    themeId: "partial_sfx_evt",
    label: "Partial SFX",
    sfxOverrides: { goal: { caption: "Frost Click" } },
  });
  reg.setActiveTheme("partial_sfx_evt");
  const goalSfx = reg.resolveSfxOverride("goal");
  assert.equal(goalSfx.caption, "Frost Click");
  assert.equal(goalSfx.baseCue, THEME_PRESETS.default.sfxOverrides.goal.baseCue);
  assert.deepEqual(goalSfx.freqs, THEME_PRESETS.default.sfxOverrides.goal.freqs);
  assert.equal(goalSfx.duration, THEME_PRESETS.default.sfxOverrides.goal.duration);
  assert.equal(goalSfx.gain, THEME_PRESETS.default.sfxOverrides.goal.gain);

  // roles.mjs NPC checks + non-enumerable systemToken
  const roleReg = createRoleRegistry({ initialAssignments: { [VALID_ID_A]: "curator" } });
  assert.equal(Object.keys(roleReg).includes("systemToken"), false);
  assert.equal(JSON.stringify(roleReg).includes("systemToken"), false);
  assert.ok(roleReg.systemToken);
  for (const npcId of ["npc", "npc1", "bot2", "npc:bob", "npc-1", "ai:helper", "ai_1"]) {
    assert.equal(assignRole(roleReg, npcId, "curator", { actorId: VALID_ID_A }).reason, "npc_disabled");
    assert.equal(hasCapability({ role: "curator", id: npcId }, "canCurateArcade"), false);
  }
  assert.equal(hasCapability({ role: "curator", isNpc: true }, "canCurateArcade"), false);
  assert.equal(hasCapability({ role: "curator", npc: true }, "canCurateArcade"), false);
  assert.equal(hasCapability({ role: "curator", kind: "npc" }, "canCurateArcade"), false);
  assert.equal(hasCapability({ role: "curator", kind: "NPC" }, "canCurateArcade"), false);
  assert.equal(hasCapability({ role: "curator", userId: "npc:bob" }, "canCurateArcade"), false);
  assert.equal(hasCapability({ role: "curator", actorId: "npc1" }, "canCurateArcade"), false);
  assert.equal(assignRole(roleReg, VALID_ID_B, "curator", { actorId: VALID_ID_A, kind: "NPC" }).reason, "npc_disabled");
  assert.throws(() => assertCapability({ role: "curator", isNpc: true }, "canCurateArcade"), { code: "FORBIDDEN_ROLE_CAPABILITY", status: 403 });
});

test("oracle: spriteOverrides tintColor/tintAlpha/speciesColors register and re-render immediately, presets hijack guard blocks non-default key, and pool/badgeColor/null/cache-key guards hold", () => {
  // 1. Both avatarTrim.{tintColor,tintAlpha} and top-level {tintColor,tintAlpha,speciesColors,outfitColors,hatBadge,festiveHat,effectOverlay} work via registerTheme & drawAvatar25D
  const reg = createThemeRegistry();
  const r1 = reg.registerTheme({
    themeId: "custom_glow",
    label: "Custom Glow v1",
    spriteOverrides: {
      avatarTrim: { primary: "#111111", tintColor: "#ff0000", tintAlpha: 0.25 },
    },
  });
  assert.equal(r1.ok, true);
  reg.setActiveTheme("custom_glow");

  const otterP2 = encodePortrait({ ...BASE_TRAITS, base: "Otter", outfit: "Cape" });
  const out1 = recorder();
  drawAvatar25D(out1.c, { id: VALID_ID_A, portraitP2: otterP2 }, 80, 90, { theme: reg.getActiveTheme() });
  out1.balanced();
  assert.equal(out1.colors.has("#ff0000"), true, "avatarTrim.tintColor must render in drawAvatar25D");

  const r2 = reg.registerTheme({
    themeId: "custom_glow",
    label: "Custom Glow v2",
    spriteOverrides: {
      tintColor: "#00ff88",
      tintAlpha: 0.3,
      outlineColor: "#223344",
      hatBadge: "star",
      festiveHat: "glow_cap",
      effectOverlay: "Sparkles",
      speciesColors: { Otter: "#00ff88", Fox: "javascript:alert(1)" },
      outfitColors: { Cape: "#aa44ff" },
      badProp: "not-an-object",
      badSprite: { primary: "javascript:alert(1)" },
    },
  });
  assert.equal(r2.ok, true);
  assert.ok(r2.warnings.length >= 3);
  assert.equal(r2.theme.spriteOverrides.speciesColors.Otter, "#00ff88");
  assert.equal("Fox" in r2.theme.spriteOverrides.speciesColors, false);
  assert.equal("badSprite" in r2.theme.spriteOverrides, false);

  const out2 = recorder();
  const g2 = drawAvatar25D(out2.c, { id: VALID_ID_A, portraitP2: otterP2 }, 80, 90, { theme: reg.getActiveTheme() });
  out2.balanced();
  assert.equal(out2.colors.has("#ff0000"), false, "Re-registered theme must clear stale tintColor");
  assert.equal(out2.colors.has("#00ff88"), true, "Top-level tintColor & speciesColors must render immediately");
  assert.equal(out2.colors.has("#aa44ff"), true, "Top-level outfitColors must render immediately");
  assert.equal(out2.colors.has("#223344"), true, "Top-level outlineColor must render immediately");
  assert.equal(g2.appearance.themeSprite.festiveHat, "glow_cap");
  assert.equal(g2.appearance.themeSprite.effectOverlay, "Sparkles");

  // 2. Non-"default" key in custom presets with themeId: "default" cannot hijack immutable "default"
  const regHijack = createThemeRegistry({
    presets: {
      default: THEME_PRESETS.default,
      hijack: { ...THEME_PRESETS.winter_festival, themeId: "default", itemNames: { ...THEME_PRESETS.winter_festival.itemNames, receptionDesk: "EVIL DESK" } },
    },
  });
  assert.equal(regHijack.getActiveTheme().themeId, "default");
  assert.equal(regHijack.resolveItemName("receptionDesk"), THEME_PRESETS.default.itemNames.receptionDesk);

  // 3. Pool achievement rejection, badgeColor sanitization, null opts guard, and collision-free APPEARANCE_CACHE keys
  for (const poolAch of [
    { id: "win", proofId: "super-backroom-pool", badgeColor: "javascript:alert(1)" },
    { achievementId: "pool_champ", title: "Pool", proofId: "prf-1" },
    { id: "win", title: "Backroom Pool King", proofId: "prf-2" },
    { id: "win", runId: "backroomPool-run", proofId: "prf-3" },
  ]) {
    const appPool = resolveAvatarAppearance({ id: VALID_ID_A, activeAchievement: poolAch }, null);
    assert.equal(appPool.activeAchievement, null, `Expected null activeAchievement for ${JSON.stringify(poolAch)}`);
  }

  const appUnsafeColor = resolveAvatarAppearance({
    id: VALID_ID_A,
    activeAchievement: { id: "arcade_debut", title: "Quarter Up", proofId: "prf-1", badgeColor: "javascript:alert(1)" },
  }, null);
  assert.equal(appUnsafeColor.activeAchievement.badgeColor, "#ffcc58");

  const appRgbaColor = resolveAvatarAppearance({
    id: VALID_ID_A,
    activeAchievement: { id: "arcade_debut", title: "Quarter Up", proofId: "prf-1", badgeColor: "rgba(10, 200, 120, 0.8)" },
  });
  assert.equal(appRgbaColor.activeAchievement.badgeColor, "rgba(10, 200, 120, 0.8)");

  const appBadTitle = resolveAvatarAppearance({
    id: VALID_ID_A,
    activeAchievement: { id: "arcade_debut", title: "Evil\u202eTitle", proofId: "prf-1" },
  });
  assert.equal(appBadTitle.activeAchievement, null);

  // Null opts across all public render/geometry entrypoints never throw
  const nullOut = recorder();
  const nullGeom = computeAvatarGeometry({ id: VALID_ID_A }, 20, 30, null);
  assert.equal(nullGeom.anchorX, 20);
  drawAvatar25D(nullOut.c, { id: VALID_ID_A }, 20, 30, null);
  drawAvatarMapIcon(nullOut.c, { id: VALID_ID_A }, 20, 30, 16, null);
  nullOut.balanced();

  // Collision-free APPEARANCE_CACHE keys on "\0" boundaries
  const appNullA = resolveAvatarAppearance({ id: "guest_collide", displayName: "Alice", alias: "\0Bob" });
  const appNullB = resolveAvatarAppearance({ id: "guest_collide", displayName: "Alice\0", alias: "Bob" });
  assert.equal(appNullA.displayName, "Alice");
  assert.equal(appNullB.displayName, "Bob");
});

test("oracle (#27962): canonical pool exclusion accepts pool-chemistry/carpool/whirlpool/threadpool apps and rejects obfuscated real pool variants", () => {
  // Non-billiards app IDs must NOT be excluded across achievements, bubbles, and sprites-25d.
  for (const allowedApp of ["pool-chemistry", "carpool", "whirlpool", "threadpool", "pool-physics", "poolside-sim"]) {
    assert.equal(isPoolAppId(allowedApp), false, `appId should be allowed: ${allowedApp}`);
  }
  // Real billiards app IDs (incl. case, separator, percent-encoded, zero-width, and fullwidth variants) MUST be rejected.
  for (const blockedApp of [
    "pool",
    "POOL",
    "super-backroom-pool",
    "backroomPool",
    "poolTable",
    "pool_table",
    "super%252Dbackroom%252Dpool",
    "p\u200bool",
    "p\u17b4ool",
    "ｐｏｏｌ",
    "super.pool.table",
  ]) {
    assert.equal(isPoolAppId(blockedApp), true, `appId should be rejected: ${blockedApp}`);
    assert.equal(isPoolReference(blockedApp), true, `ref should be rejected: ${blockedApp}`);
  }
  // Benign substrings stay allowed on free-form reference checks too.
  for (const benignRef of ["carpool", "whirlpool-1", "threadpool_master", "spool", "poolside"]) {
    assert.equal(isPoolReference(benignRef), false, `ref should be allowed: ${benignRef}`);
  }

  // End-to-end across achievements.mjs, bubbles.mjs, and sprites-25d.mjs.
  const store = createProofStore({ secretKey: "pool-chem-secret" });
  const { claim } = store.issueSignedProof({
    proofId: "chem-proof-1",
    achievementId: "arcade_debut",
    appId: "pool-chemistry",
    sourceApp: "pool-chemistry",
    playerId: VALID_ID_A,
    issuedAt: 1000,
    expiresAt: 10000,
  });
  assert.equal(verifyAchievementClaim(claim, store, { nowMs: 2000 }).valid, true);
  assert.throws(() => store.addProof({ proofId: "p-enc", achievementId: "arcade_debut", appId: "super%252Dbackroom%252Dpool" }), /pool_has_no_score/);

  const clock = timeline(1000);
  const mgr = createBubbleManager({ clock });
  assert.equal(mgr.flauntAchievement({ senderId: VALID_ID_A, achievementId: "arcade_debut", appId: "pool-chemistry", proofId: "carpool-1" }).ok, true);
  assert.equal(mgr.flauntAchievement({ senderId: VALID_ID_A, achievementId: "arcade_debut", appId: "p\u200bool" }).reason, "pool_has_no_score");
  assert.equal(mgr.flauntAchievement({ senderId: VALID_ID_A, achievementId: "arcade_debut", sourceApp: "backroomPool" }).reason, "pool_has_no_score");

  const chemAppearance = resolveAvatarAppearance({
    id: VALID_ID_A,
    activeAchievement: { id: "arcade_debut", title: "Carpool Champ", appId: "pool-chemistry", proofId: "whirlpool-1" },
  });
  assert.equal(chemAppearance.activeAchievement?.id, "arcade_debut");
  const obfAppearance = resolveAvatarAppearance({
    id: VALID_ID_A,
    activeAchievement: { id: "arcade_debut", title: "Quarter Up", appId: "super%252Dbackroom%252Dpool", proofId: "prf-ok" },
  });
  assert.equal(obfAppearance.activeAchievement, null);
});

test("oracle (Wave 2 F2): all 8 tainted pool fields are blocked consistently across sprites-25d, achievements, and bubbles", () => {
  const taintedVectors = [
    ["id", "pool_champ"],
    ["achievementId", "pool_champ"],
    ["proofId", "super-backroom-pool"],
    ["runId", "backroomPool-run"],
    ["worldProof", "super-backroom-pool"],
    ["appId", "super-backroom-pool"],
    ["sourceApp", "backroom-pool"],
    ["title", "Backroom Pool King"],
  ];

  // Baseline valid proof/claim for testing tainted claim overrides and tainted stored proofs
  const cleanStore = createProofStore({ secretKey: "clean-secret" });
  const { claim: cleanClaim } = cleanStore.issueSignedProof({
    proofId: "prf-clean-f2",
    achievementId: "arcade_champion",
    playerId: VALID_ID_A,
    runId: "run-clean-f2",
    worldProof: "wp-clean-f2",
    issuedAt: 1000,
    expiresAt: 10000,
  });

  // Ensure bubbles rate limit never masks pool rejections by creating a fresh manager per vector
  for (const [field, value] of taintedVectors) {
    // 1. resolveAvatarAppearance
    const achObj = {
      id: "arcade_champion",
      achievementId: "arcade_champion",
      title: "Arcade Champion",
      proofId: "prf-1",
      runId: "run-1",
      worldProof: "wp-1",
      appId: "rally",
      sourceApp: "rally",
      [field]: value,
    };
    const appRes = resolveAvatarAppearance({ id: VALID_ID_A, activeAchievement: achObj }, null);
    assert.equal(appRes.activeAchievement, null, `resolveAvatarAppearance must reject ${field}=${value}`);

    // 2. drawAchievementBadge
    const badgeCtx = recorder();
    const badgeRes = drawAchievementBadge(
      badgeCtx.c,
      { id: VALID_ID_A, activeAchievement: achObj },
      50,
      50,
    );
    badgeCtx.balanced();
    assert.equal(badgeRes, null, `drawAchievementBadge must reject ${field}=${value}`);

    // 3. flauntAchievement
    const mgr = createBubbleManager({ clock: timeline(1000) });
    const flauntRes = mgr.flauntAchievement({
      senderId: VALID_ID_A,
      id: "msg-clean",
      achievementId: "arcade_champion",
      title: "Arcade Champion",
      proofId: "prf-1",
      runId: "run-1",
      worldProof: "wp-1",
      appId: "rally",
      sourceApp: "rally",
      [field]: value,
    });
    assert.equal(flauntRes.ok, false, `flauntAchievement must reject ${field}=${value}`);
    assert.equal(flauntRes.reason, "pool_has_no_score", `flauntAchievement reason for ${field}=${value}`);

    // 4. signAchievementProof
    assert.throws(
      () =>
        signAchievementProof({
          id: "clean-id",
          achievementId: "arcade_champion",
          playerId: VALID_ID_A,
          title: "Arcade Champion",
          proofId: "prf-sign-1",
          runId: "run-1",
          worldProof: "wp-1",
          appId: "rally",
          sourceApp: "rally",
          [field]: value,
        }),
      /pool_has_no_score/,
      `signAchievementProof must reject ${field}=${value}`,
    );

    // 5. createProofStore.addProof
    const addStore = createProofStore();
    assert.throws(
      () =>
        addStore.addProof({
          id: "clean-id",
          achievementId: "arcade_champion",
          playerId: VALID_ID_A,
          title: "Arcade Champion",
          proofId: "prf-add-1",
          runId: "run-1",
          worldProof: "wp-1",
          appId: "rally",
          sourceApp: "rally",
          [field]: value,
        }),
      /pool_has_no_score/,
      `addProof must reject ${field}=${value}`,
    );

    // 6. verifyAchievementClaim (tainted claim)
    const verifyClaimRes = verifyAchievementClaim({ ...cleanClaim, [field]: value }, cleanStore, { nowMs: 2000 });
    assert.equal(verifyClaimRes.valid, false, `verifyAchievementClaim(claim) must reject ${field}=${value}`);
    assert.equal(verifyClaimRes.reason, "pool_has_no_score", `verifyAchievementClaim(claim) reason for ${field}=${value}`);

    // 7. verifyAchievementClaim (tainted proof in raw Map store bypassing addProof)
    const rawMap = new Map();
    const cleanProof = cleanStore.getProof("prf-clean-f2");
    rawMap.set("prf-clean-f2", { ...cleanProof, [field]: value });
    const verifyProofRes = verifyAchievementClaim(cleanClaim, rawMap, { secretKey: "clean-secret", nowMs: 2000 });
    assert.equal(verifyProofRes.valid, false, `verifyAchievementClaim(proof) must reject ${field}=${value}`);
    assert.equal(verifyProofRes.reason, "pool_has_no_score", `verifyAchievementClaim(proof) reason for ${field}=${value}`);
  }

  // Nested object element inside proof.achievements array is also rejected
  assert.throws(
    () => createProofStore().addProof({ proofId: "prf-nested", achievementId: "arcade_champion", achievements: [{ title: "Backroom Pool King" }] }),
    /pool_has_no_score/,
  );

  // Benign appIds and substrings stay allowed across all entry points
  for (const benignApp of ["pool-chemistry", "carpool", "whirlpool"]) {
    const achBenign = {
      id: "arcade_champion",
      achievementId: "arcade_champion",
      title: "Poolside Carpool Winner",
      proofId: "whirlpool-1",
      runId: "threadpool_master",
      worldProof: "spool-1",
      appId: benignApp,
      sourceApp: benignApp,
    };
    assert.equal(resolveAvatarAppearance({ id: VALID_ID_A, activeAchievement: achBenign }, null).activeAchievement?.id, "arcade_champion");
    const ctx = recorder();
    const badge = drawAchievementBadge(ctx.c, { id: VALID_ID_A, activeAchievement: achBenign }, 50, 50);
    ctx.balanced();
    assert.ok(badge, `drawAchievementBadge should allow ${benignApp}`);
    const mgr = createBubbleManager({ clock: timeline(1000) });
    assert.equal(mgr.flauntAchievement({ senderId: VALID_ID_A, ...achBenign }).ok, true, `flauntAchievement should allow ${benignApp}`);
    const st = createProofStore({ secretKey: "benign-secret" });
    const signed = st.issueSignedProof({ ...achBenign, playerId: VALID_ID_A, issuedAt: 1000, expiresAt: 10000 });
    assert.equal(verifyAchievementClaim(signed.claim, st, { nowMs: 2000 }).valid, true, `verifyAchievementClaim should allow ${benignApp}`);
  }
});

test("Pool exclusion F1 & F2 oracle • rejects Array-with-tainted-properties and snapshots mutating getters strictly once across all 6 entry points", () => {
  const cleanStore = createProofStore({ secretKey: "f12-secret" });
  const { proof: baseProof, claim: baseClaim } = cleanStore.issueSignedProof({
    achievementId: "arcade_champion",
    playerId: VALID_ID_A,
    proofId: "prf-clean-f12",
    runId: "run-clean-f12",
    worldProof: "wp-clean-f12",
    issuedAt: 1000,
    expiresAt: 10000,
  });

  // F1: Array objects carrying tainted pool properties (own and prototype-inherited)
  const arrAch = Object.assign([], {
    id: "arcade_champion",
    achievementId: "arcade_champion",
    proofId: "prf-clean-1",
    runId: "backroomPool-run",
    worldProof: "wp-clean-1",
    appId: "super-backroom-pool",
    sourceApp: "rally",
    title: "Backroom Pool King",
    playerId: VALID_ID_A,
    issuedAt: 1000,
  });
  assert.equal(isPoolAchievementTainted(arrAch), true);
  assert.equal(resolveAvatarAppearance({ id: VALID_ID_A, activeAchievement: arrAch }, null).activeAchievement, null);
  const f1Ctx = recorder();
  assert.equal(drawAchievementBadge(f1Ctx.c, { id: VALID_ID_A, activeAchievement: arrAch }, 50, 50), null);
  f1Ctx.balanced();
  assert.throws(() => signAchievementProof(arrAch), /pool_has_no_score/);
  assert.throws(() => createProofStore().addProof(arrAch), /pool_has_no_score/);
  assert.throws(() => signAchievementProof([]), TypeError);
  assert.throws(() => createProofStore().addProof([]), TypeError);

  const arrProof = Object.assign([], { ...baseProof, title: "Backroom Pool King", appId: "super-backroom-pool" });
  const arrMap = new Map([["prf-clean-f12", arrProof]]);
  const arrProofRes = verifyAchievementClaim(baseClaim, arrMap, { secretKey: "f12-secret", nowMs: 2000 });
  assert.equal(arrProofRes.valid, false);
  assert.equal(arrProofRes.reason, "pool_has_no_score");

  const arrClaim = Object.assign([], { ...baseClaim, title: "Backroom Pool King" });
  const arrClaimRes = verifyAchievementClaim(arrClaim, cleanStore, { nowMs: 2000 });
  assert.equal(arrClaimRes.valid, false);
  assert.equal(arrClaimRes.reason, "pool_has_no_score");

  const nestedArrMap = new Map([["prf-clean-f12", { ...baseProof, achievements: ["arcade_champion", arrAch] }]]);
  const nestedArrRes = verifyAchievementClaim(baseClaim, nestedArrMap, { secretKey: "f12-secret", nowMs: 2000 });
  assert.equal(nestedArrRes.valid, false);
  assert.equal(nestedArrRes.reason, "pool_has_no_score");

  const cleanNestedArrMap = new Map([["prf-clean-f12", { ...baseProof, achievements: ["arcade_champion", []] }]]);
  assert.equal(verifyAchievementClaim(baseClaim, cleanNestedArrMap, { secretKey: "f12-secret", nowMs: 2000 }).valid, false);
  assert.throws(() => createProofStore().addProof({ proofId: "prf-arr-elem", achievementId: "arcade_champion", achievements: [arrAch] }), /pool_has_no_score/);
  assert.throws(() => createProofStore().addProof({ proofId: "prf-clean-arr-elem", achievementId: "arcade_champion", achievements: [[]] }), TypeError);

  const arrProtoTainted = Object.setPrototypeOf([], Object.assign(Object.create(Array.prototype), { title: "Backroom Pool King" }));
  Object.assign(arrProtoTainted, {
    senderId: VALID_ID_A,
    achievementId: "arcade_champion",
    proofId: "prf-clean-1",
    runId: "run-1",
    worldProof: "wp-1",
    appId: "rally",
    sourceApp: "rally",
  });
  const f1Mgr = createBubbleManager({ clock: timeline(1000) });
  const arrFlauntRes = f1Mgr.flauntAchievement(arrProtoTainted);
  assert.equal(arrFlauntRes.ok, false);
  assert.equal(arrFlauntRes.reason, "pool_has_no_score");
  const cleanArrFlaunt = f1Mgr.flauntAchievement(Object.assign([], { senderId: VALID_ID_A, achievementId: "arcade_champion", title: "Clean" }));
  assert.equal(cleanArrFlaunt.ok, false);

  // Preserve invalid_proof_id precedence on plain objects and proto-inherited title precedence.
  const badProofRes = f1Mgr.flauntAchievement({
    senderId: VALID_ID_A,
    achievementId: "arcade_champion",
    proofId: "pool-1\u202e",
    title: "Arcade Champion",
  });
  assert.equal(badProofRes.ok, false);
  assert.equal(badProofRes.reason, "invalid_proof_id");

  const protoTaintedWithBadProof = Object.create({ title: "Backroom Pool King" });
  Object.assign(protoTaintedWithBadProof, {
    senderId: VALID_ID_A,
    achievementId: "arcade_champion",
    proofId: "pool-1\u202e",
  });
  const protoPrecedenceRes = f1Mgr.flauntAchievement(protoTaintedWithBadProof);
  assert.equal(protoPrecedenceRes.ok, false);
  assert.equal(protoPrecedenceRes.reason, "pool_has_no_score");

  // F2: Mutating getters flipping clean -> tainted after read 1 must be read strictly ONCE across all 6 entry points.
  const makeFlip = (obj, prop, cleanVal, taintedVal) => {
    let reads = 0;
    Object.defineProperty(obj, prop, {
      enumerable: true,
      configurable: true,
      get() {
        reads++;
        return reads === 1 ? cleanVal : taintedVal;
      },
    });
    return () => reads;
  };

  // 1. resolveAvatarAppearance (title)
  const rObj = { id: "arcade_champion", achievementId: "arcade_champion", proofId: "prf-1", runId: "run-1", worldProof: "wp-1", appId: "rally", sourceApp: "rally" };
  const rReads = makeFlip(rObj, "title", "Arcade Champion", "Backroom Pool King");
  const rRes = resolveAvatarAppearance({ id: VALID_ID_A, activeAchievement: rObj }, null);
  assert.equal(rReads(), 1, "resolveAvatarAppearance must read title strictly once");
  assert.equal(rRes.activeAchievement?.title, "Arcade Champion");

  // 2. drawAchievementBadge (title)
  const dObj = { id: "arcade_champion", achievementId: "arcade_champion", proofId: "prf-1", runId: "run-1", worldProof: "wp-1", appId: "rally", sourceApp: "rally" };
  const dReads = makeFlip(dObj, "title", "Arcade Champion", "Backroom Pool King");
  const dCtx = recorder();
  const dRes = drawAchievementBadge(dCtx.c, { id: VALID_ID_A, activeAchievement: dObj }, 50, 50);
  dCtx.balanced();
  assert.equal(dReads(), 1, "drawAchievementBadge must read title strictly once");
  assert.equal(dRes?.title, "Arcade Champion");

  // 3. flauntAchievement (title & achievementId)
  const flObj = { senderId: VALID_ID_A, proofId: "prf-1", runId: "run-1", worldProof: "wp-1", appId: "rally", sourceApp: "rally" };
  const flTitleReads = makeFlip(flObj, "title", "Arcade Champion", "Backroom Pool King");
  const flAchReads = makeFlip(flObj, "achievementId", "arcade_champion", "pool_champ");
  const flMgr = createBubbleManager({ clock: timeline(1000) });
  const flRes = flMgr.flauntAchievement(flObj);
  assert.equal(flTitleReads(), 1, "flauntAchievement must read title strictly once");
  assert.equal(flAchReads(), 1, "flauntAchievement must read achievementId strictly once");
  assert.equal(flRes.ok, true);
  assert.equal(flRes.bubble.title, "Arcade Champion");
  assert.equal(flRes.bubble.achievementId, "arcade_champion");
  assert.doesNotMatch(flRes.bubble.text, /pool/i);

  // 4. signAchievementProof (runId)
  const sObj = { achievementId: "arcade_champion", playerId: VALID_ID_A, issuedAt: 1000, worldProof: "wp-1", appId: "rally", sourceApp: "rally" };
  const sReads = makeFlip(sObj, "runId", "run-clean", "backroomPool-run");
  const sRes = signAchievementProof(sObj);
  assert.equal(sReads(), 1, "signAchievementProof must read runId strictly once");
  assert.equal(sRes.proof.runId, "run-clean");
  assert.equal(sRes.proof.proofId, "run-clean");

  // 5. createProofStore.addProof (runId + nested achievement object title)
  const nestedObj = { achievementId: "arcade_champion" };
  const nestedReads = makeFlip(nestedObj, "title", "Arcade Champion", "Backroom Pool King");
  const aObj = { achievementId: "arcade_champion", playerId: VALID_ID_A, issuedAt: 1000, worldProof: "wp-1", appId: "rally", sourceApp: "rally", achievements: ["arcade_champion", nestedObj] };
  const aReads = makeFlip(aObj, "runId", "run-clean-store", "backroomPool-run");
  const aStore = createProofStore();
  const stored = aStore.addProof(aObj);
  assert.equal(aReads(), 1, "addProof must read runId strictly once");
  assert.equal(nestedReads(), 1, "addProof must read nested achievement title strictly once");
  assert.equal(stored.runId, "run-clean-store");
  assert.equal(stored.proofId, "run-clean-store");
  assert.equal(stored.achievements[1].title, "Arcade Champion");

  // 6. verifyAchievementClaim (proof.proofId & claim.achievementId)
  const vProof = { ...baseProof };
  const vpReads = makeFlip(vProof, "proofId", "prf-clean-f12", "super-backroom-pool");
  const vClaim = { ...baseClaim };
  const vcReads = makeFlip(vClaim, "achievementId", "arcade_champion", "pool_champ");
  const vRes = verifyAchievementClaim(vClaim, new Map([["prf-clean-f12", vProof]]), { secretKey: "f12-secret", nowMs: 2000 });
  assert.equal(vpReads(), 1, "verifyAchievementClaim must read proof.proofId strictly once");
  assert.equal(vcReads(), 1, "verifyAchievementClaim must read claim.achievementId strictly once");
  assert.equal(vRes.valid, true);
  assert.equal(vRes.proofId, "prf-clean-f12");
  assert.equal(vRes.badge.id, "arcade_champion");
});

test("Round 4 regression oracle • addProof blocks JSON __proto__ prototype swaps/erasure and entry points perform single reads on senderId, activeAchievement, and proof.achievements[0]", () => {
  // C1 / R3-F1: Top-level JSON __proto__ object payload must not swap prototype or store tainted/injected properties
  const protoStore = createProofStore();
  const topSwap = JSON.parse(
    `{"proofId":"prf-swap-1","achievementId":"arcade_champion","playerId":"${VALID_ID_A}","issuedAt":1000,"__proto__":{"title":"Backroom Pool King","appId":"super-backroom-pool","verified":true,"revoked":false,"extraInjected":"YES"}}`
  );
  const storedTop = protoStore.addProof(topSwap);
  assert.equal(Object.getPrototypeOf(storedTop), Object.prototype);
  assert.equal(Object.hasOwn(storedTop, "__proto__"), false);
  assert.equal(storedTop.title, undefined);
  assert.equal(storedTop.appId, undefined);
  assert.equal(storedTop.extraInjected, undefined);
  assert.equal(storedTop.verified, undefined);
  assert.equal(storedTop.revoked, undefined);
  assert.equal(isPoolAchievementTainted(storedTop), false);
  assert.equal(protoStore.getProof("prf-swap-1").title, undefined);

  // Top-level JSON __proto__: null must preserve Object.prototype
  const nullSwap = JSON.parse(
    `{"proofId":"prf-null-1","achievementId":"arcade_champion","playerId":"${VALID_ID_A}","issuedAt":1000,"__proto__":null}`
  );
  const storedNull = protoStore.addProof(nullSwap);
  assert.equal(Object.getPrototypeOf(storedNull), Object.prototype);
  assert.equal(Object.hasOwn(storedNull, "__proto__"), false);
  assert.equal(typeof storedNull.hasOwnProperty, "function");

  // Nested achievements element JSON __proto__ object payload must not swap prototype or store tainted fields
  const nestedSwap = JSON.parse(
    `{"proofId":"prf-swap-nested","achievementId":"arcade_champion","playerId":"${VALID_ID_A}","issuedAt":1000,"achievements":[{"id":"arcade_champion","__proto__":{"title":"Backroom Pool King","appId":"super-backroom-pool"}}]}`
  );
  const storedNested = protoStore.addProof(nestedSwap);
  const elem = storedNested.achievements[0];
  assert.equal(Object.getPrototypeOf(elem), Object.prototype);
  assert.equal(Object.hasOwn(elem, "__proto__"), false);
  assert.equal(elem.title, undefined);
  assert.equal(elem.appId, undefined);
  assert.equal(isPoolAchievementTainted(elem), false);

  // Global Object.prototype remains unpolluted
  assert.equal(({}).extraInjected, undefined);
  assert.equal(({}).appId, undefined);

  // Single-read: flauntAchievement reads msg.senderId strictly once
  let senderReads = 0;
  const senderMsg = {
    achievementId: "arcade_champion",
    title: "Arcade Champion",
    proofId: "prf-clean-sender",
  };
  Object.defineProperty(senderMsg, "senderId", {
    enumerable: true,
    configurable: true,
    get() {
      senderReads++;
      return senderReads === 1 ? VALID_ID_A : "SPOOFED\u202e<script>";
    },
  });
  const senderMgr = createBubbleManager({ clock: timeline(1000) });
  const senderRes = senderMgr.flauntAchievement(senderMsg);
  assert.equal(senderRes.ok, true);
  assert.equal(senderReads, 1, "flauntAchievement must read msg.senderId strictly once");
  assert.equal(senderRes.bubble.senderId, VALID_ID_A);
  assert.equal(senderMgr.getActiveBubbles(VALID_ID_A).length, 1);
  assert.equal(senderMgr.getActiveBubbles("SPOOFED\u202e<script>").length, 0);

  // Single-read: drawAchievementBadge reads avatarState.activeAchievement strictly once
  let activeReads = 0;
  const firstAch = { id: "arcade_champion", title: "First Clean Title", badgeGlyph: "🏆", badgeColor: "#ffcc58" };
  const secondAch = { id: "arcade_debut", title: "Second Flipped Title", badgeGlyph: "★", badgeColor: "#58c6f7" };
  const avatarState = { id: VALID_ID_A, scaleClass: "medium", z: 0 };
  Object.defineProperty(avatarState, "activeAchievement", {
    enumerable: true,
    configurable: true,
    get() {
      activeReads++;
      return activeReads === 1 ? firstAch : secondAch;
    },
  });
  const badgeCtx = recorder();
  const drawn = drawAchievementBadge(badgeCtx.c, avatarState, 50, 50, { showTitle: true });
  badgeCtx.balanced();
  assert.equal(activeReads, 1, "drawAchievementBadge must read avatarState.activeAchievement strictly once");
  assert.equal(drawn?.title, "First Clean Title");

  // Single-read (N1): verifyAchievementClaim reads proof.achievements[0] strictly once
  const n1Store = createProofStore({ secretKey: "n1-secret" });
  const { proof: n1BaseProof, claim: n1BaseClaim } = n1Store.issueSignedProof({
    achievementId: "arcade_champion",
    playerId: VALID_ID_A,
    proofId: "prf-n1",
    runId: "run-n1",
    issuedAt: 1000,
    expiresAt: 10000,
  });
  let elemReadsFlipToMatch = 0;
  const achFlipToMatch = [];
  Object.defineProperty(achFlipToMatch, 0, {
    enumerable: true,
    configurable: true,
    get() {
      elemReadsFlipToMatch++;
      return elemReadsFlipToMatch === 1 ? "other_achievement" : "arcade_champion";
    },
  });
  const n1ProofMismatch = { ...n1BaseProof, achievementId: "arcade_debut", achievements: achFlipToMatch };
  const n1MismatchRes = verifyAchievementClaim(n1BaseClaim, new Map([["prf-n1", n1ProofMismatch]]), {
    secretKey: "n1-secret",
    nowMs: 2000,
  });
  assert.equal(elemReadsFlipToMatch, 1, "verifyAchievementClaim must read proof.achievements[0] strictly once");
  assert.equal(n1MismatchRes.valid, false);
  assert.equal(n1MismatchRes.reason, "achievement_mismatch");

  let elemReadsFlipAway = 0;
  const achFlipAway = [];
  Object.defineProperty(achFlipAway, 0, {
    enumerable: true,
    configurable: true,
    get() {
      elemReadsFlipAway++;
      return elemReadsFlipAway === 1 ? "arcade_champion" : "other_achievement";
    },
  });
  const n1ProofMatch = { ...n1BaseProof, achievementId: undefined, achievements: achFlipAway };
  const n1MatchRes = verifyAchievementClaim(n1BaseClaim, new Map([["prf-n1", n1ProofMatch]]), {
    secretKey: "n1-secret",
    nowMs: 2000,
  });
  assert.equal(elemReadsFlipAway, 1, "verifyAchievementClaim must read proof.achievements[0] strictly once on match");
  assert.equal(n1MatchRes.valid, true);
  assert.equal(n1MatchRes.badge.id, "arcade_champion");
});

test("oracle (#28182): pool decoder parity across queues, league, and sprites-25d; single-read TOCTOU guards; addProof inherited status", () => {
  // 1. Cross-module isPoolAppId parity across obfuscated and benign vectors.
  const parityVectors = [
    "pool",
    "POOL",
    "super-backroom-pool",
    "backroom-pool",
    "super-pool",
    "pool-table",
    "backroom-pool-table",
    "super-pool-table",
    "super-backroom-pool-table",
    "backroomPool",
    "poolTable",
    "superBackroomPool",
    "pool_table",
    "super.pool.table",
    "super:backroom:pool",
    "super.backroom/pool",
    "super_backroom\\pool",
    "super\u200bbackroom\u00adpool",
    "super\u200cbackroom\u200dpool\u200btable",
    "super%252Dbackroom%252Dpool",
    "%252525252525252570%25252525252525256f%25252525252525256f%25252525252525256c",
    "bad%ZZ",
    "pool\ud800",
    "safe\ud800",
    "100% Bricks",
    "p\u200bool",
    "p\u17b4ool",
    "p\u17b5ool",
    "ｐｏｏｌ",
    "ｓｕｐｅｒ－ｐｏｏｌ",
    "p\u2212o\u2212o\u2212l",
    "pool\u3002table",
    "pool\uff61table",
    "pool:table",
    "pool\u2013table",
    "pool\u2043table",
    "pool-chemistry",
    "carpool",
    "whirlpool",
    "threadpool",
    "pool-physics",
    "poolside-sim",
    "bricks",
    "rally",
    "pool-tournament-not-backroom",
    "",
    "   ",
    "super-pool-party",
    "arcade-pool-sim",
    "p\u0000ool",
    "p\u034fool",
    "p\u061cool",
    "p\u115fool",
    "p\u1160ol",
    "p\u2800ool",
    "p\u3164ool",
    "p\ufeffool",
    "p\uffa0ool",
    "po\u0301ol",
    "p%6f%6fl",
    "p%256f%256fl",
    "pool%20table",
    "super%2Fbackroom%2Fpool",
    "super%5Cpool",
    "super%3Apool",
    "super%2Dpool",
    "super%5Fpool",
    "super%2Epool",
    "POOL\tTABLE",
    "POOL\nTABLE",
    "backroom--pool",
    "---pool---",
    "super..backroom..pool",
    "pool\u2014table",
    "pool\u2010table",
    "pool\u2011table",
    "pool\u2012table",
    "pool\u2015table",
    "p%25256f%25256fl",
    "pool\u00a0table",
    "super\u200epool",
  ];
  assert.ok(parityVectors.length >= 79, `expected >=79 vectors, got ${parityVectors.length}`);
  for (const v of parityVectors) {
    const q = queueIsPoolAppId(v);
    const l = leagueIsPoolExcluded(v);
    const s = isPoolAppId(v);
    assert.equal(q, l, `queues vs league diverged on ${JSON.stringify(v)}`);
    assert.equal(s, l, `sprites-25d vs league diverged on ${JSON.stringify(v)}`);
  }
  assert.equal(isPoolReference("100% Clear"), false, "free-form titles with literal % must stay allowed");
  assert.equal(isPoolReference("p\u2212o\u2212o\u2212l"), true, "unicode minus separator must be caught in isPoolReference");

  // 2. verifyAchievementClaim reads proof.expiresAt strictly once.
  const expStore = createProofStore({ secretKey: "exp-secret" });
  const { proof: baseExpProof, claim: expClaim } = expStore.issueSignedProof({
    achievementId: "arcade_champion",
    playerId: VALID_ID_A,
    proofId: "prf-exp",
    runId: "run-exp",
    issuedAt: 1000,
    expiresAt: 10000,
  });
  let expiresReads = 0;
  const flippingExpProof = { ...baseExpProof };
  Object.defineProperty(flippingExpProof, "expiresAt", {
    enumerable: true,
    configurable: true,
    get() {
      expiresReads++;
      return expiresReads === 1 ? 10000 : 500;
    },
  });
  const expRes = verifyAchievementClaim(expClaim, new Map([["prf-exp", flippingExpProof]]), {
    secretKey: "exp-secret",
    nowMs: 2000,
  });
  assert.equal(expiresReads, 1, "verifyAchievementClaim must read proof.expiresAt strictly once");
  assert.equal(expRes.valid, true);

  // 3. postChat and sendSticker read msg.senderId strictly once.
  const mgr = createBubbleManager({ clock: timeline(1000) });
  let chatSenderReads = 0;
  const chatMsg = { text: "hello" };
  Object.defineProperty(chatMsg, "senderId", {
    enumerable: true,
    configurable: true,
    get() {
      chatSenderReads++;
      return chatSenderReads === 1 ? VALID_ID_A : VALID_ID_B;
    },
  });
  const chatRes = mgr.postChat(chatMsg);
  assert.equal(chatSenderReads, 1, "postChat must read msg.senderId strictly once");
  assert.equal(chatRes.ok, true);
  assert.equal(chatRes.bubble.senderId, VALID_ID_A);

  let stickerSenderReads = 0;
  const stickerMsg = { stickerId: "heart", targetId: VALID_ID_B, targetName: "Dawn" };
  Object.defineProperty(stickerMsg, "senderId", {
    enumerable: true,
    configurable: true,
    get() {
      stickerSenderReads++;
      return stickerSenderReads === 1 ? VALID_ID_A : VALID_ID_B;
    },
  });
  const stickerRes = mgr.sendSticker(stickerMsg);
  assert.equal(stickerSenderReads, 1, "sendSticker must read msg.senderId strictly once");
  assert.equal(stickerRes.ok, true);
  assert.equal(stickerRes.bubble.senderId, VALID_ID_A);

  // 4. addProof fails closed on proto-inherited revoked/verified and never promotes inherited verified: true.
  const revStore = createProofStore({ secretKey: "rev-secret" });
  const { proof: cleanRevProof, claim: revClaim } = signAchievementProof(
    {
      achievementId: "arcade_champion",
      playerId: VALID_ID_A,
      proofId: "prf-proto-rev",
      runId: "run-proto-rev",
      issuedAt: 1000,
      expiresAt: 10000,
    },
    "rev-secret",
  );
  const { revoked: _omitRev, ...revProofBase } = cleanRevProof;
  const protoRevoked = Object.assign(Object.create({ revoked: true }), revProofBase);
  const storedRevoked = revStore.addProof(protoRevoked);
  assert.equal(storedRevoked.revoked, true);
  assert.equal(Object.hasOwn(storedRevoked, "revoked"), true);
  assert.equal(verifyAchievementClaim(revClaim, revStore, { nowMs: 2000 }).reason, "proof_revoked");

  const { proof: cleanUnvProof, claim: unvClaim } = signAchievementProof(
    {
      achievementId: "arcade_champion",
      playerId: VALID_ID_A,
      proofId: "prf-proto-unv",
      runId: "run-proto-unv",
      issuedAt: 1000,
      expiresAt: 10000,
    },
    "rev-secret",
  );
  const { verified: _omitVer, ...unvProofBase } = cleanUnvProof;
  const protoUnverified = Object.assign(Object.create({ verified: false }), unvProofBase);
  const storedUnverified = revStore.addProof(protoUnverified);
  assert.equal(storedUnverified.verified, false);
  assert.equal(Object.hasOwn(storedUnverified, "verified"), true);
  assert.equal(verifyAchievementClaim(unvClaim, revStore, { nowMs: 2000 }).reason, "unverified_proof");

  const protoVerified = Object.assign(Object.create({ verified: true }), {
    ...unvProofBase,
    proofId: "prf-proto-trust",
  });
  const storedNoPromo = revStore.addProof(protoVerified);
  assert.equal(Object.hasOwn(storedNoPromo, "verified"), false, "proto-inherited verified: true must not be promoted");

  let ownRevReads = 0;
  let ownVerReads = 0;
  const getterRec = { proofId: "prf-own-status", achievementId: "arcade_debut", playerId: VALID_ID_A };
  Object.defineProperty(getterRec, "revoked", {
    enumerable: true,
    configurable: true,
    get() {
      ownRevReads++;
      return ownRevReads > 1;
    },
  });
  Object.defineProperty(getterRec, "verified", {
    enumerable: true,
    configurable: true,
    get() {
      ownVerReads++;
      return ownVerReads === 1;
    },
  });
  const storedGetter = revStore.addProof(getterRec);
  assert.equal(ownRevReads, 1, "addProof must read record.revoked strictly once");
  assert.equal(ownVerReads, 1, "addProof must read record.verified strictly once");
  assert.equal(storedGetter.revoked, false);
  assert.equal(storedGetter.verified, true);

  // 5. drawAchievementBadge reads avatarState.id strictly once.
  const out = recorder();
  let actorIdReads = 0;
  const avatarState = { activeAchievement: expRes.badge };
  Object.defineProperty(avatarState, "id", {
    enumerable: true,
    configurable: true,
    get() {
      actorIdReads++;
      return actorIdReads === 1 ? VALID_ID_A : VALID_ID_B;
    },
  });
  const drawn = drawAchievementBadge(out.c, avatarState, 100, 120, {
    mutedIds: new Set([VALID_ID_C]),
    blockedIds: new Set([VALID_ID_B]),
  });
  assert.equal(actorIdReads, 1, "drawAchievementBadge must read avatarState.id strictly once");
  assert.ok(drawn, "badge should render for unmuted/unblocked single-read actorId");
});

