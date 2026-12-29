import assert from "node:assert/strict";
import test from "node:test";
import {
  portraitTraits, portraitV3, portraitFor, portraitColors, encodePortrait, decodePortrait, validPortrait, portraitSVG,
} from "../community/portraits.mjs";

const id="u-"+"a".repeat(64);
const first={base:"Otter",hat:"None",outfit:"Scarf",gear:"None",pose:"Smile",
  effect:"None",background:"Sunburst",palette:"Lagoon"};

test("oracle: frozen v2 slots preserve a saved dolphin wizard independently of later rolls",()=>{
  const wizard={...first,base:"Dolphin",hat:"Wizard"};
  assert.deepEqual(decodePortrait("p2:11000000"),wizard);
  assert.equal(encodePortrait(wizard),"p2:11000000");
  assert.deepEqual(decodePortrait("p2:zfbb779f"),{
    base:"Robot",hat:"Chef",outfit:"Space suit",gear:"Crystal",pose:"Proud",
    effect:"Petals",background:"Arches",palette:"Sunset",
  });
  for (let seed=0; seed<128; seed++) {
    const roll=portraitFor(id,seed);
    const locked=encodePortrait({...roll,base:wizard.base,hat:wizard.hat});
    assert.equal(locked.slice(0,5),"p2:11");
    assert.deepEqual(decodePortrait(locked),{...roll,base:"Dolphin",hat:"Wizard"});
  }
});

test("oracle: only canonical, in-bounds v2 selections decode",()=>{
  for (const invalid of [null,undefined,0,{},["p2:11000000"],"","p1","p3:11000000",
    "p2:0000000","p2:000000000","p2:Z0000000","p2:00000000\n","p2:0000000!",
    "p2:0g000000","p2:00c00000","p2:000c0000","p2:00008000","p2:00000800","p2:000000a0","p2:0000000g"]) {
    assert.equal(validPortrait(invalid),false);
    assert.equal(decodePortrait(invalid),null);
  }
  assert.throws(()=>encodePortrait({...first,base:"unknown"}),RangeError);
});

// Frozen independent arithmetic oracle. Unsigned 32-bit multiplication
// via BigInt allows other clients to reproduce the same profile exactly.
function channel(owner,seed,key) {
  const mask=0xffffffffn;
  let h=2166136261n;
  for (const c of "portrait/2/"+owner+"/"+seed+"/"+key)
    h=((h^BigInt(c.charCodeAt(0)))*16777619n)&mask;
  h=((h^(h>>16n))*0x7feb352dn)&mask;
  h=((h^(h>>15n))*0x846ca68bn)&mask;
  return Number(h^(h>>16n));
}

test("oracle: independent full-ID v2 seed calculation with identical short IDs and true color",()=>{
  const presets=new Set(), accents=new Set();
  for (let i=1; i<=128; i++) {
    const owner="u-"+"a".repeat(8)+i.toString(16).padStart(48,"0")+"00000052";
    const base=portraitFor(owner);
    presets.add(encodePortrait(base));
    const colors=portraitColors(owner,base);
    accents.add(colors[1]);
    assert.match(colors[0],/^hsl\(82,/);
    assert.match(portraitColors(owner,base,271)[0],/^hsl\(271,/);
    for (const seed of [0,1,4294967295]) {
      const traits=portraitFor(owner,seed);
      for(const [key,options] of Object.entries(portraitTraits)) {
        assert.equal(traits[key],options[channel(owner,seed,key)%options.length]);
      }
      assert.deepEqual(decodePortrait(encodePortrait(traits)),traits);
    }
    assert.deepEqual(portraitFor(owner,0),base);
  }
  assert.ok(presets.size>120);
  assert.ok(accents.size>32);
});

test("oracle: each slot changes the vector illustration and only local shapes are emitted",()=>{
  for (const [key,options] of Object.entries(portraitTraits)) {
    const rendered=new Set();
    for (const value of options) {
      const traits={...first,[key]:value};
      const svg=portraitSVG(id,traits);
      assert.doesNotMatch(svg,/NaN|undefined|href|onload|url\(|<script/i);
      assert.ok([...svg.matchAll(/<\/?([a-zA-Z]+)/g)].every(m=>["svg","g","path","ellipse"].includes(m[1])));
      rendered.add(svg);
    }
    assert.equal(rendered.size,options.length,key);
  }
  for(const mode of ["standard","soft","bold"]) {
    for(let h=0;h<360;h++) {
      const colors=portraitColors(id,first,h,mode);
      assert.equal(colors.length,5);
      for(const color of colors) {
        const match=/^hsl\((\d+),(\d+)%,(\d+)%\)$/.exec(color);
        assert.ok(match && +match[1]<360 && +match[2]<=100 && +match[3]<=100);
      }
    }
  }
});

test("oracle: every subset of v2 slots inherits verbatim and new slots come from v3",()=>{
  const wizard=decodePortrait("p2:11000000");
  const fields=Object.keys(wizard);
  for(let mask=0;mask<256;mask++) {
    const keep=fields.filter((_,i)=>mask & (1<<i));
    const fresh=portraitV3(id,mask);
    const inherited=portraitV3(id,mask,wizard,keep);
    const recipe=encodePortrait(inherited);
    assert.equal(recipe.slice(0,3),"p3:");
    assert.deepEqual(decodePortrait(recipe),inherited);
    for(const key of Object.keys(fresh))
      assert.equal(inherited[key],keep.includes(key)?wizard[key]:fresh[key]);
    assert.match(portraitSVG(id,inherited),/id-portrait-trim/);
  }
  assert.doesNotMatch(portraitSVG(id,wizard),/id-portrait-trim/);
  assert.throws(()=>portraitV3(id,0,{hat:"retired"},["hat"]),RangeError);
  for(const code of ["p3:1100000060","p3:1100000008","p3:11000000000","p3:110000000","p3:110000000A"])
    assert.equal(decodePortrait(code),null);
});

test("oracle: Flower crest uses local coordinates, partial trim emits no undefined, and Wizard/Narwhal back views mirror cleanly",async()=>{
  const { portraitBackSVG } = await import("../community/portraits.mjs");
  const flower=portraitSVG(id,{...first,frame:"Halo",crest:"Flower"});
  assert.ok(!flower.includes("undefined"));
  assert.match(flower,/cx="-4"/);
  const partial=portraitSVG(id,{...first,frame:"UnknownFrame",crest:"Flower"});
  assert.ok(!partial.includes("undefined"));
  const noCrest=portraitSVG(id,{...first,frame:"Halo",crest:"UnknownCrest"});
  assert.ok(!noCrest.includes("undefined"));
  const wizardBack=portraitBackSVG(id,{...first,base:"Otter",hat:"Wizard"});
  assert.match(wizardBack,/scale\(-1 1\)/);
  assert.ok(!wizardBack.includes("undefined"));
  const narwhalBack=portraitBackSVG(id,{...first,base:"Narwhal",hat:"None"});
  assert.match(narwhalBack,/scale\(-1 1\)/);
  // Tusk path appears before the head ellipse (behind head).
  assert.ok(narwhalBack.indexOf("M46 39L13 12 34 48Z") < narwhalBack.indexOf('<ellipse cx="60" cy="61"'));
});

test("oracle: portraitSVG and portraitBackSVG coalesce null and non-object traits safely", async () => {
  const { portraitBackSVG } = await import("../community/portraits.mjs");
  const expectedFront = portraitSVG(id);
  const expectedBack = portraitBackSVG(id);
  for (const bad of [null, undefined, "invalid", 42, false]) {
    const front = portraitSVG(id, bad);
    const back = portraitBackSVG(id, bad);
    assert.ok(front.startsWith("<svg ") && front.endsWith("</svg>"));
    assert.ok(back.startsWith("<svg ") && back.endsWith("</svg>"));
    assert.doesNotMatch(front, /undefined|NaN/);
    assert.doesNotMatch(back, /undefined|NaN/);
    assert.equal(front, expectedFront);
    assert.equal(back, expectedBack);
  }
});

test("oracle: prototype keys on base/hat/frame/crest produce clean SVG with zero Function.prototype or undefined leaks", async () => {
  const { portraitBackSVG } = await import("../community/portraits.mjs");
  const protoKeys = ["toString", "valueOf", "constructor", "__proto__", "hasOwnProperty"];
  const leakPattern = /function\b|\[native code\]|undefined|NaN/i;

  for (const key of protoKeys) {
    // All four fields simultaneously set to prototype keys
    const allProto = { ...first, base: key, hat: key, frame: key, crest: key };
    const frontAll = portraitSVG(id, allProto);
    const backAll = portraitBackSVG(id, allProto);
    assert.ok(frontAll.startsWith("<svg ") && frontAll.endsWith("</svg>"), `front SVG well-formed for ${key}`);
    assert.ok(backAll.startsWith("<svg ") && backAll.endsWith("</svg>"), `back SVG well-formed for ${key}`);
    assert.doesNotMatch(frontAll, leakPattern, `front SVG must not leak for ${key}`);
    assert.doesNotMatch(backAll, leakPattern, `back SVG must not leak for ${key}`);
    assert.doesNotMatch(frontAll, /id-portrait-trim/, `prototype frame ${key} must not render trim`);

    // Valid frame + prototype crest (specifically exercises badges[crest] lookup)
    const validFrameProtoCrest = portraitSVG(id, { ...first, frame: "Halo", crest: key });
    assert.ok(validFrameProtoCrest.startsWith("<svg ") && validFrameProtoCrest.endsWith("</svg>"));
    assert.match(validFrameProtoCrest, /id-portrait-trim/);
    assert.doesNotMatch(validFrameProtoCrest, leakPattern, `valid frame + prototype crest ${key} must not leak`);

    // Prototype frame + valid crest (specifically exercises spokes[frame] lookup)
    const protoFrameValidCrest = portraitSVG(id, { ...first, frame: key, crest: "Star" });
    assert.ok(protoFrameValidCrest.startsWith("<svg ") && protoFrameValidCrest.endsWith("</svg>"));
    assert.doesNotMatch(protoFrameValidCrest, /id-portrait-trim/, `prototype frame ${key} must suppress trim`);
    assert.doesNotMatch(protoFrameValidCrest, leakPattern, `prototype frame ${key} + valid crest must not leak`);
  }

  // Non-string coercible objects on frame/crest must not bypass string check or throw
  const coercible = portraitSVG(id, {
    ...first,
    frame: { toString: () => "Halo" },
    crest: { toString: () => "Star" },
  });
  assert.ok(coercible.startsWith("<svg ") && coercible.endsWith("</svg>"));
  assert.doesNotMatch(coercible, /id-portrait-trim/);
  assert.doesNotMatch(coercible, leakPattern);
});

test("oracle: portraitV3 throws RangeError (not TypeError) on null/primitive/inherited source or non-iterable retain, and accepts retain=null", () => {
  assert.throws(() => portraitV3(id, 0, null, ["base"]), RangeError);
  assert.throws(() => portraitV3(id, 0, 42, ["base"]), RangeError);
  assert.throws(() => portraitV3(id, 0, Object.create({ base: "Otter" }), ["base"]), RangeError);
  assert.throws(() => portraitV3(id, 0, {}, 123), RangeError);
  const p = portraitV3(id, 0, {}, null);
  assert.equal(typeof p.base, "string");
  assert.equal(typeof p.crest, "string");
});


