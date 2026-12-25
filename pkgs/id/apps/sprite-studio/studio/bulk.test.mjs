import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import test from 'node:test';
import {crc32} from 'node:zlib';
import {Library,digest} from '../../../packages/id-sprites/web/assets.mjs';
import {bulkImport,MAX_IMPORT} from './bulk.mjs';

const png=readFileSync(new URL('../../../packages/id-sprites/tools/kenney/tiny-town/town.png',import.meta.url));
const sample=(name,slot='tile')=>({name,slot,width:1,height:1,frames:[{ms:110,pixels:['#123456']}]});
function setup(){
  const saved=[],progress=[];
  const library=new Library({stock:[],decodeImage:async(bytes,name='user/asset',slot)=>{
    assert.ok(png.equals(bytes));
    return sample(name,slot);
  }});
  const options={library,slot:'hero',
    freshName:leaf=>{
      let name='user/pack/'+leaf, i=1;
      while(library.entries.has(name))name='user/pack/'+leaf+'-'+(++i);
      return name;
    },
    save:async(artwork,filename,parent)=>{
      assert.equal(parent,null);
      saved.push(await library.add(artwork));
    },
    onProgress:row=>progress.push(row),
  };
  return {saved,progress,options};
}

// Two stored PNGs with the same basename in distinct directory paths.
// The full ZIP parser, digest comparison and filename policy are exercised.
function zip(){
  const files=[],directory=[];
  let offset=0;
  for(const name of ['a/tile.png','b/tile.png']){
    const path=Buffer.from(name);
    const header=Buffer.alloc(30),row=Buffer.alloc(46);
    header.writeUInt32LE(0x04034b50);
    header.writeUInt16LE(20,4);
    header.writeUInt32LE(crc32(png),14);
    header.writeUInt32LE(png.length,18);
    header.writeUInt32LE(png.length,22);
    header.writeUInt16LE(path.length,26);
    row.writeUInt32LE(0x02014b50);
    header.copy(row,6,4);
    row.writeUInt32LE(offset,42);
    directory.push(row,path);
    files.push(header,path,png);
    offset+=header.length+path.length+png.length;
  }
  const end=Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50);
  end.writeUInt16LE(2,8);
  end.writeUInt16LE(2,10);
  end.writeUInt32LE(Buffer.concat(directory).length,12);
  end.writeUInt32LE(offset,16);
  return new File([...files,...directory,end],'tiles.ZIP');
}

test('mixed file picker and ZIP preserve source order across duplicate names and a broken image',async()=>{
  const {options,saved,progress}=setup();
  const result=await bulkImport([zip(),new File(['oops'],'bad.png'),new File([png],'tile.png')],options);
  assert.deepEqual(saved.map(s=>s.name),['user/pack/tile','user/pack/tile-2','user/pack/tile-3']);
  assert.ok(saved.every(s=>s.slot==='hero'));
  assert.deepEqual(progress.map(p=>[p.done,p.total,p.failed]),[[1,4,0],[2,4,0],[3,4,1],[4,4,1]]);
  assert.deepEqual([result.saved,result.failed,result.canceled],[3,1,false]);
  assert.match(result.errors[0],/bad.png/);
});

test('canonical JSON pack drops unrelated properties and accepts a bounded selection',async()=>{
  const {options,saved}=setup();
  const json=JSON.stringify([{...sample('user/bird'),untrusted:1},sample('user/flower')]);
  const result=await bulkImport([new File([json],'originals.json')],options);
  assert.equal(result.saved,2);
  assert.deepEqual(saved,[sample('user/pack/bird'),sample('user/pack/flower')]);
  await assert.rejects(bulkImport(Array(MAX_IMPORT+1).fill(zip()),options),/500/);
  await assert.rejects(bulkImport([zip(),zip()],{...options,pin:'bad'}),/SHA-256/);
});

test('a bad manifest digest cannot insert a sprite, and cancel only retains completed writes',async()=>{
  const {options,saved}=setup();
  const row={name:'kenney/farm/fence.png',path:'a.png',sha256:await digest(png)};
  const assets=[{...row,sha256:'0'.repeat(64)},row,row];
  const controller=new AbortController();
  const result=await bulkImport({assets,read:async()=>png},{...options,signal:controller.signal,
    onProgress:({done})=>{if(done===2)controller.abort();}});
  assert.deepEqual([result.done,result.saved,result.failed,result.canceled],[2,1,1,true]);
  assert.match(result.errors[0],/SHA-256/);
  assert.equal(saved.length,1);
});

test('catalog import only reads same-origin pinned PNGs without publishing or following a supplied URL',async()=>{
  const {options,saved}=setup();
  const name='kenney/2d/tiny-town/tiles/town.png';
  const catalog=[{name,src:'https://example.org/image.png'},{name:'bad'}];
  let requests=0;
  const result=await bulkImport({catalog},{...options,send:async(url,init)=>{
    assert.equal(url,'/try/sprites/kenney.png?name='+encodeURIComponent(name));
    assert.equal(init.credentials,'omit');
    assert.equal(init.mode,'same-origin');
    assert.equal(init.method,undefined);
    requests++;
    return new Response(png);
  }});
  assert.deepEqual([requests,result.saved,result.failed],[1,1,1]);
  assert.equal(saved[0].name,'user/pack/town');
  assert.deepEqual([saved[0].width,saved[0].height],[192,176]);
  assert.ok(saved[0].frames[0].pixels.some(Boolean));
});
