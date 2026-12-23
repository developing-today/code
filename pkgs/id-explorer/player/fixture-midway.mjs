// From pkgs/id-explorer. No credentials. Install the current checkout's host,
// community and worker, plus the same two public fixtures on every runner.
import {mkdir,cp,readFile,writeFile,copyFile} from 'node:fs/promises'
import {writeMidway} from '../midway-release.mjs'
import assert from 'node:assert/strict'

const dir='starter-stage.cabinet/try',target=dir+'/player'
await mkdir('starter-stage.cabinet')
await mkdir(dir)
await cp('player',target,{recursive:true})
await cp('community',dir+'/community',{recursive:true})
await mkdir(dir+'/store',{recursive:true})
await copyFile('store/device-id.mjs',dir+'/store/device-id.mjs')
await mkdir(target+'/apps',{recursive:true})
for(const name of ['midway.mjs','renderer.mjs','runtime.mjs','live-session.mjs','run-replay.mjs','styles.css'])
  await copyFile('../id/examples/roc-web-wasm/web/'+name,target+'/'+name)
const ids=['bricks','switchback']
const games=JSON.parse(await readFile('src/packaged.json','utf8')).filter(g=>ids.includes(g.id))
assert.equal(games.length,2)
await writeFile(target+'/catalog.json',JSON.stringify(games))
const files=['club/openings.mjs',...ids.map(id=>'apps/'+id+'-web.wasm')]
const modules={}
for(const name of files){
  const response=await fetch('https://id-launchpad.developing-today.workers.dev/try/player/'+name,
    {credentials:'omit',redirect:'error',signal:AbortSignal.timeout(30000)})
  assert.equal(response.status,200)
  const data=Buffer.from(await response.arrayBuffer())
  if(name.endsWith('.wasm')){
    assert.equal(data.readUInt32BE(0),0x0061736d)
    modules[name.split('/')[1].split('-web')[0]]=data.toString('base64')
  }
  await writeFile(target+'/'+name,data)
}
await writeMidway(dir,games,modules)
