// Server only. No public endpoint accepts an internal admission header.
import {sha256Hex,timingSafeEqualHex} from './avatars/achievements.mjs'
import {isNpcId,isReservedServiceId} from './themes/roles.mjs'

export const address=id=>typeof id==='string'&&/^u-[a-f0-9]{32}$/.test(id)&&!isNpcId(id)&&!isReservedServiceId(id)
export const DEFAULT_DIRECTORY_QUOTA=100000
export const DEFAULT_LOOKUP_LIMIT=60
const LOOKUP_WINDOW_MS=60000
const PLACE_ID_RE=/^[a-z0-9_-]{1,32}$/
const ACHIEVEMENT_ID_RE=/^[a-z][a-z0-9_]{1,47}$/
const HEX64_RE=/^[a-f0-9]{64}$/
const PBKDF2_PREFIX='pbkdf2-sha256'
const PBKDF2_ITERATIONS=100000
const PBKDF2_MIN_ITERATIONS=10000
const PBKDF2_RE=/^pbkdf2-sha256\$([1-9]\d{0,6})\$([a-f0-9]{32})\$([a-f0-9]{64})$/
export const isValidPasswordHash=h=>{
  if(typeof h!=='string')return false
  if(HEX64_RE.test(h))return true
  const m=PBKDF2_RE.exec(h)
  if(!m)return false
  const iters=Number(m[1])
  return Number.isSafeInteger(iters)&&iters>=PBKDF2_MIN_ITERATIONS&&iters<=PBKDF2_ITERATIONS
}
export const TRANSFER_TOKEN_RE=/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/
const validTransferToken=t=>typeof t==='string'&&TRANSFER_TOKEN_RE.test(t)
const DENIED_RESPONSE=()=>new Response('Place unavailable',{status:403})
const INTERNAL_ORIGIN='https://super.internal'
const INTERNAL_REGISTERED=INTERNAL_ORIGIN+'/registered'

export function prefixShard(owner,buckets=16){
  if(!address(owner)||!Number.isInteger(buckets)||buckets<1||buckets>4096)throw RangeError('Invalid shard request')
  const val=Number.parseInt(owner.slice(2,6),16)
  return val%buckets
}

function ensurePlacesSchema(sql){
  sql.exec('CREATE TABLE IF NOT EXISTS places(owner TEXT PRIMARY KEY)')
  const cols=new Set([...sql.exec('PRAGMA table_info(places)')].map(c=>c.name))
  if(!cols.has('created_at'))sql.exec('ALTER TABLE places ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0')
  if(!cols.has('updated_at'))sql.exec('ALTER TABLE places ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0')
  if(!cols.has('status'))sql.exec("ALTER TABLE places ADD COLUMN status TEXT NOT NULL DEFAULT 'active'")
  if(!cols.has('rev'))sql.exec('ALTER TABLE places ADD COLUMN rev INTEGER NOT NULL DEFAULT 0')
  if(!cols.has('deleted_at'))sql.exec('ALTER TABLE places ADD COLUMN deleted_at INTEGER')
  if(!cols.has('name'))sql.exec("ALTER TABLE places ADD COLUMN name TEXT NOT NULL DEFAULT 'Side room'")
  if(!cols.has('transferred_to'))sql.exec('ALTER TABLE places ADD COLUMN transferred_to TEXT')
  if(!cols.has('transfer_token'))sql.exec('ALTER TABLE places ADD COLUMN transfer_token TEXT')
  if(!cols.has('committed_transfer_token'))sql.exec('ALTER TABLE places ADD COLUMN committed_transfer_token TEXT')
  if(!cols.has('public'))try{sql.exec('ALTER TABLE places ADD COLUMN public INTEGER NOT NULL DEFAULT 0')}catch{}
  sql.exec('CREATE TABLE IF NOT EXISTS place_lookup_rates(actor TEXT PRIMARY KEY, window_start INTEGER NOT NULL, count INTEGER NOT NULL)')
  ensurePlaceCounts(sql)
}

// Rooms per status, kept by triggers so the quota check on every new
// allocation reads one small table instead of counting the whole directory
// (#27793). A store that cannot create triggers counts the table instead.
const countedStores=new WeakMap()
const COUNT_TRIGGERS=['places_count_insert','places_count_delete','places_count_status']
function ensurePlaceCounts(sql){
  if(countedStores.has(sql))return
  let counted=false
  try{
    sql.exec('CREATE TABLE IF NOT EXISTS place_counts(status TEXT PRIMARY KEY, n INTEGER NOT NULL)')
    const present=new Set([...sql.exec("SELECT name FROM sqlite_master WHERE type='trigger' AND tbl_name='places'")].map(r=>r.name))
    if(!COUNT_TRIGGERS.every(name=>present.has(name))){
      for(const name of COUNT_TRIGGERS)sql.exec(`DROP TRIGGER IF EXISTS ${name}`)
      sql.exec(`CREATE TRIGGER places_count_insert AFTER INSERT ON places BEGIN
        INSERT INTO place_counts(status,n) VALUES(NEW.status,1) ON CONFLICT(status) DO UPDATE SET n=n+1;
      END`)
      sql.exec(`CREATE TRIGGER places_count_delete AFTER DELETE ON places BEGIN
        UPDATE place_counts SET n=n-1 WHERE status=OLD.status;
      END`)
      sql.exec(`CREATE TRIGGER places_count_status AFTER UPDATE OF status ON places WHEN OLD.status IS NOT NEW.status BEGIN
        UPDATE place_counts SET n=n-1 WHERE status=OLD.status;
        INSERT INTO place_counts(status,n) VALUES(NEW.status,1) ON CONFLICT(status) DO UPDATE SET n=n+1;
      END`)
      // Rows written before the triggers existed are counted once, here.
      sql.exec('DELETE FROM place_counts')
      sql.exec('INSERT INTO place_counts(status,n) SELECT status,count(*) FROM places GROUP BY status')
    }
    counted=true
  }catch{counted=false}
  countedStores.set(sql,counted)
}

function placeCounts(sql){
  let rows=null
  // A rolled-back first transaction can take the count table with it: count
  // the directory this once and set the triggers up again next time.
  if(countedStores.get(sql)){
    try{rows=[...sql.exec('SELECT status,n FROM place_counts')]}catch{countedStores.delete(sql)}
  }
  rows??=[...sql.exec('SELECT status,count(*) AS n FROM places GROUP BY status')]
  const by=Object.fromEntries(rows.map(r=>[r.status,r.n]))
  const transferred=by.transferred??0
  const total=rows.reduce((sum,r)=>sum+r.n,0)-transferred
  return {total,active:by.active??0,deleted:by.deleted??0,transferred}
}

function checkLookupRate(sql,actor,now,limit=DEFAULT_LOOKUP_LIMIT){
  const [row]=sql.exec('SELECT window_start,count FROM place_lookup_rates WHERE actor=?',actor)
  if(!row||now-row.window_start>=LOOKUP_WINDOW_MS){
    sql.exec('INSERT OR REPLACE INTO place_lookup_rates(actor,window_start,count) VALUES(?,?,1)',actor,now)
    return true
  }
  if(row.count>=limit)return false
  sql.exec('UPDATE place_lookup_rates SET count=count+1 WHERE actor=?',actor)
  return true
}

// Consult a single fixed object before resolving any caller-selected place.
// Only the actual signed-in owner can allocate, delete, restore, or transfer its row.
export function directory(sql,request,opts={}){
  let parsed
  try{parsed=new URL(request.url)}catch{return DENIED_RESPONSE()}
  if(parsed.origin!==INTERNAL_ORIGIN)return DENIED_RESPONSE()
  const path=parsed.pathname
  const owner=request.headers.get('X-Super-Place')
  const actor=request.headers.get('X-Super-Actor')
  const now=Number.isFinite(opts.now)?opts.now:Date.now()
  const quota=Number.isInteger(opts.quota)&&opts.quota>0?opts.quota:DEFAULT_DIRECTORY_QUOTA
  const lookupLimit=Number.isInteger(opts.lookupLimit)&&opts.lookupLimit>0?opts.lookupLimit:DEFAULT_LOOKUP_LIMIT
  ensurePlacesSchema(sql)

  if(path==='/quota'){
    if(actor!==null&&!address(actor))return DENIED_RESPONSE()
    const {total,active,deleted,transferred}=placeCounts(sql)
    return Response.json({count:total,active,deleted,transferred,quota})
  }
  if(path==='/public'){
    const rows=[...sql.exec("SELECT owner,name,updated_at FROM places WHERE status='active' AND public=1 AND transfer_token IS NULL ORDER BY updated_at DESC LIMIT 50")]
    return Response.json({rooms:rows.map(r=>({owner:r.owner,name:r.name||'Side room',updatedAt:r.updated_at}))})
  }
  if(!address(owner)||!address(actor))return DENIED_RESPONSE()
  if(path==='/sync-meta'){
    if(actor!==owner)return DENIED_RESPONSE()
    const pub=request.headers.get('X-Super-Public')==='1'?1:0
    const rawName=request.headers.get('X-Super-Name')||''
    let name='Side room'
    try{
      const decoded=decodeURIComponent(rawName).trim().slice(0,40)
      if(decoded)name=decoded
    }catch{}
    sql.exec("UPDATE places SET public=?,name=?,updated_at=? WHERE owner=? AND status='active'",pub,name,now,owner)
    return new Response(null,{status:204})
  }

  if(path==='/registered'||path==='/lookup'){
    if(actor!==owner&&!checkLookupRate(sql,actor,now,lookupLimit))return new Response('Rate limited',{status:429})
    const [existing]=sql.exec('SELECT owner,status,rev,created_at,updated_at,deleted_at,name,transfer_token FROM places WHERE owner=?',owner)
    if(existing?.transfer_token!=null)return new Response('Place transfer in progress.',{status:409})
    if(existing?.status==='transferred')return DENIED_RESPONSE()
    if(actor===owner){
      if(!existing){
        if(request.headers.get('X-Super-Check-Only')==='1')return DENIED_RESPONSE()
        const {total}=placeCounts(sql)
        if(total>=quota)return new Response('Place quota reached',{status:507})
        sql.exec("INSERT INTO places(owner,created_at,updated_at,status,rev,deleted_at,name) VALUES(?,?,?,'active',0,NULL,'Side room')",owner,now,now)
      }
      if(path==='/lookup'){
        const [row]=sql.exec('SELECT owner,status,rev,created_at,updated_at,deleted_at,name FROM places WHERE owner=?',owner)
        return Response.json({place:row})
      }
      if(request.headers.get('X-Super-Check-Only')==='1'&&existing?.status==='active'&&existing.rev===0&&existing.transfer_token===null)
        return new Response(null,{status:204,headers:{'X-Super-Independent':'1'}})
      return new Response(null,{status:204})
    }
    if(!existing||existing.status==='deleted')return DENIED_RESPONSE()
    if(path==='/lookup')return Response.json({exists:true,status:existing.status})
    return new Response(null,{status:204})
  }

  if(path==='/delete'){
    if(actor!==owner)return DENIED_RESPONSE()
    const [existing]=sql.exec('SELECT owner,status,transfer_token FROM places WHERE owner=?',owner)
    if(!existing)return new Response('Place not found',{status:404})
    if(existing.transfer_token!=null)return new Response('Place transfer in progress.',{status:409})
    if(existing.status==='transferred')return DENIED_RESPONSE()
    sql.exec("UPDATE places SET status='deleted',deleted_at=?,updated_at=?,rev=rev+1 WHERE owner=?",now,now,owner)
    return Response.json({status:'deleted',owner,deletedAt:now})
  }
  if(path==='/deactivate'){
    if(actor!==owner)return DENIED_RESPONSE()
    const [existing]=sql.exec('SELECT owner,status,transfer_token FROM places WHERE owner=?',owner)
    if(!existing)return new Response('Place not found',{status:404})
    if(existing.transfer_token!=null)return new Response('Place transfer in progress.',{status:409})
    if(existing.status==='transferred'||existing.status==='deleted')return DENIED_RESPONSE()
    sql.exec("UPDATE places SET status='inactive',updated_at=?,rev=rev+1 WHERE owner=?",now,owner)
    return Response.json({status:'inactive',owner})
  }
  if(path==='/restore'){
    if(actor!==owner)return DENIED_RESPONSE()
    const [existing]=sql.exec('SELECT owner,status,transfer_token FROM places WHERE owner=?',owner)
    if(!existing)return DENIED_RESPONSE()
    if(existing.transfer_token!=null)return new Response('Place transfer in progress.',{status:409})
    if(existing.status!=='deleted'&&existing.status!=='inactive')return DENIED_RESPONSE()
    sql.exec("UPDATE places SET status='active',deleted_at=NULL,updated_at=?,rev=rev+1 WHERE owner=?",now,owner)
    return Response.json({status:'active',owner})
  }
  if(path==='/transfer'){
    if(actor!==owner)return DENIED_RESPONSE()
    const target=request.headers.get('X-Super-Target')
    if(!address(target)||target===owner)return new Response('Invalid target',{status:400})
    const token=request.headers.get('X-Super-Transfer-Token')
    if(token!==null&&!validTransferToken(token))return new Response('Invalid transfer token',{status:400})
    const [existing]=sql.exec('SELECT * FROM places WHERE owner=?',owner)
    if(existing?.transfer_token!=null)return new Response('Place transfer in progress.',{status:409})
    if(!existing||existing.status!=='active')return DENIED_RESPONSE()
    const [conflict]=sql.exec('SELECT transfer_token FROM places WHERE owner=?',target)
    if(conflict?.transfer_token!=null)return new Response('Place transfer in progress.',{status:409})
    if(conflict)return new Response('Target already owns a place',{status:409})
    // Tombstone oldOwner so reconnect never resurrects the transferred room.
    sql.exec("UPDATE places SET status='transferred',transferred_to=?,transfer_token=?,committed_transfer_token=NULL,updated_at=?,rev=rev+1 WHERE owner=?",target,token,now,owner)
    sql.exec("INSERT INTO places(owner,created_at,updated_at,status,rev,deleted_at,name,transferred_to,transfer_token,committed_transfer_token) VALUES(?,?,?,'active',0,NULL,?,NULL,?,NULL)",
      target,now,now,existing.name??'Side room',token)
    return Response.json({status:'transferred',from:owner,to:target})
  }
  if(path==='/transfer/commit'){
    if(actor!==owner)return DENIED_RESPONSE()
    const target=request.headers.get('X-Super-Target')
    if(!address(target)||target===owner)return new Response('Invalid target',{status:400})
    const token=request.headers.get('X-Super-Transfer-Token')
    if(!validTransferToken(token))return new Response('Transfer token mismatch',{status:409})
    const [oldRow]=sql.exec('SELECT owner,status,transferred_to,transfer_token,committed_transfer_token FROM places WHERE owner=?',owner)
    if(!oldRow||oldRow.status!=='transferred'||oldRow.transferred_to!==target)
      return new Response('Transfer token mismatch',{status:409})
    if(oldRow.transfer_token===null&&oldRow.committed_transfer_token===token)
      return Response.json({status:'committed',from:owner,to:target})
    if(!oldRow.transfer_token||oldRow.transfer_token!==token)
      return new Response('Transfer token mismatch',{status:409})
    const [tgtRow]=sql.exec('SELECT transfer_token FROM places WHERE owner=?',target)
    if(!tgtRow||tgtRow.transfer_token!==token)
      return new Response('Transfer token mismatch',{status:409})
    sql.exec('UPDATE places SET transfer_token=NULL,committed_transfer_token=? WHERE owner=? AND transfer_token=?',token,owner,token)
    sql.exec('UPDATE places SET transfer_token=NULL WHERE owner=? AND transfer_token=?',target,token)
    return Response.json({status:'committed',from:owner,to:target})
  }
  if(path==='/transfer/rollback'){
    if(actor!==owner)return DENIED_RESPONSE()
    const target=request.headers.get('X-Super-Target')
    if(!address(target)||target===owner)return new Response('Invalid target',{status:400})
    const token=request.headers.get('X-Super-Transfer-Token')
    const [oldRow]=sql.exec('SELECT owner,status,transferred_to,updated_at,transfer_token FROM places WHERE owner=?',owner)
    if(!oldRow||oldRow.status!=='transferred'||oldRow.transferred_to!==target)return DENIED_RESPONSE()
    if(!validTransferToken(token)||!oldRow.transfer_token||oldRow.transfer_token!==token)
      return new Response('Transfer rollback blocked',{status:409})
    const [tgtRow]=sql.exec('SELECT owner,status,rev,created_at,updated_at,transfer_token FROM places WHERE owner=?',target)
    if(tgtRow){
      if(tgtRow.status!=='active'||tgtRow.rev!==0||tgtRow.created_at!==oldRow.updated_at||tgtRow.updated_at!==oldRow.updated_at||tgtRow.transfer_token!==token)
        return new Response('Target room already modified',{status:409})
      sql.exec('DELETE FROM places WHERE owner=?',target)
    }
    sql.exec("UPDATE places SET status='active',transferred_to=NULL,transfer_token=NULL,committed_transfer_token=NULL,updated_at=?,rev=rev+1 WHERE owner=?",now,owner)
    return Response.json({status:'rolled_back',from:owner,to:target})
  }
  return DENIED_RESPONSE()
}

export async function routePlace(url,namespace,headers,identity){
  const owners=url.searchParams.getAll('place'),owner=owners[0]
  if(owners.length!==1||!address(owner)||typeof identity!=='string'||!/^u-[0-9a-f]{64}$/.test(identity)||
    identity==='u-'+'0'.repeat(64))
    return DENIED_RESPONSE()
  headers.set('X-Super-Place',owner)
  const gate=namespace.get(namespace.idFromName('places-v1'))
  const lookup=new Headers(headers)
  lookup.delete('Upgrade')
  const res=await gate.fetch(new Request(INTERNAL_REGISTERED,{method:'POST',headers:lookup}))
  if(res.status!==204)return DENIED_RESPONSE()
  const room=namespace.get(namespace.idFromName('place-v1:'+owner))
  return room.fetch(new Request(url.origin+url.pathname,{headers}))
}

const hex=bytes=>Array.from(bytes,b=>b.toString(16).padStart(2,'0')).join('')
export async function proof(invite){
  if(typeof invite!=='string'||!HEX64_RE.test(invite))return null
  const bytes=new TextEncoder().encode('super-invite-v1:'+invite)
  return hex(new Uint8Array(await crypto.subtle.digest('SHA-256',bytes)))
}
export async function generate(){
  const invite=hex(crypto.getRandomValues(new Uint8Array(32)))
  return {invite,hash:await proof(invite)}
}

function normalizePassword(password){
  if(typeof password!=='string')return null
  const norm=password.normalize('NFC')
  if(norm.length<4||norm.length>128||/[\p{Cc}\p{Cs}\p{Cf}\p{Bidi_Control}]/u.test(norm)||!norm.trim().length)return null
  return norm
}
const fromHex=s=>{
  const out=new Uint8Array(s.length/2)
  for(let i=0;i<out.length;i++)out[i]=Number.parseInt(s.slice(i*2,i*2+2),16)
  return out
}
async function derivePbkdf2Hex(normPassword,saltBytes,iterations){
  const key=await crypto.subtle.importKey('raw',new TextEncoder().encode('super-place-pw-v2:'+normPassword),'PBKDF2',false,['deriveBits'])
  const bits=await crypto.subtle.deriveBits({name:'PBKDF2',hash:'SHA-256',salt:saltBytes,iterations},key,256)
  return hex(new Uint8Array(bits))
}
// Salted Web Crypto PBKDF2-SHA256 for new and updated room passwords (Workers cap: 100,000 iters).
export async function hashPasswordPbkdf2(password,iterations=PBKDF2_ITERATIONS){
  const norm=normalizePassword(password)
  if(!norm)return null
  if(!Number.isSafeInteger(iterations)||iterations<PBKDF2_MIN_ITERATIONS||iterations>PBKDF2_ITERATIONS)return null
  const salt=crypto.getRandomValues(new Uint8Array(16))
  const derived=await derivePbkdf2Hex(norm,salt,iterations)
  return `${PBKDF2_PREFIX}$${iterations}$${hex(salt)}$${derived}`
}
export async function verifyPasswordAsync(password,expectedHash){
  if(typeof expectedHash!=='string')return false
  const norm=normalizePassword(password)
  if(!norm)return false
  const m=PBKDF2_RE.exec(expectedHash)
  if(m){
    const iters=Number(m[1])
    if(!Number.isSafeInteger(iters)||iters<PBKDF2_MIN_ITERATIONS||iters>PBKDF2_ITERATIONS)return false
    const derived=await derivePbkdf2Hex(norm,fromHex(m[2]),iters)
    return timingSafeEqualHex(derived,m[3])
  }
  if(HEX64_RE.test(expectedHash)){
    const candidate=sha256Hex('super-place-pw-v1:'+norm)
    return timingSafeEqualHex(candidate,expectedHash)
  }
  return false
}
// Legacy synchronous SHA-256 hash retained only for backwards compatibility.
export function hashPassword(password){
  const norm=normalizePassword(password)
  if(!norm)return null
  return sha256Hex('super-place-pw-v1:'+norm)
}
export function verifyPassword(password,expectedHash){
  if(typeof expectedHash!=='string'||!HEX64_RE.test(expectedHash))return false
  const candidate=hashPassword(password)
  return candidate!==null&&timingSafeEqualHex(candidate,expectedHash)
}

export function loadPlace(sql,owner){
  if(!address(owner))throw Error('Invalid room binding')
  sql.exec('CREATE TABLE IF NOT EXISTS place_settings(id INTEGER PRIMARY KEY CHECK(id=1), policy TEXT NOT NULL)')
  const [row]=sql.exec('SELECT policy FROM place_settings WHERE id=1')
  const place=row?JSON.parse(row.policy):{owner,name:'Side room',public:false,rev:0,allow:[],block:[],epoch:0,hash:null,pwEpoch:0}
  if(place.owner!==owner)throw Error('Room binding changed')
  return place
}

export function visible(place,actor){
  const {owner,name,rev}=place
  const out={owner,name,rev,public:place.public}
  if(place.status&&place.status!=='active')out.status=place.status
  if(place.passwordHash)out.passwordProtected=true
  if(place.groupId)out.groupId=place.groupId
  if(place.minCoins>0)out.minCoins=place.minCoins
  if(Array.isArray(place.requiredAchievements)&&place.requiredAchievements.length)
    out.requiredAchievements=place.requiredAchievements.slice()
  if(Array.isArray(place.requiredTitles)&&place.requiredTitles.length)
    out.requiredTitles=place.requiredTitles.slice()
  if(actor===owner){
    out.allow=place.allow
    out.block=place.block
    out.invited=!!place.hash
  }
  return out
}

// Apply the same evidence requirements to arrivals and connected guests.
// A balance check is read-only. Only the authority supplies entitlements.
function missingEntitlement(place,actor,context){
  if(place.minCoins>0){
    const coins=context?.coinBalance?.(actor)
    if(!Number.isSafeInteger(coins)||coins<place.minCoins)return {allowed:false,ticket:null,reason:'coins_required'}
  }
  if(place.requiredAchievements?.some(id=>context?.hasAchievement?.(actor,id)!==true))return {allowed:false,ticket:null,reason:'achievement_required'}
  if(place.requiredTitles?.some(title=>context?.hasTitle?.(actor,title)!==true))return {allowed:false,ticket:null,reason:'title_required'}
  return null
}

export function evaluateAccess(place,actor,credentials={},context={}){
  if(typeof actor==='string'&&(isNpcId(actor)||isReservedServiceId(actor)))
    return {allowed:false,ticket:null,reason:'npc_forbidden'}
  if(!address(actor))return {allowed:false,ticket:null,reason:'invalid_actor'}
  if(place.status==='transferred')return {allowed:false,ticket:null,reason:'place_transferred'}
  if(place.status==='deleted'&&actor!==place.owner)return {allowed:false,ticket:null,reason:'place_deleted'}
  if(place.status==='inactive'&&actor!==place.owner)return {allowed:false,ticket:null,reason:'place_inactive'}
  if(actor===place.owner)return {allowed:true,ticket:0,pwEpoch:place.pwEpoch??0,reason:'owner'}
  if(place.block.includes(actor))return {allowed:false,ticket:null,reason:'blocked'}
  if(context?.roleDenied===true)return {allowed:false,ticket:null,reason:'role_denied'}

  const ticket=credentials?.inviteHash&&credentials.inviteHash===place.hash?place.epoch:
    (Number.isInteger(credentials?.ticket)?credentials.ticket:0)
  const inviteOk=place.hash!==null&&ticket===place.epoch
  const groupOk=Boolean(place.groupId&&context?.isGroupMember?.(place.groupId,actor)===true)
  const baseOk=place.public||place.allow.includes(actor)||inviteOk||groupOk
  if(!baseOk)return {allowed:false,ticket:null,reason:place.groupId?'group_required':'not_listed'}

  if(place.passwordHash){
    if(context?.passwordVerified===true){
      // Already verified asynchronously against this exact policy.passwordHash (PBKDF2 or legacy SHA-256).
    }else{
      const rawPw=credentials?.password
      if(typeof rawPw!=='string'||rawPw.length===0)return {allowed:false,ticket:null,reason:'password_required'}
      if(!verifyPassword(rawPw,place.passwordHash))return {allowed:false,ticket:null,reason:'password_invalid'}
    }
  }
  const refusal=missingEntitlement(place,actor,context)
  if(refusal)return refusal
  return {allowed:true,ticket:inviteOk?place.epoch:0,pwEpoch:place.pwEpoch??0,reason:'ok'}
}

export async function evaluateAccessAsync(place,actor,credentials={},context={}){
  if(place.passwordHash&&actor!==place.owner){
    const rawPw=credentials?.password
    if(typeof rawPw!=='string'||rawPw.length===0){
      return evaluateAccess(place,actor,credentials,context)
    }
    // Check base eligibility first so non-listed/blocked actors cannot trigger PBKDF2 CPU work,
    // while keeping password_invalid ahead of coins/achievement/title gates.
    const preDecision=evaluateAccess(
      {...place,passwordHash:null,minCoins:0,requiredAchievements:[],requiredTitles:[]},
      actor,credentials,context
    )
    if(!preDecision.allowed)return preDecision
    const ok=await verifyPasswordAsync(rawPw,place.passwordHash)
    if(!ok)return {allowed:false,ticket:null,reason:'password_invalid'}
    return evaluateAccess(place,actor,credentials,{...context,passwordVerified:true})
  }
  return evaluateAccess(place,actor,credentials,context)
}

export function permits(place,actor,ticket,context){
  if(!address(actor))return false
  if(place.status==='transferred')return false
  if(actor===place.owner)return true
  if(place.status==='deleted'||place.status==='inactive')return false
  if(place.block.includes(actor))return false
  const baseOk=place.public||place.allow.includes(actor)||(place.hash!==null&&ticket===place.epoch)||
    Boolean(place.groupId&&context?.isGroupMember?.(place.groupId,actor)===true)
  if(!baseOk)return false
  if(context?.pwEpoch!==undefined){
    if(context.pwEpoch!==(place.pwEpoch??0))return false
  }else if(place.passwordHash&&(place.pwEpoch??0)>0){
    return false
  }
  return context?.roleDenied!==true&&!missingEntitlement(place,actor,context)
}

export function admitted(place,actor,hash,credentials={},context={}){
  const decision=evaluateAccess(place,actor,{...credentials,inviteHash:hash},context)
  return decision.allowed?decision.ticket:null
}

const validList=(list,owner)=>Array.isArray(list)&&list.length<=64&&
  list.every(id=>address(id)&&id!==owner)&&new Set(list).size===list.length
const validTitle=t=>typeof t==='string'&&t.trim()===t&&t.length>0&&t.length<=32&&!/[\p{Cc}\p{Cs}\p{Bidi_Control}]/u.test(t)

function configure(m,owner){
  if(typeof m.name!=='string'||!m.name.trim()||m.name.length>40||
    /[\p{Cc}\p{Cs}\p{Bidi_Control}]/u.test(m.name)||typeof m.public!=='boolean'||
    !validList(m.allow,owner)||!validList(m.block,owner)||m.allow.some(id=>m.block.includes(id)))return null
  const patch={name:m.name.trim(),public:m.public,allow:m.allow,block:m.block}
  if(Object.hasOwn(m,'passwordHash')){
    if(m.passwordHash===null)patch.passwordHash=null
    else if(isValidPasswordHash(m.passwordHash))patch.passwordHash=m.passwordHash
    else return null
  }
  if(Object.hasOwn(m,'groupId')){
    if(m.groupId===null||m.groupId==='')patch.groupId=null
    else if(typeof m.groupId==='string'&&PLACE_ID_RE.test(m.groupId))patch.groupId=m.groupId
    else return null
  }
  if(Object.hasOwn(m,'minCoins')){
    if(Number.isSafeInteger(m.minCoins)&&m.minCoins>=0&&m.minCoins<=1e9)patch.minCoins=m.minCoins
    else return null
  }
  if(Object.hasOwn(m,'requiredAchievements')){
    if(!Array.isArray(m.requiredAchievements)||m.requiredAchievements.length>8||
      !m.requiredAchievements.every(id=>typeof id==='string'&&ACHIEVEMENT_ID_RE.test(id)&&!/pool/i.test(id)))return null
    patch.requiredAchievements=[...new Set(m.requiredAchievements)]
  }
  if(Object.hasOwn(m,'requiredTitles')){
    if(!Array.isArray(m.requiredTitles)||m.requiredTitles.length>8||!m.requiredTitles.every(validTitle))return null
    patch.requiredTitles=[...new Set(m.requiredTitles)]
  }
  return patch
}

// The caller must re-read policy inside the same transaction after key generation.
export function changePlace(sql,place,actor,m,rotation){
  const {owner,rev}=place
  if(actor!==owner)return {error:'Owner only.'}
  if(m.rev!==rev)return {error:'Settings changed. Check the current settings.'}
  if(place.status==='transferred')return {error:'Transferred rooms cannot be modified.'}
  const keys=['type','op','request','rev']
  let patch
  if(m.op==='configure'){
    keys.push('name','public','allow','block','passwordHash','groupId','minCoins','requiredAchievements','requiredTitles')
    patch=configure(m,owner)
    if(patch&&Object.hasOwn(patch,'passwordHash')&&patch.passwordHash!==(place.passwordHash??null)){
      patch.pwEpoch=(place.pwEpoch??0)+1
    }
  }else if(m.op==='rotate'&&rotation)patch={epoch:place.epoch+1,hash:rotation.hash}
  else if(m.op==='revoke')patch={epoch:place.epoch+1,hash:null}
  else if(m.op==='setPassword'){
    keys.push('password')
    const hashed=rotation?.passwordHash??hashPassword(m.password)
    if(!hashed)return {error:'Password must be 4 to 128 printable characters.'}
    patch={passwordHash:hashed,pwEpoch:(place.pwEpoch??0)+1}
  }else if(m.op==='clearPassword'){
    patch={passwordHash:null,pwEpoch:(place.pwEpoch??0)+1}
  }else if(m.op==='delete'){
    patch={status:'deleted',deletedAt:rotation?.now??Date.now(),public:false,epoch:place.epoch+1,hash:null}
  }else if(m.op==='deactivate'){
    patch={status:'inactive',public:false}
  }else if(m.op==='restore'){
    patch={status:'active',deletedAt:null}
  }else if(m.op==='transfer'){
    keys.push('nextOwner')
    if(!address(m.nextOwner)||m.nextOwner===owner)return {error:'Invalid transfer owner.'}
    // Keep place.owner immutable inside place-v1:<oldOwner> so loadPlace never throws.
    patch={status:'transferred',transferredTo:m.nextOwner,public:false,epoch:place.epoch+1,hash:null}
  }
  if(!patch||Object.keys(m).some(k=>!keys.includes(k)))return {error:'Invalid settings.'}
  const next={...place,...patch,rev:rev+1}
  sql.exec('INSERT OR REPLACE INTO place_settings VALUES(1,?)',JSON.stringify(next))
  return {next,invite:m.op==='rotate'?rotation.invite:undefined}
}

// --- Server-backed mutual friendships & owner-private petnames (#27792, S5.14, S5.15, S15.6) ---
function normalizePetname(value){
  if(typeof value!=='string'||value.length>80)return null
  const text=value.normalize('NFC').trim().replace(/ +/g,' ')
  if(!text)return ''
  return Array.from(text).length<=20&&/^[\p{L}\p{N}][\p{L}\p{M}\p{N} _'’-]*$/u.test(text)?text:null
}

export const PETNAME_PAGE=256

export function openFriends(sql){
  sql.exec(`CREATE TABLE IF NOT EXISTS friend_edges(
    owner TEXT NOT NULL,
    peer TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('requested','accepted')),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY(owner, peer)
  )`)
  sql.exec('CREATE INDEX IF NOT EXISTS friend_edges_peer ON friend_edges(peer, state)')
  sql.exec(`CREATE TABLE IF NOT EXISTS friend_petnames(
    owner TEXT NOT NULL,
    peer TEXT NOT NULL,
    pet TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY(owner, peer)
  )`)
  const first=(q,...args)=>[...sql.exec(q,...args)][0]

  function isMutualFriend(owner,peer){
    if(!address(owner)||!address(peer)||owner===peer)return false
    return Boolean(
      first("SELECT 1 FROM friend_edges WHERE owner=? AND peer=? AND state='accepted'",owner,peer)&&
      first("SELECT 1 FROM friend_edges WHERE owner=? AND peer=? AND state='accepted'",peer,owner)
    )
  }
  function request(owner,peer,now=Date.now()){
    if(!address(owner)||!address(peer)||owner===peer)return {error:'Invalid friend ID.'}
    const rev=first('SELECT state FROM friend_edges WHERE owner=? AND peer=?',peer,owner)
    if(rev){
      sql.exec("INSERT OR REPLACE INTO friend_edges VALUES(?,?,'accepted',?,?)",owner,peer,now,now)
      sql.exec("UPDATE friend_edges SET state='accepted',updated_at=? WHERE owner=? AND peer=?",now,peer,owner)
      return {state:'accepted',peer}
    }
    const cur=first('SELECT state FROM friend_edges WHERE owner=? AND peer=?',owner,peer)
    if(cur?.state==='accepted')return {state:'accepted',peer}
    sql.exec("INSERT OR REPLACE INTO friend_edges VALUES(?,?,'requested',?,?)",owner,peer,now,now)
    return {state:'requested',peer}
  }
  function accept(owner,peer,now=Date.now()){
    if(!address(owner)||!address(peer)||owner===peer)return {error:'Invalid friend ID.'}
    const rev=first('SELECT state FROM friend_edges WHERE owner=? AND peer=?',peer,owner)
    if(!rev)return {error:'No pending request.'}
    sql.exec("INSERT OR REPLACE INTO friend_edges VALUES(?,?,'accepted',?,?)",owner,peer,now,now)
    sql.exec("UPDATE friend_edges SET state='accepted',updated_at=? WHERE owner=? AND peer=?",now,peer,owner)
    return {state:'accepted',peer}
  }
  function revoke(owner,peer){
    if(!address(owner)||!address(peer))return {error:'Invalid friend ID.'}
    sql.exec('DELETE FROM friend_edges WHERE owner=? AND peer=?',owner,peer)
    sql.exec('DELETE FROM friend_edges WHERE owner=? AND peer=?',peer,owner)
    return {state:'none',peer}
  }
  function list(owner,{cursor='',limit=64}={}){
    if(!address(owner))return {error:'Invalid account.'}
    const cap=Math.max(1,Math.min(100,Number.isInteger(limit)?limit:64))
    const rows=[...sql.exec('SELECT peer,state,updated_at FROM friend_edges WHERE owner=? AND peer>? ORDER BY peer LIMIT ?',
      owner,typeof cursor==='string'?cursor:'',cap+1)]
    const hasMore=rows.length>cap
    const items=rows.slice(0,cap).map(r=>({peer:r.peer,state:r.state,updatedAt:r.updated_at}))
    return {items,nextCursor:hasMore?items.at(-1).peer:null}
  }
  function setPetname(owner,peer,rawPet,now=Date.now()){
    if(!address(owner)||!address(peer)||owner===peer)return {error:'Invalid contact ID.'}
    const pet=normalizePetname(rawPet)
    if(pet===null)return {error:'Invalid petname.'}
    if(!pet){
      sql.exec('DELETE FROM friend_petnames WHERE owner=? AND peer=?',owner,peer)
      return {peer,pet:''}
    }
    sql.exec('INSERT OR REPLACE INTO friend_petnames(owner,peer,pet,updated_at) VALUES(?,?,?,?)',owner,peer,pet,now)
    return {peer,pet}
  }
  function listPetnames(owner,{cursor='',limit=64}={}){
    if(!address(owner))return {error:'Invalid account.'}
    const cap=Math.max(1,Math.min(100,Number.isInteger(limit)?limit:64))
    const rows=[...sql.exec('SELECT peer,pet,updated_at FROM friend_petnames WHERE owner=? AND peer>? ORDER BY peer LIMIT ?',
      owner,typeof cursor==='string'?cursor:'',cap+1)]
    const hasMore=rows.length>cap
    const items=rows.slice(0,cap).map(r=>({peer:r.peer,pet:r.pet,updatedAt:r.updated_at}))
    return {items,nextCursor:hasMore?items.at(-1).peer:null}
  }
  // Export one page at most as large as an import, so every page can be
  // imported again as it is, and a 6,400-entry book never loads in one read.
  function exportPetnamesJsonl(owner,{cursor='',limit=PETNAME_PAGE}={}){
    if(!address(owner))return {error:'Invalid account.'}
    const cap=Math.max(1,Math.min(PETNAME_PAGE,Number.isInteger(limit)?limit:PETNAME_PAGE))
    const rows=[...sql.exec('SELECT peer,pet FROM friend_petnames WHERE owner=? AND peer>? ORDER BY peer LIMIT ?',
      owner,typeof cursor==='string'?cursor:'',cap+1)]
    const page=rows.slice(0,cap)
    return {
      jsonl:page.map(r=>JSON.stringify({owner,peer:r.peer,pet:r.pet})).join('\n'),
      count:page.length,
      nextCursor:rows.length>cap?page.at(-1).peer:null,
    }
  }
  function importPetnamesJsonl(owner,jsonl,now=Date.now()){
    if(!address(owner)||typeof jsonl!=='string')return {error:'Invalid import.'}
    const lines=jsonl.split('\n').map(l=>l.trim()).filter(Boolean)
    if(lines.length>PETNAME_PAGE)return {error:`Import exceeds ${PETNAME_PAGE} entries.`}
    // Validate every line before mutating SQLite so malformed input leaves zero partial writes.
    const parsed=[]
    for(const line of lines){
      let obj
      try{obj=JSON.parse(line)}catch{return {error:'Malformed JSONL line.'}}
      if(!obj||typeof obj!=='object'||Array.isArray(obj))return {error:'Malformed JSONL line.'}
      if(obj.owner!==owner)return {error:'Owner mismatch.'}
      if(!address(obj.peer)||obj.peer===owner)return {error:'Invalid contact ID.'}
      const pet=normalizePetname(obj.pet)
      if(pet===null)return {error:'Invalid petname.'}
      parsed.push([obj.peer,pet])
    }
    for(const [peer,pet] of parsed){
      const res=setPetname(owner,peer,pet,now)
      if(res.error)throw Error(res.error)
    }
    return {imported:parsed.length}
  }
  return {isMutualFriend,request,accept,revoke,list,setPetname,listPetnames,exportPetnamesJsonl,importPetnamesJsonl}
}

const FRIENDS_OPS=new Set(['is_member','request','accept','revoke','list','set_petname','list_petnames','export_petnames','import_petnames'])
export async function friendsRoute(sql,request,now=Date.now(),storage=null){
  let parsed
  try{parsed=new URL(request.url)}catch{return DENIED_RESPONSE()}
  if(parsed.origin!==INTERNAL_ORIGIN||!parsed.pathname.startsWith('/friends/'))return DENIED_RESPONSE()
  const op=parsed.pathname.slice('/friends/'.length)
  if(!FRIENDS_OPS.has(op))return DENIED_RESPONSE()
  const actor=request.headers.get('X-Super-Actor')
  if(op!=='is_member'&&!address(actor))return DENIED_RESPONSE()
  let raw
  try{raw=await request.json()}catch{return new Response('Invalid JSON',{status:400})}
  if(!raw||typeof raw!=='object'||Array.isArray(raw)||Object.getPrototypeOf(raw)!==Object.prototype)
    return new Response('Invalid JSON object',{status:400})
  const body=raw
  const runTx=typeof storage?.transactionSync==='function'?fn=>storage.transactionSync(fn):fn=>fn()
  return runTx(()=>{
    const store=openFriends(sql)
    if(op==='is_member'){
      const owner=body.owner,peer=body.peer
      if(!address(owner)||!address(peer))return DENIED_RESPONSE()
      return Response.json({member:store.isMutualFriend(owner,peer)})
    }
    if(op==='request')return Response.json(store.request(actor,body.peer,now))
    if(op==='accept')return Response.json(store.accept(actor,body.peer,now))
    if(op==='revoke')return Response.json(store.revoke(actor,body.peer))
    if(op==='list')return Response.json(store.list(actor,{cursor:body.cursor,limit:body.limit}))
    if(op==='set_petname')return Response.json(store.setPetname(actor,body.peer,body.pet,now))
    if(op==='list_petnames')return Response.json(store.listPetnames(actor,{cursor:body.cursor,limit:body.limit}))
    if(op==='export_petnames')return Response.json(store.exportPetnamesJsonl(actor,{cursor:body.cursor,limit:body.limit}))
    if(op==='import_petnames')return Response.json(store.importPetnamesJsonl(actor,body.jsonl,now))
    return DENIED_RESPONSE()
  })
}
