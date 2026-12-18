// Server only. No public endpoint accepts an internal admission header.
export const address=id=>typeof id==='string'&&/^u-[a-f0-9]{32}$/.test(id)
const denied=()=>new Response('Place unavailable',{status:403})
const internal='https://super.internal/registered'

// Consult a single fixed object before resolving any caller-selected place.
// Only the actual signed-in owner can allocate its one directory row.
export function directory(sql,request){
  const owner=request.headers.get('X-Super-Place')
  const actor=request.headers.get('X-Super-Actor')
  if(request.url!==internal||!address(owner)||!address(actor))return denied()
  sql.exec('CREATE TABLE IF NOT EXISTS places(owner TEXT PRIMARY KEY)')
  if(actor===owner)sql.exec('INSERT OR IGNORE INTO places(owner) VALUES(?)',owner)
  else if(![...sql.exec('SELECT 1 FROM places WHERE owner=?',owner)].length)return denied()
  return new Response(null,{status:204})
}

export async function routePlace(url,namespace,headers,identity){
  const owners=url.searchParams.getAll('place'),owner=owners[0]
  if(owners.length!==1||!address(owner)||typeof identity!=='string'||!/^u-[0-9a-f]{64}$/.test(identity)||
    identity==='u-'+'0'.repeat(64))
    return denied()
  headers.set('X-Super-Place',owner)
  const gate=namespace.get(namespace.idFromName('places-v1'))
  const lookup=new Headers(headers)
  lookup.delete('Upgrade')
  const res=await gate.fetch(new Request(internal,{method:'POST',headers:lookup}))
  if(res.status!==204)return denied()
  const room=namespace.get(namespace.idFromName('place-v1:'+owner))
  return room.fetch(new Request(url.origin+url.pathname,{headers}))
}

const hex=bytes=>Array.from(bytes,b=>b.toString(16).padStart(2,'0')).join('')
export async function proof(invite){
  if(typeof invite!=='string'||!/^[a-f0-9]{64}$/.test(invite))return null
  const bytes=new TextEncoder().encode('super-invite-v1:'+invite)
  return hex(new Uint8Array(await crypto.subtle.digest('SHA-256',bytes)))
}
export async function generate(){
  const invite=hex(crypto.getRandomValues(new Uint8Array(32)))
  return {invite,hash:await proof(invite)}
}

export function loadPlace(sql,owner){
  if(!address(owner))throw Error('Invalid room binding')
  sql.exec('CREATE TABLE IF NOT EXISTS place_settings(id INTEGER PRIMARY KEY CHECK(id=1), policy TEXT NOT NULL)')
  const [row]=sql.exec('SELECT policy FROM place_settings WHERE id=1')
  const place=row?JSON.parse(row.policy):{owner,name:'Side room',public:false,rev:0,allow:[],block:[],epoch:0,hash:null}
  if(place.owner!==owner)throw Error('Room binding changed')
  return place
}

export function visible(place,actor){
  const {owner,name,rev}=place
  return {owner,name,rev,public:place.public,...(actor===owner?{
    allow:place.allow,block:place.block,invited:!!place.hash
  }:{})}
}
export function permits(place,actor,ticket){
  return address(actor)&&(actor===place.owner||(!place.block.includes(actor)&&(
    place.public||place.allow.includes(actor)||(place.hash!==null&&ticket===place.epoch))))
}
export function admitted(place,actor,hash){
  const ticket=hash&&hash===place.hash?place.epoch:0
  return permits(place,actor,ticket)?ticket:null
}

const validList=(list,owner)=>Array.isArray(list)&&list.length<=64&&
  list.every(id=>address(id)&&id!==owner)&&new Set(list).size===list.length
function configure(m,owner) {
  if(typeof m.name!=='string'||!m.name.trim()||m.name.length>40||
    /[\p{Cc}\p{Cs}\p{Bidi_Control}]/u.test(m.name)||typeof m.public!=='boolean'||
    !validList(m.allow,owner)||!validList(m.block,owner)||m.allow.some(id=>m.block.includes(id)))return null
  return {name:m.name.trim(),public:m.public,allow:m.allow,block:m.block}
}
// The caller must re-read policy inside the same transaction after key generation.
export function changePlace(sql,place,actor,m,rotation){
  const {owner,rev}=place
  if(actor!==owner)return {error:'Owner only.'}
  if(m.rev!==rev)return {error:'Settings changed. Check the current settings.'}
  const keys=['type','op','request','rev']
  let patch
  if(m.op==='configure') {
    keys.push('name','public','allow','block')
    patch=configure(m,owner)
  } else if(m.op==='rotate'&&rotation)patch={epoch:place.epoch+1,hash:rotation.hash}
  else if(m.op==='revoke')patch={epoch:place.epoch+1,hash:null}
  if(!patch||Object.keys(m).some(k=>!keys.includes(k)))return {error:'Invalid settings.'}
  const next={...place,...patch,rev:rev+1}
  sql.exec('INSERT OR REPLACE INTO place_settings VALUES(1,?)',JSON.stringify(next))
  return {next,invite:m.op==='rotate'?rotation.invite:undefined}
}
