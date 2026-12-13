import { strict as assert } from 'node:assert';
import { mkdtempSync,readFileSync,rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';
import { deflateSync } from 'node:zlib';
import { fit,kenneyCatalog,mirror,nameOf } from './catalog.mjs';
import { decodePNG,kenneyThumbnail,kenneySprite } from './worker.mjs';

const path='2d/1-Bit Platformer Pack/Tiles/Transparent/tile_0001.png';
const name='kenney/2d/1-bit-platformer-pack/tiles/transparent/tile_0001.png';
// Oracle: exact image bytes at the pinned Git commit. This tile is indexed,
// one bit per pixel, with one white entry and transparent palette entry zero.
const tile=Buffer.from('iVBORw0KGgoAAAANSUhEUgAAABAAAAAQAQMAAAAlPW0iAAAABGdBTUEAALGPC/xhBQAAAAZQTFRFAAAA////pdmf3QAAAAF0Uk5TAEDm2GYAAAAaSURBVAjXY2BABcwHGFgUGFgXgBCQAeSiAgBI/AMZwP/FZAAAAABJRU5ErkJggg==','base64');

test('pinned Kenney metadata, PNG lookup, graph pixels and raw thumbnail agree',async t=>{
  const dir=mkdtempSync(join(tmpdir(),'id-kenney-'));
  t.after(()=>rmSync(dir,{recursive:true,force:true}));
  execFileSync('bash',[fileURLToPath(new URL('./stage.sh',import.meta.url)),join(dir,'try')]);
  const read=key=>new Response(readFileSync(join(dir,key)));
  const env={STARTER:{fetch:req=>read(new URL(req.url).pathname)}};
  const cards=await kenneyCatalog(read);
  // Oracle: upstream lists the three source counts separately.
  assert.deepEqual(['2d','ui','icons'].map(kind=>cards.filter(a=>a.kind===kind).length),[35998,4686,7508]);
  assert.equal(new Set(cards.map(a=>a.name)).size,48192);
  const card=cards.find(a=>a.name===name);
  assert.equal(card.pack,'1-Bit Platformer Pack');
  assert.equal(card.slot,'tile');
  assert.equal(nameOf(path),name);
  const request=new Request(new URL(card.src,'https://id.test'));
  const fetchPNG=(url,init)=>{
    assert.equal(init.credentials,'omit');
    assert.equal(init.redirect,'manual');
    assert.equal(url,'https://raw.githubusercontent.com/shorepine/kenney/'+mirror+'/'+path.replaceAll(' ','%20'));
    return new Response(tile);
  };
  const thumbnail=await kenneyThumbnail(request,env,fetchPNG);
  assert.equal(thumbnail.status,200);
  assert.deepEqual(Buffer.from(await thumbnail.arrayBuffer()),tile);
  const sprite=await kenneySprite(name,env,fetchPNG);
  assert.deepEqual([sprite.name,sprite.width,sprite.height,sprite.slot],[card.name,16,16,'tile']);
  assert.deepEqual(new Set(sprite.frames[0].pixels),new Set(['','#ffffff']));
  await assert.rejects(kenneySprite(name,env,()=>new Response(new Uint8Array(tile.length))),/integrity/);
  await assert.rejects(kenneySprite(name,env,()=>new Response(new Uint8Array(tile.length+1))),/Excess/);
  for(const key of ['kenney/2d/not-in-the-catalog/foo.png','https://localhost/file.png',
    'kenney/2d/../image.png','kenney/2d/foo/bar.png?query=1']){
    await assert.rejects(kenneySprite(key,env,()=>assert.fail('untrusted URL reached network')),{status:404});
  }
});

const expectedSha='a85eb10ebbf4ee0f01637c6e013c721118c3cb43';
const entry=[path,expectedSha,16,16,tile.length];
const env={STARTER:{fetch:()=>Response.json({[name]:entry})}};
const request=new Request('https://id.test/try/sprites/kenney.png?name='+encodeURIComponent(name));

test('oracle: a timed out or throttled primary can use the same pinned blob, then reuse only verified bytes',async()=>{
  const suffix=path.replaceAll(' ','%20');
  for(const status of [0,403,404,408,429,503]){
    const seen=[];
    const send=(url,init)=>{
      seen.push([url,init.redirect,init.credentials,init.cache]);
      if(seen.length===1){
        if(!status)throw new TypeError('Network unavailable');
        return new Response(null,{status});
      }
      return new Response(tile);
    };
    const preview=await kenneyThumbnail(request,env,send);
    assert.deepEqual(Buffer.from(await preview.arrayBuffer()),tile);
    assert.equal((await kenneySprite(name,env,send)).name,name);
    assert.deepEqual(seen,[
      ['https://raw.githubusercontent.com/shorepine/kenney/'+mirror+'/'+suffix,'manual','omit','no-store'],
      ['https://cdn.jsdelivr.net/gh/shorepine/kenney@'+mirror+'/'+suffix,'manual','omit','no-store'],
    ]);
    // A cached blob cannot create an alias missing from the current allowlist.
    const missing={STARTER:{fetch:()=>Response.json({})}};
    assert.equal((await kenneyThumbnail(request,missing,send)).status,404);
    assert.equal(seen.length,2);
  }
});

test('oracle: redirects and partial responses cannot supply pixels or seed the cache',async()=>{
  for(const status of [206,301,302,307,308]){
    const calls=[];
    const send=url=>{
      calls.push(url);
      return new Response(tile,{status:calls.length===1?status:200,headers:{location:'https://other.test/'}});
    };
    const denied=await kenneyThumbnail(request,env,send);
    assert.equal(denied.status,503);
    assert.equal(denied.headers.get('cache-control'),'no-store');
    assert.equal(calls.length,1);
    assert.deepEqual(Buffer.from(await (await kenneyThumbnail(request,env,send)).arrayBuffer()),tile);
    assert.deepEqual(calls,[calls[0],calls[0]]);
  }
});

test('oracle: the alternate mirror must match the same Git blob and size, and a retry may recover',async()=>{
  for(const bad of [new Uint8Array(tile.length),tile.slice(0,-1),new Uint8Array(tile.length+1)]){
    let calls=0;
    const send=()=>{
      calls++;
      if(calls===1)return new Response(null,{status:503});
      return new Response(calls===2?bad:tile);
    };
    const first=await kenneyThumbnail(request,env,send);
    assert.equal(first.status,bad.length>tile.length?413:503);
    assert.equal(first.headers.get('cache-control'),'no-store');
    assert.equal((await kenneySprite(name,env,send)).name,name);
    assert.equal(calls,3);
  }
});

// Use an independent PNG row encoder to verify every reversible filter.
// Checksums in these in-memory fixtures are unused, the public route pins
// the entire file by its original Git identity before calling the decoder.
function fixture(rows){
  const long=x=>{const b=Buffer.alloc(4);b.writeUInt32BE(x);return b;};
  const chunk=(tag,data)=>Buffer.concat([long(data.length),Buffer.from(tag),data,long(0)]);
  return Buffer.concat([Buffer.from([137,80,78,71,13,10,26,10]),
    chunk('IHDR',Buffer.concat([long(2),long(5),Buffer.from([8,6,0,0,0])])),
    chunk('IDAT',deflateSync(Buffer.from(rows))),chunk('IEND',Buffer.alloc(0))]);
}

test('oracle: hand-encoded repeated RGBA rows, output bounds and aspect fit',async()=>{
  const pixel=[10,86,128,226], zeros=[0,0,0,0];
  const rows=[0,...pixel,...pixel,1,...pixel,...zeros,2,...zeros,...zeros,
    3,5,43,64,113,...zeros,4,...zeros,...zeros];
  const decoded=await decodePNG(fixture(rows));
  assert.deepEqual([...decoded.pixels],Array(10).fill(pixel).flat());
  assert.deepEqual([...((await decodePNG(fixture(rows),{width:1,height:1})).pixels)],pixel);
  assert.deepEqual(fit(16,16),{width:16,height:16});
  const reduced=fit(4096,2048);
  assert.ok(reduced.width<=512&&reduced.width*reduced.height<=84000);
  await assert.rejects(decodePNG(fixture([...rows,0])),/damaged PNG/);
  await assert.rejects(decodePNG(fixture(rows.slice(1))),/damaged PNG/);
});
