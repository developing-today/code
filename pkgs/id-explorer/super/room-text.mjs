// Fixed vocabulary keeps arbitrary names, message bodies and addresses out
// of terminal output. The hotel is north-up. Footprints use world pixels.
const rooms=['Reception','Bar','Atrium','Arcade','Hall','Backroom','Den','Warehouse']
const names={
  desk:'Reception desk',bar:'Bar',shop:'Shop',jukebox:'Jukebox',music:'Music station',
  pool:'Pool table',chess:'Chessboard',crt:'Computer',fridge:'Fridge',sink:'Sink',
  cards:'Card table',chair:'Seat',table:'Table',cabinet:'Game cabinet',gate:'Gate',
  button:'Switch',locked:'Locked door',net:'Goal',fire:'Fireplace',window:'Window',
  plant:'Plant',wall:'Wall',shelf:'Shelf',crate:'Crate',lamp:'Lamp',
  terminal:'Map terminal',tube:'Tube',iris:'Floor iris'
}
const small=s=>typeof s==='string'&&s.length>0&&s.length<=32
const validID=s=>typeof s==='string'&&s.length<=96&&/^[A-Za-z0-9_-]+$/.test(s)
const point=p=>Number.isFinite(p?.x)&&Number.isFinite(p.y)&&Math.abs(p.x)<2**43&&Math.abs(p.y)<2**43
const dimension=n=>Number.isFinite(n)&&n>0&&n<=8192
const privateRow=p=>p.hidden||p.private||p.blocked||p.muted||p.visible===false

function sameRoom(o,frame,roomAt) {
  if(o.room!==undefined&&o.room!==frame.room)return false
  return roomAt?roomAt(o.x,o.y)===frame.room:o.room===frame.room
}

function direction(x,y) {
  if(!x&&!y)return 'Here'
  const east=x>0?'east':'west',north=y>0?'South':'North'
  if(Math.abs(y)>2.414214*Math.abs(x))return north
  if(Math.abs(x)>2.414214*Math.abs(y))return x>0?'East':'West'
  return north+east
}

function landmark(o,frame,roomAt) {
  if(!o||privateRow(o)||!small(o.kind)||!Object.hasOwn(names,o.kind))return
  if(!point(o)||!dimension(o.w)||!dimension(o.h)||!sameRoom(o,frame,roomAt))return
  const x=o.x-frame.player.x,y=o.y-frame.player.y
  const dx=Math.max(0,Math.abs(x)-o.w/2),dy=Math.max(0,Math.abs(y)-o.h/2)
  const d=dx*dx+dy*dy
  if(d>220*220)return
  const type=o.kind==='chair'&&(o.activity==='chess'||o.activity==='crt')?o.activity:o.kind
  const label=names[type]
  const where=direction(Math.sign(x)*dx,Math.sign(y)*dy)
  return {d,label,where,reach:d<86*86}
}

function guests(frame,visible,roomAt) {
  if(frame.online!==true||frame.hidePeople||typeof visible!=='function'||!validID(frame.player.id))return
  const rows=frame.people
  if(!Array.isArray(rows)||rows.length>96)return
  const ids=new Set()
  for(const p of rows) {
    if(!p||!validID(p.id)||p.id===frame.player.id||ids.has(p.id))continue
    if(visible(p.id)!==true||privateRow(p)||p.ride||!point(p)||!sameRoom(p,frame,roomAt))continue
    const dx=p.x-frame.player.x,dy=p.y-frame.player.y
    if(dx*dx+dy*dy<=220*220)ids.add(p.id)
  }
  if(ids.size)return ids.size===1?'One guest nearby.':ids.size+' guests nearby.'
}

// Callbacks must be pure synchronous lookups. Only an explicit true can
// include a peer. A policy failure suppresses the complete guest count.
export function projectRoom(frame,{maxBytes=384,roomAt,visible}={}) {
  if(!Number.isSafeInteger(maxBytes)||maxBytes<0)throw RangeError('Invalid byte budget')
  const budget=Math.min(maxBytes,768)
  let text=''
  function add(line) {
    const next=text?text+'\n'+line:line
    if(next.length>budget)return false
    text=next
    return true
  }
  if(!point(frame?.player)||!small(frame.room)||!rooms.includes(frame.room)||
     (roomAt&&roomAt(frame.player.x,frame.player.y)!==frame.room)){
    add('Location unavailable.')
    return text
  }
  const status=frame.validating?'Checking route':frame.online===true?'Online':'Offline'
  if(!add(frame.room+'. '+status+'.')||frame.validating)return text
  if(frame.riding){add('In transit.');return text}
  const rows=frame.nearby
  const closest=new Map()
  let active
  if(Array.isArray(rows)&&rows.length<=128)for(const o of rows){
    const candidate=landmark(o,frame,roomAt)
    if(!candidate)continue
    const {label,where,d,reach}=candidate
    if(o===frame.active&&reach&&o.kind!=='wall')active=candidate
    const previous=closest.get(label)
    if(!previous||d<previous.d||d===previous.d&&where<previous.where)closest.set(label,candidate)
  }
  if(frame.seated){if(!add('X to stand.'))return text}
  else if(active&&!add('Press X. '+active.label+'. '+active.where+'.'))return text
  let count
  try{count=guests(frame,visible,roomAt)}catch{/* No permission decision. */}
  if(count&&!add(count))return text
  const items=[...closest.values()].sort((a,b)=>a.d-b.d||(a.label<b.label?-1:a.label>b.label?1:0))
  let shown=0
  for(const item of items){
    if(!frame.seated&&active?.label===item.label)continue
    if(shown===6||!add(item.where+'. '+item.label+'.'))break
    shown++
  }
  return text
}

// A user-initiated snapshot. No live polling or extra scene enumeration.
export function openRoomText(api,getFrame) {
  const root=api.panel('Read the room')
  const make=(tag,parent=root)=>{
    const node=root.ownerDocument.createElement(tag)
    parent.append(node)
    return node
  }
  const output=make('p')
  output.tabIndex=-1
  output.style.whiteSpace='pre-line'
  const refresh=make('button')
  refresh.type='button'
  refresh.textContent='Refresh'
  const label=make('label'),include=make('input',label)
  include.type='checkbox'
  include.checked=false
  label.append(' Include nearby guest count')
  make('p').textContent='Close to move with the arrow keys. North is up. X uses the closest action.'
  function update(){
    const {nearby,active,seated,riding}=getFrame()
    const player=api.player,online=api.online(),validating=api.validating()
    const show=include.checked&&online&&!validating&&!riding
    const room=api.room(player.x,player.y)
    output.textContent=projectRoom({player,online,validating,room,nearby,active,seated,riding,
      people:show?api.people():undefined},{
      roomAt:api.room,
      visible:id=>api.safety?.hidden(id)===false&&api.local('mute.'+id,false)===false
    })
    output.focus()
  }
  include.onchange=refresh.onclick=update
  update()
}

export function knownRooms() {
  return [...rooms]
}

export function isKnownRoom(name) {
  return typeof name==='string'&&rooms.includes(name)
}

export function compassDirection(dx,dy) {
  if(!Number.isFinite(dx)||!Number.isFinite(dy))return 'Here'
  return direction(dx,dy)
}
