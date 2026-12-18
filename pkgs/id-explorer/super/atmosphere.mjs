// Super • Hotel time, environmental audio and free play
import { pitches } from './floor.mjs'

const clamp = (x, min=0, max=1) => Math.max(min, Math.min(max, x))
const distance = (p, q) => Math.hypot(p.x-q.x, p.y-q.y)
const inside = (p, o, r=0) => Math.abs(p.x-o.x)<o.w/2+r && Math.abs(p.y-o.y)<o.h/2+r
const tau = 2*Math.PI, tick = 1/120, radius = 9
const day = 86400000
const random = n => ((Math.imul(n ^ n>>>16, 2654435761) >>> 0) / 4294967296)

export function sky(ms) {
  const hour = ((ms/day - .25)%1+1)%1*24 // hotel clock UTC−6
  const sun = (hour-6)*Math.PI/12, forecast = Math.floor(ms/540000)
  const cloud = random(forecast), storm = cloud>.84
  return {
    night: hour<6 || hour>=19,
    sun, cloud, storm,
    light: clamp(.5+Math.sin(sun)*1.7)*(1-.55*cloud),
  }
}

export function strength(expiry, ms) {
  return Number.isFinite(expiry) ? clamp((expiry-ms)/120000) : 0
}

function collide(b, o) {
  if (b.z>(o.height??(o.kind==='rail'||o.kind==='gate'?28:100)) || !inside(b,o,radius)) return
  const dx = o.w/2+radius-Math.abs(b.x-o.x), dy = o.h/2+radius-Math.abs(b.y-o.y)
  const damp = o.kind==='net' ? .27 : .78
  if (dx<dy) {
    const s=Math.sign(b.x-o.x)||1
    b.x+=s*dx
    if(b.vx*s<0) b.vx*=-damp
  } else {
    const s=Math.sign(b.y-o.y)||1
    b.y+=s*dy
    if(b.vy*s<0) b.vy*=-damp
  }
}

// Keep collision work independent of distant furniture. Include rear and sides
// of the nets, never an invisible barrier on an unrailed touchline.
const dynamicKeys=['arcade','den','rails1','gate1w','gate1s','gate1e','rails2','gate2w','gate2s','gate2e']
function solidAtKick(o,mask) {
  if(!Number.isInteger(mask)||!dynamicKeys.includes(o.key)||o.kind==='button') return o.solid
  const closed=k=>(mask&(1<<dynamicKeys.indexOf(k)))!==0
  return closed(o.key) && (!o.gateKey || closed(o.gateKey))
}
function nearby(start, objects) {
  const solids=[]
  for(const o of objects) {
    if(!inside(start,o,1050)) continue
    if(o.kind==='net') {
      const field=pitches.find(p=>inside(o,p,55))
      if(!field) continue
      solids.push({...o,x:o.x+Math.sign(o.x-field.x)*o.w/2,w:4,height:58})
      for(const side of [-1,1]) solids.push({...o,y:o.y+side*o.h/2,h:4,height:58})
    } else if(solidAtKick(o,start.mask)) solids.push(o)
  }
  return solids
}

export function trajectory(start, objects) {
  const obstacles=nearby(start,objects)
  const frames=[{...start}]
  const b={...start}
  let goal=-1
  for(let i=1;i<=720;i++) {
    const previous=b.x
    b.x+=b.vx*tick
    b.y+=b.vy*tick
    b.z+=b.vz*tick
    b.vz-=860*tick
    if(b.z<=0) {
      b.z=0
      b.vz=b.vz< -45 ? -b.vz*.48 : 0
    }
    const drag=b.z>0?.996:.989
    b.vx*=drag
    b.vy*=drag
    for (const o of obstacles) collide(b,o)
    if(goal<0 && b.z<58) {
      for(const p of pitches) {
        if(Math.abs(previous-p.x)<p.w/2 && Math.abs(b.x-p.x)>=p.w/2 && Math.abs(b.y-p.y)<68-radius) goal=i
      }
    }
    frames.push({...b})
    if(!b.z && !b.vz && Math.hypot(b.vx,b.vy)<3) break
  }
  const last=frames.at(-1)
  last.vx=last.vy=last.vz=last.z=0
  return {frames,goal}
}

export function blocked(o, objects, people, room) {
  const target=o.key==='arcade'?'Arcade':o.key==='den'?'Den':null
  return people.some(p=> (target && room(p.x,p.y)===target) ||
    (o.kind==='button' ? objects.some(r=> (r.gateKey===o.key || (r.kind==='shutter' && r.key===o.key)) && inside(p,r,12)) : inside(p,o,12)))
}

const defaults = [
  {name:'Night ferry', notes:'1358.53.2469.642', bass:'1...4...2...5...', beat:96},
  {name:'Cherry soda', notes:'8.68.535.653243.', bass:'1.1.6.6.4.4.5.5.', beat:124},
  {name:'Green room', notes:'3.5..81.2.4.6.9.', bass:'1.......4.......', beat:72},
  {name:'Glass elevator', notes:'8.8.658.9.9.756.', bass:'1616414126265353', beat:138},
  {name:'Garden tape', notes:'1.3.5.8.6.5.3.2.', bass:'1.......5.......', beat:106},
]
const scale=[0,0,2,3,5,7,8,10,12,14]
const defaultCues={kick:[85,34],goal:[523,659,784],gate:[196,247],tube:[392,784],pool:[330,180],chess:[311,294],fridge:[135,85],glass:[1175,1568]}
const validTune=t=>typeof t==='string' && /^[.1-9]{16}$/.test(t)
function songbook(skin) {
  return defaults.map((record,i)=>{
    const alt=skin?.records?.[i]
    return (typeof alt?.name==='string' && validTune(alt.notes) && validTune(alt.bass) &&
      Number.isFinite(alt.beat) && alt.beat>=50 && alt.beat<=180) ? alt : record
  })
}

// Ray vs rectangle in normalized segment time, including parallel paths.
export function crosses(a,b,o) {
  let lo=0,hi=1
  for(const [k,r] of [['x',o.w/2],['y',o.h/2]]) {
    const d=b[k]-a[k],offset=o[k]-a[k]
    if(!d) {if(Math.abs(offset)>r) return false}
    else {
      const n=offset/d,span=r/Math.abs(d)
      lo=Math.max(lo,n-span)
      hi=Math.min(hi,n+span)
    }
  }
  return hi>=lo
}

function audio(api) {
  const records=songbook(api.skin)
  const cues={...defaultCues,...api.skin?.cues}
  let context, gain, muted=!!api.local('muted',false)
  const unlock=()=>{
    if(muted || !globalThis.AudioContext) return
    if(!context) {
      context=new AudioContext()
      gain=context.createGain()
      gain.gain.value=.6
      gain.connect(context.destination)
    }
    if(context.state==='suspended') context.resume().catch(()=>{})
  }
  if(typeof window!=='undefined') {
    window.addEventListener('pointerdown',unlock)
    window.addEventListener('keydown',unlock)
  }
  const voice=(hz,duration,volume,wave='sine',delay=0,slide=1)=>{
    if(!context || muted || context.state!=='running' || volume<.0006 || !Number.isFinite(hz) || hz<20 || hz>12000) return
    const t=context.currentTime+delay, osc=context.createOscillator(), env=context.createGain()
    osc.type=wave
    osc.frequency.setValueAtTime(hz,t)
    osc.frequency.exponentialRampToValueAtTime(hz*slide,t+duration)
    env.gain.setValueAtTime(.0001,t)
    env.gain.exponentialRampToValueAtTime(volume,t+.012)
    env.gain.exponentialRampToValueAtTime(.0001,t+duration)
    osc.connect(env)
    env.connect(gain)
    osc.start(t)
    osc.stop(t+duration+.01)
  }
  const sound=(name,vol=1)=>(Array.isArray(cues[name])?cues[name].slice(0,8):[392]).forEach((f,i)=>voice(f,.18,vol*.12,'triangle',i*.068))
  const sources=api.objects.filter(o=>['music','jukebox','fire','desk','fridge'].includes(o.kind))
  sources.push({kind:'den',x:2480,y:770},{kind:'arcade',x:-764,y:1390})
  const walls=api.objects.filter(o=>['wall','shutter','gate'].includes(o.kind))
  const beats=new Map()
  function play(ms,s) {
    if(!context || muted || context.state!=='running') return
    for(const o of sources) {
      const dist=distance(api.player,o)
      if(dist>1750) continue
      const id=o.kind==='den'?(s.night?3:2):o.kind==='music'?4:api.read('music',0)
      const rec=records[Number.isInteger(id)?id:0]??records[0]
      const beat=Math.floor(ms*rec.beat/15000)
      if(beats.get(o)===beat) continue
      beats.set(o,beat)
      let volume=.095/(1+(dist/390)**2)
      for(const wall of walls) if(wall.solid && crosses(api.player,o,wall)) volume*=.34
      const i=beat%16
      if(o.kind==='desk' || o.kind==='fridge' || o.kind==='arcade') {
        if(o.kind==='desk' && i===0) {
          voice(s.night?246.94:293.66,1.34,volume*.31)
          voice(s.night?369.99:440,.92,volume*.22,'sine',.25)
        }
        if(o.kind==='fridge' && i%8===0) voice(60,1.9,volume*.54)
        if(o.kind==='arcade' && random(beat)<.1) {
          voice(880,.13,volume*.16,'square')
          voice(1318,.18,volume*.14,'square',.075)
        }
        continue
      }
      if(o.kind==='fire') {
        if(random(beat)<.28) voice(110+random(beat+32)*230,.09,volume*.44,'triangle',0,.22)
        continue
      }
      if(o.kind==='music') {
        if(!api.read('tune',null)) {
          if(i===0 || i===3) voice(1400,.22,volume*.21,'sine',0,1.65)
          continue
        }
        volume*=.75
      }
      const tune=id===4?api.read('tune',null):null
      const note=validTune(tune)?tune[i]:rec.notes[i]
      if(note!=='.') voice(293.66*2**(scale[note]/12),.47,volume,'triangle')
      if(rec.bass[i]!=='.') voice(73.42*2**(scale[rec.bass[i]]/12),.63,volume*1.4)
      if(rec.beat>100 && i%4===0) voice(140,.19,volume*1.8,'sine',0,.25)
      if(rec.beat>115 && i%4===2) voice(5400,.04,volume*.22,'triangle',0,.56)
    }
  }
  return {play,sound,voice,records,muted:()=>muted,mute(){
    muted=!muted
    api.save('muted',muted)
    unlock()
    if(gain) gain.gain.setTargetAtTime(muted?0:.6,context.currentTime,.015)
  }}
}

function button(parent,label,fn) {
  const el=document.createElement('button')
  el.type='button'
  el.textContent=label
  el.style.minHeight='44px'
  el.onclick=fn
  parent.append(el)
  return el
}

function studio(api,a,kind) {
  const {records}=a
  const jukebox=kind==='jukebox'
  const panel=api.panel(jukebox?'South bar • 45s':'Garden • 16 steps')
  const row=document.createElement('div')
  row.style.cssText='display:grid;gap:6px;grid-template-columns:repeat('+(jukebox?1:9)+',minmax(0,1fr))'
  panel.append(row)
  if(jukebox) {
    const buttons=records.map(({name,beat},i)=>button(row,name+' · '+beat+' bpm',()=>{
      api.write('music',i)
      update(i)
    }))
    const update=id=>buttons.forEach((b,i)=>{
      b.setAttribute('aria-pressed',String(i===id))
      b.style.borderColor=i===id?'#85ebbf':''
      b.textContent=(i===id?'▶ ':'')+records[i].name+' · '+records[i].beat+' bpm'
    })
    update(api.read('music',0))
    api.watch('music',update)
  } else {
    row.style.gridTemplateColumns='repeat(8,minmax(0,1fr))'
    const saved=api.read('tune',null)
    let draft=[...(validTune(saved)?saved:records[4].notes)],step=0
    const cells=draft.map((_,i)=>button(row,'',()=>{step=i;refresh()}))
    const names=['·','D','E','F','G','A','B♭','C','D⁺','E⁺']
    function refresh() {
      cells.forEach((b,i)=>{
        b.textContent=names[+draft[i]||0]
        b.style.cssText='min-height:44px;padding:0;border:1px solid '+(i===step?'#85ebbf':'#567')+';background:'+(i===step?'#156757':'#18253c')+';color:#fff'
        b.setAttribute('aria-label','Step '+(i+1)+' '+b.textContent)
      })
    }
    refresh()
    const keys=document.createElement('div')
    keys.style.cssText='display:grid;grid-template-columns:repeat(5,1fr);gap:4px;margin:12px 0'
    panel.append(keys)
    names.forEach((name,i)=>button(keys,i?name:'Rest',()=>{
      draft[step]=i?String(i):'.'
      if(i) a.voice(293.66*2**(scale[i]/12),.4,.1,'triangle')
      step=(step+1)%16
      refresh()
    }))
    button(panel,'Preview',()=>draft.forEach((n,i)=>{
      if(n!=='.') a.voice(293.66*2**(scale[n]/12),.32,.1,'triangle',i*15/records[4].beat)
    }))
    button(panel,'Play in garden',()=>{api.write('tune',draft.join(''));api.close()})
    button(panel,'Birdsong',()=>{api.write('tune','');api.close()})
  }
  const mute=button(panel,a.muted()?'Sound on':'Mute',()=>{
    a.mute()
    mute.textContent=a.muted()?'Sound on':'Mute'
  })
}

function bird(c,x,y,size,color,wing) {
  c.save()
  c.translate(x,y)
  c.scale(size,size)
  c.fillStyle=color
  c.beginPath()
  c.moveTo(-9,-wing)
  c.lineTo(-2,-3)
  c.lineTo(0,-5)
  c.lineTo(2,-3)
  c.lineTo(9,-wing)
  c.lineTo(2,1)
  c.lineTo(1,4)
  c.lineTo(-1,4)
  c.lineTo(-2,1)
  c.fill()
  c.restore()
}

function ballSprite(c,b,goalTime) {
  const x=Math.round(b.x), y=Math.round(b.y-b.z)-9
  c.fillStyle='#100e2470'
  c.beginPath()
  c.ellipse(x,b.y,10,4,0,0,tau)
  c.fill()
  if(goalTime>=0 && goalTime<.85) {
    c.strokeStyle='#f7db85'
    c.lineWidth=3
    c.globalAlpha=1-goalTime
    c.beginPath()
    c.arc(x,y,18+56*goalTime,0,tau)
    c.stroke()
    c.globalAlpha=1
  }
  c.save()
  c.translate(x,y)
  c.fillStyle='#12152b'
  c.fillRect(-8,-8,16,16)
  c.fillRect(-6,-10,12,20)
  c.fillRect(-10,-6,20,12)
  c.fillStyle='#fff3c9'
  c.fillRect(-7,-6,14,12)
  c.fillRect(-5,-8,10,16)
  c.fillRect(-8,-4,16,8)
  c.rotate((b.x+b.y)/9)
  c.fillStyle='#24233c'
  c.fillRect(-2,-2,5,5)
  for(let i=0;i<5;i++) {
    c.rotate(tau/5)
    c.fillRect(-2,-8,4,3)
  }
  c.restore()
}

export function atmosphere(api) {
  const a=audio(api)
  const reduced=globalThis.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches
  let ms=Date.now(), weather=sky(ms), expiry=api.local('buzz',0), lastThunder=0
  const drunk=()=>strength(expiry,Date.now())
  const balls=pitches.map(({x,y},i)=>({key:'ball'+i,home:{x,y,z:0},b:{x,y,z:0},goalTime:-1}))
  const glass=api.objects.filter(o=>o.kind==='window')
  const lamps=api.objects.filter(o=>['lamp','fire','jukebox','music'].includes(o.kind))
  function step() {
    ms=Date.now()
    weather=sky(ms)
    a.play(ms,weather)
    if(weather.storm && ms%38000<1400 && ms-lastThunder>30000 && api.player.y>=220) {
      lastThunder=ms
      a.voice(67,2,.085,'triangle',.35,.42)
    }
    for(const ball of balls) {
      const start=api.read(ball.key,null)
      if(!start || !Number.isFinite(start.t)) {
        // The authoritative room may have no prior kick after an offline visit.
        ball.b=ball.home
        ball.path=ball.sig=null
        ball.goalTime=-1
        continue
      }
      const sig=[start.x,start.y,start.vx,start.vy,start.vz,start.z,start.t,start.mask].join(',')
      if(sig!==ball.sig) {
        ball.sig=sig
        ball.path=trajectory(start,api.objects)
        ball.goalTime=-1
      }
      const {frames,goal}=ball.path
      const i=Math.floor((ms-start.t)/(tick*1000))
      ball.b=frames[clamp(i,0,frames.length-1)]
      if(goal>=0) {
        const elapsed=(i-goal)*tick
        if(ball.goalTime<0 && elapsed>=0 && elapsed<.6 && distance(api.player,ball.b)<650) a.sound('goal',.8)
        ball.goalTime=elapsed
      }
    }
  }
  function kick(lob=false) {
    const ball=balls.filter(o=>o.b.z<=60 && distance(api.player,o.b)<46)
      .sort((p,q)=>distance(api.player,p.b)-distance(api.player,q.b))[0]
    if(!ball) return false
    const {x,y,z}=ball.b
    const angle=Math.atan2(y-api.player.y,x-api.player.x), speed=lob?480:620
    let mask=0
    dynamicKeys.forEach((k,i)=>{if(api.read(k,i>=2)) mask|=1<<i})
    api.write(ball.key,{x,y,z,vx:speed*Math.cos(angle),vy:speed*Math.sin(angle),vz:lob?325:54,t:Date.now(),mask})
    a.sound('kick')
    return true
  }
  function act(o) {
    switch(o.kind) {
      case 'bar': {
        const panel=api.panel('South bar')
        const drinks=api.skin?.drinks
        for(const [label,amount] of [[(drinks?.[0]??'Seltzer')+' • clear',0],[(drinks?.[1]??'Amber ale')+' • mild',.28],[(drinks?.[2]??'Moonlit punch')+' • strong',.65]]) {
          button(panel,label,()=>{
            expiry=Date.now()+(amount?clamp(drunk()+amount):0)*120000
            api.save('buzz',expiry)
            a.sound('glass')
            api.close()
          })
        }
        break
      }
      case 'music':
      case 'jukebox':
        studio(api,a,o.kind)
        break
      case 'gate':
      case 'shutter':
      case 'button': {
        if(o.gateKey && !api.read(o.gateKey,true)) {api.say('Rails lowered');break}
        const closing=!api.read(o.key,!['arcade','den'].includes(o.key))
        if(closing && blocked(o,api.objects,[api.player,...api.people()],api.room)) {
          api.say('Space occupied')
          break
        }
        api.write(o.key,closing)
        a.sound('gate')
        break
      }
      default: return false
    }
    return true
  }
  function draw(c,x,y,w,h) {
    c.save()
    for(const ball of balls) if(Math.abs(x-ball.b.x)<w/2+100 && Math.abs(y-ball.b.y)<h/2+240) {
      ballSprite(c,ball.b,ball.goalTime)
    }
    c.restore()
  }
  function effects(c,x,y,w,h) {
    if(y<220) return
    const t=reduced?0:ms/1000
    const {light,sun,storm,night}=weather
    const visible=(px,py,r)=>Math.abs(px-x)<w/2+r && Math.abs(py-y)<h/2+r
    c.save()
    c.fillStyle='rgba(18,16,61,'+(.19*(1-light))+')'
    c.fillRect(x-w/2,y-h/2,w,h)
    function glow(px,py,r,color) {
      if(!visible(px,py,r)) return
      const grad=c.createRadialGradient(px,py,0,px,py,r)
      grad.addColorStop(0,color)
      grad.addColorStop(1,'transparent')
      c.fillStyle=grad
      c.fillRect(px-r,py-r,r*2,r*2)
    }
    c.globalCompositeOperation='lighter'
    for(const o of lamps) {
      const fire=o.kind==='fire'
      glow(o.x,o.y-32,fire?182+9*Math.sin(t*9):108,fire?'#ff71252b':'#ffe58b1c')
    }
    for(const [u,v] of [[1400,1110],[2150,2580],[1860,3970]]) {
      const left=u+192*Math.cos(sun)-224, top=v-146-109*Math.sin(sun)
      if(!visible(left+220,top+140,440)) continue
      glow(left+220,top+140,395,'rgba(255,200,140,'+light*.086+')')
      c.fillStyle='rgba(255,231,160,'+light*(.08+.022*Math.cos(t*.35))+')'
      for(let i=0;i<4;i++) for(let j=0;j<3;j++) c.fillRect(left+i*112,top+j*98,106,92)
      c.save()
      c.beginPath()
      c.rect(left,top,442,288)
      c.clip()
      c.globalCompositeOperation='source-over'
      const eclipse=night && storm, flight=t%(eclipse?107:43)
      if(eclipse && flight<.65) bird(c,left+flight*1280-160,top+130,18,'#150e2b52',7)
      else if(!night && flight<5) for(let i=0;i<5;i++) {
        bird(c,left+flight*140-28*i,top+133+(i%2?-1:1)*i*23,i===0?2:1.3,'#1d1d3036',4+3*Math.sin(6*t+i))
      }
      c.restore()
    }
    for(const o of glass) {
      if(!visible(o.x,o.y,300)) continue
      c.fillStyle='rgba(255,200,140,'+light*.09+')'
      for(let i=-1;i<=1;i++) c.fillRect(o.x+i*74-34,o.y-212,68,194)
      if(!night && !storm && random(Math.floor(ms/31000)+o.x)<.42) {
        c.save()
        c.globalCompositeOperation='source-over'
        c.fillStyle='#1c2338'
        c.fillRect(o.x-7,o.y-32,13,9)
        c.fillRect(o.x+2,o.y-38,8,8)
        c.fillStyle='#ffb361'
        c.fillRect(o.x+10,o.y-35,4,3)
        c.restore()
      }
    }
    if(visible(2480,770,700)) {
      if(night) for(let i=0;i<4;i++) {
        const phase=t*.9+i*tau/4
        glow(2480+230*Math.sin(phase),770+147*Math.cos(phase),194,i%2?'#f52a9e30':'#39d6f039')
      } else glow(2480,770,275,'#7736dc1c')
    }
    if(storm && !reduced && ms%38000<700) {
      c.fillStyle='rgba(150,190,255,'+.096*(1-ms%38000/700)+')'
      c.fillRect(x-w/2,y-h/2,w,h)
    }
    const buzz=drunk()
    if(buzz>0) {
      c.globalCompositeOperation='source-over'
      const vignette=c.createRadialGradient(x,y,0,x,y,Math.hypot(w,h)*.5)
      vignette.addColorStop(.48,'transparent')
      vignette.addColorStop(1,'rgba(242,107,90,'+buzz*(.3+.06*Math.cos(t*2))+')')
      c.fillStyle=vignette
      c.fillRect(x-w/2,y-h/2,w,h)
    }
    c.restore()
  }
  return {night:()=>weather.night,sound:a.sound,step,draw,effects,act,kick,drunk,mute:a.mute,muted:a.muted}
}
