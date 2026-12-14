// Mirrors shipped Explorer presentation behavior with synthetic account IDs.
import assert from "node:assert/strict";
import { colorCSS, defaultAlias, displayName, personID, pickedColor, shortID, trueColor } from "../../id-explorer/player/club/identity.mjs";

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
console.log("ID_PEOPLE_DISPLAY_IDENTITY_OK");
