import test from 'node:test';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {descriptor,digest} from '../graph/pack.mjs';
import {loadSprite,publishSprite,publicSprites} from '../graph/sprites.mjs';
import {createCatalog} from '../graph/sdk.mjs';
import {Library} from '../../id/packages/id-sprites/web/assets.mjs';

const sprite={name:'user/firefly',slot:'light',width:1,height:1,frames:[{ms:100,pixels:['#ffaa11']}]};
const bytes=new TextEncoder().encode(JSON.stringify(sprite));
const object={kind:'file',format:'json',hash:digest(bytes),label:sprite.name,size:bytes.length,sources:['id:sprite/v1']};
const id=descriptor(object);
const sha256=createHash('sha256').update(bytes).digest('hex');
const reader=(data=bytes,copies=1)=>async (url,init)=>{
  assert.equal(init.credentials,'omit');
  const q=new URL(url,'https://id.test').searchParams;
  if(q.has('blob')){
    assert.equal(q.get('blob'),id);
    return new Response(data);
  }
  assert.equal(q.get('room'),'sprites');
  return Response.json({items:Array(copies).fill({object,id}),next:null});
};
test('oracle: the public graph reader returns identical validated bytes via all three keys',async()=>{
  const library=new Library({graph:publicSprites(reader())});
  for(const key of [id,sprite.name,'sha256:'+sha256]){
    assert.deepEqual(await library.resolve({source:'graph',key}),sprite);
  }
  await assert.rejects(publicSprites(reader(bytes,2))(sprite.name),/Multiple matches/);
  const duplicate=reader(bytes,2);
  assert.deepEqual(await publicSprites(duplicate)(sha256),bytes);
  const catalog=createCatalog({send:duplicate});
  assert.deepEqual(await catalog.resolve('sha256:'+sha256),{id,sprite});
  await assert.rejects(catalog.resolve(sprite.name),/Multiple matches/);
  await assert.rejects(publicSprites(reader())('user/someone-else'),/Wrong sprite/);
  await assert.rejects(publicSprites(reader())('0'.repeat(64)),/Wrong sprite/);
  await assert.rejects(loadSprite(id,reader(bytes.slice(1))),/Damaged/);
  await assert.rejects(loadSprite(id,reader(new Uint8Array(bytes.length+1))),/Oversized/);
  await assert.rejects(loadSprite(id,reader(bytes,0)),/not a sprite/);
});
test('publication transmits canonical pixels and a same-origin session only on explicit POST',async()=>{
  const sent=await publishSprite({...sprite,secret:'not part of the file'},null,async(url,init)=>{
    assert.equal(url,'/try/graph/api?room=sprites');
    assert.equal(init.method,'POST');
    assert.equal(init.credentials,'same-origin');
    assert.deepEqual(JSON.parse(init.body),{sprite});
    return Response.json({id});
  });
  assert.equal(sent,id);
  assert.equal(await publishSprite(sprite,id,()=>assert.fail('identical revision')),id);
});
