// Offline compilation of the immutable paths and blob hash allowlist.
import {createHash} from 'node:crypto';
import {readFileSync,writeFileSync,mkdirSync} from 'node:fs';
import {gunzipSync} from 'node:zlib';
import {join} from 'node:path';
import {nameOf,isKenney,shard} from './catalog.mjs';
if(process.argv.length!==3||!process.argv[2]||process.argv[2].startsWith('-'))throw Error('Usage: node stage.mjs DEST');
const dir=join(process.argv[2],'sprites/kenney');
const read=(file,sha)=>{
  const bytes=gunzipSync(readFileSync(new URL('./tree/'+file+'.gz',import.meta.url)),{maxOutputLength:12*1024*1024});
  if(createHash('sha256').update(bytes).digest('hex')!==sha)throw Error('Changed Kenney metadata '+file);
  return bytes.toString('utf8').trimEnd().split('\n').map(line=>line.split('\t'));
};
const hashes=new Map(read('hashes.tsv','c63aa09af0e98c66ba7f4108b953295071835b2781f65e7e536b35becd45e533'));
const rows=read('index.tsv','db1dc1ffef341813e2eb7103e4276f3d1d4a7d3ea0c0207036230031cac33fb6').slice(1);
if(rows.length!==48192 || hashes.size!==rows.length)throw Error('Incomplete Kenney metadata');
const shards=new Map();
const cards=rows.map(([path,description,size,length])=>{
  const [w,h]=size.split('x').map(Number), name=nameOf(path), sha=hashes.get(path);
  if (!isKenney(name)||!sha||!Number.isInteger(w)||!Number.isInteger(h)||w*h<1||
      Math.max(w,h)>4096||w*h>8388608||+length>2*1024*1024)throw Error('Invalid Kenney row '+path);
  const key=shard(name);
  if(!shards.has(key))shards.set(key,Object.create(null));
  const group=shards.get(key);
  if(group[name])throw Error('Duplicate Kenney sprite name '+name);
  group[name]=[path,sha,w,h,+length];
  return [path,description,w,h];
});
mkdirSync(join(dir,'hash'),{recursive:true});
for(const [key,entries] of shards)writeFileSync(join(dir,'hash',key+'.json'),JSON.stringify(entries));
writeFileSync(join(dir,'catalog.json'),JSON.stringify(cards));
console.log('Indexed '+cards.length+' Kenney images in '+shards.size+' lookup shards.');
