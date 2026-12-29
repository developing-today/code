import test from "node:test";
import assert from "node:assert/strict";
import {packControls,unpackControls,replayCursor,continueReplay} from "../reach/surf-replay.mjs";
import {surfCommand} from "../reach/surf-world.mjs";
import {allowed} from "../community/save-local.mjs";

test("oracle: all legal 13-bit samples round-trip and both reserved axis codes fail",()=>{
  for(let v=0;v<8192;v++) {
    const sample=String.fromCharCode(0x3000+v);
    const x=v%64,y=Math.floor(v/64)%64;
    if(x===63 || y===63) {
      assert.equal(surfCommand(sample),null);
      assert.throws(()=>unpackControls(sample));
    } else {
      assert.deepEqual(surfCommand(sample),{x:(x-31)/31,y:(y-31)/31,dash:v>=4096});
      assert.equal(unpackControls(packControls(sample)),sample);
    }
  }
});

test("oracle: seeded runs have one canonical encoding and cannot grow in UTF-8",()=>{
  let seed=1703;
  const rand=n=>((seed=(Math.imul(seed,1664525)+1013904223)>>>0)%n);
  for(let i=0;i<1000;i++) {
    let input="";
    for(let j=0;j<20;j++) {
      const code=0x3000+rand(63)+rand(63)*64+rand(2)*4096;
      input+=String.fromCharCode(code).repeat(1+rand(100));
    }
    const packed=packControls(input);
    assert.equal(unpackControls(packed),input);
    assert.ok(Buffer.byteLength(packed)<=Buffer.byteLength(input));
  }
});

test("oracle: limit expansion before stepping, reject ambiguous streams and unsupported builds",()=>{
  const sample=String.fromCharCode(0x3000);
  assert.equal(unpackControls("3240"+sample),sample.repeat(3240));
  for(const bad of [null,0,"","0"+sample,"1"+sample,"01"+sample,"2",sample+sample,
      "3241"+sample,"3240"+sample+"2"+sample,"99999999999"+sample,"?"])
    assert.throws(()=>unpackControls(bad));
  const file={rules:"wake-rush/60hz-wr1/v1",build:"a".repeat(64),level:1,seed:0,
    bays:[{controls:sample,next:null}],end:"WR1"};
  const game={buildSha256:file.build,update:()=>assert.fail("must fail before simulation")};
  for(const fields of [{build:"b".repeat(64)},{rules:"legacy"},{start:"WR1"},{score:1},
    {bays:[]},{bays:Array(13).fill(file.bays[0])},{bays:[{controls:sample,next:"turbo"}]}])
    assert.throws(()=>replayCursor(game,{...file,...fields}),/Invalid Wake Rush|Unsupported|unavailable/);
  for(const invalid of [null,{}, {bays:"invalid"},{bays:[]}])assert.equal(continueReplay(invalid,"turbo"),null);
});

test("oracle: the replay archive is never a private backup slot",()=>{
  for(const device of [true,false])assert.equal(allowed("aurora.wake.replays.v1",device),false);
});
