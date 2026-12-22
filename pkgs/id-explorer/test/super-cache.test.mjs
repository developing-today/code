import test from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {runInNewContext} from 'node:vm'

// Both service workers live on Launchpad. CacheStorage is shared by origin,
// even when the controlling service workers have different path scopes.
const shell=readFileSync(new URL('../super/sw.mjs',import.meta.url),'utf8')
const version=Number(/const cacheName='id-super-shell-(\d+)'/.exec(shell)?.[1])
assert.ok(Number.isSafeInteger(version)&&version>=9&&version<=10000)
const shared=['id-super-shell-'+version,'id-launchpad-shell-v4','id-launchpad-assets-v3','id-player-midway-v1']
for(const [entry,retired,present] of [
  ['store/sw.js',['id-launchpad-shell-v0','id-launchpad-shell-v1','id-launchpad-shell-v2','id-launchpad-shell-v3','id-launchpad-assets-v0','id-launchpad-assets-v1','id-launchpad-assets-v2'],shared],
  ['super/sw.mjs',Array.from({length:version-1},(_,i)=>'id-super-shell-'+(i+1)),shared],
  ['player/cabinet-sw.js',['id-player-midway-v0'],[...shared,'id-player-midway-v9','id-player-midway-v1-preview']]
]){
  test('No cross-app eviction from '+entry,async()=>{
    let activate,claimed=0,done
    const keep=[...present,'id-journal','another-game','id-launchpad-shell-v4-preview']
    const cache=new Set([...keep,...retired])
    const self={location:new URL('https://launch.invalid/try/'+entry),
      addEventListener:(k,v)=>{if(k==='activate')activate=v},clients:{claim(){claimed++}}}
    runInNewContext(readFileSync(new URL('../'+entry,import.meta.url),'utf8'),{
      self, URL, caches:{keys:async()=>[...cache],delete:async key=>cache.delete(key)}
    })
    activate({waitUntil:p=>done=p})
    await done
    assert.deepEqual([...cache],keep)
    assert.equal(claimed,1)
  })
}
