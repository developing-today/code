// Phone play: lane pads, readable default-deck buttons, a way out of a failed
// launch, and a skip link that stays hidden without the hosted theme sheet.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const read = path => readFileSync(new URL("../" + path, import.meta.url), "utf8");
const player = read("player/player.mjs");
const css = read("player/player.css");

test("Rhythm Lanes has one touch pad per lane and plays on press", () => {
  assert.match(player, /"rhythm-lanes":\["d","f","j","k"\]/);
  assert.match(player, /b\.onpointerdown = e => \{[^}]*\n?[^}]*input\(key\)/);
  assert.match(player, /if \(lane>=0 && touched\) \{ touched=false; return; \}/, "the click after a press must not play twice");
  assert.match(css, /#keys\.lane-pads \[data-lane\] \{[^}]*min-height: 72px/);
});

test("default deck buttons keep a touch-sized width in the cabinet layout", () => {
  assert.match(css, /body\[data-cabinet="play"\] #controls #keys\.default-deck \.default-deck-key \{[^}]*min-width: 48px/);
});

test("a failed launch offers a retry and a way back", () => {
  const fail = player.slice(player.indexOf("function fail(error)"), player.indexOf("function update(fn"));
  assert.match(fail, /location\.reload\(\)/);
  assert.match(fail, /"\/try\/store\/"/);
  assert.match(fail, /"\/try\/super\/"/);
});

test("pages with offline copies hide the skip link in their own stylesheet", () => {
  for (const path of ["player/player.css", "starter/style.css", "tables/workshop.css", "haven/style.css", "reach/reach.css", "realms/hollow.css"])
    assert.match(read(path), /\.skip-link:not\(:focus\) \{[^}]*translateY\(-200%\)/, path);
});

test("the player icon is a same-origin file its image policy allows", () => {
  const icon = read("player/index.html").match(/rel="icon"[^>]*href="([^"]+)"/s)[1];
  assert.equal(icon, "/try/store/icon.svg");
  assert.match(read("store/icon.svg"), /^<svg/);
});
