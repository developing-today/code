import test from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {runInNewContext} from 'node:vm'

// Both service workers live on Launchpad. CacheStorage is shared by origin,
// even when the controlling service workers have different path scopes.
const shell=readFileSync(new URL('../super/sw.mjs',import.meta.url),'utf8')
const version=Number(/const cacheName='id-super-shell-(\d+)'/.exec(shell)?.[1])
assert.ok(Number.isSafeInteger(version)&&version>=9&&version<=10000)
const launchpadSw=readFileSync(new URL('../store/sw.js',import.meta.url),'utf8')
const launchpadShell=/const SHELL_CACHE = "(id-launchpad-shell-v([0-9]+))";/.exec(launchpadSw)
const launchpadAssets=/const ASSET_CACHE = "(id-launchpad-assets-v([0-9]+))";/.exec(launchpadSw)
assert.ok(launchpadShell&&launchpadAssets)
const launchpadShellCache=launchpadShell[1]
const launchpadShellVer=Number(launchpadShell[2])
const launchpadAssetsCache=launchpadAssets[1]
const launchpadAssetsVer=Number(launchpadAssets[2])
assert.ok(Number.isSafeInteger(launchpadShellVer)&&launchpadShellVer>=1)
assert.ok(Number.isSafeInteger(launchpadAssetsVer)&&launchpadAssetsVer>=1)

const cabinetSw=readFileSync(new URL('../player/cabinet-sw.js',import.meta.url),'utf8')
const midway=/const name = "(id-player-midway-v([0-9]+))";/.exec(cabinetSw)
assert.ok(midway)
const midwayCache=midway[1]
const midwayVer=Number(midway[2])
assert.ok(Number.isSafeInteger(midwayVer)&&midwayVer>=1)

const shared=['id-super-shell-'+version,launchpadShellCache,launchpadAssetsCache,midwayCache]
for(const [entry,retired,present] of [
  ['store/sw.js',[
    ...Array.from({length:launchpadShellVer},(_,i)=>'id-launchpad-shell-v'+i),
    ...Array.from({length:launchpadAssetsVer},(_,i)=>'id-launchpad-assets-v'+i),
  ],shared],
  ['super/sw.mjs',Array.from({length:version-1},(_,i)=>'id-super-shell-'+(i+1)),shared],
  ['player/cabinet-sw.js',Array.from({length:midwayVer},(_,i)=>'id-player-midway-v'+i),[
    ...shared,
    'id-player-midway-v'+(midwayVer+8),
    midwayCache+'-preview',
  ]]
]){
  test('No cross-app eviction from '+entry,async()=>{
    let activate,claimed=0,done
    const keep=[...present,'id-journal','another-game',launchpadShellCache+'-preview']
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

test('Launchpad store/sw.js bypasses /try/super/ before super/sw.mjs registers (#27706, #28182)',()=>{
  let onFetch
  const self={location:new URL('https://launch.invalid/try/store/sw.js'),
    addEventListener:(k,v)=>{if(k==='fetch')onFetch=v}}
  runInNewContext(launchpadSw,{self,URL,caches:{}})
  for(const [path,mode] of [
    ['/try/super','navigate'],
    ['/try/super/','navigate'],
    ['/try/super/main.mjs','cors'],
    ['/try/%73uper/','navigate'],
    ['/try/%73uper/hotel.css','no-cors'],
  ]){
    let responded=false
    onFetch({
      request:{url:'https://launch.invalid'+path,method:'GET',mode,headers:{get:()=>null}},
      respondWith(){responded=true},
    })
    assert.equal(responded,false,`store/sw.js must bypass ${path}`)
  }
})
