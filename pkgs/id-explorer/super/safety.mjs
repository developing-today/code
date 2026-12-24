// Public chat is recorded once. Private blocks and reports never enter the
// shared event stream, fixtures, spectator views or local route journal.
const day=86400000
const reasons=['Harassment','Spam or scam','Hate or threats','Personal information','Other']
const address=id=>typeof id==='string'&&/^[ug]-[a-f0-9]{32}$/.test(id)
export const isSafetyAddress=address
export const isValidReportReason=reason=>typeof reason==='string'&&reasons.includes(reason)
export const safetyReasons=()=>[...reasons]
export function receiptRemainingMs(target,nowMs=Date.now()) {
  if(!target||typeof target!=='object')return 0
  const hasReceipt=Number.isSafeInteger(target.seq)&&typeof target.proof==='string'&&target.proof.length===36
  if(!hasReceipt||!Number.isFinite(target.at)||!Number.isFinite(nowMs))return 0
  const age=nowMs-target.at
  if(age<0||age>=15*60000)return 0
  return 15*60000-age
}
const clean=s=>s.normalize('NFKC').toLowerCase().replace(/[\s\p{Cf}]/gu,'')
const invalid={error:'Invalid safety request.'}
export function openSafety(sql) {
  const run=(q,...args)=>sql.exec(q,...args)
  const first=(...args)=>[...run(...args)][0]
  run("CREATE INDEX IF NOT EXISTS room_chat_actor ON events(actor,at) WHERE kind='chat'")
  run("CREATE INDEX IF NOT EXISTS room_chat_clock ON events(at) WHERE kind='chat'")
  run('CREATE TABLE IF NOT EXISTS room_blocks(owner TEXT,peer TEXT,alias TEXT,expires INTEGER,PRIMARY KEY(owner,peer))')
  run('CREATE INDEX IF NOT EXISTS room_peer ON room_blocks(peer,expires)')
  run('CREATE TABLE IF NOT EXISTS room_reports(owner TEXT,seq INTEGER,peer TEXT,reason TEXT,body TEXT,sent INTEGER,created INTEGER,expires INTEGER,PRIMARY KEY(owner,seq))')
  run('CREATE INDEX IF NOT EXISTS room_quota ON room_reports(owner,created)')
  const tables=['room_blocks','room_reports']
  for(const t of tables)run('CREATE INDEX IF NOT EXISTS '+t+'_expiry ON '+t+'(expires)')
  function expire(now) {
    let next=Infinity
    for(const t of tables){
      run('DELETE FROM '+t+' WHERE rowid IN (SELECT rowid FROM '+t+' WHERE expires<=? ORDER BY expires LIMIT 256)',now)
      next=Math.min(next,first('SELECT min(expires) AS due FROM '+t).due??Infinity)
    }
    return Number.isFinite(next)?Math.max(next,now+100):null
  }
  function list(owner,now) {
    return [...run('SELECT peer,alias,expires FROM room_blocks WHERE owner=? AND expires>? ORDER BY expires DESC LIMIT 48',owner,now)]
  }
  function excluded(actor,now) {
    return new Set([...run('SELECT peer FROM room_blocks WHERE owner=? AND expires>? UNION ALL SELECT owner FROM room_blocks WHERE peer=? AND expires>?',actor,now,actor,now)].map(row=>row.peer))
  }
  function slow(actor,text,now) {
    const recent=[...run("SELECT at,payload FROM events WHERE kind='chat' AND actor=? AND at>? ORDER BY at DESC LIMIT 5",actor,now-10000)]
    const key=clean(text)
    return !key||/\p{Cs}/u.test(text)||recent.length>=5||recent[0]?.at>now-900||
      recent.some(row=>clean(JSON.parse(row.payload).text)===key)||
      !!first("SELECT 1 FROM events WHERE kind='chat' AND at>? LIMIT 1 OFFSET 23",now-1000)
  }
  function handle(a,m,now,people) {
    const owner=a.player.id
    const only=(...fields)=>Object.keys(m).every(k=>['type','op','request',...fields].includes(k))
    function evidence(){
      if(!Number.isSafeInteger(m.seq)||typeof m.proof!=='string'||m.proof.length!==36)return
      const row=first("SELECT actor,payload,at FROM events WHERE seq=? AND kind='chat' AND at>? AND at<=?",m.seq,now-15*60000,now)
      if(!row||row.actor===owner)return
      const source=JSON.parse(row.payload)
      if(source.proof===m.proof)return {row,source}
    }
    if(!address(owner))return invalid
    if(m.op==='report'){
      if(a.user!==owner||!owner.startsWith('u-'))return {error:'Sign in to report a message.'}
      if(!only('seq','proof','reason')||!reasons.includes(m.reason))return invalid
      const {row,source}=evidence()??{}
      if(!source)return {error:'Message unavailable or expired.'}
      if(first('SELECT 1 FROM room_reports WHERE owner=? AND seq=?',owner,m.seq))return {error:'Already reported.'}
      if(first('SELECT 1 FROM room_reports WHERE owner=? AND created>?',owner,now-60000)||
        first('SELECT 1 FROM room_reports WHERE owner=? AND created>? LIMIT 1 OFFSET 4',owner,now-day))
        return {error:'Report limit reached. Try again later.'}
      if(first('SELECT 1 FROM room_reports LIMIT 1 OFFSET 1023'))return {error:'Report storage full. Try again later.'}
      run('INSERT INTO room_reports VALUES(?,?,?,?,?,?,?,?)',owner,m.seq,row.actor,m.reason,source.text,row.at,now,now+7*day)
      return {filed:true}
    }
    const peer=m.peer
    if(!address(peer)||peer===owner)return invalid
    if(m.op==='unblock'&&only('peer'))run('DELETE FROM room_blocks WHERE owner=? AND peer=?',owner,peer)
    else if(m.op==='block'){
      if(!only('peer','seq','proof'))return invalid
      const visitor=people().find(p=>p.id===peer)
      const receipt=visitor?null:evidence()
      if(!visitor&&receipt?.row.actor!==peer)return {error:'Visitor absent and message unavailable.'}
      const alias=visitor?.name??receipt?.source?.alias??'Visitor'
      if(first('SELECT 1 FROM room_blocks WHERE owner=? LIMIT 1 OFFSET 47',owner)||
        first('SELECT 1 FROM room_blocks LIMIT 1 OFFSET 4095'))return {error:'Block list full. You can still mute chat.'}
      run('INSERT OR REPLACE INTO room_blocks VALUES(?,?,?,?)',owner,peer,alias,now+30*day)
    } else return invalid
    return {blocks:list(owner,now),at:now}
  }
  return {list,excluded,slow,expire,handle}
}

export function safetyLink(online,send,say,clearSpeaker) {
  let blocks=new Map(),serial=0,pending
  function restore(list,at) {
    const baseAt=Number.isFinite(at)?at:Date.now()
    const entries=[]
    for(const item of list??[]){
      if(!item||!address(item.peer)||!Number.isFinite(item.expires))continue
      entries.push([item.peer,{peer:item.peer,alias:item.alias,until:performance.now()+item.expires-baseAt}])
    }
    blocks=new Map(entries)
    for(const id of blocks.keys())clearSpeaker?.(id)
  }
  const hidden=id=>blocks.has(id)&&blocks.get(id).until>performance.now()
  const blocked=()=>[...blocks.values()].filter(b=>hidden(b.peer))
  function clear(result={error:'No confirmation. Reconnect before retrying.'}){
    if(!pending)return
    const {timer,resolve}=pending
    pending=null
    clearTimeout(timer)
    resolve(result)
  }
  function receive(m){
    if(!m||typeof m!=='object')return
    if(m.notice)return say(m.notice)
    if(m.blocks&&m.request===serial)restore(m.blocks,m.at)
    if(pending&&pending.request===m.request)clear(m)
  }
  function request(command){
    if(!online())return Promise.resolve({error:'Reconnect to use room safety.'})
    if(pending)return Promise.resolve({error:'A request is pending.'})
    return new Promise(resolve=>{
      const request=++serial
      pending={request,resolve,timer:setTimeout(()=>clear(),10000)}
      try {if(!send({...command,type:'safety',request}))clear()} catch {clear()}
    })
  }
  return {clear,restore,hidden,blocked,receive,request}
}

export function blockAvailability(api,target,nowMs=Date.now()){
  if(!target||!address(target.id))return {canBlock:false,mode:'none',reason:'Visitor unavailable.'}
  if(api.online?.()===false)return {canBlock:false,mode:'none',reason:'Reconnect to block a visitor.'}
  if(api.people?.().some(p=>p.id===target.id))
    return {canBlock:true,mode:'live',reason:'Visitor is currently in the room (live block).'}
  const hasReceipt=Number.isSafeInteger(target.seq)&&typeof target.proof==='string'&&target.proof.length===36
  const age=Number.isFinite(target.at)?nowMs-target.at:NaN
  const fresh=Number.isFinite(age)&&age>=0&&age<15*60000
  if(hasReceipt&&fresh)
    return {canBlock:true,mode:'receipt',reason:'Visitor departed · receipt-backed block available.'}
  return {canBlock:false,mode:'none',reason:'Visitor departed and message receipt is unavailable or expired.'}
}

// Everything displayed here, including message evidence, is literal text.
export function roomSafety(api,back,visitor,message) {
  const root=api.panel(message?'Report chat':visitor?'Block in Super':'Room safety')
  let open=true,refreshTimer
  api.onClose(()=>{open=false;clearInterval(refreshTimer)})
  const add=(tag,text)=>{
    const e=document.createElement(tag)
    e.textContent=text
    root.append(e)
    return e
  }
  function button(text,action){
    const e=add('button',text)
    e.onclick=action
    return e
  }
  const label=(name,id)=>name+' · '+id.slice(-6)
  const status=add('p','')
  status.setAttribute('role','status')
  let busy=false
  // Presence and receipt lifetime can change while the dialog stays open.
  // Only observe the selected visitor, and recheck at the point of action.
  function blockAction(target,confirm=false){
    const reason=add('small','')
    reason.setAttribute('aria-live','polite')
    const action=button('',()=>{
      if(!open||busy||!refresh())return
      if(!confirm)return roomSafety(api,back,target)
      return apply({op:'block',peer:target.id,seq:target.seq,proof:target.proof},'Room block saved.')
    })
    function refresh(){
      const avail=blockAvailability(api,target)
      const text=!confirm?'Block sender':avail.mode==='receipt'?'Confirm receipt-backed block':'Confirm block'
      if(action.textContent!==text)action.textContent=text
      if(reason.textContent!==avail.reason)reason.textContent=avail.reason
      action.disabled=busy||!avail.canBlock
      return !action.disabled
    }
    refresh()
    refreshTimer=setInterval(refresh,250)
  }
  async function apply(command,success){
    if(!open||busy)return
    busy=true
    status.textContent='Waiting for confirmation…'
    const reply=await api.safety.request(command)
    busy=false
    if(!open)return
    if(reply.error){status.textContent=reply.error;return}
    clearInterval(refreshTimer)
    root.replaceChildren(status)
    status.textContent=success
    if(message&&!api.safety.hidden(message.id))blockAction(message)
    button('Back to hotel menu',back)
  }
  if(message){
    add('p',label(message.name,message.id)+' · '+message.text)
    if(!api.player.id?.startsWith('u-'))add('p','Sign in to report messages you receive while signed in.')
    else {
      add('p','Send this recorded message, both room IDs and a reason to private server storage for seven days. Review is not guaranteed. No one is automatically penalized.')
      const select=add('select','')
      select.setAttribute('aria-label','Reason')
      for(const reason of reasons){
        const option=document.createElement('option')
        option.textContent=reason
        select.append(option)
      }
      button('Submit report',()=>apply({op:'report',seq:message.seq,proof:message.proof,reason:select.value},'Report stored privately.'))
    }
    blockAction(message)
  } else {
    add('p','A 30-day block stops room chat both ways and hides that avatar on your screen. They can still see you in the public room. Manage postcards separately at reception.')
    add('small','Guest IDs can change. To report a recent message, select Report beside it before blocking.')
    if(visitor){
      add('p',label(visitor.name,visitor.id))
      blockAction(visitor,true)
    } else {
      const rows=api.safety.blocked()
      if(!rows.length)add('p','No room blocks.')
      for(const {peer,alias} of rows)
        button('Unblock '+label(alias,peer),()=>apply({op:'unblock',peer},'Room block removed.'))
    }
  }
  button('Back',back)
}
