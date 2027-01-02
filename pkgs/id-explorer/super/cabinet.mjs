import {hasArcadeControls} from './arcade-games.mjs'
import {
  DEFAULT_BOARD_ID,
  computeKda,
  computeWinRate,
  formatMetricValue,
  isPoolExcludedScope,
  isValidAppScope,
  isValidBoardId,
  isVerifiedTier,
  normalizeVerificationTier,
} from '../src/board-specs.mjs'

const VALID_CABINET_ID_RE=/^[a-z0-9][a-z0-9-]{0,79}$/
const GENRE_SLUG_RE=/^[a-z0-9]+(?:-[a-z0-9]+)*$/
const UNSAFE_URL_CHARS_RE=/[\s\u0000-\u001f\u007f\\]/
const EXPLICIT_CREDENTIALS_RE=/^https?:\/\/[^/?#]*@/i

// A repo game URL stays on the current Launchpad origin. Web-published apps
// (non-'id' namespace or origin === 'web') may launch safe external https:// URLs.
export function cabinetURL(game,origin,opts={}){
  if(!game||typeof game.launch!=='string'||!game.launch||game.launch.length>2048)return null
  const raw=game.launch
  if(UNSAFE_URL_CHARS_RE.test(raw)||raw.startsWith('//')||EXPLICIT_CREDENTIALS_RE.test(raw))return null
  const allowExternal=opts?.allowExternal===true||
    (typeof game.namespace==='string'&&game.namespace!==''&&game.namespace!=='id')||
    game.origin==='web'
  let base,url
  try{
    base=new URL(origin)
    url=new URL(raw,origin)
  }catch{return null}
  if(url.username||url.password)return null
  if(url.origin===base.origin){
    if(url.protocol!==base.protocol||!url.pathname.startsWith('/try/'))return null
    const rawPath=raw.startsWith('/')?raw.split(/[?#]/,1)[0]:raw.replace(/^[a-z][a-z0-9+.-]*:\/\/[^/?#]*/i,'').split(/[?#]/,1)[0]
    if(rawPath.includes('..'))return null
    let decodedRaw=rawPath
    for(let pass=0;pass<2;pass++){
      let next
      try{next=decodeURIComponent(decodedRaw)}catch{return null}
      if(next.includes('..')||UNSAFE_URL_CHARS_RE.test(next)||next.includes('//'))return null
      if(next===decodedRaw)break
      decodedRaw=next
    }
    let decodedPath
    try{decodedPath=decodeURIComponent(url.pathname)}catch{return null}
    if(UNSAFE_URL_CHARS_RE.test(decodedPath)||decodedPath.includes('..'))return null
    url.searchParams.set('return','super')
    if(game.id!=='irc'&&/^\/try\/(player|live|reach|haven|realms|flight|tables|crew|signal|system)\//.test(url.pathname))
      url.searchParams.set('cabinet','1')
    return url
  }
  if(allowExternal&&/^https:\/\//i.test(raw)&&url.protocol==='https:'&&Boolean(url.hostname)&&!url.username&&!url.password)return url
  return null
}

const CATEGORY_GENRE_MAP=Object.freeze({
  game:'arcade',
  tool:'productivity',
  utility:'utility',
  social:'social',
  simulation:'simulation',
  platform:'platform',
  'cartridge-machine':'programming',
  'fixture-subset':'simulation',
  'arcade-action':'arcade',
  'puzzle-logic':'puzzle',
  'tabletop-cards':'tabletop',
  simulations:'simulation',
  'strategy-roguelikes':'strategy',
  finance:'calculator',
  'home-everyday':'everyday-tool',
  'dev-electronics':'dev-tool',
  'notes-productivity':'productivity',
  'reference-tools':'utility',
  'viewers-media':'utility',
  platforms:'platform',
  'cartridge-machines':'programming',
  'examples-fixtures':'simulation',
  tools:'productivity',
  community:'social',
})

export const GENRE_SCREEN_MOTIFS=Object.freeze([
  'roguelike','board','card','dice','puzzle','arcade',
  'simulation','programming','mmorpg','social','music','utility','platform',
])

const GENRE_MOTIF_MAP=Object.freeze({
  roguelike:'roguelike',
  rpg:'roguelike',
  'dungeon-crawler':'roguelike',
  adventure:'roguelike',
  board:'board',
  strategy:'board',
  tactics:'board',
  tabletop:'board',
  card:'card',
  deckbuilder:'card',
  solitaire:'card',
  dice:'dice',
  'push-your-luck':'dice',
  puzzle:'puzzle',
  logic:'puzzle',
  word:'puzzle',
  arcade:'arcade',
  action:'arcade',
  racing:'arcade',
  shooter:'arcade',
  indie:'arcade',
  'bullet-heaven':'arcade',
  'beat-em-up':'arcade',
  'precision-platformer':'arcade',
  platformer:'arcade',
  simulation:'simulation',
  sim:'simulation',
  sandbox:'simulation',
  'falling-sand':'simulation',
  cozy:'simulation',
  programming:'programming',
  coding:'programming',
  'bbs-door':'programming',
  mmorpg:'mmorpg',
  mmo:'mmorpg',
  multiplayer:'mmorpg',
  social:'social',
  chat:'social',
  community:'social',
  music:'music',
  audio:'music',
  rhythm:'music',
  utility:'utility',
  tool:'utility',
  productivity:'utility',
  'dev-tool':'utility',
  calculator:'utility',
  'everyday-tool':'utility',
  platform:'platform',
  'cartridge-machine':'programming',
  'fixture-subset':'simulation',
  default:'arcade',
})

export function normalizeGenreSlug(raw){
  if(typeof raw!=='string')return null
  const slug=raw.trim().toLowerCase().replace(/[\s_]+/g,'-').replace(/-+/g,'-').replace(/^-+|-+$/g,'')
  if(!slug||slug.length>32||!GENRE_SLUG_RE.test(slug))return null
  return slug
}

export function resolvePrimaryGenre(game){
  if(!game||typeof game!=='object')return 'default'
  const explicit=normalizeGenreSlug(game.primaryGenre)
  if(explicit)return explicit
  const first=Array.isArray(game.genres)?normalizeGenreSlug(game.genres[0]):null
  if(first)return first
  const cat=typeof game.category==='string'?game.category.trim().toLowerCase():''
  return Object.hasOwn(CATEGORY_GENRE_MAP,cat)?CATEGORY_GENRE_MAP[cat]:'default'
}

export function genreCabinetIconUrl(genre){
  const slug=normalizeGenreSlug(genre)||'default'
  return `/try/store/cabinet-icons/genres/${slug}.svg`
}

export function genreScreenMotif(genre){
  const slug=normalizeGenreSlug(genre)
  if(!slug)return 'arcade'
  return Object.hasOwn(GENRE_MOTIF_MAP,slug)?GENRE_MOTIF_MAP[slug]:'arcade'
}

function safeCabinetImageUrl(raw,origin){
  if(typeof raw!=='string'||!raw)return null
  if(UNSAFE_URL_CHARS_RE.test(raw))return null
  if(raw.startsWith('//')||EXPLICIT_CREDENTIALS_RE.test(raw))return null
  const rawPath=raw.split(/[?#]/,1)[0]
  if(rawPath.includes('..'))return null
  let decodedRawPath
  try{decodedRawPath=decodeURIComponent(rawPath)}catch{return null}
  if(UNSAFE_URL_CHARS_RE.test(decodedRawPath)||decodedRawPath.includes('..'))return null
  const baseStr=typeof origin==='string'&&origin&&origin!=='null'?origin:'https://launchpad.local'
  let base,url
  try{
    base=new URL(baseStr)
    if(base.protocol!=='https:'&&base.protocol!=='http:')return null
    url=raw.startsWith('/')?new URL(raw,base):new URL(raw)
  }catch{return null}
  if(url.origin!==base.origin||url.protocol!==base.protocol||url.username||url.password)return null
  if(!url.pathname.startsWith('/try/')||url.pathname.includes('//'))return null
  let decoded
  try{decoded=decodeURIComponent(url.pathname)}catch{return null}
  if(UNSAFE_URL_CHARS_RE.test(decoded)||decoded.includes('..'))return null
  return url.pathname+url.search
}

export function resolveCabinetImageChain(game,origin){
  const out=[]
  const push=u=>{if(u&&!out.includes(u))out.push(u)}
  if(game&&typeof game==='object'){
    push(safeCabinetImageUrl(game.image,origin))
    const safeIcon=safeCabinetImageUrl(game.cabinetIcon,origin)
    if(safeIcon){
      push(safeIcon)
    }else{
      const id=typeof game.id==='string'?game.id.trim():''
      if(VALID_CABINET_ID_RE.test(id))push(`/try/store/cabinet-icons/${id}.svg`)
    }
  }
  const genre=resolvePrimaryGenre(game)
  push(genreCabinetIconUrl(genre))
  push(genreCabinetIconUrl('default'))
  return out
}

export function resolveCabinetMediaTiers(game,originOrDesiredPx,maybeDesiredPx){
  let origin,desiredPx
  if(typeof originOrDesiredPx==='number'){
    desiredPx=originOrDesiredPx
  }else if(originOrDesiredPx&&typeof originOrDesiredPx==='object'){
    origin=originOrDesiredPx.origin
    desiredPx=originOrDesiredPx.desiredPx
  }else{
    origin=originOrDesiredPx
    desiredPx=typeof maybeDesiredPx==='number'?maybeDesiredPx:undefined
  }
  const targetTier=Number.isFinite(desiredPx)&&desiredPx>0
    ? (desiredPx<=32?32:desiredPx<=64?64:desiredPx<=128?128:256)
    : 128
  const safe=u=>safeCabinetImageUrl(u,origin)
  const obj=game&&typeof game==='object'?game:null
  const id=obj&&typeof obj.id==='string'?obj.id.trim():''
  const iconFallback=VALID_CABINET_ID_RE.test(id)?`/try/store/cabinet-icons/${id}.svg`:null
  const mt=obj?.mediaTiers&&typeof obj.mediaTiers==='object'?obj.mediaTiers:null
  const screenshot=safe(obj?.screenshot??mt?.source??obj?.media?.screenshot)||null
  const resizeUrl=(src,w)=>{
    if(!src||typeof src!=='string'||!src.startsWith('/try/store/'))return null
    return `/try/media/resize?src=${encodeURIComponent(src)}&w=${w}`
  }
  const thumb32=safe(mt?.thumb32??mt?.['32']??obj?.thumb32??obj?.media?.thumb32)||null
  const explicitMid64=safe(mt?.mid64??mt?.['64']??obj?.mid64??obj?.media?.mid64)||null
  const explicitHi128=safe(mt?.hi128??mt?.['128']??obj?.hi128??obj?.media?.hi128)||safe(obj?.image)||null
  const explicitHi256=safe(mt?.hi256??mt?.['256']??obj?.hi256??obj?.media?.hi256)||null
  const mid64=explicitMid64||resizeUrl(screenshot,64)||null
  const hi128=explicitHi128||resizeUrl(screenshot,128)||null
  const hi256=explicitHi256||(targetTier>128?resizeUrl(screenshot,targetTier):null)||null
  const demoGif=safe(obj?.demoGif??obj?.media?.demoGif)||null
  const demoMp4=safe(obj?.demoMp4??obj?.media?.demoMp4)||null
  const rawFrames=Array.isArray(obj?.demoFrames??obj?.media?.demoFrames)?(obj?.demoFrames??obj?.media?.demoFrames):[]
  const demoFrames=rawFrames.map(safe).filter(Boolean)
  const cabinetIcon=safe(obj?.cabinetIcon)||iconFallback
  const genreFallback=genreCabinetIconUrl(resolvePrimaryGenre(obj))
  const defaultFallback=genreCabinetIconUrl('default')
  const firstFrame=screenshot||demoFrames[0]||hi128||mid64||thumb32||null
  const desiredUrl=targetTier<=32
    ? (thumb32||mid64||hi128||screenshot||cabinetIcon||genreFallback)
    : targetTier<=64
      ? (mid64||hi128||screenshot||thumb32||cabinetIcon||genreFallback)
      : targetTier<=128
        ? (hi128||screenshot||mid64||thumb32||cabinetIcon||genreFallback)
        : (hi256||resizeUrl(screenshot,targetTier)||screenshot||hi128||mid64||thumb32||cabinetIcon||genreFallback)
  const progressiveChain=[]
  const push=u=>{if(u&&!progressiveChain.includes(u))progressiveChain.push(u)}
  push(thumb32)
  push(mid64)
  push(hi128)
  if(hi256)push(hi256)
  push(screenshot)
  push(demoGif)
  for(const f of demoFrames)push(f)
  push(cabinetIcon)
  push(genreFallback)
  push(defaultFallback)
  return {
    thumb32,
    mid64,
    hi128,
    hi256,
    targetTier,
    desiredUrl,
    firstFrame,
    screenshot,
    source:screenshot,
    demoGif,
    demoMp4,
    demoFrames,
    cabinetIcon,
    genreFallback,
    defaultFallback,
    progressiveChain,
  }
}

export function createCabinetMediaPreview(game,opts={}){
  const doc=opts.doc??globalThis.document
  if(!doc||typeof doc.createElement!=='function')return null
  const tiers=resolveCabinetMediaTiers(game,{
    origin:opts.origin??globalThis.location?.origin,
    desiredPx:opts.desiredPx??256,
  })
  const reducedMotion=Boolean(opts.reducedMotion)
  const fallbackChain=[
    tiers.demoGif,
    tiers.firstFrame,
    tiers.screenshot,
    tiers.hi128,
    tiers.mid64,
    tiers.thumb32,
    tiers.cabinetIcon,
    tiers.genreFallback,
    tiers.defaultFallback,
  ].filter((u,i,a)=>u&&a.indexOf(u)===i)

  const makeImgFallback=()=>{
    if(!fallbackChain.length)return null
    const img=doc.createElement('img')
    img.className='cabinet-media-preview'
    img.alt=''
    img.setAttribute?.('aria-hidden','true')
    img.decoding='async'
    let idx=0
    img.src=fallbackChain[idx]
    img.onerror=()=>{
      idx+=1
      if(idx<fallbackChain.length){
        img.src=fallbackChain[idx]
      }else{
        img.onerror=null
        img.hidden=true
      }
    }
    return img
  }

  if(tiers.demoMp4&&!reducedMotion){
    const wrap=doc.createElement('div')
    wrap.className='cabinet-inspect-preview'
    const video=doc.createElement('video')
    video.className='cabinet-media-preview cabinet-video-preview'
    video.autoplay=true
    video.loop=true
    video.muted=true
    video.playsInline=true
    video.setAttribute?.('autoplay','')
    video.setAttribute?.('loop','')
    video.setAttribute?.('muted','')
    video.setAttribute?.('playsinline','')
    const poster=tiers.screenshot||tiers.firstFrame||tiers.hi128||''
    if(poster){
      video.poster=poster
      video.setAttribute?.('poster',poster)
    }
    const source=doc.createElement('source')
    source.src=tiers.demoMp4
    source.type='video/mp4'
    source.setAttribute?.('src',tiers.demoMp4)
    source.setAttribute?.('type','video/mp4')
    video.append?.(source)
    let swapped=false
    const swapToImg=()=>{
      if(swapped)return
      swapped=true
      releasePreviewMedia(video)
      const fallbackImg=makeImgFallback()
      if(fallbackImg){
        wrap.replaceChildren?.(fallbackImg)
        if(!wrap.replaceChildren){video.remove?.();wrap.append?.(fallbackImg)}
      }else{
        video.hidden=true
      }
    }
    video.onerror=swapToImg
    source.onerror=swapToImg
    wrap.append?.(video)
    return wrap
  }

  if(tiers.demoGif||tiers.screenshot||tiers.firstFrame){
    const wrap=doc.createElement('div')
    wrap.className='cabinet-inspect-preview'
    const img=makeImgFallback()
    if(img){
      wrap.append?.(img)
      return wrap
    }
  }
  return null
}

function releasePreviewMedia(root){
  if(!root)return
  const videos=[]
  if(root.tagName==='VIDEO')videos.push(root)
  if(typeof root.querySelectorAll==='function'){
    for(const v of root.querySelectorAll('video'))videos.push(v)
  }else if(Array.isArray(root.children)){
    const stack=[...root.children]
    while(stack.length){
      const node=stack.pop()
      if(!node)continue
      if(node.tagName==='VIDEO')videos.push(node)
      if(Array.isArray(node.children))stack.push(...node.children)
    }
  }
  for(const video of videos){
    try{video.pause?.()}catch{}
    try{video.onerror=null;video.onloadeddata=null;video.oncanplay=null}catch{}
    if(typeof video.querySelectorAll==='function'){
      for(const s of video.querySelectorAll('source')){
        try{s.onerror=null}catch{}
        try{s.remove?.()}catch{}
      }
    }else if(Array.isArray(video.children)){
      for(const child of video.children.slice()){
        if(child?.tagName==='SOURCE'||child?.nodeName==='SOURCE'){
          try{child.onerror=null}catch{}
          try{child.remove?.()}catch{}
        }
      }
    }
    try{
      if(typeof video.removeAttribute==='function')video.removeAttribute('src')
      else video.src=''
    }catch{}
    try{video.load?.()}catch{}
  }
}

const GENERATED_CABINET_SVG_RE=/^\/try\/store\/cabinet-icons\/(?:genres\/)?[^/]+\.svg$/i

export function cabinetScreenSourceRect(url,naturalWidth,naturalHeight,destWidth=40,destHeight=29){
  if(
    !Number.isFinite(naturalWidth)||naturalWidth<=0||
    !Number.isFinite(naturalHeight)||naturalHeight<=0||
    !Number.isFinite(destWidth)||destWidth<=0||
    !Number.isFinite(destHeight)||destHeight<=0
  )return null
  let pathname=''
  if(typeof url==='string'&&url){
    if(url.startsWith('/')){
      pathname=url.split(/[?#]/,1)[0]
    }else{
      try{pathname=new URL(url).pathname}catch{pathname=url.split(/[?#]/,1)[0]}
    }
  }
  if(GENERATED_CABINET_SVG_RE.test(pathname)&&!pathname.includes('..')){
    return {
      sx:naturalWidth*(12/64),
      sy:naturalHeight*(21/80),
      sw:naturalWidth*(40/64),
      sh:naturalHeight*(26/80),
    }
  }
  const srcAspect=naturalWidth/naturalHeight
  const dstAspect=destWidth/destHeight
  if(srcAspect>dstAspect){
    const sw=(naturalHeight*destWidth)/destHeight
    return {
      sx:(naturalWidth-sw)/2,
      sy:0,
      sw,
      sh:naturalHeight,
    }
  }
  const sh=(naturalWidth*destHeight)/destWidth
  return {
    sx:0,
    sy:(naturalHeight-sh)/2,
    sw:naturalWidth,
    sh,
  }
}

const GUI_IDS=new Set(['rally','driftline','aurora-reach','sky-courier','asteroids','comet-rally','lanterns','bricks','pong','snake','tetris','breakout'])
const GUI_LAUNCH=/^\/try\/(?:reach|haven|realms|flight|sprites|tables)\//
const FORM_HINTS=/(?:form|quiz|notes|survey|checklist|poll|vote|board|tracker|journal|ledger|planner|calc)/i

function hashStr(s){
  let h=2166136261>>>0
  const str=String(s||'')
  for(let i=0;i<str.length;i++)h=Math.imul(h^str.charCodeAt(i),16777619)>>>0
  return h>>>0
}

const GUI_PALETTES=[
  {bg:'#101836',primary:'#78f0bd',accent:'#ffcf63',glow:'#72ddeb',ink:'#090d1f'},
  {bg:'#1c1033',primary:'#ff8194',accent:'#9d9aff',glow:'#fb98e6',ink:'#0e071c'},
  {bg:'#0f232e',primary:'#58c6f7',accent:'#ff9a52',glow:'#74f3c5',ink:'#061117'},
  {bg:'#241524',primary:'#ffcf63',accent:'#ff779b',glow:'#8ff8db',ink:'#120912'},
]
const FORM_PALETTE={bg:'#1d2433',primary:'#e8eefc',accent:'#8ab4f8',glow:'#a8c7fa',ink:'#0e131d'}
const CLI_PALETTE={bg:'#0b1610',primary:'#6ef7a2',accent:'#ffd66e',glow:'#3be083',ink:'#040a07'}

const GUI_PATTERNS=[
  {style:'arcade',rows:['01100110','10022001','00100100','02000020','11111111']},
  {style:'racing',rows:['00100100','01022010','10000001','10200201','01100110']},
  {style:'vector',rows:['00010000','00121000','01000100','10020010','00111000']},
]
const FORM_PATTERN={style:'form-cards',rows:['11111110','10000000','22220000','11111100','00022000']}
const CLI_PATTERN={style:'terminal',rows:['20111100','00000000','20111000','11111100','22000000']}

// Classify every catalog game into 'gui' | 'form' | 'cli' with palette accent
// and mini-screen pixel pattern descriptor for cabinet previews in art.mjs.
export function cabinetPreviewMeta(game={}){
  const id=String(game?.id||'arcade').toLowerCase()
  const surface=String(game?.surface||'').toLowerCase()
  const launch=String(game?.launch||'')
  const explicit=String(game?.mode||game?.ui||'').toLowerCase()
  const h=hashStr(id)
  let kind='cli'
  if(explicit==='gui'||explicit==='form'||explicit==='cli'){
    kind=explicit
  }else if(GUI_IDS.has(id)||GUI_LAUNCH.test(launch)||(surface!=='semantic'&&hasArcadeControls(game))){
    kind='gui'
  }else if(surface==='semantic'||game?.service===true||FORM_HINTS.test(id)||FORM_HINTS.test(String(game?.title||''))){
    kind='form'
  }else if(surface==='text'){
    kind='cli'
  }else{
    kind='cli'
  }
  if(kind==='gui'){
    return {
      kind:'gui',
      rank:3,
      palette:{...GUI_PALETTES[h%GUI_PALETTES.length]},
      pattern:{...GUI_PATTERNS[h%GUI_PATTERNS.length],label:'GUI'},
    }
  }
  if(kind==='form'){
    return {
      kind:'form',
      rank:2,
      palette:{...FORM_PALETTE},
      pattern:{...FORM_PATTERN,label:'FORM'},
    }
  }
  return {
    kind:'cli',
    rank:1,
    palette:{...CLI_PALETTE},
    pattern:{...CLI_PATTERN,label:'CLI'},
  }
}

const runKey=id=>typeof id==='string'&&/^[A-Za-z0-9_-]{8,128}$/.test(id)
const nameOf=row=>{
  for(const name of [row?.displayName,row?.name,row?.player]){
    if(typeof name==='string'&&name.trim()&&!/^(?:[ug]-[a-f0-9]+|[a-f0-9]{64})$/i.test(name.trim()))return name.trim().slice(0,32)
  }
  return 'Player'
}

// Merge cached offline plays with the Cloudflare archive before ranking. Server
// replication of the same run must never increment a player's play count.
const runMatchesCabinetApp=(r,id)=>Boolean(r&&(r.appId===id||(typeof r.sourceAppId==='string'&&r.sourceAppId===id)))
export function personalPlays(id,owner,local=[],remote=[]){
  const rows=new Map()
  const signed=/^u-[a-f0-9]{64}$/.test(owner)
  if(!signed&&owner!=='local')return []
  for(const r of [...(signed?remote:[]),...local]){
    if(!runMatchesCabinetApp(r,id)||!runKey(r.runId)||!Number.isSafeInteger(r.frameCount)||r.frameCount<2)continue
    if(r.owner!==owner)continue
    const prior=rows.get(r.runId)
    const localCopy=r.local===true&&r.replayable===true
    const replay=localCopy?'local':prior?.replay??(r.local?'':'server')
    const points=r.endedAt!=null&&Number.isFinite(r.score)?r.score:prior?.score??null
    rows.set(r.runId,{id:r.runId,player:'You',at:r.startedAt,score:points,replay,
      finished:r.endedAt!=null||!!prior?.finished,offline:!!r.offline||!!prior?.offline})
  }
  return [...rows.values()].sort((a,b)=>b.at-a.at)
}

const cabinetRowKeys=new WeakMap()
function computeCabinetRowKey(r,fallbackTier=''){
  const rid=runKey(r?.receipt?.runId)?r.receipt.runId:runKey(r?.runId)?r.runId:runKey(r?.id)?r.id:null
  if(rid)return `run:${rid}`
  const tier=r?.tier||fallbackTier||''
  const pid=r?.playerId??r?.owner??r?.userId??''
  const nm=r?.name??r?.alias??r?.displayName??r?.player??''
  return `row:${tier}:${pid}:${nm}:${r?.score??''}`
}
function cabinetRowKey(r,fallbackTier=''){
  if(r&&typeof r==='object'&&cabinetRowKeys.has(r))return cabinetRowKeys.get(r)
  return computeCabinetRowKey(r,fallbackTier)
}
const safePosInt=n=>Number.isSafeInteger(n)&&n>0?n:null

// Canonical backroom Pool exclusion mirrored from src/pool-id.mjs.
const POOL_EXCLUDED_IDS=Object.freeze([
  'pool','super-backroom-pool','backroom-pool','super-pool',
  'pool-table','backroom-pool-table','super-pool-table','super-backroom-pool-table',
])
const POOL_IDS=new Set(POOL_EXCLUDED_IDS)
const POOL_IDS_FLAT=new Set(POOL_EXCLUDED_IDS.map(id=>id.replace(/-/g,'')))
const POOL_FAST_STRIP_RE=/[\u0000-\u001f\u007f-\u009f\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u200b-\u200f\u202a-\u202e\u2060-\u2069\u2800\u3164\ufeff\uffa0]+/g
const POOL_STRIP_RE=/[\p{M}\p{Cc}\p{Cf}\u00ad\u061c\u115f\u1160\u17b4\u17b5\u2800\u3164\uffa0]+/gu
const POOL_SEP_RE=/[\s_./\\:\-+\p{Pd}\u2043\u2212\u3002\uff61]+/gu
const MAX_PERCENT_DECODE_ROUNDS=16
function stripPoolInvisible(text){
  return text.replace(POOL_FAST_STRIP_RE,'').replace(POOL_STRIP_RE,'')
}
function isPoolExcludedId(value,opts={failClosedPercent:true}){
  if(typeof value!=='string')return false
  if(isPoolExcludedScope(value))return true
  const failClosedPercent=opts?.failClosedPercent!==false
  if(typeof value.isWellFormed==='function'&&!value.isWellFormed())return true
  const normToken=s=>
    stripPoolInvisible(stripPoolInvisible(s.normalize('NFD')).normalize('NFKC'))
      .trim().toLowerCase().replace(POOL_SEP_RE,'-').replace(/^-+|-+$/g,'')
  const matchesToken=norm=>POOL_IDS.has(norm)||POOL_IDS_FLAT.has(norm.replace(/-/g,''))
  let text=stripPoolInvisible(value)
  for(let i=0;i<MAX_PERCENT_DECODE_ROUNDS&&text.includes('%');i++){
    try{
      const decoded=decodeURIComponent(text)
      if(decoded===text)break
      text=stripPoolInvisible(decoded)
    }catch{
      if(failClosedPercent)return true
      break
    }
  }
  if(failClosedPercent&&text.includes('%'))return true
  const fullNorm=normToken(text.replace(POOL_SEP_RE,'-').replace(/^-+|-+$/g,''))
  if(matchesToken(fullNorm))return true
  const canonical=stripPoolInvisible(stripPoolInvisible(text.normalize('NFD')).normalize('NFKC'))
  if(/[/:\\]/.test(canonical)){
    const parts=canonical.split(/[/:\\]+/).filter(Boolean)
    for(const seg of parts){
      if(matchesToken(normToken(seg)))return true
    }
    if(parts.length>=2&&matchesToken(normToken(parts.slice(1).join('-'))))return true
  }
  return false
}

export async function fetchCabinetScores(game,{
  fetchImpl=globalThis.fetch,
  local=null,
  limit=10,
  offset=0,
  signal,
  owner=null,
  readLocal=null,
  boardId=DEFAULT_BOARD_ID,
  includeSelfReported=undefined,
  includeOffline=false,
  trust=null,
}={}){
  const id=String(game?.id||'').trim()
  const cached=id&&typeof local==='function'?local('cabinet.scores.'+id,null):null
  const size=Math.max(1,Math.min(250,Math.floor(Number(limit)||10)))
  const startOffset=Math.max(0,Math.floor(Number(offset)||0))
  const activeBoardId=typeof boardId==='string'&&isValidBoardId(boardId)?boardId:DEFAULT_BOARD_ID
  const explicitTrust=typeof trust==='string'&&trust.trim()?trust.trim():null
  const wantSelfReported=includeSelfReported===true||explicitTrust==='self_reported'||explicitTrust==='all'
  const wantOffline=includeOffline===true||explicitTrust==='offline'
  const effectiveTrust=explicitTrust||'verified_tier'
  const valid=isValidAppScope(id)&&!isPoolExcludedId(id)&&!isPoolExcludedScope(id)
  if(isPoolExcludedId(id)||isPoolExcludedScope(id)){
    return {online:false,scores:[],replays:[],personal:[],totalPlayers:null,viewerRank:null,viewerWindow:[],
      offset:startOffset,rawCount:0,hasMore:false,nextCursor:null,publicPlays:0,more:false,moreMine:false,
      boardId:activeBoardId,boardSpec:null,boards:[],selfReportedAvailable:false,defaultIncludeSelfReported:false,
      verificationTiers:[],includeSelfReported:false,errors:{},error:null}
  }
  const signed=/^u-[a-f0-9]{64}$/.test(owner)
  async function read(url,field,personal=false,legacyURL=null) {
    if(!valid||typeof fetchImpl!=='function')throw Error('Unavailable')
    const response=await fetchImpl(url,{credentials:personal?'same-origin':'omit',cache:'no-store',mode:'same-origin',redirect:'error',signal})
    // Older league Workers reject aroundViewer and limit. Fall back once,
    // only on page one and only for this specific parameter rejection.
    if(response.status===400&&legacyURL&&!signal?.aborted){
      let failure
      try{failure=await response.json()}catch{}
      if(failure?.error==='Unexpected league parameters.'&&!signal?.aborted)
        return read(legacyURL,field,personal)
    }
    if(!response.ok)throw Error('HTTP '+response.status)
    const body=await response.json()
    if(!Array.isArray(body?.[field])||body.disabled||body.scope&&body.scope!==id)throw Error('Unavailable')
    return body
  }
  const encodedId=valid?encodeURIComponent(id):''
  const runsURL=valid?'/try/runs?appId='+encodedId+'&limit=50':''
  const baseParams=new URLSearchParams()
  baseParams.set('scope',id)
  if(activeBoardId!==DEFAULT_BOARD_ID)baseParams.set('boardId',activeBoardId)
  baseParams.set('cohort','all')
  baseParams.set('filter','global')
  baseParams.set('trust',effectiveTrust)
  if(wantSelfReported)baseParams.set('includeSelfReported','1')
  else if(includeSelfReported===false)baseParams.set('includeSelfReported','0')
  if(wantOffline)baseParams.set('includeOffline','1')
  const leagueBase=valid?'/try/league/api?'+baseParams.toString():''
  const pageParams=new URLSearchParams(baseParams)
  pageParams.set('aroundViewer','1')
  pageParams.set('limit',String(size))
  if(startOffset>0)pageParams.set('offset',String(startOffset))
  const leagueURL=valid?'/try/league/api?'+pageParams.toString():''
  const [board,runs,mine,device]=await Promise.allSettled([
    valid?read(leagueURL,'rows',signed,startOffset===0?leagueBase:null):Promise.reject(Error('Unavailable')),
    valid?read(runsURL,'items'):Promise.reject(Error('Unavailable')),
    valid&&signed?read(runsURL+'&mine=1','items',true):null,
    valid&&readLocal?Promise.resolve().then(()=>readLocal(id,owner)):[],
  ])
  const personal=personalPlays(id,owner,device.value??[],mine.value?.items??[])
  const boardValue=board.status==='fulfilled'?board.value:null
  const defaultIncludeSelfReported=boardValue?.defaultIncludeSelfReported===true
  const effectiveIncludeSelfReported=wantSelfReported||(includeSelfReported!==false&&defaultIncludeSelfReported&&explicitTrust==null)
  const sections=[['rows','Verified']]
  if(effectiveIncludeSelfReported)sections.push(['selfReportedRows','Self-reported'])
  if(effectiveTrust==='all'||effectiveTrust==='step_assisted')sections.push(['stepAssistedRows','Step-assisted'])
  if(wantOffline)sections.push(['offlineRows','Offline'])
  const normProv=v=>typeof v==='string'?v.trim().toLowerCase().replace(/[\s-]+/g,'_'):''
  const VERIFIED_PROV_SET=new Set([
    'audited','verified','verified_tier',
    'verified_roc','verified_replay','verified_ram_watch','verified_host_abi',
  ])
  const classifyRawProvenance=r=>{
    const fields=[r?.verificationTier,r?.trust,r?.tier].filter(v=>v!==undefined&&v!==null&&v!=='')
    let hasSelf=false,hasOffline=false,hasStep=false,hasUnknown=false,hasVerified=false
    for(const raw of fields){
      if(typeof raw!=='string'){hasUnknown=true;continue}
      const tok=normProv(raw)
      if(!tok){hasUnknown=true;continue}
      if(VERIFIED_PROV_SET.has(tok)){hasVerified=true;continue}
      if(tok==='self_reported'){hasSelf=true;continue}
      if(tok==='offline'){hasOffline=true;continue}
      if(tok==='step_assisted'){hasStep=true;continue}
      hasUnknown=true
    }
    return {hasSelf,hasOffline,hasStep,hasUnknown,hasVerified}
  }
  const tierOf=(raw,fallback)=>{
    if(raw==null||raw==='')return fallback
    const tok=normProv(raw)
    if(VERIFIED_PROV_SET.has(tok))return 'Verified'
    if(tok==='self_reported')return 'Self-reported'
    if(tok==='step_assisted')return 'Step-assisted'
    if(tok==='offline')return 'Offline'
    return 'Self-reported'
  }
  const isRowHidden=(norm,raw=null)=>{
    const rp=classifyRawProvenance(raw)
    const np=classifyRawProvenance(norm)
    if(!effectiveIncludeSelfReported&&(rp.hasUnknown||np.hasUnknown))return true
    if(!wantOffline&&(norm?.tier==='Offline'||rp.hasOffline||np.hasOffline))return true
    if(effectiveTrust!=='all'&&effectiveTrust!=='step_assisted'&&(norm?.tier==='Step-assisted'||rp.hasStep||np.hasStep))return true
    if(!effectiveIncludeSelfReported&&norm?.tier!=='Offline'&&norm?.tier!=='Step-assisted'&&(norm?.verificationTier==='self_reported'||norm?.tier==='Self-reported'||rp.hasSelf||np.hasSelf))return true
    return false
  }
  const normalizeRow=(r,fallback)=>{
    const prov=classifyRawProvenance(r)
    let verificationTier=normalizeVerificationTier(r.verificationTier,r.trust??r.tier)
    let tier=tierOf(r.verificationTier??r.trust??r.tier,fallback)
    if(fallback==='Offline'||prov.hasOffline){
      tier='Offline'
      verificationTier='self_reported'
    }else if(fallback==='Self-reported'||prov.hasSelf||prov.hasUnknown){
      tier='Self-reported'
      verificationTier='self_reported'
    }else if(fallback==='Step-assisted'||prov.hasStep){
      tier='Step-assisted'
      verificationTier='self_reported'
    }else if(!prov.hasVerified||verificationTier==='self_reported'){
      tier='Self-reported'
      verificationTier='self_reported'
    }
    const rid=runKey(r.receipt?.runId)?r.receipt.runId:runKey(r.runId)?r.runId:null
    const norm={
      player:nameOf(r),
      score:r.score,
      rank:r.rank,
      tier,
      verificationTier,
      id:rid,
      metric:r.metric??null,
      metrics:r.metrics??null,
      matchStats:r.matchStats??null,
    }
    cabinetRowKeys.set(norm,computeCabinetRowKey({...r,tier,id:rid,player:norm.player},tier))
    return norm
  }
  let scores=(Array.isArray(cached?.scores)?cached.scores:[]).filter(r=>{
    if(!r||isRowHidden(r,r))return false
    if(typeof r.score!=='number'||!Number.isFinite(r.score))return false
    if(!effectiveIncludeSelfReported){
      const p=classifyRawProvenance(r)
      const allowed=p.hasVerified||(wantOffline&&p.hasOffline)||((effectiveTrust==='all'||effectiveTrust==='step_assisted')&&p.hasStep)
      if(!allowed)return false
    }
    return true
  })
  if(boardValue){
    const seen=new Set()
    const bucketCount=new Map()
    const out=[]
    for(const [field,fallback] of sections){
      const list=Array.isArray(boardValue[field])?boardValue[field]:[]
      for(const r of list){
        if(!Number.isFinite(r?.score))continue
        const norm=normalizeRow(r,fallback)
        if(isRowHidden(norm,r))continue
        const key=cabinetRowKey(norm,norm.tier)
        if(seen.has(key))continue
        const used=bucketCount.get(norm.tier)||0
        if(used>=size)continue
        seen.add(key)
        bucketCount.set(norm.tier,used+1)
        out.push(norm)
      }
    }
    scores=out
  }
  const totalPlayers=safePosInt(boardValue?.totalPlayers)??safePosInt(cached?.totalPlayers)
  const viewerRankRaw=boardValue?.viewerRank
  let viewerRank=viewerRankRaw&&safePosInt(viewerRankRaw.rank)
    ?{rank:viewerRankRaw.rank,
      totalPlayers:safePosInt(viewerRankRaw.totalPlayers)??totalPlayers??null,
      score:Number.isFinite(viewerRankRaw.score)?viewerRankRaw.score:null,
      runId:runKey(viewerRankRaw.runId)?viewerRankRaw.runId:null,
      trust:typeof viewerRankRaw.trust==='string'?viewerRankRaw.trust:null,
      verificationTier:normalizeVerificationTier(viewerRankRaw.verificationTier,viewerRankRaw.trust),
      row:viewerRankRaw.row?normalizeRow(viewerRankRaw.row,tierOf(viewerRankRaw.row.verificationTier??viewerRankRaw.row.trust??viewerRankRaw.tier,'Verified')):null}
    :null
  if(viewerRank&&(isRowHidden(viewerRank,viewerRankRaw)||(viewerRank.row&&isRowHidden(viewerRank.row,viewerRankRaw.row)))){
    viewerRank=null
  }
  const viewerWindow=[]
  if(Array.isArray(boardValue?.viewerWindow)){
    const winSeen=new Set()
    for(const r of boardValue.viewerWindow){
      if(!Number.isFinite(r?.score))continue
      const norm=normalizeRow(r,tierOf(r.verificationTier??r.trust??r.tier,'Verified'))
      if(isRowHidden(norm,r))continue
      const key=cabinetRowKey(norm,norm.tier)
      if(winSeen.has(key))continue
      winSeen.add(key)
      viewerWindow.push(norm)
    }
  }
  const rawCount=Array.isArray(boardValue?.rows)?boardValue.rows.length:0
  const hasMore=Boolean(boardValue?.hasMore)
  const nextCursor=boardValue?.nextCursor??null
  const resolvedOffset=Number.isSafeInteger(boardValue?.offset)?boardValue.offset:startOffset
  const plays=(runs.value?.items??[]).filter(r=>runMatchesCabinetApp(r,id)&&runKey(r.runId))
  const replays=runs.status==='fulfilled'?plays.filter(r=>r.endedAt!=null)
    .map(r=>({id:r.runId,player:nameOf(r),at:r.endedAt,score:r.score,offline:!!r.offline,replay:'server'})):cached?.replays??[]
  const errors={leaderboard:board.reason?.message,replays:runs.reason?.message,personal:mine.reason?.message||device.reason?.message}
  return {online:board.status==='fulfilled'||runs.status==='fulfilled',scores,replays,personal,
    totalPlayers,viewerRank,viewerWindow,offset:resolvedOffset,rawCount,hasMore,nextCursor,
    boardId:boardValue?.boardId??activeBoardId,
    boardSpec:boardValue?.boardSpec??null,
    boards:Array.isArray(boardValue?.boards)?boardValue.boards:[],
    selfReportedAvailable:boardValue?.selfReportedAvailable!==false,
    defaultIncludeSelfReported,
    verificationTiers:Array.isArray(boardValue?.verificationTiers)?boardValue.verificationTiers:[],
    includeSelfReported:effectiveIncludeSelfReported,
    publicPlays:plays.length,more:!!runs.value?.nextCursor,moreMine:!!mine.value?.nextCursor,
    errors,error:errors.leaderboard||errors.replays||null}
}

const normToken=v=>typeof v==='string'?v.trim().toLowerCase().replace(/[\s_]+/g,'-'):''
const NON_APP_REPLAY_KINDS=new Set(['cartridge-machine','fixture-subset','platform','fixture','id-roc-platform','roc-app-platform'])

export function isReplayCapable(game){
  if(!game||typeof game!=='object')return false
  const id=typeof game.id==='string'?game.id.trim():''
  if(!id||isPoolExcludedId(id)||isPoolExcludedScope(id))return false
  if(
    NON_APP_REPLAY_KINDS.has(normToken(game.kind))||
    NON_APP_REPLAY_KINDS.has(normToken(game.runtimeKind))||
    NON_APP_REPLAY_KINDS.has(normToken(game.programKind))||
    NON_APP_REPLAY_KINDS.has(normToken(game.leaderboardSupport?.reason))
  )return false
  if(game.leaderboardSupport?.excluded===true)return false
  const isCartridge=
    normToken(game.kind)==='cartridge'||
    normToken(game.programKind)==='cartridge'||
    (typeof game.systemId==='string'&&game.systemId.trim()!=='')
  return Boolean(
    isCartridge||
    game.hasReplayOverlay===true||
    game.verified===true||
    game.leaderboardSupport?.eligible===true||
    id.toLowerCase()==='rally'
  )
}

export function replayOverlayURL(game){
  if(!isReplayCapable(game))return null
  const id=typeof game.id==='string'?game.id.trim():''
  return '/try/player/replays/?app='+encodeURIComponent(id)+'&overlay=1'
}

// Back-capture protocol: a framed app may arm capture while it has its own
// back-able state (menu, pause, options). The first Back press then goes to
// the app instead of exiting the cabinet. Capture is capped at
// maxConsecutive presses with no intervening user gesture, so a greedy or
// broken app can never trap the user: by the next press the launchpad takes
// over and exits the cabinet. Apps arm/disarm via postMessage
// {type:'id-cabinet-back-arm'|'id-cabinet-back-disarm'} and receive
// {type:'id-cabinet-back'} for each captured press.
export function createBackCapture({maxConsecutive=2}={}){
  const cap=Number.isSafeInteger(maxConsecutive)&&maxConsecutive>0?maxConsecutive:2
  let armed=false,consecutive=0
  return {
    arm(){armed=true},
    disarm(){armed=false},
    gesture(){consecutive=0},
    press(){
      if(armed&&consecutive<cap){consecutive++;armed=false;return 'app'}
      return 'launchpad'
    },
    get armed(){return armed},
    get consecutive(){return consecutive},
  }
}

// Side rail (the floating …/X tab) dock + position helpers. The rail docks
// to whichever half of the screen it is dropped in; its vertical position
// persists as a ratio of viewport height so rotation/resize keeps it sane.
export function railDock(x,width){
  return Number.isFinite(x)&&Number.isFinite(width)&&width>0&&x<width/2?'left':'right'
}
export function railTopRatio(y,height){
  if(!Number.isFinite(y)||!Number.isFinite(height)||height<=0)return .3
  return Math.min(.9,Math.max(.04,y/height))
}
export function normalizeRailPrefs(raw){
  if(!raw||typeof raw!=='object')return {side:'right',top:.3}
  return {
    side:raw.side==='left'?'left':'right',
    top:Number.isFinite(raw.top)?Math.min(.9,Math.max(.04,raw.top)):.3,
  }
}

// Keep WebView Back inside this document. The cabinet owns exactly one
// history entry. Closing via X releases it without reloading the hotel.
const pendingDeferredBacks=new WeakMap()
const pendingVisibleBacks=new WeakMap()

export function cabinetBack(api,host=globalThis.window,opts={}){
  const history=host?.history
  if(!history?.pushState||!host.addEventListener)return
  const key=crypto.randomUUID()
  const doc=host.document
  let awaitingPendingPop=false
  let inheritedEntry=null
  const priorDeferred=pendingDeferredBacks.get(host)
  const priorVisible=pendingVisibleBacks.get(host)
  if(priorDeferred){
    priorDeferred.clear()
    pendingDeferredBacks.delete(host)
    if(history.state?.superCabinet===priorDeferred.key&&typeof history.replaceState==='function'){
      try{history.replaceState({...history.state,superCabinet:key},'')}catch{return}
    }else{
      try{history.pushState({...history.state,superCabinet:key},'')}catch{return}
    }
  }else if(priorVisible?.inFlight){
    if(history.state?.superCabinet===priorVisible.key&&typeof history.replaceState==='function'){
      try{history.replaceState({...history.state,superCabinet:key},'')}catch{return}
      awaitingPendingPop=true
      inheritedEntry=priorVisible
      inheritedEntry.key=key
      inheritedEntry.takenOver=true
    }else{
      try{history.pushState({...history.state,superCabinet:key},'')}catch{return}
    }
  }else{
    try{history.pushState({...history.state,superCabinet:key},'')}catch{return}
  }
  let popped=false
  let closed=false
  let pendingVisibility=null
  const clearDeferred=()=>{
    if(pendingVisibility&&doc?.removeEventListener){
      doc.removeEventListener('visibilitychange',pendingVisibility)
      pendingVisibility=null
    }
    if(pendingDeferredBacks.get(host)?.key===key)pendingDeferredBacks.delete(host)
  }
  const onInheritedPop=()=>{
    if(!awaitingPendingPop)return
    awaitingPendingPop=false
    inheritedEntry=null
    if(!closed&&!popped&&history.state?.superCabinet!==key){
      try{history.pushState({...history.state,superCabinet:key},'')}catch{}
    }
  }
  if(inheritedEntry)inheritedEntry.onPop=onInheritedPop
  const back=()=>{
    if(awaitingPendingPop){
      onInheritedPop()
      return
    }
    if(history.state?.superCabinet===key)return
    // App capture: hand this Back press to the app and re-arm the cabinet
    // history entry so the next press is still ours to adjudicate. The
    // capture machine caps consecutive captures, so the launchpad always
    // regains Back and exits the cabinet (never un-fullscreens Super).
    if(opts.capture?.press()==='app'){
      try{history.pushState({...history.state,superCabinet:key},'')}catch{}
      opts.onAppBack?.()
      return
    }
    popped=true
    clearDeferred()
    api.close()
  }
  const startVisibleBack=()=>{
    const entry={key,inFlight:true,takenOver:false,onPop:null}
    const onPendingPop=()=>{
      entry.inFlight=false
      host.removeEventListener('popstate',onPendingPop)
      if(pendingVisibleBacks.get(host)===entry)pendingVisibleBacks.delete(host)
      if(entry.takenOver&&entry.onPop)entry.onPop()
    }
    pendingVisibleBacks.set(host,entry)
    host.addEventListener('popstate',onPendingPop)
    try{
      history.back()
    }catch(err){
      entry.inFlight=false
      host.removeEventListener('popstate',onPendingPop)
      if(pendingVisibleBacks.get(host)===entry)pendingVisibleBacks.delete(host)
      throw err
    }
  }
  host.addEventListener('popstate',back)
  api.onClose(()=>{
    if(closed)return
    closed=true
    host.removeEventListener('popstate',back)
    if(awaitingPendingPop){
      clearDeferred()
      return
    }
    if(popped||history.state?.superCabinet!==key){
      clearDeferred()
      return
    }
    if(doc?.hidden&&doc.addEventListener){
      clearDeferred()
      pendingVisibility=()=>{
        if(doc.hidden)return
        clearDeferred()
        if(!popped&&history.state?.superCabinet===key)startVisibleBack()
      }
      pendingDeferredBacks.set(host,{key,clear:clearDeferred})
      doc.addEventListener('visibilitychange',pendingVisibility)
    }else{
      startVisibleBack()
    }
  })
}

export function createCabinetAmbienceDucker(api, dialog = null, game = null){
  let ducked=false
  let restored=false
  let mutedByCabinet=false
  let muteTarget=null
  let duckFn=null
  const gameId=game?.id??api?.currentGame?.id??null

  function emitDuckEvent(isDucked){
    try{
      if(typeof globalThis.dispatchEvent==='function'&&typeof CustomEvent==='function'){
        globalThis.dispatchEvent(new CustomEvent('id-super-cabinet-audio',{
          detail:{ducked:Boolean(isDucked),gameId},
        }))
      }
    }catch{}
  }

  function resolveAudioTarget(){
    if(typeof api?.duckAmbience==='function')return {kind:'fn',fn:v=>api.duckAmbience(v)}
    if(typeof api?.setAmbienceDucked==='function')return {kind:'fn',fn:v=>api.setAmbienceDucked(v)}
    const atmo=api?.atmosphere||api?.atmo||api
    if(typeof atmo?.setDucked==='function')return {kind:'fn',fn:v=>atmo.setDucked(v)}
    if(typeof atmo?.muted==='function'&&typeof atmo?.mute==='function')return {kind:'mute',target:atmo}
    return null
  }

  function duck(){
    if(ducked)return false
    ducked=true
    restored=false
    const resolved=resolveAudioTarget()
    if(resolved?.kind==='fn'){
      duckFn=resolved.fn
      try{duckFn(true)}catch{}
    }else if(resolved?.kind==='mute'){
      muteTarget=resolved.target
      let alreadyMuted=false
      try{alreadyMuted=Boolean(muteTarget.muted())}catch{alreadyMuted=true}
      if(!alreadyMuted){
        try{
          muteTarget.mute()
          mutedByCabinet=true
        }catch{
          mutedByCabinet=false
        }
      }
    }
    emitDuckEvent(true)
    return true
  }

  function restore(){
    if(!ducked||restored)return false
    restored=true
    ducked=false
    if(duckFn){
      const fn=duckFn
      duckFn=null
      try{fn(false)}catch{}
    }else if(mutedByCabinet&&muteTarget){
      const target=muteTarget
      mutedByCabinet=false
      muteTarget=null
      try{
        if(Boolean(target.muted()))target.mute()
      }catch{}
    }else{
      mutedByCabinet=false
      muteTarget=null
    }
    emitDuckEvent(false)
    return true
  }

  return {
    duck,
    restore,
    isDucked:()=>ducked,
  }
}

export function cabinetView(api,dialog,frame,prefs,game=null){
  const backCapture=createBackCapture()
  cabinetBack(api,undefined,{
    capture:backCapture,
    onAppBack:()=>{
      try{frame?.contentWindow?.postMessage({type:'id-cabinet-back'},globalThis.location?.origin)}catch{}
    },
  })
  const activeGame=game??api?.currentGame??null
  const ambienceDucker=createCabinetAmbienceDucker(api,dialog,activeGame)
  ambienceDucker.duck()
  const onDialogCloseDuck=()=>ambienceDucker.restore()
  dialog?.addEventListener?.('close',onDialogCloseDuck)
  const header=dialog.querySelector('header'),exit=header.querySelector('#exit')
  let disposed=false,owned=false
  const mediaTiers=activeGame?resolveCabinetMediaTiers(activeGame,globalThis.location?.origin):null
  const iconChain=mediaTiers?mediaTiers.progressiveChain:[]
  let headerIcon=null
  if(iconChain.length&&typeof document?.createElement==='function'&&header?.insertBefore){
    headerIcon=document.createElement('img')
    headerIcon.className='cabinet-header-icon'
    headerIcon.alt=''
    headerIcon.setAttribute('aria-hidden','true')
    headerIcon.width=24
    headerIcon.height=24
    headerIcon.decoding='async'
    const firstFallback=mediaTiers.thumb32||mediaTiers.mid64||mediaTiers.hi128||mediaTiers.cabinetIcon||mediaTiers.genreFallback||mediaTiers.defaultFallback
    let iconIdx=Math.max(0,iconChain.indexOf(firstFallback))
    headerIcon.onerror=()=>{
      if(disposed){headerIcon.onerror=null;return}
      iconIdx+=1
      if(iconIdx<iconChain.length){
        headerIcon.src=iconChain[iconIdx]
      }else{
        headerIcon.onerror=null
        headerIcon.hidden=true
      }
    }
    headerIcon.src=iconChain[iconIdx]
    const upgradeUrl=mediaTiers.demoGif||mediaTiers.hi128||mediaTiers.mid64
    if(upgradeUrl&&upgradeUrl!==iconChain[iconIdx]&&typeof Image==='function'){
      const loader=new Image()
      loader.onload=()=>{
        if(!disposed&&headerIcon&&!headerIcon.hidden)headerIcon.src=upgradeUrl
      }
      loader.src=upgradeUrl
    }
  }
  const menu=document.createElement('button')
  menu.type='button'
  menu.textContent='•••'
  menu.className='cabinet-tools'
  menu.setAttribute('aria-label','Game menu and scores')
  function tools(open){
    dialog.classList.toggle('tools-open',open)
    menu.setAttribute('aria-expanded',String(open))
    if(!open&&drawer)scoresBtn.click()
  }
  menu.onclick=()=>tools(menu.getAttribute('aria-expanded')!=='true')
  menu.setAttribute('aria-expanded','false')
  const expand=document.createElement('button')
  expand.type='button'
  // Super's inline games have their own turn ledger and recordings.
  // A same-named web app in a frame uses a different ranking service.
  const nativeScores=!frame && (activeGame?.id==='rally' ? dialog.querySelector('.rally [data-ranks]') :
    activeGame?.id==='lanterns' ? dialog.querySelector('.lantern-game [data-board]') : null)
  const watchURL=nativeScores ? null : replayOverlayURL(activeGame)
  function frameEscape(e){
    if(disposed||e.key!=='Escape'||e.defaultPrevented||e.isComposing||document.fullscreenElement)return
    e.preventDefault()
    if(e.repeat)return
    if(api.handleBack)api.handleBack()
    else api.close()
  }
  let replaySheet=null,replayOpener=null
  function closeReplaySheet(){
    replaySheet?.remove()
    replaySheet=null
    if(!disposed&&replayOpener){
      const target=replayOpener.isConnected?replayOpener:scoresBtn
      target.focus?.({preventScroll:true})
    }
    replayOpener=null
  }
  function openReplaySheet(url,label='Replay'){
    if(!url)return
    let safeHref=null
    try{
      const origin=globalThis.location?.origin
      if(!origin||origin==='null')return
      const parsed=new URL(url,origin)
      if(parsed.origin!==origin||parsed.username||parsed.password||!parsed.pathname.startsWith('/try/'))return
      safeHref=parsed.href
    }catch{return}
    closeReplaySheet()
    replayOpener=document.activeElement
    const sheet=document.createElement('div')
    sheet.className='cabinet-replay-sheet'
    sheet.setAttribute('role','region')
    sheet.setAttribute('aria-label',label)
    const bar=document.createElement('div')
    bar.className='cabinet-replay-bar'
    const heading=document.createElement('strong')
    heading.textContent=label
    const closeBtn=document.createElement('button')
    closeBtn.type='button'
    closeBtn.className='cabinet-replay-close'
    closeBtn.textContent='Close'
    closeBtn.setAttribute('aria-label','Close replay and return to cabinet')
    closeBtn.onclick=closeReplaySheet
    bar.append(heading,closeBtn)
    const view=document.createElement('iframe')
    view.title=label
    view.onload=()=>{
      try{view.contentWindow?.addEventListener('keydown',frameEscape)}catch{}
    }
    view.src=safeHref
    view.setAttribute('allow','fullscreen')
    sheet.append(bar,view)
    dialog.append(sheet)
    replaySheet=sheet
    closeBtn.focus?.({preventScroll:true})
  }
  let watchLink=null
  if(watchURL){
    watchLink=document.createElement('a')
    watchLink.href=watchURL
    watchLink.className='cabinet-watch-runs'
    watchLink.textContent='Watch all runs'
    watchLink.setAttribute('aria-label','Watch all runs for '+String(activeGame?.title||activeGame?.id||'this game'))
    watchLink.onclick=e=>{
      e.preventDefault()
      openReplaySheet(watchURL,'All runs · '+String(activeGame?.title||activeGame?.id||'game'))
    }
  }
  const hideScores=activeGame?.id==='irc'||isPoolExcludedId(activeGame?.id)
  const scoresBtn=document.createElement('button')
  scoresBtn.type='button'
  scoresBtn.className='cabinet-scores-toggle'
  scoresBtn.textContent='Scores'
  if(nativeScores){
    scoresBtn.setAttribute('aria-label',activeGame.id==='rally'?'View Rally scores':'View Lanterns records')
    const reflect=()=>{scoresBtn.disabled=nativeScores.hidden}
    const observer=new MutationObserver(reflect)
    observer.observe(nativeScores,{attributes:true,attributeFilter:['hidden']})
    reflect()
    api.onClose(()=>observer.disconnect())
  }else{
    scoresBtn.setAttribute('aria-expanded','false')
    scoresBtn.setAttribute('aria-label','Toggle leaderboard and replays')
  }
  let drawer=null,drawerTab='leaderboard',loaded=null,loadingMore=false,activeBoardId=DEFAULT_BOARD_ID,showSelfReported=false,userToggledSelfReported=false,submitFeedback=''
  // Cabinet fullscreen is its own state, distinct from Super's. Opening an
  // app defaults to cabinet-fullscreen: the dialog fills the viewport (CSS)
  // and, when nothing is natively fullscreen yet, native fullscreen is
  // requested on the dialog itself. When Super is already fullscreen the
  // cabinet fills Super; the Window button then windows the cabinet inside
  // Super and must never exit Super's fullscreen. (Previously fullscreen
  // targeted document.documentElement, so Window exited Super and the
  // cabinet had no window/fullscreen state of its own.)
  let cabinetFull=prefs.fullScreen!==false
  let hadNative=false
  const nativeCabinet=()=>document.fullscreenElement===dialog
  function update(){
    expand.hidden=false
    expand.textContent=cabinetFull?'Window':'Full screen'
    expand.setAttribute('aria-label',cabinetFull?'Window the game (exit cabinet full screen)':'Full screen the game')
    expand.setAttribute('aria-pressed',String(cabinetFull))
  }
  function applyCabinetFull(){
    dialog.classList.toggle('cabinet-windowed',!cabinetFull)
    update()
  }
  function leave(){
    // Closing the cabinet only ever exits the cabinet's own native
    // fullscreen; Super's fullscreen is left exactly as found.
    if(nativeCabinet())document.exitFullscreen?.().catch(()=>{})
    owned=false
  }
  let entering=false
  async function enter(){
    cabinetFull=true
    applyCabinetFull()
    if(entering||document.fullscreenElement||!document.fullscreenEnabled||!dialog.requestFullscreen){update();return}
    entering=true
    try{
      await dialog.requestFullscreen()
      owned=nativeCabinet()
      hadNative=owned
      if(disposed)leave()
    }catch{} // Denied (no live gesture): CSS fills viewport; next gesture retries via onGesture.
    finally{entering=false}
    update()
  }
  function windowCabinet(){
    cabinetFull=false
    applyCabinetFull()
    if(nativeCabinet())document.exitFullscreen?.().catch(()=>{})
    owned=false
  }
  let inspectPreview=null
  function renderDrawer(){
    if(!drawer)return
    const keepTabFocus=drawer.querySelector?.('.cabinet-score-tabs button:focus')
    drawer.replaceChildren?.()
    if(activeGame&&mediaTiers&&(mediaTiers.demoMp4||mediaTiers.demoGif||mediaTiers.screenshot)){
      if(!inspectPreview){
        inspectPreview=createCabinetMediaPreview(activeGame,{origin:globalThis.location?.origin})
      }
      if(inspectPreview)drawer.append(inspectPreview)
    }
    const tabs=document.createElement('div')
    tabs.className='cabinet-score-tabs'
    for(const [id,label] of [['leaderboard','Leaderboard'],['personal','My plays'],['replays','Replays']]){
      const b=document.createElement('button')
      b.type='button'
      b.textContent=label
      b.setAttribute('aria-pressed',String(drawerTab===id))
      b.onclick=()=>{drawerTab=id;renderDrawer()}
      tabs.append(b)
    }
    if(watchURL){
      const allRuns=document.createElement('a')
      allRuns.href=watchURL
      allRuns.className='cabinet-watch-runs cabinet-drawer-runs'
      allRuns.textContent='Watch all runs'
      allRuns.onclick=e=>{
        e.preventDefault()
        openReplaySheet(watchURL,'All runs · '+String(activeGame?.title||activeGame?.id||'game'))
      }
      tabs.append(allRuns)
    }
    drawer.append(tabs)
    if(keepTabFocus)tabs.querySelector('[aria-pressed="true"]').focus({preventScroll:true})
    const status=document.createElement('p')
    status.setAttribute('role','status')
    if(!loaded){
      status.textContent='Loading scores…'
      drawer.append(status)
      return
    }
    const mine=loaded.personal
    const top=mine.filter(row=>Number.isFinite(row.score)).sort((a,b)=>b.score-a.score).slice(0,10)
    const count=document.createElement('strong')
    count.textContent=mine.length+(loaded.moreMine?'+':'')+' of your recent plays'+
      (top.length?' · Best '+top[0].score:'')+
      (loaded.loading||loaded.errors.replays?'':' · '+loaded.publicPlays+(loaded.more?'+':'')+' public')
    drawer.append(count)
    if(loaded.loading){
      status.textContent='Checking online results…'
      drawer.append(status)
    }
    const failure=loaded.errors[drawerTab]
    if(failure){
      status.textContent=navigator.onLine===false?'Offline. Showing saved results.':'Could not load '+drawerTab+' ('+failure+').'
      drawer.append(status)
      const retry=document.createElement('button')
      retry.type='button'
      retry.textContent='Retry'
      retry.onclick=refresh
      drawer.append(retry)
    }
    function group(label,rows,ranked=false){
      if(!rows.length)return
      const title=document.createElement('h3')
      title.textContent=label
      drawer.append(title)
      for(const [index,row] of rows.entries()){
        const watch=row.replay&&runKey(row.id)
        const item=document.createElement(!watch?'div':row.replay==='local'?'button':'a')
        if(watch&&row.replay==='local'){
          item.type='button'
          item.onclick=async()=>{
            try{
              const opened=await historyClient()?.watch(activeGame.id,currentOwner(),row.id)
              if(opened){tools(false);return}
            }catch{}
            if(drawer){status.textContent='Recording unavailable. Refresh your plays.';drawer.append(status)}
          }
        }else if(watch){
          const runURL='/try/runs/'+row.id+'?format=html'
          item.href=runURL
          item.onclick=e=>{
            e.preventDefault()
            openReplaySheet(runURL,'Replay · '+row.player+(Number.isFinite(row.score)?' · '+row.score:''))
          }
        }
        item.className='cabinet-score-row'
        const date=row.at?new Date(row.at).toLocaleString(undefined,{month:'short',day:'numeric',hour:'numeric',minute:'2-digit'}):''
        const metricKey=row.metric||loaded?.boardSpec?.metric||'points'
        const metricUnit=metricKey==='timeMs'||metricKey==='bestLapMs'||metricKey==='ms'?'ms':
          metricKey==='kda'?'kda':metricKey==='elo'?'elo':metricKey==='completionPct'||metricKey==='pct'?'pct':
          metricKey==='winRate'||metricKey==='ratio'?'ratio':metricKey==='moves'?'moves':'points'
        const scoreStr=Number.isFinite(row.score)?(loaded?.boardSpec?.metric?formatMetricValue(row.score,{unit:metricUnit}):String(row.score)):''
        const tierLabel=row.tier==='Offline'?'Offline':
          row.tier==='Step-assisted'?'Step-assisted':
          row.verificationTier==='verified_roc'?'Verified · Roc':
          row.verificationTier==='verified_replay'?'Verified · Replay':
          row.verificationTier==='verified_ram_watch'?'Verified · RAM Watch':
          row.verificationTier==='verified_host_abi'?'Verified · Host ABI':
          row.verificationTier==='self_reported'?'Self-reported':row.tier||''
        const detailParts=[]
        const stats={...(row.metrics||{}),...(row.matchStats||{})}
        if(Number.isFinite(stats.wins)||Number.isFinite(stats.losses)){
          const w=Number.isFinite(stats.wins)?stats.wins:0
          const l=Number.isFinite(stats.losses)?stats.losses:0
          const d=Number.isFinite(stats.draws)?stats.draws:0
          detailParts.push(d>0?`${w}W-${l}L-${d}D`:`${w}W-${l}L`)
        }
        if(Number.isFinite(stats.kills)&&stats.kills>=0&&Number.isFinite(stats.deaths)&&stats.deaths>=0&&(stats.assists===undefined||(Number.isFinite(stats.assists)&&stats.assists>=0))){
          const a=Number.isFinite(stats.assists)?stats.assists:0
          const kdaVal=computeKda(stats.kills,stats.deaths,a)
          detailParts.push(`${stats.kills}/${stats.deaths}/${a} · KDA ${Number.isFinite(kdaVal)?kdaVal.toFixed(2):'0.00'}`)
        }
        if(Number.isFinite(stats.elo)&&metricKey!=='elo'){
          detailParts.push(`Elo ${Math.round(stats.elo)}`)
        }
        if(Number.isFinite(stats.laps))detailParts.push(`${stats.laps} laps`)
        if(Number.isFinite(stats.bestLapMs)&&stats.bestLapMs>0&&stats.bestLapMs<=86_400_000){
          detailParts.push(`Best ${formatMetricValue(stats.bestLapMs,{unit:'ms'})}`)
        }
        if(Array.isArray(stats.splitsMs)&&stats.splitsMs.length){
          const validSplits=stats.splitsMs.filter(v=>Number.isFinite(v)&&v>0&&v<=86_400_000)
          if(validSplits.length){
            detailParts.push(`Splits ${validSplits.map(v=>formatMetricValue(v,{unit:'ms'})).join(' / ')}`)
          }
        }
        if(stats.level!==undefined&&stats.level!==null&&stats.level!=='')detailParts.push(`Lv ${stats.level}`)
        if(Number.isFinite(stats.completionPct)&&stats.completionPct>=0&&stats.completionPct<=100){
          detailParts.push(`${stats.completionPct}%`)
        }
        item.textContent=(ranked?(row.rank??index+1)+'. ':'')+row.player+
          (scoreStr?' · '+scoreStr:'')+
          (detailParts.length?' · '+detailParts.join(' · '):'')+
          (tierLabel?' · '+tierLabel:'')+
          (row.offline?' · Offline *':'')+
          (date?' · '+date:'')+(row.finished===false?' · Partial':'')+(watch?' · Watch':'')
        drawer.append(item)
      }
    }
    if(drawerTab==='leaderboard'){
      const controls=document.createElement('div')
      controls.className='cabinet-board-controls'
      if((Array.isArray(loaded.boards)&&loaded.boards.length>1)||loaded.boardSpec){
        const sel=document.createElement('select')
        sel.className='cabinet-board-select'
        sel.setAttribute('aria-label','Select leaderboard')
        const boardList=Array.isArray(loaded.boards)&&loaded.boards.length?loaded.boards:[loaded.boardSpec]
        for(const b of boardList){
          if(!b?.boardId)continue
          const opt=document.createElement('option')
          opt.value=b.boardId
          opt.textContent=(b.label||b.boardId)+(b.direction==='asc'?' (ASC)':' (DESC)')
          if(b.boardId===activeBoardId)opt.selected=true
          sel.append(opt)
        }
        sel.onchange=()=>{activeBoardId=sel.value||DEFAULT_BOARD_ID;submitFeedback='';void refresh()}
        controls.append(sel)
      }
      if(!isPoolExcludedId(activeGame?.id||'')&&loaded.selfReportedAvailable!==false){
        const toggleLabel=document.createElement('label')
        toggleLabel.className='cabinet-self-reported-toggle'
        const cb=document.createElement('input')
        cb.type='checkbox'
        cb.checked=showSelfReported
        cb.onchange=()=>{userToggledSelfReported=true;showSelfReported=Boolean(cb.checked);void refresh()}
        const span=document.createElement('span')
        span.textContent='Show unverified / self-reported'
        toggleLabel.append(cb,span)
        controls.append(toggleLabel)
        if(loaded.defaultIncludeSelfReported===true&&showSelfReported){
          const fallbackBadge=document.createElement('span')
          fallbackBadge.className='cabinet-fallback-badge'
          fallbackBadge.textContent='Self-reported fallback (no RAM-watch / native scorer)'
          controls.append(fallbackBadge)
        }
      }
      if(controls.children.length)drawer.append(controls)
      if(loaded.viewerRank){
        const vr=loaded.viewerRank
        const banner=document.createElement('p')
        banner.className='cabinet-viewer-rank'
        banner.setAttribute('role','status')
        const total=safePosInt(vr.totalPlayers)??safePosInt(loaded.totalPlayers)
        banner.textContent='You: #'+vr.rank.toLocaleString()+(total?' of '+total.toLocaleString():'')+
          (Number.isFinite(vr.score)?' · Score '+vr.score.toLocaleString():'')
        drawer.append(banner)
      }else if(safePosInt(loaded.totalPlayers)){
        const total=document.createElement('p')
        total.className='cabinet-total-players'
        total.textContent=loaded.totalPlayers.toLocaleString()+' ranked players on Cloudflare'
        drawer.append(total)
      }
      const visibleTiers=showSelfReported?['Verified','Self-reported','Step-assisted','Offline']:['Verified']
      for(const tier of visibleTiers){
        group(tier+' scores',loaded.scores.filter(r=>(r.tier||'Verified')===tier)
          .map(row=>({...row,replay:row.id?'server':''})),true)
      }
      if(Array.isArray(loaded.viewerWindow)&&loaded.viewerWindow.length){
        const topKeys=new Set(loaded.scores.map(r=>cabinetRowKey(r,r.tier)))
        const nearby=loaded.viewerWindow.filter(r=>!topKeys.has(cabinetRowKey(r,r.tier)))
        if(nearby.length){
          group('Around your rank',nearby.map(row=>({...row,replay:row.id?'server':''})),true)
        }
      }
      if(loaded.hasMore){
        const moreBtn=document.createElement('button')
        moreBtn.type='button'
        moreBtn.className='cabinet-load-more'
        moreBtn.disabled=loadingMore
        moreBtn.textContent=loadingMore?'Loading…':'Load more'
        moreBtn.onclick=()=>{void loadMore()}
        drawer.append(moreBtn)
      }
      group('Your best scores',top,true)
      if(!loaded.scores.length&&!loaded.viewerRank&&!failure&&!loaded.loading&&!top.length){
        const empty=document.createElement('p')
        empty.textContent='No scores yet. Play a round to get ranked automatically.'
        drawer.append(empty)
      }
      if(!top.length)group('Your recent plays',mine.slice(0,3))
      const submitScope=String(activeGame?.id||'').trim()
      if(isValidAppScope(submitScope)&&!isPoolExcludedId(submitScope)&&!isPoolExcludedScope(submitScope)){
        const details=document.createElement('details')
        details.className='cabinet-submit-details'
        const summary=document.createElement('summary')
        summary.textContent='Log score / match (unverified)'
        details.append(summary)
        const form=document.createElement('form')
        form.className='cabinet-submit-form'
        const makeInput=(type,name,placeholder,ariaLabel,extra={})=>{
          const el=document.createElement('input')
          el.type=type
          el.name=name
          el.placeholder=placeholder
          el.setAttribute('aria-label',ariaLabel)
          for(const [k,v] of Object.entries(extra))el[k]=v
          return el
        }
        const outcomeSelect=document.createElement('select')
        outcomeSelect.name='outcome'
        outcomeSelect.setAttribute('aria-label','Entry type or match outcome')
        for(const [val,lbl] of [['','Self-reported score'],['win','Match: Win'],['loss','Match: Loss'],['draw','Match: Draw']]){
          const o=document.createElement('option')
          o.value=val
          o.textContent=lbl
          outcomeSelect.append(o)
        }
        const scoreInput=makeInput('number','score','Score / Time (ms)','Score or metric value',{step:'any'})
        const lapsInput=makeInput('number','laps','Laps','Laps',{min:'0',max:'1000',step:'1'})
        const bestLapMsInput=makeInput('number','bestLapMs','Best lap (ms)','Best lap in milliseconds',{min:'1',max:'86400000',step:'any'})
        const splitsMsInput=makeInput('text','splitsMs','Splits ms (e.g. 12340, 11900)','Splits in milliseconds')
        const levelInput=makeInput('number','level','Level','Level',{min:'0',max:'10000',step:'1'})
        const completionPctInput=makeInput('number','completionPct','Completion %','Completion percent',{min:'0',max:'100',step:'any'})
        const opponentEloInput=makeInput('number','opponentElo','Opponent Elo','Opponent Elo',{min:'100',max:'4000',step:'any'})
        const opponentIdInput=makeInput('text','opponentId','Opponent ID','Opponent ID')
        const killsInput=makeInput('number','kills','K','Kills',{min:'0',max:'1000000',step:'1'})
        const deathsInput=makeInput('number','deaths','D','Deaths',{min:'0',max:'1000000',step:'1'})
        const assistsInput=makeInput('number','assists','A','Assists',{min:'0',max:'1000000',step:'1'})
        const submitBtn=document.createElement('button')
        submitBtn.type='submit'
        submitBtn.className='cabinet-submit-btn'
        submitBtn.textContent='Submit'
        const submitStatus=document.createElement('p')
        submitStatus.className='cabinet-submit-status'
        submitStatus.setAttribute('role','status')
        if(submitFeedback)submitStatus.textContent=submitFeedback
        form.append(
          outcomeSelect,scoreInput,lapsInput,bestLapMsInput,splitsMsInput,levelInput,completionPctInput,
          opponentEloInput,opponentIdInput,killsInput,deathsInput,assistsInput,submitBtn,
        )
        form.onsubmit=async ev=>{
          ev?.preventDefault?.()
          const parseOptNum=(raw,{integer=false,min=-Infinity,max=Infinity}={})=>{
            const s=String(raw??'').trim()
            if(!s)return {present:false,invalid:false,value:undefined}
            const n=Number(s)
            if(!Number.isFinite(n)||(integer&&!Number.isInteger(n))||n<min||n>max){
              return {present:true,invalid:true,value:NaN}
            }
            return {present:true,invalid:false,value:n}
          }
          const outcome=String(outcomeSelect.value||'').trim()
          const kills=parseOptNum(killsInput.value,{integer:true,min:0,max:1_000_000})
          const deaths=parseOptNum(deathsInput.value,{integer:true,min:0,max:1_000_000})
          const assists=parseOptNum(assistsInput.value,{integer:true,min:0,max:1_000_000})
          if(kills.invalid||deaths.invalid||assists.invalid){
            submitFeedback='Kills, deaths, and assists must be non-negative integers (0-1000000).'
            submitStatus.textContent=submitFeedback
            return
          }
          const submitBoardId=typeof loaded?.boardId==='string'&&isValidBoardId(loaded.boardId)?loaded.boardId:activeBoardId
          let payload
          if(outcome==='win'||outcome==='loss'||outcome==='draw'){
            const opponentElo=parseOptNum(opponentEloInput.value,{min:100,max:4000})
            if(opponentElo.invalid){
              submitFeedback='Opponent Elo must be a number between 100 and 4000.'
              submitStatus.textContent=submitFeedback
              return
            }
            const matchBoardId=
              loaded?.boardSpec?.category==='match_competitive'
                ?submitBoardId
                :(Array.isArray(loaded?.boards)
                  ?loaded.boards.find(b=>b?.category==='match_competitive'&&typeof b.boardId==='string'&&isValidBoardId(b.boardId))?.boardId
                  :null)||'match:elo'
            const opponentId=String(opponentIdInput.value??'').trim()
            payload={
              op:'record_match',
              boardId:matchBoardId,
              outcome,
              ...(kills.present?{kills:kills.value}:{}),
              ...(deaths.present?{deaths:deaths.value}:{}),
              ...(assists.present?{assists:assists.value}:{}),
              ...(opponentElo.present?{opponentElo:opponentElo.value}:{}),
              ...(opponentId?{opponentId}:{}),
            }
          }else{
            const score=parseOptNum(scoreInput.value)
            if(!score.present||score.invalid){
              submitFeedback='Enter a valid numeric score or select a match outcome.'
              submitStatus.textContent=submitFeedback
              return
            }
            const laps=parseOptNum(lapsInput.value,{integer:true,min:0,max:1000})
            const bestLapMs=parseOptNum(bestLapMsInput.value,{min:1,max:86_400_000})
            const completionPct=parseOptNum(completionPctInput.value,{min:0,max:100})
            const level=parseOptNum(levelInput.value,{integer:true,min:0,max:10_000})
            if(laps.invalid){
              submitFeedback='Laps must be a non-negative integer (0-1000).'
              submitStatus.textContent=submitFeedback
              return
            }
            if(bestLapMs.invalid){
              submitFeedback='Best lap ms must be a positive number (1-86400000).'
              submitStatus.textContent=submitFeedback
              return
            }
            if(completionPct.invalid){
              submitFeedback='Completion % must be a number between 0 and 100.'
              submitStatus.textContent=submitFeedback
              return
            }
            if(level.invalid){
              submitFeedback='Level must be a non-negative integer (0-10000).'
              submitStatus.textContent=submitFeedback
              return
            }
            const splitsRaw=String(splitsMsInput.value??'').trim()
            const splitsMs=[]
            if(splitsRaw){
              const tokens=splitsRaw.split(/[,;/\s]+/).filter(Boolean)
              if(!tokens.length||tokens.length>64){
                submitFeedback='Splits ms must be 1 to 64 comma-separated positive numbers (1-86400000).'
                submitStatus.textContent=submitFeedback
                return
              }
              for(const tok of tokens){
                const n=Number(tok)
                const ms=Math.round(n)
                if(!Number.isFinite(n)||n<1||n>86_400_000||!Number.isFinite(ms)||ms<=0||ms>86_400_000){
                  submitFeedback='Splits ms must be comma-separated positive numbers (1-86400000).'
                  submitStatus.textContent=submitFeedback
                  return
                }
                splitsMs.push(ms)
              }
            }
            const metrics={
              ...(laps.present?{laps:laps.value}:{}),
              ...(bestLapMs.present?{bestLapMs:bestLapMs.value}:{}),
              ...(splitsMs.length?{splitsMs}:{}),
              ...(level.present?{level:level.value}:{}),
              ...(completionPct.present?{completionPct:completionPct.value}:{}),
              ...(kills.present?{kills:kills.value}:{}),
              ...(deaths.present?{deaths:deaths.value}:{}),
              ...(assists.present?{assists:assists.value}:{}),
            }
            const rawMetric=loaded?.boardSpec?.metric
            const normalizedMetric=!rawMetric||rawMetric==='score'?'points':rawMetric
            const boardDirection=loaded?.boardSpec?.direction==='asc'||loaded?.boardSpec?.direction==='desc'
              ?loaded.boardSpec.direction
              :undefined
            payload={
              op:'submit_self_reported',
              boardId:submitBoardId,
              score:score.value,
              metric:normalizedMetric,
              ...(boardDirection?{sortDirection:boardDirection}:{}),
              ...(Object.keys(metrics).length?{metrics}:{}),
            }
          }
          submitBtn.disabled=true
          submitStatus.textContent='Submitting…'
          try{
            const res=await fetch(`/try/league/api?scope=${encodeURIComponent(submitScope)}`,{
              method:'POST',
              credentials:'same-origin',
              headers:{'content-type':'application/json'},
              body:JSON.stringify(payload),
            })
            if(disposed)return
            const body=await res.json().catch(()=>({}))
            if(!res.ok||body?.ok===false){
              submitFeedback=body?.error||'Submit failed (HTTP '+res.status+').'
              submitStatus.textContent=submitFeedback
            }else{
              submitFeedback=payload.op==='record_match'?'Match recorded.':'Unverified score recorded.'
              submitStatus.textContent=submitFeedback
              await refresh()
            }
          }catch(err){
            if(!disposed){
              submitFeedback=err instanceof Error?err.message:'Submit failed.'
              submitStatus.textContent=submitFeedback
            }
          }finally{
            submitBtn.disabled=false
          }
        }
        details.append(form,submitStatus)
        drawer.append(details)
      }
    }else if(drawerTab==='personal'){
      group('Your recent plays',mine)
      if(!mine.length&&!failure){status.textContent='Play a round to start your history.';drawer.append(status)}
    }else{
      const own=mine.filter(r=>r.replay)
      group('Your replays',own)
      group('Public replays',loaded.replays)
      if(!own.length&&!loaded.replays.length&&!failure){status.textContent='No recordings yet.';drawer.append(status)}
    }
  }
  function historyClient(){
    try{return frame?.contentWindow?.idCabinetHistory}catch{return null}
  }
  const currentOwner=()=>api.owner?.()==='guest'?'local':api.owner?.()
  let request
  async function refresh(){
    if(disposed||hideScores||!drawer)return
    request?.abort()
    loadingMore=false
    const current=request=new AbortController()
    const owner=currentOwner()
    // The network may be down or verification may still be running.
    // Show device records immediately, without treating them as league rows.
    const readLocal=async(app,who)=>{
      const rows=await historyClient()?.recent(app,who)??[]
      if(!disposed&&drawer&&request===current&&owner===currentOwner()){
        const personal=personalPlays(app,who,rows)
        if(personal.length){
          loaded={loading:true,personal,scores:[],replays:[],errors:{}}
          renderDrawer()
        }
      }
      return rows
    }
    loaded=null
    renderDrawer()
    const stop=setTimeout(()=>current.abort(),10000)
    const data=await fetchCabinetScores(activeGame,{local:api.local,signal:current.signal,owner,readLocal,limit:50,offset:0,boardId:activeBoardId,includeSelfReported:userToggledSelfReported?showSelfReported:undefined})
    clearTimeout(stop)
    if(disposed||!drawer||request!==current||owner!==currentOwner())return
    if(!userToggledSelfReported){
      showSelfReported=data.defaultIncludeSelfReported===true
    }
    loaded=data
    renderDrawer()
  }
  async function loadMore(){
    if(disposed||hideScores||!drawer||!loaded?.hasMore||loadingMore)return
    loadingMore=true
    renderDrawer()
    const current=request=new AbortController()
    const owner=currentOwner()
    const readLocal=(app,who)=>historyClient()?.recent(app,who)??[]
    const nextOffset=(Number.isSafeInteger(loaded.offset)?loaded.offset:0)+(loaded.rawCount||50)
    const stop=setTimeout(()=>current.abort(),10000)
    let data
    try{
      data=await fetchCabinetScores(activeGame,{local:api.local,signal:current.signal,owner,readLocal,limit:50,offset:nextOffset,boardId:activeBoardId,includeSelfReported:userToggledSelfReported?showSelfReported:undefined})
    }catch(err){
      clearTimeout(stop)
      if(disposed||!drawer||request!==current||owner!==currentOwner()){loadingMore=false;return}
      const msg=err?.message||'Unavailable'
      loaded={...loaded,errors:{...loaded.errors,leaderboard:msg},error:msg}
      loadingMore=false
      renderDrawer()
      return
    }
    clearTimeout(stop)
    if(disposed||!drawer||request!==current||owner!==currentOwner()){loadingMore=false;return}
    if(data.errors?.leaderboard){
      loaded={
        ...loaded,
        errors:{...loaded.errors,leaderboard:data.errors.leaderboard},
        error:data.errors.leaderboard,
      }
      loadingMore=false
      renderDrawer()
      return
    }
    const seen=new Set(loaded.scores.map(r=>cabinetRowKey(r,r.tier)))
    const merged=loaded.scores.slice()
    for(const row of data.scores){
      const key=cabinetRowKey(row,row.tier)
      if(seen.has(key))continue
      seen.add(key)
      merged.push(row)
    }
    loaded={
      ...loaded,
      scores:merged,
      totalPlayers:safePosInt(data.totalPlayers)??loaded.totalPlayers,
      viewerRank:data.viewerRank??loaded.viewerRank,
      viewerWindow:data.viewerWindow?.length?data.viewerWindow:loaded.viewerWindow,
      offset:data.offset,
      rawCount:data.rawCount,
      hasMore:data.hasMore,
      nextCursor:data.nextCursor,
      errors:data.errors,
      error:data.error,
    }
    loadingMore=false
    renderDrawer()
  }
  if(!hideScores)globalThis.addEventListener?.('online',refresh)
  scoresBtn.onclick=()=>{
    if(nativeScores){
      if(nativeScores.hidden)return
      if(activeGame.id==='lanterns')nativeScores.click()
      else{
        nativeScores.open=true
        nativeScores.querySelector('summary').focus({preventScroll:true})
        nativeScores.scrollIntoView({block:'nearest'})
      }
      return
    }
    if(drawer){
      request?.abort()
      releasePreviewMedia(inspectPreview)
      inspectPreview?.remove?.()
      inspectPreview=null
      drawer.remove()
      drawer=null
      scoresBtn.setAttribute('aria-expanded','false')
      scoresBtn.focus?.({preventScroll:true})
      return
    }
    // Wake Rush owns its difficulty, lap, private scores and replay viewer.
    // Opening that same screen pauses play and preserves the current bay.
    if(activeGame?.id==='aurora-reach'){
      const boards=frame?.contentDocument?.getElementById('surfBoards')
      if(boards&&!boards.hidden&&boards.closest('#surf:not([hidden])')){
        tools(false)
        boards.click()
        return
      }
    }
    drawer=document.createElement('aside')
    drawer.setAttribute('role','region')
    drawer.setAttribute('aria-label','Leaderboard and replays')
    drawer.className='cabinet-scores'
    dialog.append(drawer)
    scoresBtn.setAttribute('aria-expanded','true')
    refresh()
    drawer.querySelector?.('[aria-pressed="true"]')?.focus({preventScroll:true})
  }
  expand.onclick=()=>{
    if(cabinetFull)windowCabinet()
    else enter()
  }
  if(frame){
    let detachFrame=null
    const onFrameLoad=()=>{
      detachFrame?.()
      detachFrame=null
      if(disposed)return
      try{
        const win=frame.contentWindow
        if(!win)return
        let awaitingRank=false
        const finished=()=>{
          if(disposed)return
          // Surface scores once a round ends, without interrupting a new game.
          awaitingRank=true
          scoresBtn.classList.add('cabinet-finished')
          scoresBtn.textContent='Results'
          refresh()
        }
        // The local finish notification precedes upload. Refresh once more
        // when this frame confirms sync, including a queued offline upload.
        const synced=event=>{
          const state=event.detail?.state
          if(state==='queued')awaitingRank=true
          if(state!=='synced'||!awaitingRank)return
          awaitingRank=false
          refresh()
        }
        if(!hideScores){
          win.addEventListener('id-sync-state',synced)
          win.addEventListener('id-cabinet-finished',finished)
          win.addEventListener('id-cabinet-ready',refresh)
        }
        win.addEventListener('pointerdown',onGesture,true)
        win.addEventListener('keydown',onGesture,true)
        win.addEventListener('keydown',frameEscape)
        detachFrame=()=>{
          try{
            if(!hideScores){
              win.removeEventListener('id-sync-state',synced)
              win.removeEventListener('id-cabinet-finished',finished)
              win.removeEventListener('id-cabinet-ready',refresh)
            }
            win.removeEventListener('pointerdown',onGesture,true)
            win.removeEventListener('keydown',onGesture,true)
            win.removeEventListener('keydown',frameEscape)
          }catch{}
        }
        if(document.activeElement===exit||document.activeElement===dialog||document.activeElement===document.body)win.focus()
      }catch{} // The return control remains available even if a frame navigates.
    }
    frame.addEventListener('load',onFrameLoad)
    api.onClose(()=>{
      frame.removeEventListener('load',onFrameLoad)
      detachFrame?.()
      detachFrame=null
    })
  }
  let permissionBanner=null
  function closePermissionBanner(){
    if(permissionBanner){
      try{permissionBanner.close?.()}catch{}
      permissionBanner.remove?.()
    }
    permissionBanner=null
  }
  function replyDirectTerminal(decision){
    closePermissionBanner()
    try{
      frame?.contentWindow?.postMessage(
        {type:'id-terminal-direct-result',status:decision==='deny'?'deny':'grant',lifetime:decision},
        globalThis.location?.origin
      )
    }catch{}
  }
  function showDirectTerminalPrompt(reason=''){
    closePermissionBanner()
    if(document.fullscreenElement||nativeCabinet())document.exitFullscreen?.().catch(()=>{})
    if(cabinetFull)windowCabinet()
    const host=document.body||dialog
    const banner=document.createElement('dialog')
    banner.id='direct-terminal-prompt'
    banner.className='launchpad-system-prompt'
    banner.setAttribute('role','alertdialog')
    banner.setAttribute('aria-modal','true')
    banner.setAttribute('aria-label','Launchpad system permission request: Direct Terminal access')
    const titleEl=document.createElement('strong')
    titleEl.textContent='LAUNCHPAD SYSTEM · Direct Terminal Access Request'
    const bodyEl=document.createElement('p')
    const appTitle=activeGame?.title||activeGame?.id||'This app'
    bodyEl.textContent=`${appTitle} requests optional direct terminal access (chat, forums, notifications, settings, graph).${reason?' Reason: '+String(reason).slice(0,180):''}`
    const btnRow=document.createElement('div')
    btnRow.className='launchpad-system-prompt-actions'
    const makeBtn=(label,decision,cls)=>{
      const b=document.createElement('button')
      b.type='button'
      b.textContent=label
      if(cls)b.className=cls
      b.onclick=()=>replyDirectTerminal(decision)
      return b
    }
    btnRow.append(
      makeBtn('Allow once','once','prompt-allow-once'),
      makeBtn('Allow session','session','prompt-allow-session'),
      makeBtn('Deny','deny','prompt-deny'),
    )
    banner.append(titleEl,bodyEl,btnRow)
    banner.addEventListener?.('cancel',ev=>{ev.preventDefault();replyDirectTerminal('deny')})
    host.append(banner)
    if(typeof banner.showModal==='function'){
      try{banner.showModal()}catch{}
    }
    permissionBanner=banner
    api.onClose(closePermissionBanner)
  }
  const onCabinetMessage=e=>{
    if(disposed||!frame)return
    if(!e.origin||e.origin==='null'||e.origin!==globalThis.location?.origin)return
    if(!e.source||!frame.contentWindow||e.source!==frame.contentWindow)return
    if(e.data?.type==='id-cabinet-close')api.close()
    else if(e.data?.type==='id-cabinet-back-arm')backCapture.arm()
    else if(e.data?.type==='id-cabinet-back-disarm')backCapture.disarm()
    else if(e.data?.type==='id-terminal-direct-request'){
      if(!api.directTerminalEnabled?.()){
        replyDirectTerminal('deny')
        return
      }
      showDirectTerminalPrompt(e.data?.reason)
    }
  }
  if(frame&&globalThis.addEventListener)globalThis.addEventListener('message',onCabinetMessage)
  // A real user gesture ends any consecutive-capture run: the cap only
  // stops back-to-back captures with no interaction in between.
  const onGesture=()=>{
    backCapture.gesture()
    // Launch often happens after the opening gesture's activation expires
    // (walk-to arrival, async catalog), so native fullscreen was denied and
    // games sat windowed under browser chrome. Retry on the first real
    // gesture inside the cabinet; Window/Esc set cabinetFull=false first.
    if(cabinetFull&&!disposed&&!document.fullscreenElement)enter()
  }
  document.addEventListener?.('pointerdown',onGesture,true)
  document.addEventListener?.('keydown',onGesture,true)
  // Game options live in the … overflow, not as a button row over the game.
  // The framed player toggles its options/tools view on this message.
  const optionsBtn=document.createElement('button')
  optionsBtn.type='button'
  optionsBtn.className='cabinet-options-toggle'
  optionsBtn.textContent='Options'
  optionsBtn.setAttribute('aria-label','Game options')
  optionsBtn.onclick=()=>{
    tools(false)
    try{frame?.contentWindow?.postMessage({type:'id-cabinet-options'},globalThis.location?.origin)}catch{}
  }
  // Draggable side rail: grip drags the …/X tab vertically and docks it to
  // either screen edge; side + height persist across cabinets and visits.
  const grip=document.createElement('button')
  grip.type='button'
  grip.className='cabinet-rail-grip'
  grip.textContent='⠿'
  grip.setAttribute('aria-label','Drag to move cabinet controls')
  let rail=normalizeRailPrefs(null)
  try{rail=normalizeRailPrefs(api.local?.('cabinet.rail',null))}catch{}
  const applyRail=()=>{
    dialog.classList.toggle('rail-left',rail.side==='left')
    dialog.classList.toggle('rail-right',rail.side!=='left')
    if(header.style)header.style.top=(rail.top*100)+'%'
  }
  const saveRail=()=>{
    try{api.save?.('cabinet.rail',rail)}catch{}
  }
  grip.addEventListener?.('pointerdown',e=>{
    if(disposed||dialog.classList.contains('tools-open'))return
    e.preventDefault?.()
    const startY=e.clientY,startTop=rail.top,height=globalThis.innerHeight||1
    try{grip.setPointerCapture?.(e.pointerId)}catch{}
    const move=ev=>{
      rail={side:railDock(ev.clientX,globalThis.innerWidth||0),
        top:railTopRatio(startTop*height+(ev.clientY-startY),height)}
      applyRail()
    }
    const up=()=>{
      grip.removeEventListener?.('pointermove',move)
      grip.removeEventListener?.('pointerup',up)
      grip.removeEventListener?.('pointercancel',up)
      saveRail()
    }
    grip.addEventListener?.('pointermove',move)
    grip.addEventListener?.('pointerup',up)
    grip.addEventListener?.('pointercancel',up)
  })
  dialog.classList.add('game-view')
  dialog.classList.toggle('framed',!!frame)
  if(headerIcon)header.insertBefore(headerIcon,header.firstChild||exit)
  if(watchLink)header.insertBefore(watchLink,exit)
  if(!hideScores)header.insertBefore(scoresBtn,exit)
  if(frame)header.insertBefore(optionsBtn,exit)
  header.insertBefore(expand,exit)
  header.insertBefore(menu,exit)
  header.insertBefore(grip,exit)
  const oldLabel=exit.getAttribute('aria-label')
  exit.setAttribute('aria-label','Close game and return to hotel')
  const onFullscreenChange=()=>{
    // Native exit (Esc / system gesture) of the cabinet's own fullscreen
    // windows the cabinet; Super entering/leaving fullscreen changes
    // nothing about cabinet state.
    if(hadNative&&!document.fullscreenElement&&cabinetFull){
      cabinetFull=false
      applyCabinetFull()
    }
    hadNative=nativeCabinet()
    update()
  }
  document.addEventListener('fullscreenchange',onFullscreenChange)
  applyRail()
  applyCabinetFull()
  api.onClose(()=>{
    disposed=true
    dialog?.removeEventListener?.('close',onDialogCloseDuck)
    ambienceDucker.restore()
    request?.abort()
    closeReplaySheet()
    globalThis.removeEventListener?.('message',onCabinetMessage)
    globalThis.removeEventListener?.('online',refresh)
    document.removeEventListener?.('pointerdown',onGesture,true)
    document.removeEventListener?.('keydown',onGesture,true)
    menu.remove()
    grip.remove()
    optionsBtn.remove()
    dialog.classList.remove('tools-open','cabinet-windowed','rail-left','rail-right')
    if(header.style)header.style.top=''
    document.removeEventListener('fullscreenchange',onFullscreenChange)
    if(headerIcon)headerIcon.onerror=null
    headerIcon?.remove()
    releasePreviewMedia(inspectPreview)
    inspectPreview?.remove?.()
    inspectPreview=null
    watchLink?.remove()
    scoresBtn.remove()
    drawer?.remove()
    expand.remove()
    dialog.classList.remove('game-view','framed')
    exit.setAttribute('aria-label',oldLabel)
    leave()
  })
  // Opening an app defaults to cabinet fullscreen. Native fullscreen is
  // requested on the dialog when nothing is fullscreen yet; if the opening
  // gesture's activation already expired the request is denied and
  // onGesture retries on the first pointer/key inside the cabinet.
  if(cabinetFull)enter()
}
