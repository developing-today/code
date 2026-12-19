import {placeLabel,wrapBubble} from './labels.mjs'
import {account,hotelScope,takeRoom,storageKey,roomGate,rooms} from './places.mjs'
import {choices,duration,interrupt,speech,stickers} from './expressions.mjs'
import {contacts,editContact,friends} from './contacts.mjs'
import {postcards} from './postcards.mjs'
import {openRoomText} from './room-text.mjs'
import {roomSafety} from './safety.mjs'
import {arcadeRefresh} from './curation.mjs'
import {encodePortrait,portraitFor} from '../community/portraits.mjs'
import {decorate} from './events.mjs'
import {floor,spawn} from './floor.mjs'
import {movement,near,catalog,gap,createTapWalk} from './play.mjs'
import {art} from './art.mjs'
import {warehouse} from './tube.mjs'
import {atmosphere} from './atmosphere.mjs'
import {backroom} from './backroom.mjs'
import {connect} from './sync.mjs'
import {history as journal} from './history.mjs'
import {wardrobe,skin,visit} from './wardrobe.mjs'
import {boards} from './boards.mjs'
import {lanterns} from './lanterns.mjs'
import {rally} from './rally.mjs'
import {defaultAlias} from '../player/club/identity.mjs'

const destination=takeRoom(window)
const place=destination?.owner
// A fragment navigation to a different room must replace all world state,
// even when an invitation is opened in the currently running hotel tab.
addEventListener('hashchange',()=>{if(destination||/^#(?:place|invite)/.test(location.hash))location.reload()})
const $=id=>document.getElementById(id), canvas=$('world'), ctx=canvas.getContext?.('2d',{alpha:false})
const dialog=$('panel'), compose=$('compose'), field=compose.querySelector('input')
const player={...spawn,face:1,emote:'',jump:0,game:'',view:''}
const tapWalk=createTapWalk(player)
const held=new Set(), joy={x:0,y:0}, bubbles=speech(), chat=[]
let exits=[], scope='guest', till=0, notice='', active, emoteUntil=0, hide=false, tapToWalk=false, atmo, tube, travel, session
function local(k,fallback){try{return JSON.parse(localStorage.getItem(storageKey(scope,place,k)))??fallback}catch{return fallback}}
function save(k,v){try{localStorage.setItem(storageKey(scope,place,k),JSON.stringify(v))}catch{say('Device storage full')}}
function say(text){notice=text;till=performance.now()+2700}
function release(){tapWalk.cancel();held.clear();joy.x=joy.y=0;$('stick').firstElementChild.style.transform='';$('run').classList.remove('active')}
function clean(){for(const fn of exits.splice(0))fn();dialog.classList.remove('cabinet-mode');$('content').replaceChildren();release()}
function close(){clean();dialog.close();canvas.focus({preventScroll:true})}
function panel(title){
  clean();compose.hidden=true;$('title').textContent=title
  if(!dialog.open)dialog.showModal()
  $('panel').scrollTop=0
  return $('content')
}
dialog.oncancel=e=>{e.preventDefault();close()}
$('exit').onclick=close
function add(root,tag,text){const e=document.createElement(tag);e.textContent=text;root.append(e);return e}
function button(root,label,fn){const e=add(root,'button',label);e.onclick=fn;return e}
function link(root,label,url){const a=add(root,'a',label);a.href=url;return a}
function message(p,text,seq,proof){
  if(!p||local('mute.'+p.id,false))return
  bubbles.push(p.id,text,performance.now())
  $('spoken').textContent=api.contacts.label(p)+' · '+text
  chat.push({id:p.id,name:p.name,text,seq,proof});if(chat.length>40)chat.shift()
}
function clearSpeaker(id){
  bubbles.delete(id)
  if(chat.at(-1)?.id===id)$('spoken').textContent=''
}
function recover(fn){
  tube?.cancel()
  const b=$('recover');b.hidden=false
  b.onclick=()=>{
    const root=panel('Reconnect')
    add(root,'p','The server could not verify your path. Your position may return to your last online stop. Local changes to shared objects will be replaced.')
    const status=add(root,'p','')
    status.setAttribute('role','status')
    button(root,'Return online',()=>{
      if(!fn()){
        status.textContent='No connection yet. Try again when the hotel reconnects.'
        return
      }
      b.hidden=true
      close()
    })
    button(root,'Stay offline',close)
  }
}
function concealPrivate(){
  compose.hidden=true
  field.value=''
  $('spoken').textContent=''
  if(dialog.open)close()
}
function accountChanged(){
  if(place){roomClosed=true;canvas.hidden=true;session?.stop()}
  concealPrivate()
  const root=panel('Account changed')
  $('exit').hidden=true
  dialog.oncancel=e=>e.preventDefault()
  add(root,'p','Reload Super to join with your current Launchpad profile.')
  button(root,'Reload Super',()=>location.reload())
}
let roomClosed=false
function roomDenied(){
  roomClosed=true
  concealPrivate()
  session?.stop()
  canvas.hidden=true
  $('exit').hidden=true
  $('status').textContent='Disconnected'
  dialog.oncancel=e=>e.preventDefault()
  roomGate(api,'Room unavailable',scope==='guest'
    ?'Sign in to Launchpad and reopen your original room link.'
    :'Check your connection and ask the owner for access or a current invitation.')
  if(scope==='guest')link($('content'),'Open Launchpad','/try/store/')
}
const api={place,roomDenied,owner:()=>scope,applySkin:()=>location.reload(),player,panel,close,onClose:fn=>exits.push(fn),say,save,local,message,clearSpeaker,recover,launch,concealPrivate,accountChanged,
  sound:name=>atmo?.sound(name),night:()=>atmo?.night()??false,stage:()=>atmo?.stage?.(),log:(...args)=>session?.log(...args)}
function log(...args){api.log(...args)}
function express(value){
  if(tube.riding()||player.emote==='fall'){close();return}
  const ttl=duration(value)
  travel.stand();player.emote=value;emoteUntil=ttl?performance.now()+ttl:0
  log('input',{action:'gesture',value});close();api.pose()
}
function launch(game,watch=false){
  if(!game)return
  tapWalk.cancel()
  log('launch',{game:game.id,phase:watch?'watch':'play'})
  if(game.id==='lanterns')return lanterns(api,game.mirror)
  if(game.id==='rally'){rally(api,watch,game.seed);return}
  const root=panel(game.title+(api.online()?'':' *'))
  if(!game.launch)return
  const url=new URL(game.launch,location.origin)
  if(url.origin!==location.origin||!url.pathname.startsWith('/try/'))return
  const isCabinet=game.id!=='irc'&&url.pathname==='/try/player/'
  if(isCabinet){
    dialog.classList.add('cabinet-mode')
    url.searchParams.set('embed','cabinet')
  }
  player.game=game.id;api.pose()
  const frame=add(root,'iframe','')
  frame.title=game.title;frame.allow='fullscreen; gamepad';frame.src=url.href
  frame.onload=()=>{if(dialog.open)frame.focus()}
  if(!isCabinet)link(root,'Open full page ↗',url.href)
  api.onClose(()=>{log('end',{game:game.id});player.game='';player.view='';api.pose()})
}
function readRoom(){openRoomText(api,()=>({nearby,active,seated:!!travel.seat(),riding:tube.riding()}))}
function menu(){
  const root=panel((api.rooms.current()?.name||'Super')+' · '+player.name)
  button(root,'Rooms',()=>rooms(api))
  api.contacts.protect()
  button(root,'Read the room (R)',readRoom)
  for(const [id,label] of choices)button(root,label,()=>express(id))
  if(api.online()&&player.id.startsWith('u-')&&api.rallyScores?.().some(r=>r.tag===player.id.slice(-6)))
    button(root,'Show court trophy',()=>express('trophy'))
  add(root,'p','Walk with the pad or WASD. X interacts. Shift runs. Space jumps. Enter chats. Tap a nearby object to use it.')
  button(root,atmo.muted()?'Sound on':'Mute',()=>{atmo.mute();log('settings',{key:'audio',value:!atmo.muted()});menu()})
  button(root,'Sound & light',()=>atmo.settings())
  button(root,'Tap to walk: '+(tapToWalk?'On':'Off'),()=>{tapToWalk=!tapToWalk;if(!tapToWalk)tapWalk.cancel();save('tapWalk',tapToWalk);log('settings',{key:'tapWalk',value:tapToWalk});menu()})
  button(root,'Route journal',()=>session.show())
  button(root,'Change name',()=>{
    const form=panel('Public display name'), input=add(form,'input','')
    input.value=player.name;input.maxLength=24;input.setAttribute('aria-label','Display name')
    button(form,'Save',()=>{const s=input.value.trim();if(s){player.name=s;save('name',s);api.pose();close()}})
  })
  button(root,hide?'Show frozen players':'Hide frozen players',()=>{hide=!hide;save('hide',hide);menu()})
  button(root,'Personal records',()=>boards(api))
  button(root,'My friends',()=>friends(api,menu)).disabled=!api.contacts.unlock()
  button(root,'Room safety',()=>roomSafety(api,menu))
  link(root,'Launchpad ↗','/try/store/')
  add(root,'h3',(place?'In the room · ':'In the hotel · ')+(api.people().length+1))
  for(const p of api.people()){
    const line=add(root,'div',api.contacts.label(p)+' · '+api.room(p.x,p.y)+' ');line.className='people'
    button(line,'Private contact',()=>editContact(api,menu,p)).disabled=!api.contacts.unlock()
    if(p.game==='rally'&&p.view&&api.read('rally',{}).turn===p.id)button(line,'Watch Rally',()=>launch(api.catalog[0],true))
    if(p.game)button(line,'Open '+p.game,()=>launch(api.catalog.find(g=>g.id===p.game)))
    const k='mute.'+p.id
    button(line,local(k,false)?'Unmute':'Mute chat',()=>{save(k,!local(k,false));clearSpeaker(p.id);menu()})
    button(line,'Block',()=>roomSafety(api,menu,p))
  }
  add(root,'small','Names are self-chosen. The room records activity, positions and chat. Device history can be managed in Route journal.')
  if(place)add(root,'small','Launchpad games and public feedback use their own services outside this room.')
  for(const s of chat.slice(-12)){
    if(api.safety.hidden(s.id)||local('mute.'+s.id,false))continue
    const row=add(root,'p',api.contacts.label(s)+' · '+s.text)
    if(s.id!==player.id&&s.proof)button(row,'Report',()=>roomSafety(api,menu,null,s))
  }
}
function cards(table){
  const root=panel('Table deck')
  const output=add(root,'div','');output.className='card'
  function show(state){
    const n=state?.deck[state.index-1]
    output.textContent=n==null?'♠':'A23456789TJQK'[n%13]+'♠♥♦♣'[Math.floor(n/13)]
    output.style.color=n>=13&&n<39?'#bc2950':'#241942'
  }
  show(api.read('cards'));api.watch('cards',show)
  button(root,'Draw',()=>{
    const deck=api.read('cards')
    if(!deck||deck.index===52)return shuffle()
    api.write('cards',{...deck,index:deck.index+1})
  })
  function shuffle(){
    const deck=Array.from({length:52},(_,i)=>i)
    for(let i=51;i>0;i--){const j=Math.floor(Math.random()*(i+1));[deck[i],deck[j]]=[deck[j],deck[i]]}
    api.write('cards',{deck,index:1})
  }
  button(root,'Shuffle',shuffle)
  if(table.booth)button(root,'Dress booth',()=>decorate(api,table,hotel))
}
function interact(o=active){
  if(dialog.open||!compose.hidden||tube.riding())return
  log('input',{action:'interact',key:o?.kind})
  if(atmo.kick(player.jump>0))return
  if(travel.seat()){travel.stand();return}
  if(!o){say('Move a little closer');return}
  if(o.station&&tube.act(o))return
  api.sound('click')
  const kind=o.activity||o.kind
  if(o.kind==='chair'){travel.sit(o);emoteUntil=0}
  if(['crt','fridge','pool','chess'].includes(kind))return backroom(kind,api)
  if(atmo.act(o))return
  switch(kind){
    case 'desk':{
      const root=panel('Reception')
      add(root,'p','Welcome to Super. Walk north for the arcade, east to the pitches, or around the corner for the bar. Press X near an object to use it.')
      button(root,'Meet people',menu)
      button(root,'Postcards',()=>postcards(api))
      button(root,'Bar',()=>atmo.act({kind:'bar'}))
      const discuss=button(root,'Public feedback',()=>launch({id:'irc',title:'Public feedback · Super',
        launch:'/try/player/?app=irc&room=links&target=id%3Aapp%2Fsuper'}))
      discuss.disabled=!api.online()
      add(root,'small',discuss.disabled?'Reconnect to open the public discussion.':'Messages in this discussion are public. Leave out personal details.')
      link(root,'Track development ↗','https://github.com/developing-today/code/issues/27657')
      link(root,'Community ↗','/try/community/')
      break
    }
    case 'shop':wardrobe(api);break
    case 'cabinet':launch(o.game);break
    case 'cards':cards(o);break
    case 'table':if(o.booth)decorate(api,o,hotel);break
    case 'sink':say('The tap drips.');break
    case 'locked':say('Locked');break
  }
}
const colors=['#ff8059','#58c6f7','#ad96ff','#74f3c5','#ffc456','#f588cf','#97ce64']
function startInput(){
  function talk(){if(!dialog.open){release();compose.hidden=false;field.focus()}}
  function dismiss(){compose.hidden=true;field.value='';canvas.focus()}
  $('talk').onclick=talk;$('menu').onclick=menu;$('cancel').onclick=dismiss
  compose.onsubmit=e=>{
    e.preventDefault()
    const text=field.value.trim()
    if(text&&api.chat(text)){log('chat',{action:'send'});dismiss()}
  }
  const fast=()=>held.has('shift')
  const jump=()=>{travel.jump(fast());log('input',{action:'jump'})}
  const mappings={arrowup:'w',arrowdown:'s',arrowleft:'a',arrowright:'d'}
  function key(e){const k=e.key.toLowerCase();return mappings[k]||k}
  addEventListener('keydown',e=>{
    if(dialog.open)return
    if(!compose.hidden){if(e.key==='Escape')dismiss();return}
    if(e.ctrlKey||e.altKey||e.metaKey||e.isComposing)return
    const k=key(e)
    if(k==='r'){e.preventDefault();if(!e.repeat)readRoom();return}
    if(!['w','a','s','d','x',' ','shift','enter','escape'].includes(k))return
    if(e.target.tagName==='BUTTON'&&(k==='enter'||k===' '))return
    e.preventDefault()
    if(e.repeat)return
    held.add(k);log('input',{key:k,phase:'down'})
    if(k==='x')interact()
    if(k===' '&&!tube.riding())jump()
    if(k==='enter')talk()
    if(k==='escape')menu()
  })
  addEventListener('keyup',e=>{const k=key(e);if(held.delete(k))log('input',{key:k,phase:'up'})})
  addEventListener('blur',release)
  document.addEventListener('visibilitychange',()=>{release();log(document.hidden?'pause':'resume',{action:'visibility'})})
  function pointer(el,start,end){
    el.oncontextmenu=e=>e.preventDefault()
    el.onpointerdown=e=>{e.preventDefault();el.setPointerCapture(e.pointerId);start(e)}
    el.onlostpointercapture=end
  }
  $('act').onclick=()=>interact()
  $('jump').onclick=()=>{if(!tube.riding())jump()}
  pointer($('run'),()=>{held.add('shift');log('input',{key:'shift',phase:'down'});$('run').classList.add('active')},()=>{held.delete('shift');log('input',{key:'shift',phase:'up'});$('run').classList.remove('active')})
  const stick=$('stick')
  function steer(e){
    if(!stick.hasPointerCapture(e.pointerId))return
    const r=stick.getBoundingClientRect(),x=e.clientX-r.x-r.width/2,y=e.clientY-r.y-r.height/2
    const scale=Math.max(36,Math.hypot(x,y))
    joy.x=x/scale;joy.y=y/scale
    stick.firstElementChild.style.transform='translate('+joy.x*32+'px,'+joy.y*32+'px)'
    log('input',{action:'stick',x:joy.x,y:joy.y})
  }
  pointer(stick,steer,()=>{joy.x=joy.y=0;stick.firstElementChild.style.transform='';log('input',{action:'stick',x:0,y:0})})
  stick.onpointermove=steer
  canvas.onpointerdown=e=>{
    if(dialog.open||!compose.hidden||tube.riding())return
    const pos={x:cam.x+(e.clientX-innerWidth/2)/zoom,y:cam.y+(e.clientY-innerHeight/2)/zoom}
    const o=near(pos,nearby.filter(o=>gap(player,o)<88))
    if(o&&gap(pos,o)<48){tapWalk.cancel();interact(o);return}
    if(tapToWalk&&!api.validating()&&player.emote!=='fall'){
      const visibleObjs=player.y<220?tube.objects(pos.x,pos.y):hotel.objects
      const tappedObj=near(pos,visibleObjs)
      const hit=tappedObj&&gap(pos,tappedObj)<48?tappedObj:null
      tapWalk.set(hit?{x:hit.x,y:hit.y}:pos,hit,hit?obj=>interact(obj):null)
    }
  }
  return ()=>({x:joy.x+Number(held.has('d'))-Number(held.has('a')),y:joy.y+Number(held.has('s'))-Number(held.has('w')),fast:fast()})
}

let refreshArcade
let cam={...spawn},zoom=1,nearby=[],previous=0,lastPose=0,lastSample='',lastRoom='',directions,hotel,sprites
const within=(v,l,r)=>l>r?(l+r)/2:Math.min(r,Math.max(l,v))
const placed=[],wraps=new Map()
let labelView,marks,chrome
const staticMarks=matchMedia('(prefers-reduced-motion: reduce)').matches
function tag(p,t,offset,accent){
  if(!t)return
  ctx.font='bold 13px system-ui';ctx.textAlign='center';ctx.textBaseline='middle'
  const width=Math.min(224,Math.floor(labelView.right-labelView.left)-20)
  if(width<10)return
  const key=width+'|'+accent+'|'+t
  let shape=wraps.get(key)
  if(!shape){
    const measure=s=>ctx.measureText(s).width
    const lines=wrapBubble(t,measure,width,accent?4:1)
    shape={w:18+Math.min(width,Math.max(0,...lines.map(measure))),h:6+16*lines.length,lines}
    if(wraps.size>=256)wraps.delete(wraps.keys().next().value)
    wraps.set(key,shape)
  }
  const {w,h,lines}=shape
  const box=placeLabel(p.x,p.y-p.jump-offset+11,w,h,labelView,placed)
  if(!box)return
  ctx.fillStyle=accent?(chrome?.badgeText??'#fff2cf'):(chrome?.badgeBg??'#171126e6')
  ctx.beginPath();ctx.roundRect(box.left,box.top,w,h,7);ctx.fill()
  if(accent){
    const tail=Math.min(box.right-10,Math.max(box.left+10,p.x))
    ctx.beginPath();ctx.moveTo(tail-3,box.bottom-1);ctx.lineTo(tail+3,box.bottom-1)
    ctx.lineTo(tail,box.bottom+3);ctx.fill()
  }
  ctx.fillStyle=accent?(chrome?.badgeBg??'#161124'):(chrome?.badgeText??'#fff1da')
  for(let i=0;i<lines.length;i++)ctx.fillText(lines[i],box.x,box.top+11+16*i)
}
function render(dt){
  const dpr=Math.min(2,devicePixelRatio||1),W=innerWidth,H=innerHeight
  if(canvas.width!==Math.round(W*dpr)||canvas.height!==Math.round(H*dpr)){canvas.width=Math.round(W*dpr);canvas.height=Math.round(H*dpr)}
  zoom=within(Math.min(W/660,H/530),.88,1.56)
  const w=W/zoom,h=H/zoom,warehouse=player.y<220
  let x=player.x,y=player.y
  if(!warehouse){
    const b=hotel.bounds(x,y)
    x=within(x,b.left+w/2,b.right-w/2);y=within(y,b.top+h/2,b.bottom-h/2)
    // Keep the full silhouette visible on the near side of a door.
    x=within(x,player.x-w/2+55,player.x+w/2-55)
    y=within(y,player.y-h/2+50,player.y+h/2-Math.min(195,h*.46))
  }
  const snap=tube.riding()||Math.hypot(x-cam.x,y-cam.y)>1300
  const weight=snap?1:1-Math.exp(-dt*9)
  cam.x+=(x-cam.x)*weight;cam.y+=(y-cam.y)*weight
  x=cam.x;y=cam.y
  const scale=dpr*zoom
  ctx.setTransform(scale,0,0,scale,Math.round((w/2-x)*scale),Math.round((h/2-y)*scale))
  ctx.imageSmoothingEnabled=false;ctx.fillStyle='#130e22';ctx.fillRect(x-w/2-2,y-h/2-2,w+4,h+4)
  const scene=[ctx,x,y,w,h]
  if(y+h/2>=220)hotel.draw(...scene)
  if(y-h/2<=220&&x+w/2> -544)tube.draw(...scene)
  const visible=o=>Math.abs(x-o.x)<w/2+(o.w||0)/2+110&&Math.abs(y-o.y)<h/2+(o.h||0)/2+160
  const actors=[...(!api.online()&&hide?[]:api.people().filter(visible)),player]
  const drawables=y+h/2>=180?hotel.objects.filter(visible):[]
  if(y+h/2>=220)atmo.draw(...scene)
  for(const o of [...drawables,...actors].sort((a,b)=>a.y-b.y)){
    if(o.kind){hotel.paint(ctx,o);continue}
    if(o===player&&tube.riding())continue
    ctx.save()
    if(o!==player&&!api.online())ctx.filter='grayscale(1)'
    if(o!==player&&o.ride){tube.drawRemote(ctx,o,sprites.avatar);ctx.restore();continue}
    const chair=o===player&&travel.seat()
    sprites.avatar(ctx,chair?{...o,x:chair.x,y:chair.y}:o);ctx.restore()
  }
  if(tube.riding())tube.drawRide(ctx,(c,x,y)=>sprites.avatar(c,{...player,x,y}))
  if(y+h/2>=220)atmo.effects(...scene)
  placed.length=0
  labelView={left:x-w/2+6,right:x+w/2-6,top:y-h/2+4,bottom:y+h/2}
  const time=performance.now(),visibleActors=[]
  for(const p of actors.reverse()){
    if((p===player&&tube.riding())||p.ride)continue
    if(Math.abs(p.x-x)>w/2+14)continue
    tag(p,api.contacts.label(p,true),66,false)
    visibleActors.push(p)
  }
  // Give every visible speaker a turn before placing older bubbles.
  for(let i=0;i<3;i++)for(const p of visibleActors){
    const line=bubbles.lines(p.id,time)[i]
    if(line)tag(p,line.text,92,true)
  }
  for(const p of visibleActors){
    const trophy=p.emote==='trophy'
    if(!trophy&&!stickers.includes(p.emote))continue
    if(!marks){tag(p,trophy?'🏆 Court top ten':p.emote,92,true);continue}
    const box=placeLabel(p.x,p.y-(p.jump||0)-81,trophy?112:30,trophy?45:40,labelView,placed)
    if(!box)continue
    ctx.save()
    const frozen=p!==player&&!api.online()
    if(frozen)ctx.filter='grayscale(1)'
    marks.drawMark(ctx,p,box,time,staticMarks||frozen)
    ctx.restore()
  }
  const dest=tapWalk.target()
  if(dest){
    const pulse=11+Math.sin(time/140)*3
    ctx.save()
    ctx.strokeStyle='#7bf6d1'
    ctx.lineWidth=2
    ctx.beginPath();ctx.ellipse(dest.x,dest.y,pulse,pulse*.55,0,0,Math.PI*2);ctx.stroke()
    ctx.restore()
  }
  canvas.dataset.x=Math.round(player.x);canvas.dataset.y=Math.round(player.y)
}
function frame(t){
  if(roomClosed)return
  const dt=Math.max(0,Math.min(.05,(t-previous)/1000));previous=t
  const input=directions()
  atmo.step(dt);player.drunk=atmo.drunk()
  const p=player
  nearby=p.y<220?tube.objects(p.x,p.y):hotel.objects.filter(o=>Math.abs(p.x-o.x)<o.w/2+170&&Math.abs(p.y-o.y)<o.h/2+170)
  const canMove=!api.validating()&&!dialog.open&&compose.hidden&&!tube.riding()&&p.emote!=='fall'
  if(!canMove)tapWalk.cancel()
  const effectiveInput=canMove?tapWalk.steer(dt,input):input
  if(!tube.step(dt,effectiveInput)&&!api.validating()&&!dialog.open&&compose.hidden){
    travel.step(dt,effectiveInput,nearby)
    if(canMove)tapWalk.afterStep(dt,p.moving)
  }
  else p.moving=false
  if(p.emote==='fall'||p.emote==='sit')emoteUntil=0
  else if((emoteUntil&&t>=emoteUntil)||interrupt(p.emote,p.moving,p.jump>0)||tube.riding()){
    p.emote='';emoteUntil=0
  }
  active=near(p,nearby)
  if(t-lastPose>=150){
    api.contacts.poll()
    refreshArcade()
    api.pose();lastPose=t
    session.capture(t,p,api.people(),api.online())
    const pose={x:Math.round(p.x),y:Math.round(p.y),jump:Math.round(p.jump),emote:p.emote,game:p.game}
    const s=JSON.stringify(pose)
    if(s!==lastSample){log('pose',pose);lastSample=s}
    const zone=api.room(p.x,p.y)
    if(zone!==lastRoom){visit(api,zone);lastRoom=zone}
    $('room').textContent=zone
    $('status').textContent=api.validating()?'Checking route…':api.online()?'● Online · '+(api.people().length+1):'○ Offline *'
  }
  const hint=t<till?notice:tube.riding()?'':travel.seat()?'X · Stand':active?'X · '+active.label:''
  if(hint!==$('hint').textContent)$('hint').textContent=hint
  if(ctx)render(dt)
  requestAnimationFrame(frame)
}
async function boot(){
  // Match the HTML preload's CORS and same-origin credentials defaults.
  // Never put the personalized response in the service worker's shell cache.
  const store=await fetch('/try/store/api',{signal:AbortSignal.timeout(3000)}).then(r=>r.json()).catch(()=>null)
  scope=hotelScope(store?.actor)
  if(destination&&(destination.invalid||!account(scope)||!navigator.onLine))return roomDenied()
  const listings=store?.listings?.filter(x=>x.namespace==='id'&&!x.hidden).map(({id,title,launch,namespace,featured})=>({id,title,launch,namespace,featured:featured===true}))
  if(listings?.length)save('catalog',listings)
  const available=listings?.length?listings:local('catalog',[])
  api.catalog=catalog(available.filter(o=>o.id!=='lanterns'))
  api.catalog.push({id:'lanterns',title:'Lanterns'})
  const id=scope==='guest'?local('seed','u-'+crypto.randomUUID().replaceAll('-','').repeat(2)):scope
  save('seed',id)
  const n=parseInt(id.slice(-6),16)||101
  Object.assign(player,{id,name:local('name',store?.actor?.alias||defaultAlias(n)),color:local('color',colors[n%colors.length]),avatar:store?.actor?.avatar||encodePortrait(portraitFor(id)),hue:n%360})
  hide=local('hide',false)
  tapToWalk=local('tapWalk',false)
  Object.assign(api,connect(api,destination))
  api.contacts=contacts(api,()=>{$('spoken').textContent=''})
  addEventListener('storage',api.contacts.storage)
  document.addEventListener('visibilitychange',api.contacts.poll)
  addEventListener('pagehide',api.contacts.lock)
  if(place){
    $('exit').hidden=true
    dialog.oncancel=e=>e.preventDefault()
    roomGate(api,'Entering room','Checking access…')
    const timeout=setTimeout(()=>{api.stop();roomDenied()},15000)
    const admitted=await api.rooms.ready
    clearTimeout(timeout)
    if(!admitted||roomClosed)return
    close()
    document.querySelector('.sign b').textContent='ROOM'
    $('exit').hidden=false
    dialog.oncancel=e=>{e.preventDefault();close()}
    $('talk').setAttribute('aria-label','Chat in this room')
    field.setAttribute('aria-label','Room message')
    field.placeholder='Message this room'
    compose.querySelector('small').textContent='This room records chat.'
  }
  session=journal(api)
  api.skin=skin(api);api.palette=api.skin.palette
  sprites=art(api);api.cabinet=sprites.cabinet;api.avatar=sprites.avatar
  hotel=floor(api);api.objects=hotel.objects;api.room=hotel.room
  for(const o of hotel.objects)if(api.skin.labels[o.kind])o.label=api.skin.labels[o.kind]
  tube=warehouse(api);atmo=atmosphere(api);travel=movement(player,api)
  cam={x:player.x,y:player.y}
  refreshArcade=arcadeRefresh(api,available.filter(o=>o.featured===true).map(o=>o.id))
  refreshArcade()
  directions=startInput()
  log('start',{game:'super'});log('settings',{sound:!atmo.muted()})
  say((api.rooms.current()?.name||'Public room')+' · Chat and movement are recorded')
  requestAnimationFrame(t=>{
    if(roomClosed)return
    frame(t)
    if(!ctx){readRoom();return}
    performance.mark('super:first-frame')
    import('./marks.mjs').then(module=>{
      chrome=module.chrome(api.skin.id)
      marks=module
    }).catch(()=>{})
  })
  if('serviceWorker' in navigator)navigator.serviceWorker.register('./sw.mjs',{scope:'./'}).catch(()=>{})
  addEventListener('pagehide',e=>{if(!e.persisted){clean();log('end',{game:'super'});session.stop();api.stop()}})
}
boot().catch(e=>{$('hint').textContent='Could not enter Super. Reload to try again.';console.error(e)})
