// Private station receipt log. A browser bookmark is never an entitlement.
const maxStops=128,maxProfiles=65536
const isEntry=p=>p&&[p.x,p.y].every(n=>Number.isInteger(n)&&n>=0&&n<=2147483647&&n%4===0)
const same=(p,q)=>p.x===q.x&&p.y===q.y
const origin={x:0,y:0}
const validTarget=p=>p&&[p.x,p.y].every(n=>Number.isInteger(n)&&n>=0&&n<=2147483647)&&!(p.x%4===3&&p.y%4===3)
const far=p=>Math.max(p.x,p.y)>100
function remember(data,point) {
  const old=data.entries.findIndex(q=>same(q,point))
  if(old>=0)data.entries.splice(old,1)
  data.entries.unshift({x:point.x,y:point.y})
  if(data.entries.length>maxStops){
    // Never evict an already discovered route back to the lobby.
    data.entries.splice(same(data.entries.at(-1),origin)?-2:-1,1)
  }
  return old>=0?'WELCOME':data.entries.length===1?'INITIALIZED':'REGISTERED'
}

export function openRegistration(sql) {
  sql.exec('CREATE TABLE IF NOT EXISTS super_stops(actor TEXT PRIMARY KEY, guest INTEGER NOT NULL, touched INTEGER NOT NULL, data TEXT NOT NULL)')
  sql.exec('CREATE INDEX IF NOT EXISTS super_stops_age ON super_stops(guest,touched,actor)')
  function load(actor) {
    const [r]=sql.exec('SELECT data FROM super_stops WHERE actor=?',actor)
    return r?JSON.parse(r.data):null
  }
  function store(actor,data,now,fresh) {
    const guest=Number(actor.startsWith('g-'))
    if(fresh){
      // Independent guest and signed-in pools. An anonymous flood cannot
      // displace the confirmed stop history of a signed-in visitor.
      const [{n}]=sql.exec('SELECT count(*) AS n FROM super_stops WHERE guest=?',guest)
      if(n>=maxProfiles)sql.exec('DELETE FROM super_stops WHERE actor=(SELECT actor FROM super_stops WHERE guest=? ORDER BY touched,actor LIMIT 1)',guest)
    }
    sql.exec('INSERT OR REPLACE INTO super_stops(actor,guest,touched,data) VALUES(?,?,?,?)',actor,guest,now,JSON.stringify(data))
  }
  function restore(actor,anchor,now) {
    const stored=load(actor)
    if(stored)return stored
    const data={entries:[],warned:false}
    if(!anchor||anchor.y>=220)return data
    // Reconstruct only server-observed departures, never client station lists.
    // A bounded tail keeps old-account recovery independent of total world size.
    const rows=[...sql.exec(`SELECT payload FROM events
      WHERE seq>(SELECT coalesce(max(seq),0) FROM events)-2048 AND actor=? AND kind='trip'
      ORDER BY seq DESC LIMIT 256`,actor)]
    for(const row of rows.reverse()){
      const e=JSON.parse(row.payload),r=e.trip
      if(e.phase!=='start'||!Array.isArray(r)||r.length!==6||r[5]!==0)continue
      const p={x:r[1]/1088,y:-r[2]/896}
      if(!isEntry(p))continue
      remember(data,p)
      if(Math.round(r[3]/1088)>100||Math.round(-r[4]/896)>100)data.warned=true
    }
    if(data.entries.length)store(actor,data,now,true)
    else if(anchor.x>544||anchor.y< -448)data.rescue=true
    return data
  }
  function register(player,point,target,now) {
    if(!isEntry(point)||player.y>=220)return null
    const x=player.x-point.x*1088,y=player.y+point.y*896
    if(Math.min(Math.hypot(x,y),Math.hypot(x-114,y-73))>154)return null
    if(target!==undefined&&(!validTarget(target)||!far(target)))return null
    const old=load(player.id), data=old??{entries:[],warned:false}
    const greeting=remember(data,point)
    const warning=target!==undefined&&!data.warned
    if(warning)data.warned=true
    store(player.id,data,now,!old)
    return {data,greeting,warning}
  }
  function permits(id,target,rescue) {
    if(!isEntry(target))return false
    const data=load(id)
    return data?data.entries.some(p=>same(p,target)):rescue===true&&same(target,origin)
  }
  return {restore,register,permits}
}
