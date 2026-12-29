import {hasArcadeControls,raceIds} from './arcade-games.mjs'
import {cabinetPreviewMeta} from './cabinet.mjs'

// The authority sends only a bounded list of IDs. Labels, routes and featured
// flags always come from the local Launchpad catalog, never from a room pose.
export const lineupKey='arcadeLineup'
// Operational limits: maxRows=512, horizon=2048 (counts all event kinds, so
// bursts of chat/edits can narrow the pose window), perVisitor=4, shortlist=48, 24 slots.
const maxRows=512, horizon=2048, shortlist=48, perVisitor=4
const valid=id=>typeof id==='string' && /^[a-z0-9][a-z0-9_-]{0,99}$/.test(id) &&
  !['super','constructor','prototype'].includes(id)
const core=['rally','driftline','aurora-reach','sky-courier','asteroids','comet-rally','lanterns',...raceIds]
// Older offline listings have no category. Only named games qualify in
// that case. Keep the Warehouse directory and its stable addresses separate.
const favorites=['pacifism','space-invaders','orbit','cloud-cobbler','copper-current',
  'river-crossing','tunnel-digger','chomper-maze','chess','bricks','cave-copter','dockyard-dash',
  'territory','checkers','battleship',
  'artillery-wind','brass-darts','crank-castle','burrow-bell','connect-four',
  'tetromino-well','missile-command','street-brawler','gauntlet-crawl','horde-survival',
  'joust-flap','pinball-table','twinstick-arena','vector-tank','chain-blobs','orb-merge',
  'stix-slice','arc-sling','deck-delver','bloodline-ascent','diplomacy-at-dawn',
  'riichi-mahjong','vaultbreak','ghost-armada']
const knownGames=new Set([...core,...favorites,'backgammon','bridge','domino-topple','freecell'])
const pinned=new Set(core)
const byId=(a,b)=>a<b?-1:a>b?1:0

// Score functional richness so GUI > Form > CLI and verified/playable titles rise.
export function richnessScore(game) {
  const meta=cabinetPreviewMeta(game)
  const base=meta.kind==='gui'?300:meta.kind==='form'?200:100
  const verified=game?.verified===true?60:0
  const playable=(game?.playable===true||typeof game?.launch==='string'&&game.launch.startsWith('/try/'))?20:0
  const featured=game?.featured===true?15:0
  const healthy=game?.degraded===true?0:10
  const replay=game?.hasReplayOverlay===true?12:0
  const prog=game?.hasProgression===true?10:0
  const graph=game?.graphIntegrated===true?8:0
  const quality=Number.isFinite(Number(game?.qualityScore))?Math.max(0,Math.min(50,Math.round(Number(game.qualityScore)/2))):0
  const tier=game?.qualityTier==='featured'?40:game?.qualityTier==='arcade'?20:0
  return {kind:meta.kind,base,verified,playable,featured,healthy,replay,prog,graph,quality,tier,total:base+verified+playable+featured+healthy+replay+prog+graph+quality+tier}
}

// Count distinct recent player votes with the same per-visitor cap as recentGames,
// without filtering pinned titles so front-arcade candidates compare evenly.
function countDistinctVotes(rows,{limitRows=maxRows,capPerVisitor=perVisitor}={}) {
  const votes=new Map(), players=new Map()
  let examined=0
  for(const row of rows??[]) {
    if(++examined>limitRows) break
    const {actor,game}=row||{}
    if(typeof actor!=='string'||!actor.length||actor.length>128||!valid(game)) continue
    let titles=players.get(actor)
    if(!titles) players.set(actor,titles=new Set())
    if(titles.size>=capPerVisitor||titles.has(game)) continue
    titles.add(game)
    votes.set(game,(votes.get(game)??0)+1)
  }
  return votes
}

// Rank front-arcade promotion candidates combining functional richness
// (GUI > Form > CLI, playable/verified flag) + distinct recent player votes.
export function rankFrontArcade(catalog,voteRows=[],{voteWeight=25,limit=24,limitRows=maxRows,capPerVisitor=perVisitor}={}) {
  const votes=countDistinctVotes(voteRows,{limitRows,capPerVisitor})
  const seen=new Set()
  const ranked=[]
  for(const raw of catalog??[]) {
    const game=cabinetGame(raw)
    if(!game||seen.has(game.id)) continue
    seen.add(game.id)
    const richness=richnessScore({...raw,...game})
    const distinctVotes=votes.get(game.id)??0
    ranked.push({
      id:game.id,
      game,
      kind:richness.kind,
      richness:richness.total,
      verified:raw?.verified===true,
      playable:richness.playable>0,
      votes:distinctVotes,
      score:richness.total+distinctVotes*voteWeight,
    })
  }
  ranked.sort((a,b)=>b.score-a.score||b.votes-a.votes||byId(a.id,b.id))
  return ranked.slice(0,Math.max(0,limit))
}

// Input order is newest first. Several seconds of one person's motion cannot
// count more than one vote for that title. No persistent voter set is needed.
export function recentGames(rows) {
  const votes=new Map(), players=new Map()
  let examined=0
  for(const {actor,game} of rows) {
    if (++examined>maxRows) break
    if(typeof actor!=='string'||!actor.length||actor.length>128||!valid(game)||pinned.has(game)) continue
    let titles=players.get(actor)
    if(!titles) players.set(actor,titles=new Set())
    if(titles.size>=perVisitor||titles.has(game)) continue
    titles.add(game)
    votes.set(game,(votes.get(game)??0)+1)
  }
  return [...votes].sort(([a,x],[b,y])=>y-x||byId(a,b)).slice(0,shortlist).map(([id])=>id)
}

// Called inside the existing shutter transaction, only after the server has
// checked actor reach, vacancy, revision, transit state and fixture shape.
export function rotateArcade(sql,key,before,next) {
  if(key!=='arcade'||before.value===true||next.value!==true) return null
  const value=recentGames(sql.exec(
    `SELECT actor, json_extract(payload,'$.player.game') AS game
     FROM events WHERE seq>(SELECT coalesce(max(seq),0) FROM events)-?
     AND kind='pose' ORDER BY seq DESC LIMIT ?`, horizon,maxRows))
  if(!value.length) return null
  sql.exec('INSERT OR REPLACE INTO fixtures(key,rev,value) VALUES(?,?,?)',lineupKey,next.rev,JSON.stringify(value))
  return {rev:next.rev,value}
}

const normToken=v=>typeof v==='string'?v.trim().toLowerCase().replace(/[\s_]+/g,'-'):''
const NON_GAME_KINDS=new Set(['cartridge-machine','fixture-subset','platform','fixture','id-roc-platform','roc-app-platform'])

const EXPLICIT_CREDS_RE=/^https?:\/\/[^/?#]*@/i
const UNSAFE_LAUNCH_CHARS_RE=/[\s\u0000-\u001f\u007f\\]/
const SAME_ORIGIN_CURATION_RE=/^\/try\/(?:player|reach|live|haven|realms|tables|flight|crew|signal|system)\//

function cabinetGame(item) {
  if(!valid(item?.id)||item.hidden) return null
  if(item.degraded===true||item.playable===false||item.qualityTier==='utility') return null
  if(
    NON_GAME_KINDS.has(normToken(item.kind))||
    NON_GAME_KINDS.has(normToken(item.runtimeKind))||
    NON_GAME_KINDS.has(normToken(item.programKind))||
    NON_GAME_KINDS.has(normToken(item.leaderboardSupport?.reason))||
    NON_GAME_KINDS.has(normToken(item.category))||
    (item.rocAppPlatform===false&&typeof item.launch==='string'&&item.launch.trim().startsWith('/try/system/'))
  ) return null
  const gameCategories=new Set(['game','arcade-action','puzzle-logic','tabletop-cards','strategy-roguelikes'])
  const isGameCat=gameCategories.has(item.category)||
    (item.category==='simulations'&&Array.isArray(item.tags)&&item.tags.includes('game'))
  if(item.category==null ? !knownGames.has(item.id) : !isGameCat) return null
  if(!hasArcadeControls(item)) return null
  if(item.id==='lanterns') return {id:'lanterns',title:'Lanterns'}
  if(item.id==='rally') return {id:'rally',title:'Rally'}
  if(typeof item.launch!=='string'||!item.launch||item.launch.length>2048||
     UNSAFE_LAUNCH_CHARS_RE.test(item.launch)||item.launch.startsWith('//')||EXPLICIT_CREDS_RE.test(item.launch)) return null
  const isWebPublished=(typeof item.namespace==='string'&&item.namespace!==''&&item.namespace!=='id')||item.origin==='web'
  if(item.launch.startsWith('/')) {
    const rawPath=item.launch.split(/[?#]/,1)[0]
    if(rawPath.includes('..')) return null
    let decodedRaw=rawPath
    for(let pass=0;pass<2;pass++) {
      let next
      try { next=decodeURIComponent(decodedRaw) } catch { return null }
      if(next.includes('..')||UNSAFE_LAUNCH_CHARS_RE.test(next)||next.includes('//')) return null
      if(next===decodedRaw) break
      decodedRaw=next
    }
    let route
    try { route=new URL(item.launch,'https://example.invalid') } catch { return null }
    if(route.origin!=='https://example.invalid'||route.username||route.password) return null
    let decodedPath
    try { decodedPath=decodeURIComponent(route.pathname) } catch { return null }
    if(UNSAFE_LAUNCH_CHARS_RE.test(decodedPath)||decodedPath.includes('..')) return null
    if(!SAME_ORIGIN_CURATION_RE.test(route.pathname)) return null
    // All four races share a single page. Missing, duplicate or mismatched
    // game selectors would silently load the default course instead.
    if(raceIds.includes(item.id)||route.pathname.startsWith('/try/live/races/')) {
      const selected=route.searchParams.getAll('game')
      if(!raceIds.includes(item.id)||!/^\/try\/live\/races\/(?:index\.html)?$/.test(route.pathname)||
        selected.length!==1||selected[0]!==item.id) return null
    }
    if(route.pathname.startsWith('/try/player/')) {
      const apps=route.searchParams.getAll('app')
      if(apps.length!==1||apps[0]!==item.id) return null
    }
  } else if(isWebPublished&&/^https:\/\//i.test(item.launch)) {
    let route
    try { route=new URL(item.launch) } catch { return null }
    if(route.protocol!=='https:'||route.username||route.password||!route.hostname) return null
  } else {
    return null
  }
  const name=typeof item.title==='string' ? item.title.replace(/[<>\x00-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]/g,'').trim().slice(0,80) : ''
  return {
    id:item.id,
    title:name||item.id,
    launch:item.launch,
    ...(typeof item.namespace==='string'&&item.namespace&&item.namespace!=='id'?{namespace:item.namespace}:{}),
    ...(item.origin==='web'?{origin:'web'}:{}),
  }
}

function normalizeCustomLayout(customLayout) {
  if(!Array.isArray(customLayout)||!customLayout.length) return null
  const slots=new Array(24).fill(null)
  let any=false
  if(typeof customLayout[0]==='object'&&customLayout[0]!==null&&Object.hasOwn(customLayout[0],'slot')) {
    for(const entry of customLayout) {
      if(!entry||!Number.isInteger(entry.slot)||entry.slot<0||entry.slot>=24) continue
      const id=typeof entry.id==='string'?entry.id:typeof entry.gameId==='string'?entry.gameId:null
      if(valid(id)) { slots[entry.slot]=id; any=true }
    }
  } else {
    for(let i=0;i<Math.min(24,customLayout.length);i++) {
      const id=customLayout[i]
      if(valid(id)) { slots[i]=id; any=true }
    }
  }
  return any?slots:null
}

// Keep the opening bank in place. Allow up to three editorial picks, then
// order the other games by recent audience and fall back to the default list.
// When an admin customLayout is set, pin specified slots (0..23) first and
// backfill remaining slots without duplicates.
export function selectGames(catalog,order,featured=[],customLayout=null) {
  const available=new Map()
  const rawById=new Map()
  for(const raw of catalog) {
    const game=cabinetGame(raw)
    if(game&&!available.has(game.id)) {
      available.set(game.id,game)
      rawById.set(game.id,raw)
    }
  }
  const pinnedSlots=normalizeCustomLayout(customLayout)
  if(pinnedSlots) {
    const result=new Array(24).fill(null)
    for(let i=0;i<24;i++) {
      const id=pinnedSlots[i]
      if(id&&available.has(id)) {
        result[i]=available.get(id)
        available.delete(id)
        rawById.delete(id)
      }
    }
    const fill=[]
    const useFill=id=>{
      if(!available.has(id)) return
      fill.push(available.get(id))
      available.delete(id)
      rawById.delete(id)
    }
    for(const id of core) useFill(id)
    if(Array.isArray(order)&&order.length) {
      const picks=[...new Set(featured)].filter(id=>available.has(id)).sort((a,b)=>
        richnessScore(rawById.get(b)).total-richnessScore(rawById.get(a)).total||byId(a,b))
      for(const id of picks.slice(0,3)) useFill(id)
      for(const id of order.slice(0,shortlist)) if(valid(id)) useFill(id)
    }
    for(const id of favorites) useFill(id)
    for(const id of available.keys()) useFill(id)
    let fi=0
    for(let i=0;i<24;i++) {
      if(!result[i]&&fi<fill.length) result[i]=fill[fi++]
    }
    return result.filter(Boolean)
  }
  const chosen=[]
  function use(id) {
    if(chosen.length>=24||!available.has(id)) return
    chosen.push(available.get(id))
    available.delete(id)
    rawById.delete(id)
  }
  for(const id of core) use(id)
  if(Array.isArray(order)&&order.length) {
    const picks=[...new Set(featured)].filter(id=>available.has(id)).sort((a,b)=>
      richnessScore(rawById.get(b)).total-richnessScore(rawById.get(a)).total||byId(a,b))
    for(const id of picks.slice(0,3)) use(id)
    for(const id of order.slice(0,shortlist)) if(valid(id)) use(id)
  }
  for(const id of favorites) use(id)
  const hasEnriched=[...rawById.values()].some(g=>g?.qualityScore!==undefined||g?.qualityTier==='featured'||g?.qualityTier==='arcade'||g?.hasReplayOverlay||g?.hasProgression||g?.graphIntegrated)
  if((Array.isArray(order)&&order.length)||hasEnriched) {
    const remaining=[...available.entries()].map(([id,game],idx)=>({
      id,
      idx,
      score:richnessScore({...rawById.get(id),...game}).total,
    }))
    remaining.sort((a,b)=>b.score-a.score||a.idx-b.idx)
    for(const item of remaining) {
      if(chosen.length>=24) break
      use(item.id)
    }
  } else {
    for(const id of available.keys()) {
      if(chosen.length>=24) break
      use(id)
    }
  }
  return chosen
}

// Call at boot and on the existing pose cadence. World watches are scoped to
// modal panels, whereas cabinet selection must survive every panel close.
const sameOrder=(a,b)=>{
  if(Object.is(a,b)) return true
  if(!Array.isArray(a)||!Array.isArray(b)||a.length!==b.length) return false
  for(let i=0;i<a.length;i++) if(!Object.is(a[i],b[i])) return false
  return true
}
export function arcadeRefresh(api,featured) {
  const cabinets=api.objects.filter(o=>o.kind==='cabinet')
  let last,lastLayout,initialized=false
  return ()=>{
    const order=api.read(lineupKey,null)
    const rawLayout=typeof api.readArcadeLayout==='function'?api.readArcadeLayout():(api.arcadeLayout??null)
    const customLayout=normalizeCustomLayout(rawLayout)
    if(initialized&&sameOrder(order,last)&&sameOrder(customLayout,lastLayout)) return false
    const games=selectGames(api.catalog,order,featured,customLayout)
    if(!games.length) return false
    for(const o of cabinets) {
      o.game=games[o.slot%games.length]
      o.label=api.skin?.labels?.cabinet||o.game.title
    }
    last=Array.isArray(order)?[...order]:order
    lastLayout=Array.isArray(customLayout)?[...customLayout]:customLayout
    initialized=true
    return true
  }
}
