import {test} from 'node:test'
import assert from 'node:assert/strict'
import {CABINET_VIDEO_POOL_MAX,art,createCabinetMediaLoader} from './art.mjs'
import {
  GENRE_SCREEN_MOTIFS,
  cabinetScreenSourceRect,
  cabinetView,
  genreCabinetIconUrl,
  genreScreenMotif,
  normalizeGenreSlug,
  resolveCabinetImageChain,
  resolvePrimaryGenre,
} from './cabinet.mjs'
import {catalog} from './play.mjs'

function makeCanvasRecorder(extra={}) {
  let depth=0
  const rects=[],draws=[],labels=[]
  const c=new Proxy({
    save(){depth++},
    restore(){assert.ok(--depth>=0,'unbalanced restore')},
    createRadialGradient(){return {addColorStop(){}}},
    fillText(s){labels.push(s)},
    fillRect(...args){
      assert.ok(args.every(Number.isFinite),'fillRect args must be finite')
      rects.push([...args,this.fillStyle])
    },
    drawImage(...args){draws.push(args)},
    ...extra,
  },{get:(o,key)=>key in o?o[key]:(()=>{})})
  return {c,rects,draws,labels,balanced:()=>assert.equal(depth,0)}
}

function captureScreenSignature(draw,game,extra={}) {
  const rec=makeCanvasRecorder(extra)
  draw(rec.c,{x:0,y:0,game,facing:'south'})
  rec.balanced()
  // Isolate calls made inside the clipped 40x29 cabinet screen region
  // (after c.translate(-20,-48) and c.rect(0,0,40,29)).
  return JSON.stringify(rec.rects.filter(([x,y,w,h])=>x>=0&&y>=0&&w<=40&&h<=29))
}

test('oracle: resolveCabinetImageChain priority, deduplication, and strict CSP/same-origin rejection',()=>{
  const origin='https://launchpad.test'
  assert.deepEqual(
    resolveCabinetImageChain({
      id:'chess',
      image:'/try/store/screenshots/chess.png',
      cabinetIcon:'/try/store/cabinet-icons/chess.svg',
      primaryGenre:'board',
    },origin),
    [
      '/try/store/screenshots/chess.png',
      '/try/store/cabinet-icons/chess.svg',
      '/try/store/cabinet-icons/genres/board.svg',
      '/try/store/cabinet-icons/genres/default.svg',
    ],
  )

  // Absolute same-origin URL normalized to relative /try/... path & deduplicated.
  assert.deepEqual(
    resolveCabinetImageChain({
      id:'chess',
      image:'https://launchpad.test/try/store/cabinet-icons/chess.svg',
      cabinetIcon:'/try/store/cabinet-icons/chess.svg',
      primaryGenre:'default',
    },origin),
    [
      '/try/store/cabinet-icons/chess.svg',
      '/try/store/cabinet-icons/genres/default.svg',
    ],
  )

  // Derived cabinetIcon from valid id when cabinetIcon field omitted.
  assert.deepEqual(
    resolveCabinetImageChain({id:'burrow-bell',genres:['roguelike']},origin),
    [
      '/try/store/cabinet-icons/burrow-bell.svg',
      '/try/store/cabinet-icons/genres/roguelike.svg',
      '/try/store/cabinet-icons/genres/default.svg',
    ],
  )

  // Reject unsafe URLs: cross-origin, javascript:, data:, protocol-relative //,
  // path traversal (.. and %2e%2e), whitespace, control chars, credentials, non-/try/, backslash.
  const unsafe=[
    'https://evil.example/try/store/x.png',
    'http://launchpad.test/try/store/x.png',
    'javascript:alert(1)',
    'data:image/svg+xml,<svg/>',
    '//evil.example/try/store/x.png',
    '/try/store/../secret.svg',
    '/try/store/%2e%2e/secret.svg',
    '/try/store/bad path.svg',
    '/try/store/bad\npath.svg',
    '/try/store/bad\u0000path.svg',
    'https://user:pass@launchpad.test/try/store/x.png',
    'https://:@launchpad.test/try/store/x.png',
    '/static/not-try.png',
    '/try/store/bad\\path.svg',
    '/try//store/double.svg',
  ]
  for(const bad of unsafe){
    const chain=resolveCabinetImageChain({id:'../invalid',image:bad,cabinetIcon:bad,category:'game'},origin)
    assert.deepEqual(
      chain,
      [
        '/try/store/cabinet-icons/genres/arcade.svg',
        '/try/store/cabinet-icons/genres/default.svg',
      ],
      `unsafe URL must be rejected: ${JSON.stringify(bad)}`,
    )
  }

  // Invalid id must not produce /try/store/cabinet-icons/<id>.svg fallback.
  assert.deepEqual(
    resolveCabinetImageChain({id:'UPPER_INVALID',category:'utility'},origin),
    [
      '/try/store/cabinet-icons/genres/utility.svg',
      '/try/store/cabinet-icons/genres/default.svg',
    ],
  )
})

test('oracle: normalizeGenreSlug, resolvePrimaryGenre, genreCabinetIconUrl, and genreScreenMotif determinism',()=>{
  assert.equal(normalizeGenreSlug('  Action RPG  '),'action-rpg')
  assert.equal(normalizeGenreSlug('precision_platformer'),'precision-platformer')
  assert.equal(normalizeGenreSlug('a'.repeat(32)),'a'.repeat(32))
  assert.equal(normalizeGenreSlug('a'.repeat(33)),null)
  assert.equal(normalizeGenreSlug('bad/slug'),null)
  assert.equal(normalizeGenreSlug(''),null)
  assert.equal(normalizeGenreSlug(null),null)
  assert.equal(normalizeGenreSlug('---'),null)

  assert.equal(resolvePrimaryGenre({primaryGenre:'Card',genres:['board'],category:'game'}),'card')
  assert.equal(resolvePrimaryGenre({genres:['Roguelike','rpg'],category:'game'}),'roguelike')
  assert.equal(resolvePrimaryGenre({category:'game'}),'arcade')
  assert.equal(resolvePrimaryGenre({category:'tool'}),'productivity')
  assert.equal(resolvePrimaryGenre({category:'utility'}),'utility')
  assert.equal(resolvePrimaryGenre({category:'social'}),'social')
  assert.equal(resolvePrimaryGenre({category:'simulation'}),'simulation')
  assert.equal(resolvePrimaryGenre({category:'platform'}),'platform')
  assert.equal(resolvePrimaryGenre({category:'unknown-cat'}),'default')
  assert.equal(resolvePrimaryGenre(null),'default')

  assert.equal(genreCabinetIconUrl('Card'),'/try/store/cabinet-icons/genres/card.svg')
  assert.equal(genreCabinetIconUrl('bad/slug'),'/try/store/cabinet-icons/genres/default.svg')
  assert.equal(genreCabinetIconUrl(undefined),'/try/store/cabinet-icons/genres/default.svg')

  const motifSet=new Set(GENRE_SCREEN_MOTIFS)
  assert.equal(motifSet.size,13)
  for(const motif of GENRE_SCREEN_MOTIFS){
    assert.equal(genreScreenMotif(motif),motif)
  }
  const mappings=[
    ['dungeon-crawler','roguelike'],
    ['tactics','board'],
    ['deckbuilder','card'],
    ['push-your-luck','dice'],
    ['logic','puzzle'],
    ['racing','arcade'],
    ['sandbox','simulation'],
    ['bbs-door','programming'],
    ['mmo','mmorpg'],
    ['chat','social'],
    ['rhythm','music'],
    ['calculator','utility'],
    ['platform','platform'],
    ['default','arcade'],
    ['totally-unknown-genre','arcade'],
    ['','arcade'],
  ]
  for(const [input,expected] of mappings){
    assert.equal(genreScreenMotif(input),expected,`genre ${input} -> ${expected}`)
    assert.ok(motifSet.has(genreScreenMotif(input)))
  }
})

test('oracle: art() cabinet image loading wakes on load, cover-crops, advances chain on error without retry loops, and caps cache at 512',t=>{
  const images=[]
  const prevImage=Object.getOwnPropertyDescriptor(globalThis,'Image')
  const prevLocation=Object.getOwnPropertyDescriptor(globalThis,'location')
  t.after(()=>{
    if(prevImage)Object.defineProperty(globalThis,'Image',prevImage);else delete globalThis.Image
    if(prevLocation)Object.defineProperty(globalThis,'location',prevLocation);else delete globalThis.location
  })
  globalThis.location={origin:'https://launchpad.test'}
  globalThis.Image=class{
    complete=false
    naturalWidth=0
    naturalHeight=0
    src=''
    onload=null
    onerror=null
    constructor(){images.push(this)}
  }

  let wakes=0
  const {cabinet}=art({player:{id:'me'},people:()=>[],online:()=>true,wake(){wakes++}})
  const game={
    id:'test-card',
    title:'Test Card',
    image:'/try/store/screenshots/test-card.png',
    cabinetIcon:'/try/store/cabinet-icons/test-card.svg',
    primaryGenre:'card',
  }

  // First draw initiates loading chain[0] and falls back to procedural screen while loading.
  const firstRec=makeCanvasRecorder()
  cabinet(firstRec.c,{x:0,y:0,game,facing:'south'})
  firstRec.balanced()
  assert.equal(images.length,1)
  assert.equal(images[0].src,'/try/store/screenshots/test-card.png')
  assert.equal(firstRec.draws.length,0)
  assert.equal(wakes,0)

  // Resolving chain[0] wakes once and subsequent draws cover-crop into 40x29 via 9-arg drawImage.
  images[0].complete=true
  images[0].naturalWidth=80
  images[0].naturalHeight=40 // 2:1 wider than 40:29 -> sw = 40*(40/29), sh = 40, sx = (80-sw)/2, sy = 0
  images[0].onload()
  assert.equal(wakes,1)
  images[0].onload()
  assert.equal(wakes,1,'duplicate onload ignored')

  const loadedRec=makeCanvasRecorder()
  cabinet(loadedRec.c,{x:0,y:0,game,facing:'south'})
  loadedRec.balanced()
  assert.equal(loadedRec.draws.length,1)
  assert.equal(loadedRec.draws[0].length,9,'must invoke 9-arg drawImage')
  const [,sx,sy,sw,sh,dx,dy,dw,dh]=loadedRec.draws[0]
  const expectedSw=40*(40/29)
  assert.ok(Math.abs(sx-(80-expectedSw)/2)<1e-6)
  assert.equal(sy,0)
  assert.ok(Math.abs(sw-expectedSw)<1e-6)
  assert.equal(sh,40)
  assert.equal(dx,0)
  assert.equal(dy,0)
  assert.equal(dw,40)
  assert.equal(dh,29)

  // Error chain progression: image -> cabinetIcon -> genre SVG -> default.svg -> exhausted (no retry loop).
  const failGame={
    id:'fail-game',
    title:'Fail',
    image:'/try/store/screenshots/fail.png',
    cabinetIcon:'/try/store/cabinet-icons/fail.svg',
    primaryGenre:'puzzle',
  }
  cabinet(makeCanvasRecorder().c,{x:0,y:0,game:failGame,facing:'south'})
  const start=images.length-1
  assert.equal(images[start].src,'/try/store/screenshots/fail.png')
  images[start].onerror()
  assert.equal(images.length,start+2)
  assert.equal(images[start+1].src,'/try/store/cabinet-icons/fail.svg')
  // Late onload on failed first image must not wake.
  images[start].complete=true;images[start].naturalWidth=40
  images[start].onload()
  assert.equal(wakes,1)

  images[start+1].onerror()
  assert.equal(images.length,start+3)
  assert.equal(images[start+2].src,'/try/store/cabinet-icons/genres/puzzle.svg')

  images[start+2].onerror()
  assert.equal(images.length,start+4)
  assert.equal(images[start+3].src,'/try/store/cabinet-icons/genres/default.svg')

  images[start+3].onerror()
  assert.equal(images.length,start+4,'no retries after exhausting chain')
  cabinet(makeCanvasRecorder().c,{x:0,y:0,game:failGame,facing:'south'})
  cabinet(makeCanvasRecorder().c,{x:0,y:0,game:failGame,facing:'south'})
  assert.equal(images.length,start+4,'exhausted entry must not retry in render loop')

  // Cache cap 512: adding 514 distinct games evicts oldest entry (`game`).
  const beforeEvict=images.length
  for(let i=0;i<514;i++){
    cabinet(makeCanvasRecorder().c,{x:0,y:0,game:{id:`cap-${i}`,title:'C',primaryGenre:'arcade'},facing:'south'})
  }
  assert.equal(images.length,beforeEvict+514)
  cabinet(makeCanvasRecorder().c,{x:0,y:0,game,facing:'south'})
  assert.equal(images.length,beforeEvict+515,'oldest entry must have been evicted at 512 cap')
})

test('oracle: headless canvas fallback renders distinct genre motifs and preserves lanterns custom screen',t=>{
  const prevImage=Object.getOwnPropertyDescriptor(globalThis,'Image')
  t.after(()=>{
    if(prevImage)Object.defineProperty(globalThis,'Image',prevImage);else delete globalThis.Image
  })
  delete globalThis.Image

  const {cabinet}=art({player:{id:'me'},people:()=>[],online:()=>false,stage:()=>({still:true})})
  // Use identical id-derived color seed? No, compare full screen rect arrays for all 13 motifs.
  const sigs=new Map()
  for(const motif of GENRE_SCREEN_MOTIFS){
    sigs.set(motif,captureScreenSignature(cabinet,{id:'same-id',title:'Same',primaryGenre:motif}))
  }
  const keyMotifs=['card','roguelike','board','music','utility']
  assert.equal(new Set(keyMotifs.map(m=>sigs.get(m))).size,keyMotifs.length)
  assert.equal(sigs.size,13)
  assert.equal(new Set(sigs.values()).size,13,'all 13 genre motifs must render distinct screens')

  // Lanterns keeps its custom screen distinct from generic arcade motif.
  const lanternsSig=captureScreenSignature(cabinet,{id:'lanterns',title:'Lanterns',primaryGenre:'arcade'})
  const arcadeSig=captureScreenSignature(cabinet,{id:'other',title:'Other',primaryGenre:'arcade'})
  assert.notEqual(lanternsSig,arcadeSig)
})

test('oracle: cabinetView header icon walks image chain with onerror fallback and cleans up on close',t=>{
  const prevDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const prevLocation=Object.getOwnPropertyDescriptor(globalThis,'location')
  t.after(()=>{
    if(prevDoc)Object.defineProperty(globalThis,'document',prevDoc);else delete globalThis.document
    if(prevLocation)Object.defineProperty(globalThis,'location',prevLocation);else delete globalThis.location
  })
  globalThis.location={origin:'https://launchpad.test'}
  const created=[]
  const makeEl=tag=>{
    const el={
      tagName:tag.toUpperCase(),
      className:'',
      children:[],
      attrs:{},
      hidden:false,
      onerror:null,
      classList:{add(){},remove(){},toggle(){}},
      setAttribute(k,v){this.attrs[k]=String(v)},
      getAttribute(k){return this.attrs[k]??null},
      insertBefore(node){this.children.unshift(node);return node},
      remove(){this.removed=true},
    }
    created.push(el)
    return el
  }
  const exit=makeEl('button')
  const header=makeEl('header')
  header.querySelector=sel=>sel==='#exit'?exit:null
  const dialog=makeEl('dialog')
  dialog.querySelector=sel=>sel==='header'?header:null
  globalThis.document={
    createElement:makeEl,
    fullscreenElement:null,
    fullscreenEnabled:false,
    addEventListener(){},
    removeEventListener(){},
  }
  let closeCb=null
  const api={onClose:fn=>{closeCb=fn},currentGame:{
    id:'bridge',
    title:'Bridge',
    image:'/try/store/screenshots/bridge.png',
    cabinetIcon:'/try/store/cabinet-icons/bridge.svg',
    primaryGenre:'card',
  }}
  cabinetView(api,dialog,null,{})
  const icon=created.find(el=>el.tagName==='IMG')
  assert.ok(icon,'expected header icon img')
  assert.equal(icon.className,'cabinet-header-icon')
  assert.equal(icon.src,'/try/store/screenshots/bridge.png')
  assert.equal(icon.style,undefined,'must not set inline style on header icon')
  icon.onerror()
  assert.equal(icon.src,'/try/store/cabinet-icons/bridge.svg')
  icon.onerror()
  assert.equal(icon.src,'/try/store/cabinet-icons/genres/card.svg')
  icon.onerror()
  assert.equal(icon.src,'/try/store/cabinet-icons/genres/default.svg')
  icon.onerror()
  assert.equal(icon.hidden,true)
  assert.equal(icon.onerror,null)
  closeCb()
  assert.equal(icon.removed,true)
})

test('oracle: play.mjs catalog() preserves primaryGenre/image/screenshot and populates offline fallback entries',()=>{
  // Offline fallback: empty listings -> rally + all 23 other first entries populated.
  const offline=catalog([])
  assert.equal(offline.length,24)
  assert.equal(offline[0].id,'rally')
  for(const entry of offline){
    assert.ok(typeof entry.primaryGenre==='string'&&entry.primaryGenre.length>0,`${entry.id} missing primaryGenre`)
    assert.ok(Array.isArray(entry.genres)&&entry.genres.length>=1,`${entry.id} missing genres`)
    assert.equal(entry.genres[0],entry.primaryGenre,`${entry.id} genres[0] must equal primaryGenre`)
    assert.equal(entry.cabinetIcon,`/try/store/cabinet-icons/${entry.id}.svg`)
  }

  // Live listings preserve primaryGenre, image, screenshot, cabinetIcon, genres,
  // and derive primaryGenre from genres[0] or category when omitted.
  const live=catalog([
    {
      id:'live-full',
      title:'Live Full',
      namespace:'id',
      launch:'/try/player/?app=live-full',
      primaryGenre:'card',
      genres:['card','tabletop'],
      image:'/try/store/screenshots/live-full.png',
      screenshot:'/try/store/screenshots/live-full-full.png',
      cabinetIcon:'/try/store/cabinet-icons/live-full.svg',
    },
    {
      id:'live-from-genres',
      title:'From Genres',
      namespace:'id',
      launch:'/try/player/?app=live-from-genres',
      genres:['roguelike','rpg'],
      category:'game',
    },
    {
      id:'live-from-cat',
      title:'From Cat',
      namespace:'id',
      launch:'/try/player/?app=live-from-cat',
      category:'utility',
    },
    {
      id:'live-default',
      title:'Default',
      namespace:'id',
      launch:'/try/player/?app=live-default',
    },
  ])
  const byId=new Map(live.map(item=>[item.id,item]))
  assert.equal(byId.get('live-full').primaryGenre,'card')
  assert.equal(byId.get('live-full').image,'/try/store/screenshots/live-full.png')
  assert.equal(byId.get('live-full').screenshot,'/try/store/screenshots/live-full-full.png')
  assert.equal(byId.get('live-full').cabinetIcon,'/try/store/cabinet-icons/live-full.svg')
  assert.equal(byId.get('live-from-genres').primaryGenre,'roguelike')
  assert.equal(byId.get('live-from-cat').primaryGenre,'utility')
  assert.equal(byId.get('live-default').primaryGenre,'arcade')
})

test('oracle: cabinetScreenSourceRect crops 64x80 cabinet SVGs to CRT rect, cover-crops app covers, handles invalid dims, and drives 9-arg drawImage',t=>{
  // Generated cabinet icon SVG exact inner CRT crop (12, 21, 40, 26) at 64x80 and scaled at 128x160.
  assert.deepEqual(
    cabinetScreenSourceRect('/try/store/cabinet-icons/chess.svg',64,80),
    {sx:12,sy:21,sw:40,sh:26},
  )
  assert.deepEqual(
    cabinetScreenSourceRect('/try/store/cabinet-icons/chess.svg?v=2#screen',128,160),
    {sx:24,sy:42,sw:80,sh:52},
  )
  assert.deepEqual(
    cabinetScreenSourceRect('/try/store/cabinet-icons/genres/board.svg',64,80),
    {sx:12,sy:21,sw:40,sh:26},
  )
  assert.deepEqual(
    cabinetScreenSourceRect('https://launchpad.test/try/store/cabinet-icons/genres/default.svg?rev=5',128,160),
    {sx:24,sy:42,sw:80,sh:52},
  )

  // Real app cover images: centered aspect-preserving cover-crop fitting 40x29.
  const wide=cabinetScreenSourceRect('/try/store/screenshots/wide.png',200,100,40,29)
  const expectedWideSw=100*(40/29)
  assert.ok(Math.abs(wide.sx-(200-expectedWideSw)/2)<1e-9)
  assert.equal(wide.sy,0)
  assert.ok(Math.abs(wide.sw-expectedWideSw)<1e-9)
  assert.equal(wide.sh,100)

  const tall=cabinetScreenSourceRect('/try/assets/tall-cover.png',40,80,40,29)
  assert.equal(tall.sx,0)
  assert.ok(Math.abs(tall.sy-25.5)<1e-9)
  assert.equal(tall.sw,40)
  assert.equal(tall.sh,29)

  // Invalid / zero / negative / non-finite dimensions return null.
  for(const args of [
    ['/try/store/cabinet-icons/chess.svg',0,80],
    ['/try/store/cabinet-icons/chess.svg',64,0],
    ['/try/store/cabinet-icons/chess.svg',-64,80],
    ['/try/store/cabinet-icons/chess.svg',NaN,80],
    ['/try/store/cabinet-icons/chess.svg',64,Infinity],
    ['/try/store/screenshots/a.png',80,40,0,29],
    ['/try/store/screenshots/a.png',80,40,40,NaN],
  ]){
    assert.equal(cabinetScreenSourceRect(...args),null,`expected null for ${JSON.stringify(args)}`)
  }

  // art.mjs invokes 9-arg drawImage with the exact cropped CRT source rect and (0, 0, 40, 29) destination.
  const images=[]
  const prevImage=Object.getOwnPropertyDescriptor(globalThis,'Image')
  const prevLocation=Object.getOwnPropertyDescriptor(globalThis,'location')
  t.after(()=>{
    if(prevImage)Object.defineProperty(globalThis,'Image',prevImage);else delete globalThis.Image
    if(prevLocation)Object.defineProperty(globalThis,'location',prevLocation);else delete globalThis.location
  })
  globalThis.location={origin:'https://launchpad.test'}
  globalThis.Image=class{
    complete=false
    naturalWidth=0
    naturalHeight=0
    src=''
    onload=null
    onerror=null
    constructor(){images.push(this)}
  }

  const {cabinet}=art({player:{id:'me'},people:()=>[],online:()=>false})
  const svgGame={id:'chess',title:'Chess',primaryGenre:'board'}
  cabinet(makeCanvasRecorder().c,{x:0,y:0,game:svgGame,facing:'south'})
  assert.equal(images[0].src,'/try/store/cabinet-icons/chess.svg')
  images[0].complete=true
  images[0].naturalWidth=64
  images[0].naturalHeight=80
  images[0].onload()

  const rec=makeCanvasRecorder()
  cabinet(rec.c,{x:0,y:0,game:svgGame,facing:'south'})
  rec.balanced()
  assert.equal(rec.draws.length,1)
  assert.deepEqual(rec.draws[0],[images[0],12,21,40,26,0,0,40,29])

  // Falling back from failing cabinet icon to genre SVG still crops the resolved genre SVG URL.
  const genreGame={id:'missing-icon',title:'Missing',primaryGenre:'card'}
  cabinet(makeCanvasRecorder().c,{x:0,y:0,game:genreGame,facing:'south'})
  const start=images.length-1
  images[start].onerror()
  assert.equal(images[start+1].src,'/try/store/cabinet-icons/genres/card.svg')
  images[start+1].complete=true
  images[start+1].naturalWidth=128
  images[start+1].naturalHeight=160
  images[start+1].onload()

  const genreRec=makeCanvasRecorder()
  cabinet(genreRec.c,{x:0,y:0,game:genreGame,facing:'south'})
  genreRec.balanced()
  assert.equal(genreRec.draws.length,1)
  assert.deepEqual(genreRec.draws[0],[images[start+1],24,42,80,52,0,0,40,29])

  // Invalid dimensions after load fall back cleanly to procedural genre motif instead of drawing.
  const badDimGame={id:'bad-dim',title:'Bad',image:'/try/store/screenshots/bad.png',primaryGenre:'music'}
  cabinet(makeCanvasRecorder().c,{x:0,y:0,game:badDimGame,facing:'south'})
  const badImg=images[images.length-1]
  badImg.complete=true
  badImg.naturalWidth=64
  badImg.naturalHeight=-5
  const badRec=makeCanvasRecorder()
  cabinet(badRec.c,{x:0,y:0,game:badDimGame,facing:'south'})
  badRec.balanced()
  assert.equal(badRec.draws.length,0,'invalid rect must fall back to procedural motif')
})

test('Race cabinets oracle • every featured race has its own cabinet picture',async()=>{
  const {access}=await import('node:fs/promises')
  for(const id of ['summit-circuit','windward','powder-gates','skyline-roll','driftline'])
    await access(new URL('../store/cabinet-icons/'+id+'.svg',import.meta.url))
})

test('oracle: play.mjs catalog() preserves demoGif, demoMp4, demoFrames, and mediaTiers',()=>{
  const live=catalog([
    {
      id:'chess',
      title:'Chess',
      namespace:'id',
      launch:'/try/player/?app=chess',
      primaryGenre:'board',
      cabinetIcon:'/try/store/cabinet-icons/chess.svg',
      screenshot:'/try/store/screenshots/chess.png',
      demoGif:'/try/store/demos/chess.gif',
      demoMp4:'/try/store/demos/chess.mp4',
      demoFrames:['/try/store/demos/chess-f1.png','/try/store/demos/chess-f2.png'],
      mediaTiers:{
        thumb32:'/try/store/cabinet-icons/chess-32.png',
        mid64:'/try/store/cabinet-icons/chess-64.png',
        hi128:'/try/store/cabinet-icons/chess-128.png',
      },
    },
  ])
  const entry=live.find(item=>item.id==='chess')
  assert.ok(entry,'chess entry present')
  assert.equal(entry.demoGif,'/try/store/demos/chess.gif')
  assert.equal(entry.demoMp4,'/try/store/demos/chess.mp4')
  assert.deepEqual(entry.demoFrames,['/try/store/demos/chess-f1.png','/try/store/demos/chess-f2.png'])
  assert.deepEqual(entry.mediaTiers,{
    thumb32:'/try/store/cabinet-icons/chess-32.png',
    mid64:'/try/store/cabinet-icons/chess-64.png',
    hi128:'/try/store/cabinet-icons/chess-128.png',
  })
})

test('oracle: art() scale-aware desiredPx loads 32 -> 64 -> 128 -> 256 progressively and falls back to first-frame before genre',t=>{
  const images=[]
  const prevImage=Object.getOwnPropertyDescriptor(globalThis,'Image')
  const prevLocation=Object.getOwnPropertyDescriptor(globalThis,'location')
  t.after(()=>{
    if(prevImage)Object.defineProperty(globalThis,'Image',prevImage);else delete globalThis.Image
    if(prevLocation)Object.defineProperty(globalThis,'location',prevLocation);else delete globalThis.location
  })
  globalThis.location={origin:'https://launchpad.test'}
  globalThis.Image=class{
    complete=false
    naturalWidth=0
    naturalHeight=0
    src=''
    onload=null
    onerror=null
    constructor(){images.push(this)}
  }

  const {cabinet}=art({player:{id:'me'},people:()=>[],online:()=>false,stage:()=>({still:true})})
  const game={
    id:'prog-game',
    title:'Progressive',
    primaryGenre:'arcade',
    screenshot:'/try/store/screenshots/prog-game.png',
    cabinetIcon:'/try/store/cabinet-icons/prog-game.svg',
    mediaTiers:{
      thumb32:'/try/store/cabinet-icons/prog-game-32.png',
      mid64:'/try/store/cabinet-icons/prog-game-64.png',
      hi128:'/try/store/cabinet-icons/prog-game-128.png',
    },
  }

  // Zoomed-out transform (scale 0.5 -> 40*0.5 = 20px <= 32): only loads thumb32.
  const zoomedOutRec=makeCanvasRecorder({getTransform:()=>({a:0.5,b:0,c:0,d:0.5})})
  cabinet(zoomedOutRec.c,{x:0,y:0,game,facing:'south'})
  assert.deepEqual(images.map(i=>i.src),['/try/store/cabinet-icons/prog-game-32.png'])

  // 1x transform (40px > 32, <= 64): upgrades to mid64 without eagerly fetching hi128.
  const midRec=makeCanvasRecorder({getTransform:()=>({a:1,b:0,c:0,d:1})})
  cabinet(midRec.c,{x:0,y:0,game,facing:'south'})
  assert.deepEqual(images.map(i=>i.src),[
    '/try/store/cabinet-icons/prog-game-32.png',
    '/try/store/cabinet-icons/prog-game-64.png',
  ])

  // 2x transform (80px > 64, <= 128): upgrades to hi128.
  const hiRec=makeCanvasRecorder({getTransform:()=>({a:2,b:0,c:0,d:2})})
  cabinet(hiRec.c,{x:0,y:0,game,facing:'south'})
  assert.deepEqual(images.map(i=>i.src),[
    '/try/store/cabinet-icons/prog-game-32.png',
    '/try/store/cabinet-icons/prog-game-64.png',
    '/try/store/cabinet-icons/prog-game-128.png',
  ])

  // 4x transform (160px > 128): requests dynamic 256px resize fallback.
  const dynRec=makeCanvasRecorder({getTransform:()=>({a:4,b:0,c:0,d:4})})
  cabinet(dynRec.c,{x:0,y:0,game,facing:'south'})
  assert.equal(images[3].src,'/try/media/resize?src=%2Ftry%2Fstore%2Fscreenshots%2Fprog-game.png&w=256')

  // First-frame fallback before genre placeholder when thumb32 fails.
  const fbGame={
    id:'fb-game',
    title:'Fallback',
    primaryGenre:'puzzle',
    screenshot:'/try/store/screenshots/fb-game.png',
    mediaTiers:{thumb32:'/try/store/cabinet-icons/fb-game-32.png'},
  }
  const beforeFb=images.length
  cabinet(makeCanvasRecorder({getTransform:()=>({a:0.5,b:0,c:0,d:0.5})}).c,{x:0,y:0,game:fbGame,facing:'south'})
  assert.equal(images[beforeFb].src,'/try/store/cabinet-icons/fb-game-32.png')
  images[beforeFb].onerror()
  assert.equal(images[beforeFb+1].src,'/try/store/screenshots/fb-game.png','must fall back to screenshot first-frame before genre placeholder')
})

test('oracle: art() animates demoFrames and supports muted looping demoMp4 video playback on Canvas 2D cabinets',t=>{
  const images=[],videos=[]
  const prevImage=Object.getOwnPropertyDescriptor(globalThis,'Image')
  const prevDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const prevLocation=Object.getOwnPropertyDescriptor(globalThis,'location')
  const prevNow=Date.now
  t.after(()=>{
    Date.now=prevNow
    if(prevImage)Object.defineProperty(globalThis,'Image',prevImage);else delete globalThis.Image
    if(prevDoc)Object.defineProperty(globalThis,'document',prevDoc);else delete globalThis.document
    if(prevLocation)Object.defineProperty(globalThis,'location',prevLocation);else delete globalThis.location
  })
  globalThis.location={origin:'https://launchpad.test'}
  globalThis.Image=class{
    complete=false
    naturalWidth=0
    naturalHeight=0
    src=''
    onload=null
    onerror=null
    constructor(){images.push(this)}
  }
  globalThis.document={
    createElement(tag){
      const el={
        tagName:tag.toUpperCase(),
        attrs:{},
        readyState:0,
        videoWidth:0,
        videoHeight:0,
        setAttribute(k,v){this.attrs[k]=String(v)},
        addEventListener(){},
        play(){return Promise.resolve()},
      }
      if(tag==='video')videos.push(el)
      return el
    },
  }

  const {cabinet}=art({player:{id:'me'},people:()=>[],online:()=>false,stage:()=>({still:false})})
  const frameGame={
    id:'anim-frames',
    title:'Anim Frames',
    primaryGenre:'arcade',
    demoFrames:['/try/store/demos/anim-1.png','/try/store/demos/anim-2.png'],
  }
  Date.now=()=>0
  cabinet(makeCanvasRecorder().c,{x:0,y:0,game:frameGame,facing:'south'})
  const frameImgs=images.filter(i=>i.src.includes('/try/store/demos/anim-'))
  assert.ok(frameImgs.length>=2,'preloads multiple demoFrames')
  for(const img of frameImgs){
    img.complete=true;img.naturalWidth=64;img.naturalHeight=64;img.onload()
  }
  const rec0=makeCanvasRecorder()
  Date.now=()=>0
  cabinet(rec0.c,{x:0,y:0,game:frameGame,facing:'south'})
  const rec1=makeCanvasRecorder()
  Date.now=()=>700
  cabinet(rec1.c,{x:0,y:0,game:frameGame,facing:'south'})
  assert.equal(rec0.draws.length,1)
  assert.equal(rec1.draws.length,1)
  assert.notEqual(rec0.draws[0][0].src,rec1.draws[0][0].src,'must cycle between loaded demoFrames')

  // Live MP4 video playback on Canvas 2D cabinet.
  const mp4Game={
    id:'anim-mp4',
    title:'Anim MP4',
    primaryGenre:'action',
    screenshot:'/try/store/screenshots/anim-mp4.png',
    demoMp4:'/try/store/demos/anim-mp4.mp4',
  }
  cabinet(makeCanvasRecorder().c,{x:0,y:0,game:mp4Game,facing:'south'})
  assert.equal(videos.length,1)
  assert.equal(videos[0].muted,true)
  assert.equal(videos[0].loop,true)
  assert.equal(videos[0].autoplay,true)
  assert.equal(videos[0].playsInline,true)
  assert.equal(videos[0].src,'/try/store/demos/anim-mp4.mp4')
  videos[0].readyState=2
  videos[0].videoWidth=160
  videos[0].videoHeight=120
  videos[0].onloadeddata()
  const videoRec=makeCanvasRecorder()
  cabinet(videoRec.c,{x:0,y:0,game:mp4Game,facing:'south'})
  assert.equal(videoRec.draws.length,1)
  assert.equal(videoRec.draws[0][0],videos[0],'must draw active MP4 video element onto cabinet screen')
})

test('oracle: tube.mjs drawWarehouseItem renders progressive cabinet images instead of static rectangles',async t=>{
  const {drawWarehouseItem}=await import('./tube.mjs')
  const images=[]
  const prevImage=Object.getOwnPropertyDescriptor(globalThis,'Image')
  const prevLocation=Object.getOwnPropertyDescriptor(globalThis,'location')
  t.after(()=>{
    if(prevImage)Object.defineProperty(globalThis,'Image',prevImage);else delete globalThis.Image
    if(prevLocation)Object.defineProperty(globalThis,'location',prevLocation);else delete globalThis.location
  })
  globalThis.location={origin:'https://launchpad.test'}
  globalThis.Image=class{
    complete=false
    naturalWidth=0
    naturalHeight=0
    src=''
    onload=null
    onerror=null
    constructor(){images.push(this)}
  }

  const game={
    id:'warehouse-cab',
    title:'Warehouse Cab',
    primaryGenre:'arcade',
    mediaTiers:{thumb32:'/try/store/cabinet-icons/warehouse-cab-32.png'},
  }
  const {drawCabinetScreen}=art({player:{id:'me'},people:()=>[],online:()=>false,stage:()=>({still:true})})
  const firstRec=makeCanvasRecorder()
  drawWarehouseItem(firstRec.c,{kind:'cabinet',x:0,y:0,w:52,h:81,label:'Warehouse Cab',game},{drawCabinetScreen})
  firstRec.balanced()
  assert.equal(images.length,1)
  assert.equal(images[0].src,'/try/store/cabinet-icons/warehouse-cab-32.png')

  images[0].complete=true
  images[0].naturalWidth=32
  images[0].naturalHeight=32
  images[0].onload()

  const loadedRec=makeCanvasRecorder()
  drawWarehouseItem(loadedRec.c,{kind:'cabinet',x:0,y:0,w:52,h:81,label:'Warehouse Cab',game},{drawCabinetScreen})
  loadedRec.balanced()
  assert.equal(loadedRec.draws.length,1,'warehouse cabinet must drawImage loaded progressive media')
  assert.equal(loadedRec.draws[0][0],images[0])
})

test('oracle: art.mjs LRU video pool caps active <video> elements at <= 8 across 388 cabinets and releases cleanly on eviction and clear()',t=>{
  const videos=[]
  const prevImage=Object.getOwnPropertyDescriptor(globalThis,'Image')
  const prevDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const prevLocation=Object.getOwnPropertyDescriptor(globalThis,'location')
  t.after(()=>{
    if(prevImage)Object.defineProperty(globalThis,'Image',prevImage);else delete globalThis.Image
    if(prevDoc)Object.defineProperty(globalThis,'document',prevDoc);else delete globalThis.document
    if(prevLocation)Object.defineProperty(globalThis,'location',prevLocation);else delete globalThis.location
  })
  globalThis.location={origin:'https://launchpad.test'}
  globalThis.Image=class{
    complete=false
    naturalWidth=0
    naturalHeight=0
    src=''
    onload=null
    onerror=null
  }
  globalThis.document={
    createElement(tag){
      const el={
        tagName:tag.toUpperCase(),
        attrs:{},
        children:[],
        readyState:2,
        videoWidth:160,
        videoHeight:120,
        paused:false,
        pauseCount:0,
        loadCount:0,
        removedSrcAttr:false,
        addEventListenerCalls:0,
        setAttribute(k,v){this.attrs[k]=String(v)},
        removeAttribute(k){if(k==='src'){this.removedSrcAttr=true;this.src=''}},
        addEventListener(){this.addEventListenerCalls++},
        pause(){this.paused=true;this.pauseCount++},
        load(){this.loadCount++},
        play(){this.paused=false;return Promise.resolve()},
      }
      if(tag==='video')videos.push(el)
      return el
    },
  }

  assert.equal(CABINET_VIDEO_POOL_MAX,8)
  const loader=createCabinetMediaLoader({reduced:()=>false})
  for(let i=0;i<388;i++){
    loader.cabinetImage({
      id:`cab-${i}`,
      title:`Cab ${i}`,
      primaryGenre:'arcade',
      demoMp4:`/try/store/demos/cab-${i}.mp4`,
    },64)
    assert.ok(loader.activeVideoCount()<=8,`activeVideoCount must stay <= 8 (got ${loader.activeVideoCount()} at i=${i})`)
    const liveUnpaused=videos.filter(v=>!v.paused).length
    assert.ok(liveUnpaused<=8,`simultaneous unpaused videos must stay <= 8 (got ${liveUnpaused} at i=${i})`)
  }
  assert.equal(loader.activeVideoCount(),8)
  assert.equal(videos.length,388)
  // First 380 videos were evicted and cleanly released.
  for(let i=0;i<380;i++){
    assert.equal(videos[i].pauseCount,1,`evicted video ${i} must be paused`)
    assert.equal(videos[i].removedSrcAttr,true,`evicted video ${i} must removeAttribute('src')`)
    assert.equal(videos[i].loadCount,1,`evicted video ${i} must call load()`)
    assert.equal(videos[i].onloadeddata,null)
    assert.equal(videos[i].oncanplay,null)
    assert.equal(videos[i].onerror,null)
    assert.equal(videos[i].addEventListenerCalls,0,'must not attach duplicate addEventListener handlers')
  }
  // clear() pauses and releases the remaining 8 active videos.
  loader.clear()
  assert.equal(loader.activeVideoCount(),0)
  for(let i=380;i<388;i++){
    assert.equal(videos[i].pauseCount,1,`video ${i} must be paused on clear()`)
    assert.equal(videos[i].removedSrcAttr,true)
    assert.equal(videos[i].loadCount,1)
  }
})

test('oracle: cabinetView pauses and releases modal inspectPreview <video> on close and hotel.css defines preview classes',async t=>{
  const {readFileSync}=await import('node:fs')
  const css=readFileSync(new URL('./hotel.css',import.meta.url),'utf8')
  assert.ok(css.includes('.cabinet-inspect-preview'),'hotel.css must define .cabinet-inspect-preview')
  assert.ok(css.includes('.cabinet-media-preview'),'hotel.css must define .cabinet-media-preview')
  assert.ok(css.includes('.cabinet-video-preview'),'hotel.css must define .cabinet-video-preview')

  const prevDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const prevLocation=Object.getOwnPropertyDescriptor(globalThis,'location')
  const prevFetch=Object.getOwnPropertyDescriptor(globalThis,'fetch')
  t.after(()=>{
    if(prevDoc)Object.defineProperty(globalThis,'document',prevDoc);else delete globalThis.document
    if(prevLocation)Object.defineProperty(globalThis,'location',prevLocation);else delete globalThis.location
    if(prevFetch)Object.defineProperty(globalThis,'fetch',prevFetch);else delete globalThis.fetch
  })
  globalThis.location={origin:'https://launchpad.test'}
  globalThis.fetch=async()=>({ok:false,status:503,json:async()=>({})})

  const created=[]
  const makeEl=tag=>{
    const el={
      tagName:tag.toUpperCase(),
      className:'',
      children:[],
      attrs:{},
      hidden:false,
      paused:false,
      pauseCount:0,
      loadCount:0,
      removedSrcAttr:false,
      onerror:null,
      classList:{add(){},remove(){},toggle(){}},
      setAttribute(k,v){this.attrs[k]=String(v)},
      getAttribute(k){return this.attrs[k]??null},
      removeAttribute(k){if(k==='src'){this.removedSrcAttr=true;this.src=''}},
      append(...nodes){this.children.push(...nodes)},
      replaceChildren(...nodes){this.children=[...nodes]},
      insertBefore(node){this.children.unshift(node);return node},
      remove(){this.removed=true},
      pause(){this.paused=true;this.pauseCount++},
      load(){this.loadCount++},
      querySelector(){return null},
    }
    created.push(el)
    return el
  }
  const exit=makeEl('button')
  const header=makeEl('header')
  header.querySelector=sel=>sel==='#exit'?exit:null
  const dialog=makeEl('dialog')
  dialog.querySelector=sel=>sel==='header'?header:null
  globalThis.document={
    createElement:makeEl,
    fullscreenElement:null,
    fullscreenEnabled:false,
    addEventListener(){},
    removeEventListener(){},
  }
  const closeCbs=[]
  const api={
    onClose:fn=>{closeCbs.push(fn)},
    currentGame:{
      id:'modal-vid',
      title:'Modal Vid',
      primaryGenre:'arcade',
      screenshot:'/try/store/screenshots/modal-vid.png',
      demoMp4:'/try/store/demos/modal-vid.mp4',
    },
  }
  cabinetView(api,dialog,null,{})
  const scoresBtn=created.find(el=>el.className==='cabinet-scores-toggle')
  assert.ok(scoresBtn,'expected scores toggle button')
  scoresBtn.onclick()
  const video=created.find(el=>el.tagName==='VIDEO')
  assert.ok(video,'expected modal inspectPreview <video>')
  const source=video.children.find(el=>el.tagName==='SOURCE')
  assert.ok(source,'expected <source> inside modal <video>')
  for(const fn of closeCbs)fn()
  assert.equal(video.pauseCount,1,'modal <video> must be paused on cabinet close')
  assert.equal(video.removedSrcAttr,true,'modal <video> must removeAttribute("src") on close')
  assert.equal(video.loadCount,1,'modal <video> must call load() on close')
  assert.equal(source.removed,true,'modal <source> must be removed on close')
})

