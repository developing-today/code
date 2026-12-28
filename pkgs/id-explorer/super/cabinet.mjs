import {hasArcadeControls} from './arcade-games.mjs'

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
  for(const name of [row?.displayName,row?.name]){
    if(typeof name==='string'&&name.trim()&&!/^(?:[ug]-[a-f0-9]+|[a-f0-9]{64})$/i.test(name.trim()))return name.trim().slice(0,32)
  }
  return 'Player'
}

// Merge cached offline plays with the Cloudflare archive before ranking. Server
// replication of the same run must never increment a player's play count.
export function personalPlays(id,owner,local=[],remote=[]){
  const rows=new Map()
  const signed=/^u-[a-f0-9]{64}$/.test(owner)
  if(!signed&&owner!=='local')return []
  for(const r of [...(signed?remote:[]),...local]){
    if(!r||r.appId!==id||!runKey(r.runId)||!Number.isSafeInteger(r.frameCount)||r.frameCount<2)continue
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
  const failClosedPercent=opts?.failClosedPercent!==false
  if(typeof value.isWellFormed==='function'&&!value.isWellFormed())return true
  let text=stripPoolInvisible(value)
  for(let i=0;i<MAX_PERCENT_DECODE_ROUNDS&&text.includes('%');i++){
    try{
      const decoded=decodeURIComponent(text)
      if(decoded===text)break
      text=stripPoolInvisible(decoded)
    }catch{break}
  }
  if(failClosedPercent&&text.includes('%'))return true
  text=text.replace(POOL_SEP_RE,'-').replace(/^-+|-+$/g,'')
  const norm=stripPoolInvisible(stripPoolInvisible(text.normalize('NFD')).normalize('NFKC'))
    .trim().toLowerCase().replace(POOL_SEP_RE,'-').replace(/^-+|-+$/g,'')
  return POOL_IDS.has(norm)||POOL_IDS_FLAT.has(norm.replace(/-/g,''))
}

export async function fetchCabinetScores(game,{fetchImpl=globalThis.fetch,local=null,limit=10,offset=0,signal,owner=null,readLocal=null}={}){
  const id=String(game?.id||'').trim()
  const cached=id&&typeof local==='function'?local('cabinet.scores.'+id,null):null
  const size=Math.max(1,Math.min(250,Math.floor(Number(limit)||10)))
  const startOffset=Math.max(0,Math.floor(Number(offset)||0))
  const valid=/^[a-z0-9][a-z0-9_-]{0,79}$/.test(id)&&!isPoolExcludedId(id)
  if(isPoolExcludedId(id)){
    return {online:false,scores:[],replays:[],personal:[],totalPlayers:null,viewerRank:null,viewerWindow:[],
      offset:startOffset,rawCount:0,hasMore:false,nextCursor:null,publicPlays:0,more:false,moreMine:false,
      errors:{},error:null}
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
  const leagueBase='/try/league/api?scope='+encodedId+'&cohort=all&filter=global&trust=all&includeOffline=1'
  const leagueURL=leagueBase+'&aroundViewer=1&limit='+size+(startOffset>0?'&offset='+startOffset:'')
  const [board,runs,mine,device]=await Promise.allSettled([
    valid?read(leagueURL,'rows',signed,startOffset===0?leagueBase:null):Promise.reject(Error('Unavailable')),
    valid?read(runsURL,'items'):Promise.reject(Error('Unavailable')),
    valid&&signed?read(runsURL+'&mine=1','items',true):null,
    valid&&readLocal?Promise.resolve().then(()=>readLocal(id,owner)):[],
  ])
  const personal=personalPlays(id,owner,device.value??[],mine.value?.items??[])
  const sections=[['rows','Verified'],['selfReportedRows','Self-reported'],['stepAssistedRows','Step-assisted'],['offlineRows','Offline']]
  const tierOf=(raw,fallback)=>{
    if(raw==null||raw==='')return fallback
    if(raw==='audited'||raw==='verified'||raw==='verified_tier'||raw==='Verified')return 'Verified'
    if(raw==='self_reported'||raw==='self-reported'||raw==='Self-reported')return 'Self-reported'
    if(raw==='step_assisted'||raw==='step-assisted'||raw==='Step-assisted')return 'Step-assisted'
    if(raw==='offline'||raw==='Offline')return 'Offline'
    return 'Self-reported'
  }
  const normalizeRow=(r,fallback)=>{
    const tier=tierOf(r.trust??r.tier,fallback)
    const id=runKey(r.receipt?.runId)?r.receipt.runId:runKey(r.runId)?r.runId:null
    const norm={player:nameOf(r),score:r.score,rank:r.rank,tier,id}
    cabinetRowKeys.set(norm,computeCabinetRowKey({...r,tier,id,player:norm.player},tier))
    return norm
  }
  const boardValue=board.status==='fulfilled'?board.value:null
  let scores=cached?.scores??[]
  if(boardValue){
    const seen=new Set()
    const bucketCount=new Map()
    const out=[]
    for(const [field,fallback] of sections){
      const list=Array.isArray(boardValue[field])?boardValue[field]:[]
      for(const r of list){
        if(!Number.isFinite(r?.score))continue
        const norm=normalizeRow(r,fallback)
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
  const viewerRank=viewerRankRaw&&safePosInt(viewerRankRaw.rank)
    ?{rank:viewerRankRaw.rank,
      totalPlayers:safePosInt(viewerRankRaw.totalPlayers)??totalPlayers??null,
      score:Number.isFinite(viewerRankRaw.score)?viewerRankRaw.score:null,
      runId:runKey(viewerRankRaw.runId)?viewerRankRaw.runId:null,
      trust:typeof viewerRankRaw.trust==='string'?viewerRankRaw.trust:null,
      row:viewerRankRaw.row?normalizeRow(viewerRankRaw.row,tierOf(viewerRankRaw.row.trust??viewerRankRaw.trust,'Verified')):null}
    :null
  const viewerWindow=[]
  if(Array.isArray(boardValue?.viewerWindow)){
    const winSeen=new Set()
    for(const r of boardValue.viewerWindow){
      if(!Number.isFinite(r?.score))continue
      const norm=normalizeRow(r,tierOf(r.trust??r.tier,'Verified'))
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
  const plays=(runs.value?.items??[]).filter(r=>r?.appId===id&&runKey(r.runId))
  const replays=runs.status==='fulfilled'?plays.filter(r=>r.endedAt!=null)
    .map(r=>({id:r.runId,player:nameOf(r),at:r.endedAt,score:r.score,offline:!!r.offline,replay:'server'})):cached?.replays??[]
  const errors={leaderboard:board.reason?.message,replays:runs.reason?.message,personal:mine.reason?.message||device.reason?.message}
  return {online:board.status==='fulfilled'||runs.status==='fulfilled',scores,replays,personal,
    totalPlayers,viewerRank,viewerWindow,offset:resolvedOffset,rawCount,hasMore,nextCursor,
    publicPlays:plays.length,more:!!runs.value?.nextCursor,moreMine:!!mine.value?.nextCursor,
    errors,error:errors.leaderboard||errors.replays||null}
}

const normToken=v=>typeof v==='string'?v.trim().toLowerCase().replace(/[\s_]+/g,'-'):''
const NON_APP_REPLAY_KINDS=new Set(['cartridge-machine','fixture-subset','platform','fixture','id-roc-platform','roc-app-platform'])

export function isReplayCapable(game){
  if(!game||typeof game!=='object')return false
  const id=typeof game.id==='string'?game.id.trim():''
  if(!id||isPoolExcludedId(id))return false
  if(
    NON_APP_REPLAY_KINDS.has(normToken(game.kind))||
    NON_APP_REPLAY_KINDS.has(normToken(game.runtimeKind))||
    NON_APP_REPLAY_KINDS.has(normToken(game.programKind))||
    NON_APP_REPLAY_KINDS.has(normToken(game.leaderboardSupport?.reason))
  )return false
  if(game.leaderboardSupport?.excluded===true)return false
  return Boolean(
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

export function cabinetView(api,dialog,frame,prefs,game=null){
  const backCapture=createBackCapture()
  cabinetBack(api,undefined,{
    capture:backCapture,
    onAppBack:()=>{
      try{frame?.contentWindow?.postMessage({type:'id-cabinet-back'},globalThis.location?.origin)}catch{}
    },
  })
  const activeGame=game??api?.currentGame??null
  const header=dialog.querySelector('header'),exit=header.querySelector('#exit')
  let disposed=false,owned=false
  const iconChain=activeGame?resolveCabinetImageChain(activeGame,globalThis.location?.origin):[]
  let headerIcon=null
  if(iconChain.length&&typeof document?.createElement==='function'&&header?.insertBefore){
    headerIcon=document.createElement('img')
    headerIcon.className='cabinet-header-icon'
    headerIcon.alt=''
    headerIcon.setAttribute('aria-hidden','true')
    headerIcon.width=24
    headerIcon.height=24
    headerIcon.decoding='async'
    let iconIdx=0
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
    headerIcon.src=iconChain[0]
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
  let drawer=null,drawerTab='leaderboard',loaded=null,loadingMore=false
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
  async function enter(){
    cabinetFull=true
    applyCabinetFull()
    if(!document.fullscreenElement&&document.fullscreenEnabled&&dialog.requestFullscreen){
      try{
        await dialog.requestFullscreen()
        owned=nativeCabinet()
        hadNative=owned
        if(disposed)leave()
      }catch{} // Denied: CSS cabinet-fullscreen still fills the viewport.
    }
    update()
  }
  function windowCabinet(){
    cabinetFull=false
    applyCabinetFull()
    if(nativeCabinet())document.exitFullscreen?.().catch(()=>{})
    owned=false
  }
  function renderDrawer(){
    if(!drawer)return
    const keepTabFocus=drawer.querySelector?.('.cabinet-score-tabs button:focus')
    drawer.replaceChildren?.()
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
        item.textContent=(ranked?(row.rank??index+1)+'. ':'')+row.player+
          (Number.isFinite(row.score)?' · '+row.score:'')+
          (row.tier?' · '+row.tier:'')+
          (row.offline?' · Offline *':'')+
          (date?' · '+date:'')+(row.finished===false?' · Partial':'')+(watch?' · Watch':'')
        drawer.append(item)
      }
    }
    if(drawerTab==='leaderboard'){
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
      for(const tier of ['Verified','Self-reported','Step-assisted','Offline']){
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
    const data=await fetchCabinetScores(activeGame,{local:api.local,signal:current.signal,owner,readLocal,limit:50,offset:0})
    clearTimeout(stop)
    if(disposed||!drawer||request!==current||owner!==currentOwner())return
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
      data=await fetchCabinetScores(activeGame,{local:api.local,signal:current.signal,owner,readLocal,limit:50,offset:nextOffset})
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
  const onCabinetMessage=e=>{
    if(disposed||!frame)return
    if(!e.origin||e.origin==='null'||e.origin!==globalThis.location?.origin)return
    if(!e.source||!frame.contentWindow||e.source!==frame.contentWindow)return
    if(e.data?.type==='id-cabinet-close')api.close()
    else if(e.data?.type==='id-cabinet-back-arm')backCapture.arm()
    else if(e.data?.type==='id-cabinet-back-disarm')backCapture.disarm()
  }
  if(frame&&globalThis.addEventListener)globalThis.addEventListener('message',onCabinetMessage)
  // A real user gesture ends any consecutive-capture run: the cap only
  // stops back-to-back captures with no interaction in between.
  const onGesture=()=>backCapture.gesture()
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
    watchLink?.remove()
    scoresBtn.remove()
    drawer?.remove()
    expand.remove()
    dialog.classList.remove('game-view','framed')
    exit.setAttribute('aria-label',oldLabel)
    leave()
  })
  // Opening an app defaults to cabinet fullscreen. Native fullscreen is
  // requested on the dialog when nothing is fullscreen yet and the opening
  // gesture is still active; inside fullscreen Super the CSS fill applies.
  if(cabinetFull&&navigator.userActivation?.isActive!==false)enter()
}
