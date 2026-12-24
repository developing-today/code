// The post office is deliberately separate from fixtures, room events, broadcasts
// and the offline journal. Every response goes to the requesting socket alone.
export const postcardLife=30*86400000
const address=v=>typeof v==='string'&&/^u-[0-9a-f]{32}$/.test(v)
const account=a=>address(a?.user)&&a.player?.id===a.user
const atDesk=p=>Number.isFinite(p?.x)&&Number.isFinite(p?.y)&&
  Math.hypot(Math.max(0,Math.abs(p.x+550)-164),Math.max(0,Math.abs(p.y-2840)-31))<=150
const code=v=>typeof v==='string'&&/^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/.test(v)
const denied='Delivery unavailable. Check your contact list or try later.'
const invalid='Invalid postcard request.'
const nonceRe=v=>typeof v==='string'&&/^[A-Za-z0-9_:-]{8,64}$/.test(v)
const columns=Object.freeze({list:[],allow:['peer'],block:['peer'],remove:['peer'],send:['peer','body'],delete:['id']})
const optionalColumns=Object.freeze({
  list:['cardCursor','cardLimit','linkCursor','linkLimit'],
  send:['clientNonce'],
})
const validRequest=m=>m?.type==='postcard'&&typeof m.op==='string'&&Object.hasOwn(columns,m.op)&&
  Object.keys(m).every(k=>['type','op','request',...columns[m.op],...(optionalColumns[m.op]??[])].includes(k))&&
  columns[m.op].every(k=>Object.hasOwn(m,k))
function postcardText(v) {
  if(typeof v!=='string'||v.length>320||/[\u0000-\u0009\u000b-\u001f\u007f-\u009f\p{Bidi_Control}\p{Cs}]/u.test(v))return ''
  return v.trim()
}

export function openPostcards(ctx,{onSent}={}) {
  const {storage}=ctx
  const run=(sql,...values)=>storage.sql.exec(sql,...values)
  const first=(sql,...values)=>[...run(sql,...values)][0]
  run('CREATE TABLE IF NOT EXISTS postcard_links(owner TEXT NOT NULL, peer TEXT NOT NULL, alias TEXT NOT NULL, blocked INTEGER NOT NULL, PRIMARY KEY(owner,peer))')
  run('CREATE TABLE IF NOT EXISTS postcards(id TEXT PRIMARY KEY, recipient TEXT NOT NULL, sender TEXT NOT NULL, alias TEXT NOT NULL, body TEXT NOT NULL, sent INTEGER NOT NULL, expires INTEGER NOT NULL)')
  run('CREATE INDEX IF NOT EXISTS postcard_inbox ON postcards(recipient,expires)')
  run('CREATE INDEX IF NOT EXISTS postcard_due ON postcards(expires)')
  run('CREATE TABLE IF NOT EXISTS postcard_delay(actor TEXT PRIMARY KEY, until_at INTEGER NOT NULL)')
  run('CREATE INDEX IF NOT EXISTS postcard_delay_due ON postcard_delay(until_at)')
  run('CREATE TABLE IF NOT EXISTS postcard_receipts(owner TEXT NOT NULL, nonce TEXT NOT NULL, card_id TEXT NOT NULL, expires INTEGER NOT NULL, PRIMARY KEY(owner,nonce))')
  run('CREATE INDEX IF NOT EXISTS postcard_receipts_due ON postcard_receipts(expires)')

  function expire(now) {
    // Bound one alarm's work. A backlog gets an early follow-up.
    run('DELETE FROM postcards WHERE id IN (SELECT id FROM postcards WHERE expires<=? ORDER BY expires LIMIT 256)',now)
    run('DELETE FROM postcard_delay WHERE actor IN (SELECT actor FROM postcard_delay WHERE until_at<=? ORDER BY until_at LIMIT 256)',now)
    run('DELETE FROM postcard_receipts WHERE rowid IN (SELECT rowid FROM postcard_receipts WHERE expires<=? ORDER BY expires LIMIT 256)',now)
    const due=first('SELECT min(expires) AS tick FROM postcards').tick
    const delay=first('SELECT min(until_at) AS tick FROM postcard_delay').tick
    const rcp=first('SELECT min(expires) AS tick FROM postcard_receipts').tick
    if(due==null&&delay==null&&rcp==null)return null
    return Math.max(now+100,Math.min(due??Infinity,delay??Infinity,rcp??Infinity))
  }
  function inbox(owner,now,opts={}) {
    const usePage=opts.cardCursor!==undefined||opts.cardLimit!==undefined||opts.linkCursor!==undefined||opts.linkLimit!==undefined
    const cardLimit=Math.max(1,Math.min(24,Number.isInteger(opts.cardLimit)?opts.cardLimit:24))
    const linkLimit=Math.max(1,Math.min(64,Number.isInteger(opts.linkLimit)?opts.linkLimit:64))
    let cards
    if(opts.cardCursor!==undefined&&opts.cardCursor!==null){
      if(typeof opts.cardCursor!=='string')return {error:'Invalid cursor.'}
      const parts=opts.cardCursor.split(':')
      if(parts.length!==2||!/^\d+$/.test(parts[0])||!code(parts[1]))return {error:'Invalid cursor.'}
      const expNum=Number(parts[0])
      if(!Number.isSafeInteger(expNum))return {error:'Invalid cursor.'}
      cards=[...run('SELECT id,sender,alias,body,sent,expires FROM postcards WHERE recipient=? AND expires>? AND (expires<? OR (expires=? AND id>?)) ORDER BY expires DESC,id ASC LIMIT ?',
        owner,now,expNum,expNum,parts[1],cardLimit+1)]
    }else{
      cards=[...run('SELECT id,sender,alias,body,sent,expires FROM postcards WHERE recipient=? AND expires>? ORDER BY expires DESC,id ASC LIMIT ?',
        owner,now,usePage?cardLimit+1:24)]
    }
    let nextCardCursor=null
    if(usePage&&cards.length>cardLimit){
      cards=cards.slice(0,cardLimit)
      const tail=cards.at(-1)
      nextCardCursor=tail.expires+':'+tail.id
    }
    // Reveal only a mutual connection. A one-sided allow, block and absence
    // on the other side are deliberately indistinguishable.
    const linkCursor=typeof opts.linkCursor==='string'?opts.linkCursor:''
    const linkOrder=usePage?'a.peer':'a.alias,a.peer'
    let links=[...run(`SELECT a.peer,a.alias,a.blocked,
      CASE WHEN a.blocked=0 AND b.blocked=0 THEN 1 ELSE 0 END AS ready
      FROM postcard_links a LEFT JOIN postcard_links b ON b.owner=a.peer AND b.peer=a.owner
      WHERE a.owner=?${usePage?' AND a.peer>?':''} ORDER BY ${linkOrder} LIMIT ?`,
      ...(usePage?[owner,linkCursor,linkLimit+1]:[owner,64]))]
    let nextLinkCursor=null
    if(usePage&&links.length>linkLimit){
      links=links.slice(0,linkLimit)
      nextLinkCursor=links.at(-1).peer
    }
    return usePage?{cards,links,now,nextCardCursor,nextLinkCursor}:{cards,links,now}
  }
  function knownName(owner,peer,now) {
    for(const socket of ctx.getWebSockets()) {
      if(socket.readyState!==1)continue
      const a=socket.deserializeAttachment()
      if(account(a)&&a.user===peer)return a.player.name
    }
    return first('SELECT alias FROM postcards WHERE recipient=? AND sender=? AND expires>? ORDER BY expires DESC LIMIT 1',owner,peer,now)?.alias
  }
  function handle(a,m,now) {
    if(!account(a))return {error:'Sign in to use the post office.'}
    if(a.trip||!atDesk(a.player))return {error:'Visit the reception desk.'}
    if(!validRequest(m))return {error:invalid}
    const owner=a.user, peer=m.peer
    if(m.op==='list')return inbox(owner,now,m)
    if(m.op==='delete'){
      if(!code(m.id))return {error:invalid}
      run('DELETE FROM postcards WHERE recipient=? AND id=?',owner,m.id)
      return inbox(owner,now)
    }
    if(!address(peer)||peer===owner)return {error:invalid}
    const old=first('SELECT alias,blocked FROM postcard_links WHERE owner=? AND peer=?',owner,peer)
    if(m.op==='remove'){
      run('DELETE FROM postcard_links WHERE owner=? AND peer=?',owner,peer)
    }else if(m.op==='send'){
      const hasNonce=m.clientNonce!==undefined
      if(hasNonce&&!nonceRe(m.clientNonce))return {error:invalid}
      if(hasNonce){
        const prev=first('SELECT card_id,expires FROM postcard_receipts WHERE owner=? AND nonce=? AND expires>?',owner,m.clientNonce,now)
        if(prev)return {...inbox(owner,now),duplicate:true,receiptId:prev.card_id}
      }
      const body=postcardText(m.body)
      if(!body)return {error:'Use 1–320 characters of plain text.'}
      if(!old||old.blocked||!first('SELECT 1 FROM postcard_links WHERE owner=? AND peer=? AND blocked=0',peer,owner))return {error:denied}
      if(first('SELECT 1 FROM postcard_delay WHERE actor=? AND until_at>?',owner,now))return {error:'Wait ten seconds between postcards.'}
      if(first('SELECT 1 FROM postcards WHERE recipient=? AND expires>? LIMIT 1 OFFSET 23',peer,now))return {error:denied}
      const cardId=crypto.randomUUID()
      const expires=now+postcardLife
      run('INSERT INTO postcards(id,recipient,sender,alias,body,sent,expires) VALUES(?,?,?,?,?,?,?)',
        cardId,peer,owner,a.player.name,body,now,expires)
      run('INSERT OR REPLACE INTO postcard_delay(actor,until_at) VALUES(?,?)',owner,now+10000)
      if(hasNonce){
        run('INSERT OR REPLACE INTO postcard_receipts(owner,nonce,card_id,expires) VALUES(?,?,?,?)',owner,m.clientNonce,cardId,expires)
        onSent?.(owner,cardId,now)
        return {...inbox(owner,now),receiptId:cardId}
      }
      onSent?.(owner,cardId,now)
    }else{
      if(m.op==='allow'&&old?.blocked)return {error:'Unblock this person before allowing mail.'}
      const alias=old?.alias??knownName(owner,peer,now)
      if(!alias)return {error:'Choose a signed-in visitor at the hotel.'}
      if(!old&&first('SELECT 1 FROM postcard_links WHERE owner=? LIMIT 1 OFFSET 63',owner))return {error:'Remove a contact before adding another.'}
      run('INSERT OR REPLACE INTO postcard_links(owner,peer,alias,blocked) VALUES(?,?,?,?)',owner,peer,alias,m.op==='block'?1:0)
    }
    return inbox(owner,now)
  }
  function dispatch(ws,m,now=Date.now()) {
    if(ws.readyState!==1||!Number.isSafeInteger(m?.request)||m.request<1)return
    let reply
    try {
      const a=ws.deserializeAttachment()
      reply=storage.transactionSync(()=>handle(a,m,now))
    } catch {
      // Do not let a SQL error or its arguments enter a generic socket log.
      reply={error:'Post office unavailable.'}
    }
    try { ws.send(JSON.stringify({type:'postcard',request:m.request,...reply})) } catch { /* no delivery replay */ }
  }
  return {dispatch,expire}
}

// One private request in flight. No reconnect queue, automatic retry, storage or logging.
export function postcardLink(online,send) {
  let serial=0,pending
  function clear(result={error:'Connection lost. Check your inbox before retrying.'}) {
    if(!pending)return
    const {timer,resolve}=pending
    pending=null
    clearTimeout(timer)
    resolve(result)
  }
  function receive(m) {
    if(pending&&m.type==='postcard'&&m.request===pending.request)clear(m)
  }
  function postcard(command) {
    if(!online())return Promise.resolve({error:'Connect to collect your postcards.'})
    if(pending)return Promise.resolve({error:'Please wait for the previous request.'})
    return new Promise(resolve=>{
      const request=++serial
      pending={request,resolve,timer:setTimeout(()=>clear(),10000)}
      try {
        if(!send({...command,type:'postcard',request}))clear()
      } catch {clear()}
    })
  }
  return {postcard,receive,clear}
}

function el(parent,tag,text='') {
  const node=document.createElement(tag)
  node.textContent=text
  parent.append(node)
  return node
}
function action(parent,label,fn) {
  const button=el(parent,'button',label)
  button.type='button'
  button.style.cssText='margin:4px 4px 4px 0;min-height:44px'
  button.onclick=fn
  return button
}

export function postcards(api) {
  const root=api.panel('Reception · Postcards')
  if(!api.online()||!address(api.player.id)||api.owner?.()==='guest'){
    el(root,'p','Sign in to Launchpad and return to reception while online to exchange postcards.')
    return
  }
  const owner=api.player.id
  api.contacts?.protect()
  function person(name,id,blocked=false){
    const label=blocked?name:api.contacts?.label({id,name})??name
    return label+' · '+id.slice(-8)
  }
  el(root,'small','Private to the recipient. The hotel stores each card for up to 30 days. Mail is not end-to-end encrypted. Names can change, so check the account suffix.')
  const status=el(root,'p','Collecting mail…')
  status.setAttribute('role','status')
  status.tabIndex=-1
  const body=el(root,'div')
  let closed=false,busy=false,deadline=Infinity
  function available(){return api.online()&&api.player.id===owner&&!document.hidden}
  function conceal(){if(!closed)api.close()}
  const poll=setInterval(()=>{
    if(!available()||performance.now()>=deadline)conceal()
  },1000)
  const visibility=()=>{if(document.hidden)conceal()}
  document.addEventListener('visibilitychange',visibility)
  window.addEventListener('pagehide',conceal)
  api.onClose(()=>{
    closed=true
    clearInterval(poll)
    document.removeEventListener('visibilitychange',visibility)
    window.removeEventListener('pagehide',conceal)
    body.replaceChildren()
  })
  async function request(command={op:'list'},note='') {
    if(busy||closed)return
    if(!available())return conceal()
    busy=true
    body.inert=true
    const start=performance.now()
    const reply=await api.postcard(command)
    if(closed)return
    if(!available())return conceal()
    busy=false
    body.inert=false
    if(reply.error){
      status.textContent=reply.error
      if(!body.childElementCount)action(body,'Try again',()=>request())
      status.focus()
      return
    }
    deadline=Math.min(...reply.cards.map(c=>start+c.expires-reply.now))
    if(performance.now()>=deadline)return conceal()
    render(reply,note)
  }
  function compose(contact) {
    body.replaceChildren()
    status.textContent='To '+person(contact.alias,contact.peer)
    const label=el(body,'label','Write a postcard')
    const message=el(label,'textarea')
    message.maxLength=320
    message.rows=5
    message.autocomplete='off'
    message.spellcheck=false
    message.setAttribute('autocorrect','off')
    message.style.cssText='display:block;width:100%;font:inherit;color:inherit;background:#18132c;padding:12px;border-radius:12px;border:1px solid #8583ab;margin:8px 0'
    const counter=el(body,'small')
    // A lost acknowledgment leaves this draft open. Reuse its receipt key
    // on deliberate retry only, never across contacts or edited messages.
    let attempt
    const send=action(body,'Send postcard',()=>{
      if(attempt?.body!==message.value)attempt={body:message.value,clientNonce:crypto.randomUUID()}
      return request({op:'send',peer:contact.peer,...attempt},'Delivered.')
    })
    message.oninput=()=>{
      counter.textContent=message.value.length+' / 320 · Closing or hiding this view discards your draft.'
      send.disabled=!postcardText(message.value)
    }
    message.oninput()
    action(body,'Discard',()=>request())
    message.focus()
  }
  function render({cards,links},note) {
    body.replaceChildren()
    status.textContent=note||'Your address ends in '+owner.slice(-8)+'.'
    status.focus()
    const known=new Map(links.map(o=>[o.peer,o]))
    const intro=el(body,'div')
    action(intro,'Refresh',()=>request())
    el(intro,'small','Both people must choose Allow. No invitation is sent. Once connected, either person can leave mail while the other is away.')
    el(body,'h3','Inbox · '+cards.length+' / 24')
    if(!cards.length)el(body,'p','No postcards waiting.')
    for(const card of cards){
      const row=el(body,'article')
      row.style.cssText='padding:14px;margin:10px 0;background:#372948;border-left:4px solid #f6bf82;border-radius:8px'
      el(row,'strong',person(card.alias,card.sender,known.get(card.sender)?.blocked))
      el(row,'small',new Date(card.sent).toLocaleString()+' · Expires '+new Date(card.expires).toLocaleString())
      const text=el(row,'p',card.body)
      text.style.whiteSpace='pre-wrap'
      text.dir='auto'
      const contact=known.get(card.sender)
      if(contact?.ready)action(row,'Reply',()=>compose(contact))
      if(!contact?.blocked)action(row,'Block sender',()=>request({op:'block',peer:card.sender},'Blocked. Existing cards remain until deleted or expired.'))
      const del=action(row,'Delete',()=>{
        del.textContent='Confirm deletion'
        del.onclick=()=>request({op:'delete',id:card.id},'Postcard deleted.')
        action(row,'Keep',()=>request())
      })
    }
    el(body,'h3','Contacts · '+links.length+' / 64')
    if(!links.length)el(body,'small','Choose a signed-in visitor below to get started.')
    for(const contact of links){
      const {peer,alias,blocked,ready}=contact
      const row=el(body,'div')
      row.style.cssText='padding:10px 0;border-bottom:1px solid #61486f'
      el(row,'strong',person(alias,peer,blocked))
      el(row,'small',blocked?'Blocked':ready?'Connected':'Allowed by you')
      if(ready)action(row,'Write',()=>compose(contact))
      if(!blocked)action(row,'Block',()=>request({op:'block',peer},'Blocked in both directions.'))
      action(row,blocked?'Unblock':'Revoke',()=>request({op:'remove',peer},blocked?'Unblocked. Mail stays off until you allow it again.':'Permission removed.'))
    }
    const visitors=api.people().filter(o=>address(o.id)&&o.id!==owner&&!known.has(o.id))
    el(body,'h3','Signed-in visitors')
    if(!visitors.length)el(body,'small','No new visitors. Refresh when a friend arrives.')
    for(const visitor of visitors)action(body,'Allow '+person(visitor.name,visitor.id),
      ()=>request({op:'allow',peer:visitor.id},'Allowed. Both people must choose Allow before exchanging mail.'))
  }
  request()
}
