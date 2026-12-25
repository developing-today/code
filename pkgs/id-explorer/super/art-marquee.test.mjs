import {readdirSync,readFileSync} from 'node:fs'
import {join} from 'node:path'
import {fileURLToPath} from 'node:url'
import test from 'node:test'
import assert from 'node:assert/strict'
import {art,drawGenreScreen,resolveCabinetMotif,wrapCabinetLabel} from './art.mjs'

const appsDir=fileURLToPath(new URL('../../id/apps',import.meta.url))
const hasLoneSurrogate=s=>/[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/.test(s)

function loadAllAppTitles(){
  const titles=[]
  for(const entry of readdirSync(appsDir,{withFileTypes:true})){
    if(!entry.isDirectory())continue
    const tomlPath=join(appsDir,entry.name,'app.toml')
    let text=''
    try{text=readFileSync(tomlPath,'utf8')}catch{continue}
    const appBlock=/\[app\]([\s\S]*?)(?:\n\[|$)/.exec(text)?.[1]??text
    const match=/^\s*(?:title|name)\s*=\s*"((?:[^"\\]|\\.)*)"/m.exec(appBlock)
    if(match)titles.push({id:entry.name,title:match[1].replace(/\\"/g,'"').replace(/\\\\/g,'\\')})
  }
  return titles
}

function recordCabinet(draw){
  let depth=0
  const labels=[],rects=[]
  const c=new Proxy({
    save(){depth++},
    restore(){assert.ok(--depth>=0)},
    createRadialGradient(){return {addColorStop(){}}},
    fillRect(x,y,w,h){rects.push({x,y,w,h,fill:this.fillStyle})},
    fillText(text,x,y,maxW){labels.push({text,x,y,maxW,font:this.font,fill:this.fillStyle})},
  },{get:(o,k)=>k in o?o[k]:(()=>{})})
  draw(c)
  assert.equal(depth,0)
  return {labels,rects}
}

test('wrapCabinetLabel PBT oracle • all ~375 catalog app titles + edge cases satisfy 2-line, non-empty, surrogate-safe, word-boundary invariants',()=>{
  const apps=loadAllAppTitles()
  assert.ok(apps.length>=300,`expected >=300 Roc apps in catalog, found ${apps.length}`)

  for(const {id,title} of apps){
    const lines=wrapCabinetLabel(title.toUpperCase(),11)
    assert.ok(Array.isArray(lines)&&lines.length>=1&&lines.length<=2,`${id}: expected 1..2 lines, got ${JSON.stringify(lines)}`)
    for(const line of lines){
      assert.ok(line.trim().length>0,`${id}: empty line in ${JSON.stringify(lines)}`)
      assert.ok(Array.from(line).length<=11,`${id}: line too long (${Array.from(line).length}): ${JSON.stringify(line)}`)
      assert.equal(hasLoneSurrogate(line),false,`${id}: broken surrogate pair in ${JSON.stringify(line)}`)
    }
    const words=title.toUpperCase().trim().split(/\s+/)
    // First word <= 11 chars must appear completely intact on line 1 (never sliced to 10 chars).
    if(Array.from(words[0]).length<=11){
      assert.ok(lines[0].startsWith(words[0]),`${id}: first word ${JSON.stringify(words[0])} broken in ${JSON.stringify(lines)}`)
    }
    // Every 2-word title where each word fits on its own line must show BOTH full words with zero ellipsis!
    if(words.length===2&&Array.from(words[0]).length<=11&&Array.from(words[1]).length<=11){
      const joined=lines.join(' ')
      assert.equal(joined,words.join(' '),`${id}: expected full 2-word title, got ${JSON.stringify(lines)}`)
      assert.equal(joined.includes('…'),false,`${id}: unexpected ellipsis in ${JSON.stringify(lines)}`)
    }
  }

  // Edge cases: empty, whitespace, null, undefined, emoji, hyphenated, long unhyphenated, invalid cap.
  for(const empty of ['', '   ', null, undefined]){
    assert.deepEqual(wrapCabinetLabel(empty,11),['ARCADE'])
  }
  const emoji=wrapCabinetLabel('🚀 Space Dash',11)
  assert.deepEqual(emoji,['🚀 Space','Dash'])
  assert.ok(emoji.every(l=>!hasLoneSurrogate(l)))
  const manyEmoji=wrapCabinetLabel('🚀🚀🚀🚀🚀🚀🚀🚀🚀🚀🚀🚀',11)
  assert.equal(manyEmoji.length,1)
  assert.equal(Array.from(manyEmoji[0]).length,11)
  assert.ok(manyEmoji[0].endsWith('…'))
  assert.equal(hasLoneSurrogate(manyEmoji[0]),false)
  assert.deepEqual(wrapCabinetLabel('ROCK-PAPER-SCISSORS',11),['ROCK-PAPER-','SCISSORS'])
  assert.deepEqual(wrapCabinetLabel('SNOWBALL-VS-AVALANCHE',11),['SNOWBALL-','VS-…'])
  const longWord=wrapCabinetLabel('RECOMMENDATIONS',11)
  assert.deepEqual(longWord,['RECOMMENDA…'])
  assert.equal(Array.from(longWord[0]).length,11)
  // Degenerate caps clamp safely to >=4.
  assert.equal(wrapCabinetLabel('CRANK CASTLE',0).length,2)
  assert.equal(wrapCabinetLabel('CRANK CASTLE',NaN).join(' '),'CRANK CASTLE')
})

test('wrapCabinetLabel regression oracle • empty fallbacks respect effCap and grapheme clusters never split mid-sequence',()=>{
  const seg=new Intl.Segmenter(undefined,{granularity:'grapheme'})
  const gSplit=s=>Array.from(seg.segment(s),x=>x.segment)
  const gLen=s=>gSplit(s).length
  const caps=[0,-1,1,2,3,4,5,6,11]
  for(const empty of ['', '   \t\n  ', null, undefined]){
    for(const rawCap of caps){
      const effCap=Math.max(4,Math.floor(rawCap))
      const lines=wrapCabinetLabel(empty,rawCap)
      assert.equal(lines.length,1,`empty=${JSON.stringify(empty)} cap=${rawCap}`)
      assert.ok(gLen(lines[0])<=effCap,`fallback ${JSON.stringify(lines[0])} exceeds effCap=${effCap}`)
      assert.equal(hasLoneSurrogate(lines[0]),false)
      const expected=effCap===4?'ARC…':effCap===5?'ARCA…':'ARCADE'
      assert.equal(lines[0],expected,`empty=${JSON.stringify(empty)} cap=${rawCap}`)
    }
  }
  const family='👨‍👩‍👧‍👦'
  // 3 ZWJ family emojis are 3 graphemes (<= 4), so all 3 stay intact without truncation.
  assert.deepEqual(wrapCabinetLabel(family.repeat(3),4),[family.repeat(3)])
  // 6 ZWJ family emojis truncate to 3 whole families + ellipsis without splitting U+200D.
  const famTrunc=wrapCabinetLabel(family.repeat(6),4)
  assert.deepEqual(famTrunc,[family.repeat(3)+'…'])
  assert.equal(gLen(famTrunc[0]),4)
  assert.deepEqual(gSplit(famTrunc[0]),[family,family,family,'…'])
  assert.equal(famTrunc[0].endsWith('\u200D…'),false)
  // Skin-tone modifiers stay attached to their base emoji.
  const wave='👋🏽'
  const waveTrunc=wrapCabinetLabel(wave.repeat(5),4)
  assert.deepEqual(waveTrunc,[wave.repeat(3)+'…'])
  assert.equal(gLen(waveTrunc[0]),4)
  assert.deepEqual(gSplit(waveTrunc[0]),[wave,wave,wave,'…'])
  // Combining marks stay attached to their base character (e + U+0301).
  const eAcute='e\u0301'
  const markTrunc=wrapCabinetLabel(eAcute.repeat(6),4)
  assert.deepEqual(markTrunc,[eAcute.repeat(3)+'…'])
  assert.equal(gLen(markTrunc[0]),4)
  assert.deepEqual(gSplit(markTrunc[0]),[eAcute,eAcute,eAcute,'…'])
  assert.deepEqual(wrapCabinetLabel(`caf${eAcute} bar`,4),[`caf${eAcute}`,'bar'])
  // Line-2 ellipsis truncation preserves full grapheme clusters.
  const twoLine=wrapCabinetLabel(`${family.repeat(2)} ${eAcute.repeat(4)} extra`,4)
  assert.deepEqual(twoLine,[family.repeat(2),eAcute.repeat(3)+'…'])
  assert.ok(twoLine.every(l=>gLen(l)<=4&&!hasLoneSurrogate(l)))
  // Regional indicator flag pairs stay intact.
  const flags=['🇺🇸','🇯🇵','🇬🇧','🇩🇪','🇫🇷']
  const flagTrunc=wrapCabinetLabel(flags.join(''),4)
  assert.deepEqual(flagTrunc,[flags.slice(0,3).join('')+'…'])
  assert.equal(gLen(flagTrunc[0]),4)
})

test('cabinet marquee oracle • long titles render static whole-word 2-line plates, crisp LIVE separation, and optional hovered pill',t=>{
  let now=1000
  t.mock.method(Date,'now',()=>now)
  const {cabinet}=art({player:{id:'me',game:'crank-castle'},people:()=>[],online:()=>true})
  const cases=[
    ['crank-castle','Crank Castle',['CRANK','CASTLE']],
    ['connect-four','Connect Four',['CONNECT','FOUR']],
    ['burrow-bell','Burrow Bell',['BURROW BELL']],
    ['aurora-reach','Aurora Reach',['AURORA','REACH']],
    ['coffee-brew-ratio','Coffee Brew Ratio',['COFFEE BREW','RATIO']],
    ['pwm-frequency','PWM Calculator',['PWM','CALCULATOR']],
  ]
  for(const [id,title,expected] of cases){
    const first=recordCabinet(c=>cabinet(c,{x:0,y:0,game:{id,title},facing:'south'}))
    now+=330*7 // Advance across old scrolling marquee ticks.
    const later=recordCabinet(c=>cabinet(c,{x:0,y:0,game:{id,title},facing:'south'}))
    const marqueeFirst=first.labels.filter(l=>l.text!=='LIVE').map(l=>l.text)
    const marqueeLater=later.labels.filter(l=>l.text!=='LIVE').map(l=>l.text)
    assert.deepEqual(marqueeFirst,expected,`${id} marquee must show full words`)
    assert.deepEqual(marqueeLater,expected,`${id} marquee must not scroll mid-word`)
    // Inner cream backing ensures high contrast even under dark custom neon skins.
    assert.ok(first.rects.some(r=>r.fill==='#fff6e3'&&r.w>=56&&r.h>=15),'expected high-contrast cream marquee glass')
    if(id==='crank-castle'){
      const live=first.labels.find(l=>l.text==='LIVE')
      assert.ok(live,'expected LIVE badge on active game')
      assert.ok(live.y<-77,'LIVE badge must sit above marquee outer top bezel (-77)')
    }
  }
  // Hovered/nearest cabinet shows enlarged full-title contrast pill without altering signature.
  const hovered=recordCabinet(c=>cabinet(c,{x:0,y:0,game:{id:'pwm-frequency',title:'PWM Frequency & Duty Calculator'},facing:'south',nearest:true}))
  assert.ok(hovered.labels.some(l=>l.text==='PWM Frequency & Duty Calculator'&&l.y<-88))
})

test('genre screen motif oracle • utility/form/cli/racing/shooter/simulation render distinct miniature screens',()=>{
  assert.equal(resolveCabinetMotif({id:'coffee-brew-ratio',title:'Coffee Brew Ratio',primaryGenre:'utility',surface:'semantic'}),'form')
  assert.equal(resolveCabinetMotif({id:'regex-glob-test',title:'Regex Glob Test',primaryGenre:'utility',surface:'text'}),'cli')
  assert.equal(resolveCabinetMotif({id:'subnet-cidr',title:'Subnet CIDR',primaryGenre:'dev-tool',surface:'text'}),'cli')
  assert.equal(resolveCabinetMotif({id:'driftline',title:'Driftline',primaryGenre:'racing'}),'racing')
  assert.equal(resolveCabinetMotif({id:'space-invaders',title:'Space Invaders',primaryGenre:'shooter'}),'shooter')
  assert.equal(resolveCabinetMotif({id:'ant-colony-sim',title:'Ant Colony',primaryGenre:'simulation'}),'simulation')
  assert.equal(resolveCabinetMotif({id:'freecell',title:'FreeCell',primaryGenre:'card'}),'card')
  assert.equal(resolveCabinetMotif({id:'sokoban',title:'Sokoban',primaryGenre:'puzzle'}),'puzzle')

  const motifs=[
    'roguelike','board','card','dice','puzzle','racing','shooter','simulation',
    'cli','form','programming','mmorpg','social','music','platform','arcade',
  ]
  const signatures=new Map()
  for(const motif of motifs){
    const pixels=[]
    const r=(x,y,w,h,fill)=>pixels.push(`${x},${y},${w},${h},${fill}`)
    const c={fillStyle:'',fillRect(x,y,w,h){r(x,y,w,h,this.fillStyle)}}
    drawGenreScreen(c,motif,r,'#78f0bd','#ffcf63',4,17)
    assert.ok(pixels.length>=4,`${motif} must draw a multi-primitive motif`)
    const sig=pixels.join('|')
    assert.equal(signatures.has(sig),false,`motif ${motif} duplicates ${signatures.get(sig)}`)
    signatures.set(sig,motif)
  }
  // Form renders light input boxes (#eef2ff) and CLI renders dark phosphor screen (#09140e).
  const formPx=[]
  drawGenreScreen({},'form',(x,y,w,h,fill)=>formPx.push({x,y,w,h,fill}),'#78f0bd','#ffcf63',0,0)
  assert.ok(formPx.filter(p=>p.fill==='#eef2ff').length>=2,'form motif must render distinct input boxes')
  const cliPx=[]
  drawGenreScreen({},'cli',(x,y,w,h,fill)=>cliPx.push({x,y,w,h,fill}),'#78f0bd','#ffcf63',0,0)
  assert.ok(cliPx.some(p=>p.fill==='#09140e'),'cli motif must render dark terminal screen')
  assert.ok(cliPx.some(p=>p.fill==='#6ef7a2'),'cli motif must render phosphor green prompt/text')
})
