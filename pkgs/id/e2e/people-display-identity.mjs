// Mirrors shipped Explorer presentation behavior with synthetic account IDs.
import assert from "node:assert/strict";
import { decodePortrait, encodePortrait, portraitFor } from "../../id-explorer/community/portraits.mjs";
import { colorCSS, defaultAlias, displayName, drawAvatar, personID, pickedColor, shortID, trueColor } from "../../id-explorer/player/club/identity.mjs";

const generated = Array.from({ length: 8 }, (_, n) => defaultAlias(n).split(" ")[0]);
assert.deepEqual(generated, ["Sprout", "Comet", "Otter", "Finch", "Dawn", "Ember", "Moth", "Clover"]);
assert.equal(defaultAlias(82), "Otter 82");
assert.equal(defaultAlias(82 + 10_000), "Comet 82");
assert.equal(defaultAlias(82 + 63 * 10_000), "Spring 82");
assert.equal(defaultAlias(82 + 64 * 10_000), "Sprout 82");
const expanded = Array.from({ length: 64 }, (_, n) => defaultAlias(82 + (n + 1) * 10_000));
assert.equal(new Set(expanded).size, 64);
assert(expanded.every(label => label.endsWith(" 82")));

const a = "u-" + "1".repeat(58) + "000052";
const b = "u-" + "2".repeat(58) + "000052";
assert(personID(a) && personID(b));
assert.notEqual(a, b);
assert.notEqual(shortID(a), shortID(b));
assert.equal(trueColor(a), 82);
assert.equal(trueColor(b), trueColor(a));
assert.equal(displayName(a, "", ""), displayName(b, "", ""));
assert.equal(displayName(a, "Fern", ""), "Fern");
assert.equal(displayName(a, "Fern", "Pip"), "Pip");

assert.equal(pickedColor(a, 241, false), 241);
assert.equal(pickedColor(a, 241, true), 82);
assert.notEqual(colorCSS(82, "soft"), colorCSS(82, "bold"));
// Exercise the explicit p1 pixel mark against a recording canvas. The same
// visible hue is held fixed; this isolates the geometric cue, not contrast.
function captureLegacyMark(id) {
  const marks = [];
  const canvas = {
    getContext(kind) {
      assert.equal(kind, "2d");
      return { fillRect: (...rectangle) => marks.push(rectangle) };
    },
  };
  const attributes = new Map();
  const classes = new Set();
  const node = {
    style: {},
    classList: { add: key => classes.add(key) },
    setAttribute: (key, value) => attributes.set(key, value),
    replaceChildren: value => assert.equal(value, canvas),
  };
  const prior = globalThis.document;
  globalThis.document = {
    createElement(kind) {
      assert.equal(kind, "canvas");
      return canvas;
    },
  };
  try {
    drawAvatar(node, id, "p1", 82, "standard");
  } finally {
    if (prior === undefined) delete globalThis.document;
    else globalThis.document = prior;
  }
  assert.equal(canvas.width, 9);
  assert.equal(canvas.height, 9);
  assert.equal(attributes.get("aria-hidden"), "true");
  assert(classes.has("id-avatar"));
  assert(marks.length > 0);
  const cells = new Set(marks.map(([x, y]) => `${x},${y}`));
  for (const [x, y, width, height] of marks) {
    assert(width === 1 && height === 1);
    assert(x >= 1 && x <= 7 && y >= 1 && y <= 7);
    assert(cells.has(`${8 - x},${y}`));
  }
  return { marks, color: node.style.backgroundColor };
}

const markA = captureLegacyMark(a);
const markB = captureLegacyMark(b);
assert.equal(markA.color, markB.color);
assert.deepEqual(captureLegacyMark(a), markA);
assert.notDeepEqual(markA.marks, markB.marks);
console.log("ID_AVATAR_NON_COLOR_CUE_OK");

// The current default portrait selector is independent of the old mark.
// Compare descriptors without claiming a browser or cross-device render.
const portraitA = portraitFor(a);
const portraitB = portraitFor(b);
const presetA = encodePortrait(portraitA);
assert.equal(encodePortrait(portraitFor(a)), presetA);
assert.notEqual(encodePortrait(portraitB), presetA);
assert.deepEqual(decodePortrait(presetA), portraitA);
console.log("ID_AVATAR_PORTRAIT_DESCRIPTOR_OK");

console.log("ID_PEOPLE_DISPLAY_IDENTITY_OK");
