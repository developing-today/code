import test from 'node:test';
import assert from 'node:assert/strict';
import {webcrypto} from 'node:crypto';
import {art,palettes} from './art.mjs';
import {applyDiff,compatible,diff,encode,frameIndex,hashOf,Library,sliceSheet,validate,verified} from './assets.mjs';
import {effects,fromPixels,shade,decodeImage} from './paint.mjs';
globalThis.crypto ??= webcrypto;
const scout=art.find(s=>s.name==='hero/scout');

test('oracle: patch reconstruction equals the independently edited pixels, timing and frame order',async()=>{
  let seed=12688;
  const rand=n=>((seed=(Math.imul(1664525,seed)+1013904223)>>>0)%n);
  for(let k=0;k<45;k++){
    const sources=Array.from({length:1+rand(10)},()=>rand(scout.frames.length));
    const edited={...scout,name:'user/test',frames:sources.map(i=>structuredClone(scout.frames[i]))};
    for(const frame of edited.frames){
      frame.ms=20+rand(9900);
      for(let j=0;j<32;j++)frame.pixels[rand(576)]=['','#11223366',...palettes.grove][rand(34)];
    }
    const patch=await diff(scout,edited,sources);
    const restored=await applyDiff(scout,patch,'user/test');
    assert.deepEqual(encode(restored),encode(edited));
  }
});
test('oracle: reject changed bases, bad edits, duplicate indices and broken input lengths',async()=>{
  const patch=await diff(scout,scout);
  assert(patch.frames.every(f=>f.edits.length===0));
  await assert.rejects(applyDiff({...scout,name:'hero/pilot'},patch));
  for(const edits of [[[-1,1]],[[576,0]],[[0,'red']],[[0,33]],[[0,0],[0,1]]]){
    await assert.rejects(applyDiff(scout,{...patch,frames:[{source:0,ms:50,edits}]}));
  }
  assert.throws(()=>validate({...scout,width:23}));
  assert.throws(()=>validate({...scout,name:'../bad'}));
});
test('oracle: local, graph, HTTPS and hash keys yield the same bytes, tampered pins fail',async()=>{
  const bytes=encode(scout),key='sha256:'+await hashOf(scout);
  const reader=async name=>{assert.equal(name,key);return bytes;};
  const lib=new Library({stock:[scout],file:reader,graph:reader,get:async (u,options)=>{
    assert.equal(u.protocol,'https:');assert.equal(options.credentials,'omit');
    return new Response(bytes);
  }});
  for(const ref of [scout.name,key,{source:'file',key},{source:'graph',key},
    {source:'url',key:'https://example.test/scout',pin:key}]){
    assert.deepEqual(encode(await lib.resolve(ref)),bytes);
  }
  await assert.rejects(lib.resolve({source:'url',key:'http://example.test'}));
  await assert.rejects(verified(bytes,'0'.repeat(64)));
  await assert.rejects(lib.add({...scout,slot:'incorrect'}));
});
test('oracle: skins preserve geometry, slot and requested timing without changing source',async()=>{
  const lib=new Library();
  assert.equal(lib.variants(scout.name).length,5);
  lib.swap(scout.name,'hero/keeper');
  assert.equal(lib.draw(scout.name).name,'hero/keeper');
  assert.equal(lib.get(scout.name),scout);
  assert.throws(()=>lib.swap(scout.name,'creature/frog'));
  assert.throws(()=>lib.swap(scout.name,'hero/pilot',{allowed:['hero/magus']}));
  lib.swap(scout.name,null);
  const other=structuredClone(scout);other.name='user/pet';other.frames[0].ms++;
  await lib.add(other);
  assert(compatible(scout,other));
  assert(!compatible(scout,other,{exactTiming:true}));
  assert(!compatible(scout,other,{allowCustom:false}));
  assert.throws(()=>lib.swap(scout.name,other.name,{coverage:0}));
  assert.equal(lib.draw(scout.name),scout);
  for(let mask=0;mask<16;mask++)assert.equal(lib.tile('grass',mask).name,'terrain/grass-'+mask);
});
test('oracle: exact timeline boundaries, region copying, no effect on original inks',()=>{
  for(let t=0;t<8000;t++)assert.equal(frameIndex(scout,t),Math.floor(t/110)%8);
  const clip=sliceSheet(scout,[{x:6,y:5,w:4,h:8}],'user/eye');
  assert.equal(clip.frames[0].pixels[0],scout.frames[0].pixels[5*24+6]);
  assert.throws(()=>sliceSheet(scout,[{x:23,y:5,w:4,h:8}],'user/bad'));
  assert.deepEqual(fromPixels(shade(scout,0)),scout.frames[0].pixels);
  for(const effect of effects)assert.equal(shade(scout,0,{effect,shift:180,time:850}).length,24*24*4);
  assert.notDeepEqual(shade(scout,0,{theme:'tide'}),shade(scout,0));
});
test('oracle: raster signature filter accepts PNG bytes before requesting a decoder', async t=>{
  const original = globalThis.createImageBitmap;
  t.after(()=>{globalThis.createImageBitmap=original;});
  globalThis.createImageBitmap=async()=>{throw Error('reached decoder');};
  await assert.rejects(decodeImage(Uint8Array.of(137,80,78,71,13,10,26,10)),/reached decoder/);
  await assert.rejects(decodeImage(new TextEncoder().encode('<svg/>')),/Choose PNG/);
});

test('atlas oracle: each timed frame occupies a unique in-bounds cell with identical metadata',async()=>{
  const {layoutAtlas}=await import('./paint.mjs');
  const atlas=layoutAtlas(art);
  const cells=new Set();
  for(const [i,s] of atlas.sprites.entries()){
    assert.equal(s.name,art[i].name);
    assert.equal(s.frames.length,art[i].frames.length);
    for(const [j,{x,y,w,h,ms}] of s.frames.entries()){
      assert(x>=0 && y>=0 && x+w<=atlas.width && y+h<=atlas.height);
      assert.equal(ms,art[i].frames[j].ms);
      assert(!cells.has(x+','+y));cells.add(x+','+y);
    }
  }
  assert(cells.size>1000);
});

test('oracle: selected files and pack blobs resolve by name and verified hash, no inferred paths',async()=>{
  const {localFiles,packReader}=await import('./assets.mjs');
  const bytes=encode(scout),sha256=await hashOf(scout);
  const local=await localFiles([Object.assign(new Blob([bytes]),{name:'scout.json'})]);
  assert.deepEqual(await local('scout.json'),bytes);
  assert.deepEqual(await local('sha256:'+sha256),bytes);
  await assert.rejects(local('unselected.json'));
  const manifest={assets:[{name:'kenney/pack/scout',path:'blob/entry.json',sha256}]};
  const pack=packReader(manifest,async path=>{assert.equal(path,'blob/entry.json');return bytes;});
  assert.deepEqual(await pack.read('kenney/pack/scout'),bytes);
  assert.deepEqual(await pack.read('sha256:'+sha256),bytes);
  const changed=packReader(manifest,async()=>Uint8Array.of(1));
  await assert.rejects(changed.read('kenney/pack/scout'),/mismatch/);
});
