// Run from pkgs/id-explorer with node --test super/shell-cache.test.mjs.
// Exercise the shipping event handlers with isolated browser cache generations.
import test from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {runInNewContext} from 'node:vm'

const read=name=>readFileSync(new URL(name,import.meta.url),'utf8')
const source=read('sw.mjs')
const name=/const cacheName='([^']+)'/.exec(source)[1]
const previous=name.replace(/\d+$/,n=>String(Number(n)-1))
const root='https://launch.invalid/try/super/'
const page=read('index.html')
const type=url=>url===root?'text/html':url.endsWith('.css')?'text/css':'text/javascript'
function asset(url,text,headers={}){
  const response=new Response(url===root?page+text:text,{headers:{
    'content-type':type(url)+'; charset=utf-8','cache-control':'private, no-store',...headers}})
  Object.defineProperty(response,'url',{value:url})
  return response
}
function fixture(){
  const stores=new Map()
  const state={network:req=>asset(req.url,'installed'),requests:[],reads:0,claims:0}
  const caches={
    keys:async()=>[...stores.keys()],
    delete:async key=>stores.delete(key),
    async open(key){
      if(state.blockStorage)throw Error('storage unavailable')
      if(!stores.has(key))stores.set(key,new Map())
      const table=stores.get(key)
      return {async put(request,response){
        if(request.url===state.fullAt)throw Error('quota')
        table.set(request.url,response.clone())
      }}
    },
    async match(url,{cacheName}){
      state.reads++
      if(state.blockStorage)throw Error('storage unavailable')
      return stores.get(cacheName)?.get(url)?.clone()
    }
  }
  function start(version=name){
    const listeners={}
    const self={registration:{get active(){return state.claims>0}},location:new URL('sw.mjs',root),clients:{claim(){state.claims++}},
      addEventListener:(key,fn)=>listeners[key]=fn}
    const fetch=request=>{
      state.requests.push(request)
      return state.network(request)
    }
    runInNewContext(source.replace(name,version),{self,caches,URL,Request,Response,fetch})
    function emit(action,request){
      let task
      listeners[action]({request,waitUntil:p=>task=p,respondWith:p=>task=p})
      return task
    }
    return {
      install:()=>emit('install'),activate:()=>emit('activate'),
      visit:(path='',options)=>emit('fetch',new Request(new URL(path,root),options))
    }
  }
  return {start,stores,state}
}
const disconnected=()=>{throw Error('offline')}

test('Shell manifest oracle • include every client dependency, omit network state and account credentials',async()=>{
  const {start,stores,state}=fixture()
  await start().install()
  const manifest=new Set(stores.get(name).keys())
  // These two release assets inline their dependencies during staging.
  const bundled=new Set([new URL('marks.mjs',root).href,new URL('../graph/pack.mjs',root).href])
  const expected=new Set([root,root+'hotel.css',root+'fixtures.css'])
  function visit(path,from){
    const url=new URL(path,from).href
    if(expected.has(url))return
    expected.add(url)
    if(bundled.has(url))return
    const script=read(new URL(url).pathname.slice('/try/'.length).replace(/^super\//,'./').replace(/^(community|graph|platforms|player|src)\//,'../$1/'))
    for(const [,child] of script.matchAll(/(?:\bfrom\s*|\bimport\s*\(?\s*)['"](\.\.?\/[^'"]+?\.mjs)['"]/g))visit(child,url)
  }
  visit('main.mjs',root)
  for(const lazy of ['../player/default-controls.mjs','../player/ui-layout-prefs.mjs','../src/ui-layout-prefs.mjs','../community/embed.mjs']){
    expected.add(new URL(lazy,root).href)
  }
  assert.deepEqual(manifest,expected)
  assert.equal(state.requests.length,expected.size)
  for(const request of state.requests){
    assert.equal(request.credentials,'omit')
    assert.equal(request.redirect,'error')
    assert.equal(request.referrerPolicy,'no-referrer')
    assert.equal(request.cache,'no-store')
  }
})

test('Upgrade oracle • incomplete release remains unclaimed, retry activates one complete generation',async()=>{
  const {start,state,stores}=fixture()
  const old=start(previous),fresh=start()
  await old.install()
  await old.activate()
  const urls=[...stores.get(previous).keys()]
  const missing=root+'walk.mjs'
  for(const miss of [
    ()=>new Response('missing',{status:404}),
    url=>asset(url,'login',{'content-type':'text/html'}),
    url=>asset(url,'secret',{vary:'accept-encoding, Cookie'}),
    url=>asset(url,'secret',{vary:'Authorization'}),
    url=>asset(url+'?redirected','redirect'),
    disconnected
  ]){
    state.network=req=>req.url===missing?miss(req.url):asset(req.url,'new')
    await assert.rejects(fresh.install())
    assert.equal(stores.has(name),false)
  }
  state.network=req=>req.url===root?new Response('login',{headers:{'content-type':'text/html'}}):asset(req.url,'new')
  await assert.rejects(fresh.install())
  state.network=req=>asset(req.url,'new')
  state.fullAt=missing
  await assert.rejects(fresh.install(),/quota/)
  assert.equal(stores.has(name),false)
  state.network=disconnected
  assert.equal(await (await old.visit(missing)).text(),'installed')
  assert.equal(state.claims,1)
  state.fullAt=null
  state.network=req=>asset(req.url,'new')
  await fresh.install()
  assert.equal(stores.has(previous),true)
  state.network=disconnected
  assert.equal(await (await old.visit(missing)).text(),'installed')
  await fresh.activate()
  assert.equal(stores.has(previous),false)
  assert.equal(state.claims,2)
  for(const url of urls)assert.equal(await (await fresh.visit(url)).text(),url===root?page+'new':'new')
})

test('Fetch oracle • refuse denied pages, bypass overrides, never persist a runtime response',async()=>{
  const {start,state}=fixture()
  const app=start()
  await app.install()
  const n=state.requests.length
  for(const path of ['?room=other','?server=elsewhere','/api/super/world','../store/api',
    '../store/save-session','../player/?app=bricks','https://other.invalid/try/super/','sw.mjs'])
    assert.equal(app.visit(path),undefined)
  for(const headers of [{Range:'bytes=0-63'},{Authorization:'Bearer test'},{Upgrade:'websocket'}])
    assert.equal(app.visit('main.mjs',{headers}),undefined)
  for(const method of ['HEAD','POST','DELETE'])assert.equal(app.visit('',{method}),undefined)
  assert.equal(state.requests.length,n)
  for(const code of [302,401,403,404,500]){
    state.network=()=>new Response('refused',{status:code})
    assert.equal((await app.visit()).status,code)
  }
  state.network=()=>new Response('personalized')
  assert.equal(await (await app.visit()).text(),'personalized')
  state.blockStorage=true
  assert.equal(await (await app.visit('controls.mjs')).text(),'personalized')
  assert.equal(state.reads,0)
  state.network=disconnected
  assert.equal((await app.visit()).type,'error')
  state.blockStorage=false
  assert.equal(await (await app.visit()).text(),page+'installed')
  assert.equal(await (await app.visit('controls.mjs')).text(),'installed')
})

test('installation drains earlier responses before waiting for all response headers',async()=>{
  const {start,state,stores}=fixture()
  let release
  const later=new Promise(resolve=>{release=resolve})
  let requests=0
  state.network=async req=>{
    if(++requests>4)await later
    return asset(req.url,'installed')
  }
  const old=start(previous)
  const network=state.network
  state.network=req=>asset(req.url,'previous')
  await old.install()
  await old.activate()
  state.network=network
  const pending=start().install()
  await new Promise(resolve=>setImmediate(resolve))
  const streamed=stores.get(name)?.has(root+'main.mjs')
  state.network=disconnected
  assert.equal(await (await old.visit('main.mjs')).text(),'previous')
  release()
  await pending
  assert.ok(streamed,'a queued response cannot depend on all later requests')
  assert.equal(stores.get(name).size,requests)
})

test('a changed worker cannot write over the active cache under the same name',async()=>{
  const {start,state}=fixture()
  const old=start()
  await old.install()
  await old.activate()
  await assert.rejects(start().install(),/new cache generation/)
  state.network=disconnected
  assert.equal(await (await old.visit('main.mjs')).text(),'installed')
})

// #27731: the browser learns every static import of main.mjs from the page,
// so none waits for its parent to download before it is requested, and the
// service worker installs the same graph for the offline shell.
test('Critical path oracle • index.html preloads exactly the static import graph of main.mjs and sw.mjs installs all of it',async()=>{
  const {readFileSync}=await import('node:fs')
  const {dirname,relative,resolve}=await import('node:path')
  const {fileURLToPath}=await import('node:url')
  const here=dirname(fileURLToPath(import.meta.url))
  const staticImport=/^\s*(?:import|export)\s+(?:[^'";]*?\sfrom\s+)?['"](\.{1,2}\/[^'"]+)['"]/gm
  const graph=new Set(),queue=[resolve(here,'main.mjs')]
  while(queue.length){
    const file=queue.shift()
    if(graph.has(file))continue
    graph.add(file)
    for(const m of readFileSync(file,'utf8').matchAll(staticImport))queue.push(resolve(dirname(file),m[1]))
  }
  const asPage=file=>{const r=relative(here,file);return r.startsWith('..')?r:'./'+r}
  const preloaded=[...page.matchAll(/<link rel="modulepreload" href="([^"]+)"/g)].map(m=>m[1])
  assert.equal(new Set(preloaded).size,preloaded.length,'no module is preloaded twice')
  assert.deepEqual([...preloaded].sort(),[...graph].map(asPage).sort())
  const files=new Set(eval(/const files=(\[[^\]]*\])/.exec(source)[1]).map(f=>f.replace(/^\.\//,'')))
  for(const file of graph)assert.ok(files.has(relative(here,file)),`sw.mjs installs ${relative(here,file)}`)
})
