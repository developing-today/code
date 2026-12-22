// A game URL stays on the current Launchpad origin. Keep app, room and variant
// routing intact. Feedback retains the ordinary discussion UI.
export function cabinetURL(game,origin){
  let url
  try{url=new URL(game.launch,origin)}catch{return null}
  if(url.origin!==origin||url.protocol!==new URL(origin).protocol||url.username||url.password||!url.pathname.startsWith('/try/'))return null
  if(game.id!=='irc'&&/^\/try\/(player|live|reach|haven|realms|flight|tables|crew|signal)\//.test(url.pathname))
    url.searchParams.set('cabinet','1')
  return url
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
  }else if(surface==='screen'||surface==='html'||GUI_IDS.has(id)||GUI_LAUNCH.test(launch)){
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

export async function fetchCabinetScores(game,{fetchImpl=globalThis.fetch,local=null,limit=10}={}){
  const id=String(game?.id||'').trim()
  const cacheKey=id?'cabinet.scores.'+id:''
  const cached=cacheKey&&typeof local==='function'?local(cacheKey,null):null
  if(!id||typeof fetchImpl!=='function'){
    return {online:false,scores:cached?.scores??[],replays:cached?.replays??[],error:'Offline'}
  }
  const target=encodeURIComponent('id:app/'+id)
  const url=`/try/graph/api?feed=recent&target=${target}&verb=app.run.v1&limit=${Math.max(1,Math.min(25,Number(limit)||10))}`
  try{
    const res=await fetchImpl(url,{credentials:'omit'})
    if(!res||!res.ok)throw Error('HTTP '+(res?.status??0))
    const data=await res.json()
    const items=Array.isArray(data?.items)?data.items:Array.isArray(data?.rows)?data.rows:[]
    const scores=items.map(item=>({
      player:String(item?.actorName||item?.name||item?.actor||'Player').slice(0,32),
      score:Number.isFinite(Number(item?.score??item?.points))?Number(item.score??item.points):null,
      at:item?.at??item?.createdAt??null,
    }))
    const replays=items
      .filter(item=>item?.replay||item?.replayId||item?.blob||item?.objId)
      .map(item=>({
        id:String(item?.replayId||item?.id||item?.blob||item?.objId||'replay').slice(0,64),
        player:String(item?.actorName||item?.name||item?.actor||'Player').slice(0,32),
        at:item?.at??item?.createdAt??null,
      }))
    return {online:true,scores,replays,error:null}
  }catch(err){
    return {
      online:false,
      scores:cached?.scores??[],
      replays:cached?.replays??[],
      error:err?.message||'Offline',
    }
  }
}

const REPLAY_EXCLUDED_IDS=new Set([
  'pool','super-backroom-pool','backroom-pool','super-pool',
  'pool-table','backroom-pool-table','super-pool-table','super-backroom-pool-table',
])

export function isReplayCapable(game){
  if(!game||typeof game!=='object')return false
  const id=String(game.id||'').trim().toLowerCase()
  if(!id||REPLAY_EXCLUDED_IDS.has(id))return false
  if(game.leaderboardSupport?.excluded===true)return false
  return Boolean(
    game.hasReplayOverlay===true||
    game.verified===true||
    game.leaderboardSupport?.eligible===true||
    id==='rally'
  )
}

export function replayOverlayURL(game){
  if(!isReplayCapable(game))return null
  const id=String(game.id||'').trim()
  return '/try/player/replays/?app='+encodeURIComponent(id)+'&overlay=1'
}

export function cabinetView(api,dialog,frame,prefs,game=null){
  const activeGame=game??api?.currentGame??null
  const header=dialog.querySelector('header'),exit=header.querySelector('#exit')
  const expand=document.createElement('button')
  expand.type='button'
  const watchURL=replayOverlayURL(activeGame)
  let watchLink=null
  if(watchURL){
    watchLink=document.createElement('a')
    watchLink.href=watchURL
    watchLink.target='_blank'
    watchLink.rel='noopener noreferrer'
    watchLink.className='cabinet-watch-runs'
    watchLink.textContent='Watch all runs'
    watchLink.setAttribute('aria-label','Watch all runs for '+String(activeGame?.title||activeGame?.id||'this game'))
  }
  const scoresBtn=document.createElement('button')
  scoresBtn.type='button'
  scoresBtn.textContent='Scores'
  scoresBtn.setAttribute('aria-expanded','false')
  scoresBtn.setAttribute('aria-label','Toggle leaderboard and replays')
  let drawer=null,drawerTab='leaderboard',loaded=null
  const fullscreen=()=>document.fullscreenElement===document.documentElement
  const original=fullscreen()
  let disposed=false,owned=false
  function update(){
    expand.hidden=!document.fullscreenEnabled||!!(document.fullscreenElement&&!fullscreen())
    expand.textContent=fullscreen()?'Window':'Full screen'
    expand.setAttribute('aria-label',fullscreen()?'Exit full screen':'Enter full screen')
  }
  function leave(){
    if(owned&&fullscreen())document.exitFullscreen().catch(()=>{})
    owned=false
  }
  async function enter(){
    try{
      await document.documentElement.requestFullscreen()
      owned=!original
      if(disposed)leave()
    }catch{} // Browser denied the request. The viewport layout is independent.
    update()
  }
  function renderDrawer(){
    if(!drawer)return
    drawer.replaceChildren?.()
    const tabs=document.createElement('div')
    tabs.style.cssText='display:flex;gap:6px;margin-bottom:8px'
    for(const [id,label] of [['leaderboard','Leaderboard'],['replays','Replays']]){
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
      allRuns.target='_blank'
      allRuns.rel='noopener noreferrer'
      allRuns.className='cabinet-watch-runs cabinet-drawer-runs'
      allRuns.textContent='Watch all runs'
      tabs.append(allRuns)
    }
    drawer.append(tabs)
    const status=document.createElement('p')
    status.setAttribute('role','status')
    if(!loaded){
      status.textContent='Loading scores…'
      drawer.append(status)
      return
    }
    status.textContent=loaded.online?'Live feed':'Offline fallback'
    drawer.append(status)
    const list=drawerTab==='replays'?loaded.replays:loaded.scores
    if(!list.length){
      const empty=document.createElement('small')
      empty.textContent=drawerTab==='replays'?'No replays available yet.':'No scores recorded yet.'
      drawer.append(empty)
      return
    }
    for(const row of list){
      const item=document.createElement('div')
      item.style.cssText='display:flex;justify-content:space-between;gap:8px;padding:4px 0'
      item.textContent=drawerTab==='replays'
        ? `${row.player} · ${row.id}`
        : `${row.player}${row.score!==null?' · '+row.score:''}`
      drawer.append(item)
    }
  }
  scoresBtn.onclick=async()=>{
    if(drawer){
      drawer.remove()
      drawer=null
      scoresBtn.setAttribute('aria-expanded','false')
      return
    }
    drawer=document.createElement('aside')
    drawer.setAttribute('role','region')
    drawer.setAttribute('aria-label','Leaderboard and replays')
    drawer.style.cssText='position:relative;padding:10px;border-top:1px solid #403274;max-height:30dvh;overflow:auto;background:#141024;color:#f3e9d2'
    dialog.append(drawer)
    scoresBtn.setAttribute('aria-expanded','true')
    renderDrawer()
    if(!loaded){
      loaded=await fetchCabinetScores(activeGame,{local:api?.local})
      if(!disposed&&drawer)renderDrawer()
    }
  }
  expand.onclick=()=>{
    if(fullscreen())document.exitFullscreen().catch(()=>{})
    else enter()
  }
  if(frame){
    frame.addEventListener('load',()=>{
      if(disposed)return
      try{
        const win=frame.contentWindow
        win.addEventListener('keydown',e=>{
          if(!disposed&&e.key==='Escape'&&!e.defaultPrevented&&!e.isComposing&&!document.fullscreenElement){
            e.preventDefault();api.close()
          }
        })
        if(document.activeElement===exit||document.activeElement===dialog||document.activeElement===document.body)win.focus()
      }catch{} // The return control remains available even if a frame navigates.
    },{once:true})
  }
  dialog.classList.add('game-view')
  dialog.classList.toggle('framed',!!frame)
  if(watchLink)header.insertBefore(watchLink,exit)
  header.insertBefore(scoresBtn,exit)
  header.insertBefore(expand,exit)
  const oldLabel=exit.getAttribute('aria-label')
  exit.setAttribute('aria-label','Close game and return to hotel')
  document.addEventListener('fullscreenchange',update)
  update()
  api.onClose(()=>{
    disposed=true
    document.removeEventListener('fullscreenchange',update)
    watchLink?.remove()
    scoresBtn.remove()
    drawer?.remove()
    expand.remove()
    dialog.classList.remove('game-view','framed')
    exit.setAttribute('aria-label',oldLabel)
    leave()
  })
  if(prefs.fullScreen&&!document.fullscreenElement&&document.fullscreenEnabled&&navigator.userActivation?.isActive)enter()
}
