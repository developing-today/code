// Cache only the public, unpersonalized hotel shell. Never intercept API, account or chat traffic.
const cacheName='id-super-shell-15'
const files=['./','hotel.css','main.mjs','camera.mjs','controls.mjs','touch.mjs','walk.mjs','cabinet.mjs','contacts.mjs','places.mjs','room-text.mjs','art.mjs','expressions.mjs','avatars/actions.mjs','marks.mjs','boards.mjs','wardrobe.mjs','atmosphere.mjs','backroom.mjs','curation.mjs','events.mjs','floor.mjs','history.mjs','labels.mjs','play.mjs','postcards.mjs','rally.mjs','lanterns.mjs','scores.mjs','sdk.mjs','segments.mjs','safety.mjs','sync.mjs','tube.mjs','../community/portraits.mjs','../player/club/identity.mjs','../graph/pack.mjs']
const urls=new Set(files.map(f=>new URL(f,self.location).href))
self.addEventListener('install',e=>e.waitUntil(caches.open(cacheName).then(c=>c.addAll(files))))
self.addEventListener('activate',e=>e.waitUntil((async()=>{
  for(const name of await caches.keys())if(name.startsWith('id-super-shell-')&&name!==cacheName)await caches.delete(name)
  await self.clients.claim()
})()))
self.addEventListener('fetch',e=>{
  if(e.request.method!=='GET'||!urls.has(e.request.url))return
  e.respondWith((async()=>{
    const c=await caches.open(cacheName)
    try {
      const response=await fetch(e.request)
      if(response.ok&&!response.redirected)await c.put(e.request,response.clone()).catch(()=>{})
      return response
    }catch{return await c.match(e.request)||Response.error()}
  })())
})
