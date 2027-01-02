// Cache only the public, unpersonalized hotel shell. Never intercept API, account or chat traffic.
const cacheName='id-super-shell-55'
const files=['./','hotel.css','fixtures.css','main.mjs','admin.mjs','camera.mjs','controls.mjs','touch.mjs','walk.mjs','cabinet.mjs','arcade-games.mjs','cabinet-registry.mjs','cards.mjs','contacts.mjs','places.mjs','room-text.mjs','art.mjs','expressions.mjs','avatars/actions.mjs','marks.mjs','boards.mjs','wardrobe.mjs','atmosphere.mjs','backroom.mjs','curation.mjs','events.mjs','floor.mjs','graph-sync.mjs','history.mjs','labels.mjs','music-jukebox.mjs','play.mjs','postcards.mjs','rally.mjs','lanterns.mjs','scores.mjs','sdk.mjs','segments.mjs','safety.mjs','chat-log.mjs','forums.mjs','command-host.mjs','commands.mjs','command-config.mjs','sync.mjs','theme-dag.mjs','tube.mjs','warehouse-placement.mjs','../community/portraits.mjs','../community/embed.mjs','../community/presence.mjs','../platforms/first-load-notice.mjs','../platforms/notices-panel.mjs','../platforms/system-registry.mjs','../src/board-specs.mjs','../src/ui-layout-prefs.mjs','../player/club/identity.mjs','../player/virtual-stick.mjs','../player/default-controls.mjs','../player/ui-layout-prefs.mjs','../graph/pack.mjs']
const urls=new Set(files.map(f=>new URL(f,self.location).href))

// Bump cacheName when releasing a new shell. Public starter assets carry
// private/no-store even though their producer strips cookies. Fetch just the
// fixed manifest without credentials, parameters, referrers or redirects.
// Never promote a runtime navigation or an account's response into this set.
async function asset(url){
  const request=new Request(url,{credentials:'omit',redirect:'error',cache:'no-store',referrerPolicy:'no-referrer'})
  const response=await fetch(request)
  const vary=response.headers.get('vary')||''
  const type=(response.headers.get('content-type')||'').split(';')[0].trim().toLowerCase()
  const expected=url.endsWith('.mjs')?/^(application|text)\/(java|ecma)script$/.test(type):
    url.endsWith('.css')?type==='text/css':type==='text/html'
  if(response.status!==200||response.redirected||response.url!==url||!expected||
    vary.split(',').some(key=>/^(cookie|authorization|\*)$/i.test(key.trim()))){
    void response.body?.cancel().catch(()=>{})
    throw Error('Unexpected Super shell response')
  }
  if(type==='text/html'){
    const html=await response.clone().text()
    if(!html.includes('id="world"')||!html.includes('src="./main.mjs"')||!html.includes('href="./hotel.css"')||!html.includes('href="./fixtures.css"')){
      void response.body?.cancel().catch(()=>{})
      throw Error('Missing Super shell')
    }
  }
  return {request,response}
}

async function install(){
  // Drain each validated response into the new generation immediately. A
  // browser may stall further requests while earlier bodies are unread.
  // This worker cannot activate until all writes succeed. On failure,
  // wait for every sibling before dropping the incomplete generation.
  if(self.registration?.active&&(await caches.keys()).includes(cacheName))
    throw Error('Super shell update needs a new cache generation')
  const cache=await caches.open(cacheName)
  const writes=await Promise.allSettled([...urls].map(async url=>{
    const {request,response}=await asset(url)
    await cache.put(request,response)
  }))
  const failure=writes.find(item=>item.status==='rejected')
  if(failure){
    await caches.delete(cacheName)
    throw failure.reason
  }
}
self.addEventListener('install',event=>event.waitUntil(install()))
self.addEventListener('activate',event=>event.waitUntil((async()=>{
  for(const name of await caches.keys())if(/^id-super-shell-\d+$/.test(name)&&name!==cacheName)await caches.delete(name)
  await self.clients.claim()
})()))

async function load(request){
  // A real HTTP refusal always wins. Storage denial cannot break online
  // launches. Only a transport failure may read the installed snapshot.
  try{return await fetch(request)}
  catch{
    try{return await caches.match(request.url,{cacheName})||Response.error()}
    catch{return Response.error()}
  }
}
self.addEventListener('fetch',event=>{
  const {request}=event
  if(request.method!=='GET'||!urls.has(request.url)||request.headers.has('range')||
    request.headers.has('authorization')||request.headers.has('upgrade'))return
  event.respondWith(load(request))
})
