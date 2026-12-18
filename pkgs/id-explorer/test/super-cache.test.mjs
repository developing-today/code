import test from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {runInNewContext} from 'node:vm'

// Both service workers live on Launchpad. CacheStorage is shared by origin,
// even when the controlling service workers have different path scopes.
for(const [entry,retired,present] of [
  ['store/sw.js',['id-launchpad-shell-v0','id-launchpad-shell-v1','id-launchpad-assets-v0'],['id-super-shell-9','id-launchpad-shell-v2','id-launchpad-assets-v1','id-player-midway-v1']],
  ['super/sw.mjs',['id-super-shell-1','id-super-shell-2','id-super-shell-3','id-super-shell-4','id-super-shell-5','id-super-shell-6','id-super-shell-7','id-super-shell-8'],['id-super-shell-9','id-launchpad-shell-v2','id-launchpad-assets-v1','id-player-midway-v1']]
]){
  test('No cross-app eviction from '+entry,async()=>{
    let activate,claimed=0,done
    const keep=[...present,'id-journal','another-game','id-launchpad-shell-v2-preview']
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
