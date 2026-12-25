import {renderMusicJukebox} from './music-jukebox.mjs'

// The patch counter stores cosmetic choices and visit stamps per device profile.
// Recipes are collectable colorways. No trade, currency or ranking is involved.
const key='wardrobe.v1'
const rooms=['Reception','Bar','Atrium','Arcade','Hall','Den','Backroom','Warehouse']
const recipes=[
  {id:'bell',name:'First round',needs:['Reception','Bar'],icon:['00100','01110','01110','11111','00100']},
  {id:'leaf',name:'Garden club',needs:['Atrium','Den','Bar'],icon:['00011','01111','11101','11000','10000']},
  {id:'bolt',name:'High score',needs:['Arcade','Hall','Den'],icon:['00111','01110','11111','00110','01100']},
  {id:'moon',name:'After hours',needs:['Backroom','Warehouse'],icon:['01110','11000','11000','11101','01110']},
  {id:'star',name:'House regular',needs:rooms,icon:['00100','11111','01110','01010','10001']},
]
const plain=[
  ['Tangerine','#ff8059'],['Sky','#58c6f7'],['Lilac','#ad96ff'],['Mint','#74f3c5'],
  ['Amber','#ffc456'],['Rose','#f588cf'],['Pistachio','#97ce64']
]
const packs=[
  {
    id:'house',name:'House lights',mood:'Walnut booths, cherry soda and warm brass.',
    palette:{},labels:{},neon:['#78f0bd','#ff8194','#ffcf63','#9d9aff','#72ddeb','#fb98e6'],
    drinks:['Seltzer','Amber ale','Moonlit punch'],
    dyes:['#ffca57','#48d88f','#ea73ff','#91abff','#ff8888'],
    threads:['Brass','Clover','Orchid','Twilight','Coral']
  },{
    id:'frost',name:'Winter glass',mood:'Ice blue counters, spruce trim and a glockenspiel refrain.',
    palette:{wood:'#345375',maple:'#497998',honey:'#90effe',wine:'#336182',plum:'#43498a',teal:'#127579',
      mint:'#8ff8db',gold:'#ffdd93',peach:'#ff96ab',violet:'#b8b8ff',metal:'#a6cddd',stone:'#445570'},
    neon:['#9ff8fc','#abd2ff','#c6aeff','#fff3a0','#8effc5','#ffa2b9'],
    labels:{shop:'Snow stitch',music:'Ice bells',bar:'Frost bar',jukebox:'Winter radio',desk:'Snow lodge'},
    drinks:['Spruce fizz','Snowcap lager','Northern lights'],
    cues:{click:[784,1046],gate:[523,784],glass:[1318,1760],goal:[784,988,1175,1568]},
    records:[
      {name:'Ice lanterns',notes:'5..8.6.5.32..1..',bass:'1.......4...5...',beat:88},
      {name:'Last tram',notes:'1.35.8.6.53.23.5',bass:'1...6...4...5...',beat:112},
      {name:'Snowfall',notes:'8...5.3...2.1...',bass:'1.......6.......',beat:68},
      {name:'Ice race',notes:'8.6858.59.8576.5',bass:'1.1.6.6.4.4.5.5.',beat:130},
    ],
    dyes:['#ffe397','#80e6d0','#33c2ff','#c4b2ff','#edf7ff'],
    threads:['Candle','Spruce','Glacier','Polar sky','Snow']
  },{
    id:'parade',name:'Lantern parade',mood:'Plum, persimmon and a syncopated night market.',
    palette:{wood:'#713146',maple:'#d35040',honey:'#ffb63b',wine:'#9d215b',plum:'#6e315d',teal:'#2e7473',
      mint:'#92e9bc',gold:'#ffde72',peach:'#ff704a',violet:'#e676ad',metal:'#bb8681',stone:'#563d5c'},
    neon:['#ffb946','#ff8b53','#ff779b','#b593ff','#ffdba5','#64e4bb'],
    labels:{shop:'Silk stall',music:'Market stage',bar:'Lantern bar',jukebox:'Parade band',desk:'Welcome tent'},
    drinks:['Ginger soda','Peach ale','Midnight spark'],
    cues:{click:[440,659],gate:[330,494,659],glass:[880,1319],goal:[392,494,587,784]},
    records:[
      {name:'Paper kites',notes:'1.3.55.8.6..53.2',bass:'1..14..45..56..6',beat:109},
      {name:'Long shadows',notes:'6.8.96.5.358.6.5',bass:'6...6...4...5...',beat:117},
      {name:'Peach tea',notes:'1.5..3.5.6..8...',bass:'1.......4.......',beat:79},
      {name:'Sky parade',notes:'85.8.68.95.9.79.',bass:'1.5.4.5.6.5.4.5.',beat:145},
    ],
    dyes:['#ff943b','#74e384','#ff446b','#b179ff','#ffe461'],
    threads:['Persimmon','Jade','Firework','Plum','Sunbeam']
  }
]
const designs=packs.flatMap(pack=>recipes.map((r,i)=>({
  ...r,code:pack.id+'.'+r.id,pack:pack.id,color:pack.dyes[i],thread:pack.threads[i]
})))
const byColor=new Map(designs.map(d=>[d.color,d]))
const known=(list,value)=>list.find(o=>o.id===value)
const array=v=>Array.isArray(v)?v:[]
function state(api) {
  const data=api.local(key,{})||{}
  const stamps=rooms.filter(r=>array(data.stamps).includes(r))
  return {
    theme:known(packs,data.theme)?.id??'house',
    stamps,
    sewn:designs.filter(d=>array(data.sewn).includes(d.code) && d.needs.every(r=>stamps.includes(r))).map(d=>d.code)
  }
}
function persist(api,next) {
  api.save(key,next)
  return JSON.stringify(state(api))===JSON.stringify(next)
}
const THEME_ID_MAP=Object.freeze({house:'default',frost:'winter_festival',parade:'spring_parade'})
const SFX_KEY_MAP=Object.freeze({poolHit:'pool',chessMove:'chess',drink:'glass'})
const clampTempo=bpm=>Number.isFinite(bpm)?Math.max(50,Math.min(180,Math.round(bpm))):112
function adaptOverrides(marks,themeId){
  const preset=marks?.THEME_PRESETS?.[themeId]
  if(!preset)return {}
  const active=marks.getActiveTheme?.()?.themeId===themeId?marks.getActiveTheme():preset
  const sfxOverrides={}
  for(const [k,v] of Object.entries(active.sfxOverrides??{})){
    sfxOverrides[SFX_KEY_MAP[k]??k]=v
  }
  const audioStems={}
  for(const [k,v] of Object.entries(active.audioStems??{})){
    audioStems[k]={...v,tempoBpm:clampTempo(v.tempoBpm)}
  }
  return {
    tilesheetOverrides:active.tilesheetOverrides??{},
    spriteOverrides:active.spriteOverrides??{},
    audioStems,
    sfxOverrides,
    itemNames:active.itemNames??{},
    skyboxTint:active.skyboxTint??{},
    uiChrome:active.uiChrome??{},
  }
}
export function skin(api,themeOverride='') {
  const override=typeof themeOverride==='string'?themeOverride.trim():''
  const basePack=known(packs,override)??known(packs,state(api).theme)??packs[0]
  const pack=structuredClone(basePack)
  const presetIds=new Set(['default','winter_festival','spring_parade','harvest_moon','arcade_anniversary'])
  const themeId=THEME_ID_MAP[override]??(presetIds.has(override)?override:(THEME_ID_MAP[pack.id]??'default'))
  return {...pack,themeId,overrides:adaptOverrides(api?.marks,themeId)}
}
export function visit(api,room) {
  if(!rooms.includes(room)) return false
  const before=state(api)
  if(before.stamps.includes(room)) return false
  const stamps=rooms.filter(r=>r===room || before.stamps.includes(r))
  if(!persist(api,{...before,stamps})) return false
  const earned=recipes.filter(r=>r.needs.includes(room)&&r.needs.every(k=>stamps.includes(k)))
  api.log?.('input',{action:'stamp',room})
  if(earned.length) {
    api.say?.(earned.map(r=>r.name).join(' · ')+' · Pattern ready')
    api.sound?.('glass')
  }
  return true
}
export function tailor(api,action,id) {
  const s=state(api)
  if(action==='theme') {
    if(!known(packs,id)||s.theme===id||!persist(api,{...s,theme:id}))return false
    api.log?.('settings',{key:'festival',value:id})
    api.marks?.setActiveTheme?.(THEME_ID_MAP[id]??'default')
    const activeOverride=api.read?.('adminFlags',null)?.themeOverride||''
    api.applySkin?.(skin(api,activeOverride))
    return true
  }
  if(action==='sew') {
    const d=designs.find(v=>v.code===id && v.pack===s.theme)
    if(!d || !d.needs.every(r=>s.stamps.includes(r)) || s.sewn.includes(id))return false
    const sewn=designs.filter(v=>v===d||s.sewn.includes(v.code)).map(v=>v.code)
    if(!persist(api,{...s,sewn}))return false
    api.log?.('input',{action:'stitch',pattern:id})
    api.sound?.('glass')
    return true
  }
  if(action==='wear') {
    const d=byColor.get(id)
    if(!(d?s.sewn.includes(d.code):plain.some(([,color])=>color===id)))return false
    api.save('color',id)
    if(api.local('color',null)!==id)return false
    api.player.color=id
    api.pose?.()
    api.log?.('settings',{key:'jacket',value:id})
    return true
  }
  return false
}

// Each jacket colorway carries a pin in the shared renderer. This visual cue
// is cosmetic and never proves ownership to another player.
export function stitch(c,color) {
  const d=byColor.get(color)
  if(!d)return false
  c.fillStyle='#221933'
  c.fillRect(1,-16,7,7)
  c.fillStyle='#fff6bc'
  d.icon.forEach((line,y)=>{
    for(let x=0;x<5;x++)if(line[x]==='1')c.fillRect(x+2,y-15,1,1)
  })
  return true
}
function el(root,tag,text='') {
  const node=document.createElement(tag)
  node.textContent=text
  root.append(node)
  return node
}
function chip(parent,color) {
  const swatch=el(parent,'span')
  swatch.style.cssText='display:inline-block;vertical-align:middle;width:1em;height:1em;margin-right:6px;border-radius:50%;background:'+color
  swatch.setAttribute('aria-hidden','true')
  parent.prepend(swatch)
}
export function wardrobe(api) {
  const root=api.panel('Patch counter')
  const live=el(root,'div')
  live.setAttribute('role','status')
  live.style.color='#adffdb'
  const body=el(root,'div')
  function render(focus) {
    body.replaceChildren()
    const s=state(api), selected=known(packs,s.theme)
    const buttons=new Map()
    const grid=title=>{
      el(body,'h3',title)
      const row=el(body,'div')
      row.style.cssText='display:grid;grid-template-columns:repeat(auto-fit,minmax(min(130px,100%),1fr));gap:8px'
      return row
    }
    function option(row,caption,action,id,pressed=false) {
      const btn=el(row,'button',caption)
      btn.type='button'
      btn.style.cssText='text-align:left;line-height:1.35;min-height:48px;padding:8px'
      const token=action+'-'+id
      buttons.set(token,btn)
      if(action!=='sew'){
        btn.setAttribute('aria-pressed',String(pressed))
        if(pressed) {
          btn.style.borderColor='#8fffd2'
          el(btn,'small',action==='wear'?'✓ Wearing':'✓ Current')
        }
      }
      btn.onclick=()=>{
        if(pressed)return
        if(!tailor(api,action,id)){live.textContent='Could not update local wardrobe cache.';return}
        live.textContent=action==='sew'?'Sewn and ready to wear.':action==='wear'?'Jacket changed.':'Festival selected.'
        render(action==='sew'?'wear-'+designs.find(d=>d.code===id).color:token)
      }
      return btn
    }
    const row=grid('Jackets')
    function garment(name,color) {
      const btn=option(row,name,'wear',color,api.player.color===color)
      chip(btn,color)
    }
    plain.forEach(([name,color])=>garment(name,color))
    for(const d of designs)if(s.sewn.includes(d.code))garment(d.thread+' · '+d.name,d.color)
    const available=designs.filter(d=>d.pack===s.theme)
    const bench=grid(selected.name+' · Sewing table')
    for(const d of available) {
      const missing=d.needs.filter(r=>!s.stamps.includes(r))
      const done=s.sewn.includes(d.code)
      const btn=option(bench,(done?'✓ ':missing.length?'':'Sew ')+d.name,'sew',d.code)
      btn.disabled=done || missing.length>0
      chip(btn,d.color)
      const desc=el(btn,'small',d.thread+' · '+(done?'Sewn':missing.length?'Visit '+missing.map(r=>rooms.indexOf(r)>=6?'?':r).join(' + '):'Ready'))
      desc.style.color='#f4dfc8'
    }
    el(body,'p',s.stamps.length+' stamps · '+s.stamps.join(' · '))
    el(body,'small','Stamps and jackets are cached locally. Stitch as many patterns as you unlock. Your jacket is visible to others.')
    const looks=grid('Festival looks')
    for(const pack of packs) {
      const btn=option(looks,pack.name,'theme',pack.id,pack.id===s.theme)
      el(btn,'small',pack.mood)
      const swatches=el(btn,'span')
      swatches.style.display='block'
      for(const color of pack.neon.slice(0,4))chip(swatches,color)
    }
    el(body,'small','Festival looks update immediately without reloading. Stamps and sewn jackets carry over.')
    if(api.shop&&api.online?.()){
      const trade=grid('South Bar Shop · Trade & Receipts')
      const note=el(trade,'small','Official festival patterns and two-party atomic swaps are verified by the server.')
      const loadBtn=el(trade,'button','View catalog & inventory')
      loadBtn.type='button'
      loadBtn.onclick=async()=>{
        const cat=await api.shop({op:'catalog'})
        if(cat.error){note.textContent=cat.error;return}
        const patterns=(cat.patterns??[]).map(p=>p.title).join(' · ')
        const parts=[patterns?'Patterns: '+patterns:'No official patterns active.']
        const inv=await api.shop({op:'inventory'})
        if(!inv.error){
          const items=(inv.items??[]).map(i=>i.itemId+'×'+i.qty).join(', ')
          parts.push('Inventory: '+(items||'empty'))
          if((inv.offers??[]).length)parts.push('Open offers: '+inv.offers.length)
        }
        note.textContent=parts.join(' | ')
      }
      const rcpInput=el(trade,'input')
      rcpInput.placeholder='rcp-… receipt ID'
      rcpInput.setAttribute('aria-label','Receipt ID')
      const verifyBtn=el(trade,'button','Verify receipt')
      verifyBtn.type='button'
      verifyBtn.onclick=async()=>{
        const res=await api.shop({op:'verify_receipt',receiptId:rcpInput.value.trim()})
        note.textContent=res.error||(res.valid?'Receipt verified ('+res.receipt.kind+').':'Receipt invalid.')
      }
    }
    const musicRow=grid('Garden Music & Jukebox')
    const musicBtn=el(musicRow,'button','Open plant melody editor')
    musicBtn.type='button'
    musicBtn.onclick=()=>renderMusicJukebox(api)
    el(musicRow,'small','Compose a 16-step melody, sign it with your Iroh ID, and upload from inventory to the jukebox.')
    buttons.get(focus)?.focus()
  }
  render()
}

export function knownThemes() {
  return packs.map(p=>p.id)
}

export function knownRecipes() {
  return recipes.map(r=>({id:r.id,name:r.name,needs:[...r.needs]}))
}

export function progress(api) {
  const s=state(api)
  return {
    theme:s.theme,
    stamps:[...s.stamps],
    totalRooms:rooms.length,
    sewnCount:s.sewn.length,
    readyToSew:designs
      .filter(d=>d.pack===s.theme && !s.sewn.includes(d.code) && d.needs.every(r=>s.stamps.includes(r)))
      .map(d=>d.code)
  }
}
