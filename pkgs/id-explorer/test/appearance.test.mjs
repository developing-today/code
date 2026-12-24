import test from "node:test";
import assert from "node:assert/strict";
import { defaults, fonts, normalizeAppearance, palette, themes } from "../community/appearance.mjs";

test("appearance preferences are bounded, independent and safe to apply",()=>{
  for (const bad of [false, null, {}, 5, ["paper"], {
    theme:"unknown", body:"__proto__", title:"constructor", code:"url(file:x)",
    size:"20", titleScale:Infinity, codeScale:NaN,
  }]) assert.deepEqual(normalizeAppearance(bad),defaults);
  const saved = normalizeAppearance({
    theme:"mech", body:"theme", title:"system", code:"terminal",
    size:24.5, titleScale:15, codeScale:183, hidden:"not persisted",
  });
  assert.deepEqual(saved,{
    theme:"mech", body:"theme", title:"system", code:"terminal",
    size:24, titleScale:80, codeScale:160,
  });
  assert.deepEqual(normalizeAppearance(saved),saved);
  for (const face of Object.keys(fonts)) {
    for (const role of ["body","title","code"]) {
      assert.equal(normalizeAppearance({[role]:face})[role],face);
    }
  }
});

test("device mode resolves to a light or dark palette, original ID themes stay black",()=>{
  assert.equal(palette("auto",false).light,true);
  assert.equal(palette("auto",true).light,false);
  assert.equal(palette("unknown",false).id,"app");
  assert.equal(new Set(themes.map(t=>t.id)).size,themes.length);
  for (const id of ["oled","sneak","arch","mech"]) {
    const theme = palette(id,false);
    assert.equal(theme.terminal,true);
    assert.equal(theme.colors.bg,"#000000");
  }
  const original = palette("oled",true).colors;
  assert.equal(new Set([original.accent,original.link,original.warm]).size,3);
});

function luminance(hex) {
  assert.match(hex,/^#[0-9a-f]{6}$/i);
  const [r,g,b] = hex.slice(1).match(/../g).map(part=>{
    const channel = Number.parseInt(part,16)/255;
    return channel<=0.04045 ? channel/12.92 : ((channel+0.055)/1.055)**2.4;
  });
  return 0.2126*r+0.7152*g+0.0722*b;
}

test("all theme text and solid actions have at least 4.5 to 1 contrast",()=>{
  for (const theme of themes) {
    const check = (front,back)=>{
      const a=luminance(theme.colors[front]), b=luminance(theme.colors[back]);
      const ratio=(Math.max(a,b)+0.05)/(Math.min(a,b)+0.05);
      assert.ok(ratio>=4.5,theme.id+" "+front+" on "+back+" = "+ratio);
    };
    for (const bg of ["bg","panel","raised"]) {
      for (const fg of ["text","muted","accent","link","danger","warm"]) check(fg,bg);
    }
    check("on-accent","accent");
  }
});
