import {race,step,result,events,bend,clip} from './course.mjs'
import {createVirtualStick} from '../../player/virtual-stick.mjs'
import {startPlayerPresence} from '../../community/presence.mjs'
const $=q=>document.querySelector(q),canvas=$('canvas'),c=canvas.getContext('2d'),dialog=$('main dialog')
const params=new URL(location.href).searchParams,chosen=params.get('game')
const id=Object.hasOwn(events,chosen)?chosen:'summit-circuit'
const [title,brief,action]=events[id],key='id.summit.v1.'+id
try{startPlayerPresence({appId:id})}catch{}
let tap=false,w,h,s,paused=true,last=0,acc=0,rounds=[],stage=1,stickX=0,steerStick=null
const keys=new Set(),pointers=new Map()
const store=()=>globalThis.idSaveStorage||localStorage
function readRecords(){
try{
  const saved=JSON.parse(store().getItem(key)||'[]')
  if(Array.isArray(saved))rounds=saved.filter(x=>Number.isFinite(x?.time)&&[1,2,3].includes(x.stage))
 }catch{}
}
readRecords()
const statusButton=$('#id-save-status')
if(statusButton)dialog.append(statusButton)
addEventListener('id-saves-restored',e=>{
  if(e.detail.names.includes(key)){readRecords();best()}
})
addEventListener('storage',e=>{
  if(e.key===key+(globalThis.idSaveSuffix||'')){readRecords();best()}
})
function best(){
  const times=rounds.filter(x=>x.stage===stage).map(x=>x.time)
  $('#best').textContent='Course '+stage+' / 3 · '+(times.length?'Best '+Math.min(...times).toFixed(2)+' s':'No finish yet')
}
function panel(heading,text,label,retry){
  paused=true;cancel();$('h1').textContent=heading;$('#brief').textContent=text
  $('#go').textContent=label;$('#retry').hidden=!retry
  best();if(!dialog.open)dialog.showModal()
}
function run(reset){
  if(reset)s=race(id,stage)
  dialog.close();paused=false;last=performance.now();acc=0
}
function submitRaceScore(state,r){
  if(typeof fetch!=='function'||!/^https?:$/.test(location.protocol))return
  fetch('/try/league/api?scope='+encodeURIComponent(state.id),{
    method:'POST',
    referrerPolicy:'same-origin',
    headers:{'content-type':'application/json'},
    body:JSON.stringify({
      op:'submit_self_reported',
      score:Math.round(r.time*1000),
      boardId:'stage:'+state.stage,
      metric:'time_ms',
      sortDirection:'asc',
      metrics:{
        time_s:Number(r.time.toFixed(3)),
        stars:r.stars,
        rank:r.rank,
        hits:r.hits,
        penalty:state.penalty,
        stage:state.stage
      }
    })
  }).catch(()=>{})
}
function finish(){
  const r=result(s)
  readRecords()
  rounds.push({...r,at:Date.now()})
  let saved=true
  try{store().setItem(key,JSON.stringify(rounds))}catch{saved=false}
  submitRaceScore(s,r)
  const stats=(s.car||s.powerboat)?'Place '+r.rank+' of 6':r.hits+' / '+s.gates.length+(s.ball?' jumps':' gates')
  panel('★'.repeat(r.stars)+'☆'.repeat(3-r.stars),stats+' · '+r.time.toFixed(2)+' s including '+s.penalty+' s penalties.'+(saved?'':' Device storage full.'),stage===3?'Race again':'Next course',true)
}
function pause(){if(!paused)panel('Paused',brief,'Resume',true)}
$('#go').onclick=()=>{if(s.finished)stage=stage%3+1;run(s.finished||s.t===0)}
$('#retry').onclick=()=>run(true)
$('#pause').onclick=pause
dialog.oncancel=e=>{e.preventDefault();if(!s.finished&&s.t)run(false)}
document.title=$('#name').textContent=title
$('#action').textContent=action
for(const [other,[name]] of Object.entries(events)){
  if(other===id)continue
  const link=document.createElement('a');link.textContent=name
  const url=new URL(location.href);url.searchParams.set('game',other)
  link.href=url;$('#links').append(link)
}
const commands={ArrowLeft:'left',KeyA:'left',ArrowRight:'right',KeyD:'right',Space:'action',ArrowUp:'action',KeyW:'action',ArrowDown:'brake',KeyS:'brake'}
addEventListener('keydown',e=>{
  if(e.code==='KeyP'&&!e.repeat){if(paused&&s.t&&!s.finished)run(false);else pause();return}
  if(paused||!commands[e.code])return
  e.preventDefault();keys.add(e.code)
})
addEventListener('keyup',e=>keys.delete(e.code))
const navControls=[...document.querySelectorAll('nav button[id="left"], nav button[id="right"], nav button[id="brake"], nav button[id="action"]')]
function cancel(){tap=false;stickX=0;steerStick?.reset();keys.clear();pointers.clear();for(const b of navControls)b.classList.remove('down')}
const dropPointer=e=>pointers.delete(e.pointerId)
for(const el of [canvas,...navControls]){
  el.onpointerdown=e=>{
    if(paused||(e.button!==undefined&&e.button!==0))return
    if(el.id==="action")tap=true
    e.preventDefault();try{el.setPointerCapture?.(e.pointerId)}catch{}
    const x=Number.isFinite(e.clientX)?e.clientX:NaN
    pointers.set(e.pointerId,{id:el.id,x,start:x})
  }
  el.onpointermove=e=>{const p=pointers.get(e.pointerId);if(p&&Number.isFinite(e.clientX))p.x=e.clientX}
  el.onlostpointercapture=el.onpointerup=el.onpointercancel=dropPointer
  el.oncontextmenu=e=>e.preventDefault()
}
const steerHost=$('#steer-stick')
if(steerHost && typeof steerHost.addEventListener==='function'){
  steerStick=createVirtualStick({
    container:steerHost,
    mode:'analog',
    labels:{w:'◀',e:'▶'},
    className:'race-stick',
    active:()=>!paused && !s?.finished,
    onChange:st=>{ stickX=st.x },
  })
}
addEventListener('pointerup',dropPointer)
addEventListener('pointercancel',dropPointer)
addEventListener('blur',pause)
addEventListener('pagehide',pause)
document.addEventListener('visibilitychange',()=>{if(document.hidden)pause()})
const poly=(color,...xy)=>{
  c.fillStyle=color;c.beginPath();c.moveTo(xy[0],xy[1])
  for(let i=2;i<xy.length;i+=2)c.lineTo(xy[i],xy[i+1])
  c.closePath();c.fill()
}
function circle(x,y,r,color){c.fillStyle=color;c.beginPath();c.arc(x,y,r,0,Math.PI*2);c.fill()}
function rect(x,y,a,b,color){c.fillStyle=color;c.fillRect(x,y,a,b)}
function kart(x,y,k,col){
  c.save();c.translate(x,y);c.scale(k,k)
  for(const a of [-1,1]){
    rect(a*21-6,-16,12,20,'#10142c');rect(a*16-4,-30,8,12,'#22263a')
    rect(a*21-5,-12,10,3,'#393c50')
  }
  poly(col,-20,-5,-15,-28,-7,-36,7,-36,15,-28,20,-5)
  rect(-24,-25,48,5,'#181824');rect(-25,-26,50,2,col)
  rect(-14,-14,28,11,'#11172b');rect(-5,-12,10,4,'#ff563d')
  circle(0,-31,6,'#ffdc78');rect(-5,-34,10,3,'#1d384d')
  c.restore()
}
function draw(){
  const horizon=h*.35,base=h*.76,half=Math.min(w*.45,h*.65),curve=bend(s,s.z)
  const sky=c.createLinearGradient(0,0,0,horizon)
  sky.addColorStop(0,'#081630');sky.addColorStop(.5,s.ball?'#3f2467':'#3968a1');sky.addColorStop(1,s.ski?'#b8efff':s.ball?'#f45792':'#ffbe87')
  rect(0,0,w,h,sky);circle(w*.68,horizon*.75,Math.min(w,h)*.084,s.ball?'#ffb1be':'#ffedbc')
  for(let layer=0;layer<3;layer++){
    const step=w/10
    for(let i=-2;i<13;i++){
      const x=i*step-Math.sin(s.z/300)*step,y=horizon*(.58+.12*layer+.14*Math.sin(i*12.31+layer))
      poly(['#647aa4','#384975','#1b3252'][layer],x-step*2,horizon,x,y,x+step*2,horizon)
      if(s.ski)poly('#e6f5ff',x,y,x-step*.48,y+(horizon-y)*.24,x,y+(horizon-y)*.17,x+step*.48,y+(horizon-y)*.24)
    }
  }
  rect(0,horizon,w,h,(s.boat||s.powerboat)?'#187d98':s.ball?'#191333':s.ski?'#d6e9fc':'#5a4a36')
  const project=d=>{
    const t=20/(20+d)
    return {x:w/2+half*(curve*1.55*(1-t)**2-.42*s.x*t),y:horizon+(base-horizon)*t,k:half*t}
  }
  const strip=(a,b,l,r,color)=>poly(color,a.x+l*a.k,a.y,a.x+r*a.k,a.y,b.x+r*b.k,b.y,b.x+l*b.k,b.y)
  const isWater=s.boat||s.powerboat
  for(let i=95;i>=-5;i--){
    const d=i*2+2-s.z%2,a=project(d+2),b=project(d),n=Math.floor(s.z/2)+i+1
    if(s.ball&&s.gates.some(g=>Math.abs(g.z-s.z-d)<2))continue
    if(isWater){
      for(let j=-4;j<=4;j++){
        const x=(j+.6*Math.sin(n*144+j*2))*.56
        strip(a,b,x,x+.14,n%2?'#75dcd33d':'#0a48633b')
      }
    }else{
      if(s.car)strip(a,b,-1.75,1.75,n%3?'#6e5b42':'#614f38')
      strip(a,b,-1,1,s.ball?(n%2?'#402877':'#392669'):s.ski?(n%3?'#eff9ff':'#e5f4ff'):n%3?'#38455a':'#404e62')
      if(s.car&&n%5<2)for(const l of [-.34,.34])strip(a,b,l,l+.018,'#f1eef6')
      if(s.ball&&s.gates.some(g=>g.z-s.z-d>2&&g.z-s.z-d<10))strip(a,b,-1,1,n%2?'#ffa059':'#b94b57')
    }
    for(const sign of [-1,1]){
      if(!isWater)strip(a,b,sign,sign*1.055,s.ball?'#56fffa':s.ski?'#96caec':n%4<2?'#ff6057':'#fff4dc')
      if(n%5===0&&!s.ball&&!isWater){
        const x=b.x+sign*b.k*(s.car?1.9:1.29)
        for(let j=0;j<3;j++)poly(j===2?'#31706e':'#174457',x-b.k*.11,b.y-j*b.k*.1,x,b.y-(j*.1+.32)*b.k,x+b.k*.11,b.y-j*b.k*.1)
      }
    }
    if(Math.abs(s.length-s.z-d)<1)for(let j=0;j<16;j++)strip(a,b,j/8-1,(j+1)/8-1,j%2?'white':'#172038')
  }
  // Draw wakes
  for(const wk of s.wakes||[]){
    const d=wk.z-s.z;if(d<0||d>170)continue
    const b=project(d)
    const x=b.x+wk.x*b.k,rw=wk.width*b.k
    poly('#c7fbff55',x-rw,b.y,x,b.y-b.k*.08,x+rw,b.y,x,b.y+b.k*.04)
  }
  // Draw ramps (ski, powerboat)
  for(const rm of s.ramps||[]){
    const d=rm.z-s.z;if(d<0||d>170)continue
    const b=project(d)
    const x=b.x+rm.x*b.k,rw=rm.width*b.k
    poly('#ffcf54',x-rw,b.y,x-rw*.8,b.y-b.k*.14,x+rw*.8,b.y-b.k*.14,x+rw,b.y)
    rect(x-rw*.7,b.y-b.k*.14,rw*1.4,b.k*.03,'#fff7d6')
  }
  // Draw SkiFree moguls, stumps, and on-slope trees
  for(const mg of s.moguls||[]){
    const d=mg.z-s.z;if(d<0||d>170)continue
    const b=project(d),x=b.x+mg.x*b.k,rw=mg.r*b.k
    poly('#c7e3f7',x-rw,b.y,x,b.y-rw*.55,x+rw,b.y)
    poly('#ffffff',x-rw*.7,b.y-rw*.06,x,b.y-rw*.52,x+rw*.45,b.y-rw*.06)
  }
  for(const st of s.stumps||[]){
    const d=st.z-s.z;if(d<0||d>170)continue
    const b=project(d),x=b.x+st.x*b.k,rw=st.r*b.k
    rect(x-rw*.7,b.y-rw*.8,rw*1.4,rw*.8,'#6d472c')
    circle(x,b.y-rw*.8,rw*.68,'#c99c6b')
    circle(x,b.y-rw*.8,rw*.35,'#8a5d3b')
  }
  for(const tr of s.trees||[]){
    const d=tr.z-s.z;if(d<0||d>175)continue
    const b=project(d),x=b.x+tr.x*b.k,rw=tr.r*b.k
    rect(x-rw*.25,b.y-rw*.9,rw*.5,rw*.9,'#5b3a24')
    if(tr.kind==='dead'){
      poly('#5c5552',x-rw*.18,b.y-rw*.5,x-rw*.95,b.y-rw*2.0,x-rw*.65,b.y-rw*2.15,x,b.y-rw*1.2)
      poly('#6e6662',x+rw*.18,b.y-rw*.6,x+rw*.9,b.y-rw*2.2,x+rw*.6,b.y-rw*2.35,x,b.y-rw*1.3)
    }else{
      for(let j=0;j<3;j++)poly(j===2?'#2c7b5f':'#185144',x-rw*(1.15-j*.22),b.y-rw*(.7+j*.75),x,b.y-rw*(2.05+j*.75),x+rw*(1.15-j*.22),b.y-rw*(.7+j*.75))
    }
  }
  // Draw rocks & turbo pickups (powerboat & ski)
  for(const rk of s.rocks||[]){
    const d=rk.z-s.z;if(d<0||d>170)continue
    const b=project(d),x=b.x+rk.x*b.k
    poly('#465263',x-rk.r*b.k,b.y,x-rk.r*.4*b.k,b.y-rk.r*1.1*b.k,x+rk.r*.6*b.k,b.y-rk.r*.8*b.k,x+rk.r*b.k,b.y)
    poly('#708096',x-rk.r*.3*b.k,b.y-rk.r*1.05*b.k,x+rk.r*.3*b.k,b.y-rk.r*.6*b.k,x-rk.r*.5*b.k,b.y-rk.r*.2*b.k)
  }
  for(const pk of s.pickups||[]){
    if(pk.taken)continue
    const d=pk.z-s.z;if(d<0||d>170)continue
    const b=project(d),x=b.x+pk.x*b.k
    circle(x,b.y-b.k*.08,b.k*.09,'#3ef7b8')
    circle(x,b.y-b.k*.08,b.k*.045,'#ffffff')
  }
  if(!s.ball)for(const g of [...s.gates].reverse()){
    const d=g.z-s.z;if(d<0||d>176)continue
    const b=project(d)
    if(s.car){const x=b.x+g.x*b.k;poly('#80ffcc',x-b.k*.16,b.y,x,b.y-b.k*.1,x+b.k*.16,b.y,x,b.y-b.k*.04)}
    else for(const sign of [-1,1]){
      const x=b.x+(g.x+sign*.36)*b.k
      if(isWater){circle(x,b.y,b.k*.07,sign<0?'#ff6954':'#a8fc75');circle(x,b.y-b.k*.02,b.k*.027,'#fff')}
      else{rect(x,b.y-b.k*.46,b.k*.02,b.k*.46,'#19376a');rect(x,b.y-b.k*.46,sign*b.k*.17,b.k*.16,'#1673ce')}
    }
  }
  if(s.car||s.powerboat||s.ski||s.boat)for(const r of [...s.rivals].sort((a,b)=>b.z-a.z)){
    const d=r.z-s.z;if(d< -4||d>185)continue
    const a=project(d),col=['#f87d66','#ba98ff','#57ceeb','#ffd342','#eb668a'][r.i%5]
    const rx=a.x+a.k*r.x,ry=a.y,rk=a.k/155
    if(s.powerboat){
      c.save();c.translate(rx,ry);c.scale(rk,rk)
      poly('#ccf8ff66',-10,0,-24,28,0,10,24,28,10,0)
      poly(col,-13,4,-16,-14,0,-36,16,-14,13,4)
      rect(-7,-16,14,10,'#1b2a47')
      c.restore()
    }else if(s.ski){
      c.save();c.translate(rx,ry);c.scale(rk,rk)
      for(const si of [-1,1]){rect(si*7-2,-24,4,36,'#18264f');rect(si*14-1,-18,2,28,'#4f6680')}
      rect(-9,-29,18,22,col);circle(0,-34,8,'#1b2747');rect(-6,-37,12,3,'#e6f7ff')
      c.restore()
    }else if(s.boat){
      c.save();c.translate(rx,ry);c.scale(rk,rk)
      if(r.shadowed)c.globalAlpha=.78
      poly('#ccf8ff55',-9,-2,-26,30,0,10,26,30,9,-2)
      poly('#3c4f6b',-10,4,-14,-18,0,-46,14,-18,10,4)
      poly('#f4ecd8',-8,0,-11,-18,0,-41,11,-18,8,0)
      rect(-1,-64,2,54,'#18294a')
      poly(col,0,-64,24*(r.shadowed?.6:1),-26,0,-20)
      poly('#ffffffdd',-2,-56,-18*(r.shadowed?.6:1),-26,-2,-22)
      c.restore()
    }else{
      kart(rx,ry,rk,col)
    }
  }
  // Draw SkiFree Yeti chaser when active
  if(s.ski&&s.yeti?.active){
    const d=s.yeti.z-s.z
    if(d>=-16&&d<=170){
      const projD=Math.max(-12,d),a=project(projD)
      const yx=a.x+a.k*s.yeti.x,yy=a.y,yk=a.k/135
      c.save();c.translate(yx,yy);c.scale(yk,yk)
      const stride=Math.sin(s.t*16)*6
      rect(-14,-44,28,36,'#d8e2ec');circle(0,-52,13,'#e8f1f8')
      rect(-24,-38+stride,10,24,'#c6d4e1');rect(14,-38-stride,10,24,'#c6d4e1')
      rect(-12,-10+stride,9,18,'#b2c3d4');rect(3,-10-stride,9,18,'#b2c3d4')
      circle(-4,-54,2.5,'#141926');circle(4,-54,2.5,'#141926')
      rect(-5,-48,10,4,'#d9383a')
      c.restore()
    }
  }
  const x=w/2+s.x*half*.58,y=base
  c.save();c.translate(x,y);c.scale(half/165,half/165)
  if(s.shield)c.globalAlpha=.65+.3*Math.cos(s.t*30)
  if(s.ball){
    circle(0,0,12,'#160f2c88');circle(0,-18-60*s.jump,18,'#ec5188');circle(-5,-24-60*s.jump,8,'#fff2d6')
  }else if(s.car){
    // Flat chassis with subtle roll (<= 0.04 rad), gravel dust off-track, skids on oversteer
    if(s.offTrack&&s.dust>0.1){
      for(const a of [-1,1]){circle(a*24,6,8+s.dust*6,'#c8ab7a88');circle(a*30,10,5+s.dust*4,'#a3875b66')}
    }
    if(s.slashing){
      for(const a of [-1,1])rect(a*19-3,4,6,22,'#11111888')
    }
    c.rotate(clip(s.tilt,-0.04,0.04));kart(0,0,1.15,'#bfff79')
  }else if(s.powerboat){
    const lift=-52*s.jump
    if(s.jump>0.05)circle(0,8,16,'#09324677')
    c.translate(0,lift)
    c.rotate(s.tilt*.28)
    poly('#adf9faaa',-12,0,-38,44,0,14,38,44,12,0)
    poly('#1c2a44',-14,6,-19,-22,0,-52,19,-22,14,6)
    poly('#ff6d3d',-11,2,-15,-18,0,-44,15,-18,11,2)
    rect(-8,-20,16,12,'#0c1628');rect(-5,-18,10,6,'#54fff2')
    if(s.energy>0.08&&s.v>s.limit*0.95)poly('#ffef66',-5,6,0,26,5,6)
  }else if(s.ski){
    const lift=-50*s.jump
    if(s.jump>0.05)circle(0,4,12,'#162a4755')
    if(s.spray>0.15){
      for(const a of [-1,1])poly('#ffffffcc',a*6,0,a*(24+s.spray*16),16,a*10,20)
    }
    c.translate(0,lift)
    c.rotate(s.edge*.48)
    for(const i of [-1,1]){rect(i*8-2,-28,4,43,'#162353');rect(i*17-1,-21,2,35,'#4f6680')}
    rect(-10,-33,20,26,'#ff6241');circle(0,-38,10,'#19274f');rect(-8,-42,16,4,'#74fff4')
  }else{
    c.rotate(s.heel*.52)
    poly('#adf9fa88',-11,-4,-33,41,0,11,33,41,11,-4)
    poly('#903d3f',-11,4,-16,-22,0,-57,16,-22,11,4)
    poly('#fff3d2',-9,0,-13,-22,0,-52,13,-22,9,0)
    rect(-1,-76,2,64,'#172952')
    poly(s.inNoGo?'#ff5252':'#ff8357',0,-76,34*s.sailTrim*Math.cos(s.windAngle),-30,0,-22)
    poly('white',-2,-66,-26*s.sailTrim,-31,-2,-26)
  }
  c.restore()
  // Sailboat wind compass arrow
  if(s.boat){
    c.save();c.translate(w-46,horizon+36)
    circle(0,0,22,'#0c2238bb');c.rotate(s.windAngle)
    poly('#7fffe8',0,-16,6,4,0,0,-6,4)
    c.restore()
  }
  $('#stage').textContent='COURSE 0'+s.stage
  $('#speed').textContent=Math.round(s.v*(isWater?1.94:3.6))+(isWater?' kn':' km/h')
  $('#time').textContent=(s.t+s.penalty).toFixed(1)+' s'
  const turboPips=s.powerboat?' · '+'●'.repeat(Math.min(5,s.turboLeft))+'○'.repeat(Math.max(0,3-s.turboLeft)):''
  const dmgText=s.damage>0?' · DMG '+s.damage:''
  const spinText=s.spinout>0?' · SPINOUT!':''
  $('#progress').textContent=((s.car||s.powerboat)?(1+s.rivals.filter(r=>r.z>s.z).length)+'/6 · '+Math.round(s.energy*100)+'%':s.hits+'/'+s.gates.length)+turboPips+dmgText+spinText
  $('i').style.width=Math.min(100,s.z/s.length*100)+'%'
  $('output').textContent=s.t<s.until?s.notice
    :s.spinout>0?'SPINOUT! Recover steering'
    :s.ski&&s.yeti?.active?'YETI CHASING! '+Math.max(0,Math.round(s.z-s.yeti.z))+' m'
    :s.boat?(s.inNoGo?'NO-GO ZONE! Tack ':'Wind '+(s.wind<0?'←':'→')+' ')+Math.round(Math.abs(s.wind)*25)+' kn'
    :s.powerboat&&s.turboLeft<=0?'No turbo charges — grab green pickups!'
    :s.powerboat&&s.energy<0.15?'Turbo low!'
    :s.car&&s.offTrack?'Off-track gravel!'
    :s.ball&&s.gates.some(g=>g.z>s.z&&g.z-s.z<13)?'Jump!':''
}
function resize(){
  w=innerWidth;h=innerHeight;const ratio=Math.min(devicePixelRatio,2)
  canvas.width=w*ratio;canvas.height=h*ratio;c.setTransform(ratio,0,0,ratio,0,0);draw()
}
function frame(now){
  if(!paused){
    const held=new Set([...keys].map(k=>commands[k]));let drag=0
    for(const p of pointers.values()){if(p.id)held.add(p.id);else if(Number.isFinite(p.x)&&Number.isFinite(p.start))drag=clip((p.x-p.start)/55,-1,1)}
    for(const b of navControls)b.classList.toggle('down',held.has(b.id))
    acc+=Math.min(.1,(now-last)/1000)
    while(acc>=1/60&&!s.finished){step(s,1/60,stickX+drag+Number(held.has('right'))-Number(held.has('left')),tap||held.has('action'),held.has('brake'));tap=false;acc-=1/60}
    draw()
    if(s.finished)finish()
  }
  last=now;requestAnimationFrame(frame)
}
s=race(id);resize();addEventListener('resize',resize);panel(title,brief,'Start',false);requestAnimationFrame(frame)
