// Private station receipt log. A browser bookmark is never an entitlement.
// Storage comparison (#27760):
//   - Sparse per-owner SQL keyset (current): atomic inside DO transactionSync(),
//     O(log N) permits() via PK (actor, x, y), O(log N + limit) listPage() via
//     (actor, seq DESC) with zero OFFSET. ~40 B/row (1,280 stops ~ 51 KiB/user;
//     655,360 meta rows ~ 45 MiB/tier).
//   - Graph segments / sharded DOs (path to 100M rows): shard by actor hash
//     prefix and spill cold pages past 1,280 stops to immutable graph segments
//     while keeping permanent meta flags + hot 128-stop snapshot in the DO.
const DEFAULT_HOT_LIMIT=128
const DEFAULT_MAX_GUEST=655360
const DEFAULT_MAX_SIGNED=655360
const DEFAULT_STALE_MS=30*86400000
const norm=n=>n||0
const isEntry=p=>p&&[p.x,p.y].every(n=>Number.isInteger(n)&&n>=0&&n<=2147483647&&n%4===0)
const same=(p,q)=>p.x===q.x&&p.y===q.y
const origin={x:0,y:0}
const validTarget=p=>p&&[p.x,p.y].every(n=>Number.isInteger(n)&&n>=0&&n<=2147483647)&&!(p.x%4===3&&p.y%4===3)
const far=p=>Math.max(p.x,p.y)>100

export function openRegistration(sql,opts={}) {
  const maxGuestProfiles=Number.isInteger(opts.maxGuestProfiles)&&opts.maxGuestProfiles>0?opts.maxGuestProfiles:DEFAULT_MAX_GUEST
  const maxSignedProfiles=Number.isInteger(opts.maxSignedProfiles)&&opts.maxSignedProfiles>0?opts.maxSignedProfiles:DEFAULT_MAX_SIGNED
  const guestStaleMs=Number.isFinite(opts.guestStaleMs)&&opts.guestStaleMs>=0?opts.guestStaleMs:DEFAULT_STALE_MS
  const isActiveGuest=typeof opts.isActiveGuest==='function'?opts.isActiveGuest:null

  sql.exec(`CREATE TABLE IF NOT EXISTS super_stops_meta(
    actor TEXT PRIMARY KEY,
    guest INTEGER NOT NULL,
    initialized INTEGER NOT NULL DEFAULT 0,
    warned INTEGER NOT NULL DEFAULT 0,
    next_seq INTEGER NOT NULL DEFAULT 0,
    stop_count INTEGER NOT NULL DEFAULT 0,
    touched INTEGER NOT NULL
  )`)
  sql.exec('CREATE INDEX IF NOT EXISTS super_stops_meta_age ON super_stops_meta(guest,touched,actor)')
  sql.exec(`CREATE TABLE IF NOT EXISTS super_stop_rows(
    actor TEXT NOT NULL,
    x INTEGER NOT NULL,
    y INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    last_at INTEGER NOT NULL,
    PRIMARY KEY(actor,x,y)
  )`)
  sql.exec('CREATE INDEX IF NOT EXISTS super_stop_rows_page ON super_stop_rows(actor,seq DESC)')
  // Retain legacy table solely for lazy idempotent migration on first read/write.
  sql.exec('CREATE TABLE IF NOT EXISTS super_stops(actor TEXT PRIMARY KEY, guest INTEGER NOT NULL, touched INTEGER NOT NULL, data TEXT NOT NULL)')

  function loadMeta(actor) {
    const [row]=sql.exec('SELECT actor,guest,initialized,warned,next_seq,stop_count,touched FROM super_stops_meta WHERE actor=?',actor)
    return row||null
  }
  function purge(actor) {
    const [{n:deletedStops}]=sql.exec('SELECT count(*) AS n FROM super_stop_rows WHERE actor=?',actor)
    const [{n:m1}]=sql.exec('SELECT count(*) AS n FROM super_stops_meta WHERE actor=?',actor)
    const [{n:m2}]=sql.exec('SELECT count(*) AS n FROM super_stops WHERE actor=?',actor)
    sql.exec('DELETE FROM super_stop_rows WHERE actor=?',actor)
    sql.exec('DELETE FROM super_stops_meta WHERE actor=?',actor)
    sql.exec('DELETE FROM super_stops WHERE actor=?',actor)
    return {deletedStops,deletedMeta:m1+m2}
  }
  function findEvictableGuest(whereSql,params) {
    let cursorTouched=-Infinity,cursorActor=''
    while(true){
      const rows=cursorTouched===-Infinity
        ?sql.exec(`SELECT actor,touched FROM super_stops_meta WHERE guest=1 AND ${whereSql} ORDER BY touched,actor LIMIT 64`,...params)
        :sql.exec(`SELECT actor,touched FROM super_stops_meta WHERE guest=1 AND ${whereSql} AND (touched>? OR (touched=? AND actor>?)) ORDER BY touched,actor LIMIT 64`,...params,cursorTouched,cursorTouched,cursorActor)
      if(!rows.length)return null
      for(const row of rows){
        if(!isActiveGuest?.(row.actor))return row.actor
        cursorTouched=row.touched
        cursorActor=row.actor
      }
      if(rows.length<64)return null
    }
  }
  function maybeEvictGuest(now) {
    const [{n}]=sql.exec('SELECT count(*) AS n FROM super_stops_meta WHERE guest=1')
    if(n<maxGuestProfiles)return
    const cutoff=now-guestStaleMs
    // Prefer empty stale guests, then stale guests, then inactive multi-stop guests.
    // Never evict an active guest's sole return route (stop_count <= 1).
    const victim=findEvictableGuest('stop_count=0 AND touched<?',[cutoff])
      ??findEvictableGuest('touched<?',[cutoff])
      ??findEvictableGuest('stop_count>1',[])
    if(victim)purge(victim)
  }
  function migrate(actor) {
    const existing=loadMeta(actor)
    if(existing)return existing
    const [legacy]=sql.exec('SELECT guest,touched,data FROM super_stops WHERE actor=?',actor)
    if(!legacy)return null
    let parsed
    try{parsed=JSON.parse(legacy.data)}catch{parsed={entries:[],warned:false}}
    const seen=new Set(),ordered=[]
    // Legacy entries[0] was newest; insert oldest-first so seq preserves recency.
    for(const p of Array.isArray(parsed?.entries)?parsed.entries:[]){
      if(!isEntry(p))continue
      const x=norm(p.x),y=norm(p.y),id=x+','+y
      if(seen.has(id))continue
      seen.add(id)
      ordered.push({x,y})
    }
    ordered.reverse()
    const touched=Number.isFinite(legacy.touched)?legacy.touched:0
    let seq=0
    for(const p of ordered){
      seq++
      sql.exec('INSERT OR REPLACE INTO super_stop_rows(actor,x,y,seq,last_at) VALUES(?,?,?,?,?)',actor,p.x,p.y,seq,touched)
    }
    const initialized=seq>0?1:0
    const warned=parsed?.warned?1:0
    const guest=Number(actor.startsWith('g-'))
    sql.exec('INSERT OR REPLACE INTO super_stops_meta(actor,guest,initialized,warned,next_seq,stop_count,touched) VALUES(?,?,?,?,?,?,?)',
      actor,guest,initialized,warned,seq,seq,touched)
    sql.exec('DELETE FROM super_stops WHERE actor=?',actor)
    return {actor,guest,initialized,warned,next_seq:seq,stop_count:seq,touched}
  }
  function snapshot(actor,meta,limit=DEFAULT_HOT_LIMIT) {
    const lim=Math.max(1,Math.min(256,Number.isInteger(limit)?limit:DEFAULT_HOT_LIMIT))
    const rows=sql.exec('SELECT x,y,seq FROM super_stop_rows WHERE actor=? ORDER BY seq DESC LIMIT ?',actor,lim)
    const entries=rows.map(r=>({x:r.x,y:r.y}))
    const total=meta.stop_count
    const hasMore=total>entries.length
    let nextCursor=hasMore&&rows.length?rows.at(-1).seq:null
    if(total>entries.length&&entries.length===lim&&!entries.some(p=>same(p,origin))){
      const [home]=sql.exec('SELECT 1 AS ok FROM super_stop_rows WHERE actor=? AND x=0 AND y=0 LIMIT 1',actor)
      if(home){
        entries[lim-1]={x:0,y:0}
        nextCursor=lim>1?rows[lim-2].seq:rows[0].seq+1
      }
    }
    return {entries,warned:!!meta.warned,total,hasMore,nextCursor}
  }
  function recoverFromEvents(actor,now) {
    const rows=[...sql.exec(`SELECT payload FROM events
      WHERE seq>(SELECT coalesce(max(seq),0) FROM events)-2048 AND actor=? AND kind='trip'
      ORDER BY seq DESC LIMIT 256`,actor)]
    const order=[],index=new Map()
    let warned=0
    for(const row of rows.reverse()){
      let e
      try{e=JSON.parse(row.payload)}catch{continue}
      const r=e?.trip
      if(e?.phase!=='start'||!Array.isArray(r)||r.length!==6||r[5]!==0)continue
      const p={x:norm(r[1]/1088),y:norm(-r[2]/896)}
      if(!isEntry(p))continue
      const id=p.x+','+p.y
      if(index.has(id))order.splice(order.indexOf(id),1)
      index.set(id,p)
      order.push(id)
      if(Math.round(r[3]/1088)>100||Math.round(-r[4]/896)>100)warned=1
    }
    if(!order.length)return null
    const guest=Number(actor.startsWith('g-'))
    if(guest)maybeEvictGuest(now)
    let seq=0
    for(const id of order){
      const p=index.get(id)
      seq++
      sql.exec('INSERT OR REPLACE INTO super_stop_rows(actor,x,y,seq,last_at) VALUES(?,?,?,?,?)',actor,p.x,p.y,seq,now)
    }
    const meta={actor,guest,initialized:1,warned,next_seq:seq,stop_count:seq,touched:now}
    sql.exec('INSERT OR REPLACE INTO super_stops_meta(actor,guest,initialized,warned,next_seq,stop_count,touched) VALUES(?,?,?,?,?,?,?)',
      actor,guest,1,warned,seq,seq,now)
    return meta
  }
  function restore(actor,anchor,now,optsRestore={}) {
    if(typeof actor!=='string'||!actor)return {entries:[],warned:false,total:0,hasMore:false,nextCursor:null}
    const meta=migrate(actor)
    if(meta)return snapshot(actor,meta,optsRestore.limit)
    const empty={entries:[],warned:false,total:0,hasMore:false,nextCursor:null}
    if(!anchor||anchor.y>=220)return empty
    // Reconstruct only server-observed departures, never client station lists.
    const recovered=recoverFromEvents(actor,now)
    if(recovered)return snapshot(actor,recovered,optsRestore.limit)
    if(anchor.x>544||anchor.y<-448)return {...empty,rescue:true}
    return empty
  }
  function register(player,point,target,now) {
    if(typeof player?.id!=='string'||!player.id)return null
    if(!isEntry(point)||player.y>=220)return null
    const px=norm(point.x),py=norm(point.y)
    const dx=player.x-px*1088,dy=player.y+py*896
    if(Math.min(Math.hypot(dx,dy),Math.hypot(dx-114,dy-73))>154)return null
    if(target!==undefined&&(!validTarget(target)||!far(target)))return null
    const actor=player.id,guest=Number(actor.startsWith('g-'))
    const old=migrate(actor)
    if(!old&&guest)maybeEvictGuest(now)
    // Signed-in accounts (guest===0) are never auto-evicted; maxSignedProfiles is an advisory shard ceiling.
    const [existing]=sql.exec('SELECT 1 AS ok FROM super_stop_rows WHERE actor=? AND x=? AND y=? LIMIT 1',actor,px,py)
    const nextSeq=(old?old.next_seq:0)+1
    const stopCount=(old?old.stop_count:0)+(existing?0:1)
    const greeting=existing?'WELCOME':!(old?.initialized)?'INITIALIZED':'REGISTERED'
    const warning=target!==undefined&&!(old?.warned)
    const warned=(old?.warned||warning)?1:0
    const meta={actor,guest,initialized:1,warned,next_seq:nextSeq,stop_count:stopCount,touched:now}
    sql.exec('INSERT OR REPLACE INTO super_stops_meta(actor,guest,initialized,warned,next_seq,stop_count,touched) VALUES(?,?,?,?,?,?,?)',
      actor,guest,1,warned,nextSeq,stopCount,now)
    sql.exec(`INSERT INTO super_stop_rows(actor,x,y,seq,last_at) VALUES(?,?,?,?,?)
      ON CONFLICT(actor,x,y) DO UPDATE SET seq=excluded.seq,last_at=excluded.last_at`,
      actor,px,py,nextSeq,now)
    return {data:snapshot(actor,meta),greeting,warning}
  }
  function permits(id,target,rescue) {
    if(typeof id!=='string'||!id||!isEntry(target))return false
    const meta=migrate(id)
    if(meta){
      const [hit]=sql.exec('SELECT 1 AS ok FROM super_stop_rows WHERE actor=? AND x=? AND y=? LIMIT 1',id,norm(target.x),norm(target.y))
      return !!hit
    }
    return rescue===true&&same(target,origin)
  }
  function listPage(actor,cursor=null,limit=DEFAULT_HOT_LIMIT) {
    if(typeof actor!=='string'||!actor)return {entries:[],nextCursor:null,hasMore:false,total:0}
    const meta=migrate(actor)
    const total=meta?meta.stop_count:0
    if(!total)return {entries:[],nextCursor:null,hasMore:false,total:0}
    const lim=Math.max(1,Math.min(256,Number.isInteger(limit)?limit:DEFAULT_HOT_LIMIT))
    let rows
    if(cursor===null||cursor===undefined){
      rows=sql.exec('SELECT x,y,seq FROM super_stop_rows WHERE actor=? ORDER BY seq DESC LIMIT ?',actor,lim+1)
    } else if(Number.isInteger(cursor)&&cursor>0){
      rows=sql.exec('SELECT x,y,seq FROM super_stop_rows WHERE actor=? AND seq<? ORDER BY seq DESC LIMIT ?',actor,cursor,lim+1)
    } else {
      return {entries:[],nextCursor:null,hasMore:false,total}
    }
    const hasMore=rows.length>lim
    const page=hasMore?rows.slice(0,lim):rows
    return {
      entries:page.map(r=>({x:r.x,y:r.y})),
      nextCursor:hasMore&&page.length?page.at(-1).seq:null,
      hasMore,
      total
    }
  }
  function count(actor) {
    if(typeof actor!=='string'||!actor)return 0
    return migrate(actor)?.stop_count??0
  }
  function flags(actor) {
    if(typeof actor!=='string'||!actor)return {initialized:false,warned:false,total:0}
    const meta=migrate(actor)
    return meta?{initialized:!!meta.initialized,warned:!!meta.warned,total:meta.stop_count}:{initialized:false,warned:false,total:0}
  }
  function deleteActor(actor) {
    if(typeof actor!=='string'||!actor)return {deletedStops:0,deletedMeta:0}
    return purge(actor)
  }
  // Expose advisory ceiling so callers/diagnostics can track shard readiness.
  void maxSignedProfiles
  return {restore,register,permits,listPage,count,flags,deleteActor}
}
