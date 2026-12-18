// One owner per optional room. The default route always targets the hotel.
const address=x=>typeof x==='string'&&/^u-[0-9a-f]{32}$/.test(x)
const secret=x=>typeof x==='string'&&/^[0-9a-f]{64}$/.test(x)
export const account=x=>x!=='u-'+'0'.repeat(64)&&typeof x==='string'&&/^u-[0-9a-f]{64}$/.test(x)
// Catalog.#account marks guests explicitly and omits guest for signed-in actors.
// A guest can also have a well-formed id. Never use it as an account scope.
export function hotelScope(actor){
  return account(actor?.id)&&(actor.guest===undefined||actor.guest===false)?actor.id:'guest'
}
export function roomURL(origin,owner,invite){
  if(!address(owner)||(invite!==undefined&&!secret(invite)))throw Error('Invalid room link')
  const url=new URL('/try/super/',origin)
  url.hash='place='+owner+(invite?'&invite='+invite:'')
  return url.href
}
export function takeRoom(win) {
  const {hash,origin}=win.location
  if(!/^#(?:place|invite)(?:=|&|$)/.test(hash))return null
  const match=/^#place=(u-[a-f0-9]{32})(?:&invite=([a-f0-9]{64}))?$/.exec(hash)
  // Never keep the bearer secret in the visible URL or the history entry.
  // Preserve owner-only routing on reload. A visitor using just an invite
  // must use their original link again after closing or reloading the tab.
  win.history.replaceState(null,'',match?roomURL(origin,match[1]):'/try/super/#place')
  return match?{owner:match[1],invite:match[2]}:{invalid:true}
}
export function storageKey(scope,room,key){
  if(!room||key==='contacts.v1')return 'super.'+scope+'.'+key
  if(!address(room)||!account(scope))throw Error('Invalid room profile')
  return 'super.places.'+scope+'.'+room+'.'+key
}
function navigate(owner){
  history.replaceState(null,'',owner?roomURL(location.origin,owner):'/try/super/')
  location.reload()
}
function validName(name) {
  return typeof name==='string'&&name.length>0&&name.length<=40&&name.trim()===name&&
    !/[\p{Cc}\p{Cs}\p{Bidi_Control}]/u.test(name)
}
function list(text,owner){
  const ids=[...new Set(text.split(/[\s,]+/).filter(Boolean))]
  if(ids.length>64)throw Error('Keep each list to 64 people or fewer.')
  if(ids.includes(owner))throw Error('The owner always has access. Remove your own ID.')
  if(!ids.every(address))throw Error('Use hotel IDs beginning with u- followed by 32 lowercase hexadecimal characters.')
  return ids
}
export function settings(owner,name,open,allowed,blocked){
  name=name.trim()
  if(!validName(name))throw Error('Enter a room name of 1 to 40 printable characters.')
  const allow=list(allowed,owner),block=list(blocked,owner)
  if(allow.some(id=>block.includes(id)))throw Error('A person cannot appear on both lists.')
  return {op:'configure',name,public:open===true,allow,block}
}
function metadata(raw,owner,me){
  if(raw?.owner!==owner||!validName(raw.name)||typeof raw.public!=='boolean'||
     !Number.isSafeInteger(raw.rev)||raw.rev<0)return null
  const view={owner,name:raw.name,public:raw.public,rev:raw.rev}
  if(me===owner){
    for(const k of ['allow','block']){
      if(!Array.isArray(raw[k])||raw[k].length>64||!raw[k].every(address))return null
      view[k]=raw[k].slice()
    }
    view.invited=raw.invited===true
  }
  return view
}

// Commands cannot enter the fixture journal or retry after a dropped receipt.
// Rev is the version the owner actually reviewed while filling out the form.
export function roomLink(route,scope,online,send) {
  if(route&&(!address(route.owner)||!account(scope)||
      (route.invite!==undefined&&!secret(route.invite))))throw Error('Invalid room request')
  const owner=route?.owner
  let current=null,me,serial=0,pending
  function clear(result={error:'Connection changed. Reopen Rooms to check access.'}){
    if(!pending)return
    clearTimeout(pending.timer)
    const {resolve}=pending
    pending=null
    resolve(result)
  }
  function welcome(m) {
    if(!owner)return m.place==null
    me=m.player.id
    current=metadata(m.place,owner,me)
    return !!current
  }
  function receive(m){
    if(!owner||!current)return
    const next=metadata(m.place,owner,me)
    if(next&&next.rev>=current.rev)current=next
    if(!pending||m.request!==pending.id)return
    if(m.error||!next||next.rev!==current.rev||next.rev!==pending.rev+1)return clear({error:'Access was not confirmed. Reopen Rooms and check the current settings.'})
    if(pending.op==='rotate'){
      if(!secret(m.invite))return clear({error:'No usable invite received. Replace it and try again.'})
      return clear({invite:m.invite})
    }
    clear({ok:true})
  }
  function request(command){
    if(!owner||!online()||!current||me!==owner||pending||command.rev!==current.rev||
       !['rotate','revoke','configure'].includes(command.op))
      return Promise.resolve({error:'Check the connection and reopen Rooms to review the latest access list.'})
    let body={op:command.op}
    if(command.op==='configure'){
      try{
        body=settings(owner,command.name,command.public,command.allow.join(' '),command.block.join(' '))
      }catch{return Promise.resolve({error:'Check the room settings and try again.'})}
    }
    return new Promise(resolve=>{
      const id=++serial
      pending={id,resolve,rev:command.rev,op:command.op,timer:setTimeout(()=>clear(),10000)}
      try{
        if(!send({...body,type:'place',request:id,rev:command.rev}))clear()
      }catch{clear()}
    })
  }
  return {
    endpoint(url){if(owner)url.searchParams.set('place',owner)},
    hello(){return owner?{place:owner,...(route.invite?{invite:route.invite}:{})}:{}},
    welcome,receive,request,clear,current:()=>current
  }
}

function node(parent,tag,text='') {
  const el=document.createElement(tag)
  el.textContent=text
  parent.append(el)
  return el
}
function button(parent,text,action){
  const el=node(parent,'button',text)
  el.type='button'
  el.onclick=action
  return el
}
function field(root,label,value='',multi=false){
  const el=node(node(root,'label',label),multi?'textarea':'input')
  el.value=value
  el.autocomplete='off'
  el.spellcheck=false
  if(multi)el.rows=2
  return el
}
function copyField(root,label,text,status){
  const el=field(root,label,text)
  el.readOnly=true
  el.style.maxWidth='100%'
  button(root,'Copy '+label.toLowerCase(),async()=>{
    try{
      await navigator.clipboard.writeText(text)
      status.textContent=label+' copied.'
    }catch{
      el.focus();el.select()
      status.textContent='Selected. Copy the text using your device.'
    }
  })
}
export function roomGate(api,title,message){
  const panel=api.panel(title)
  node(panel,'p',message)
  button(panel,'Return to hotel',()=>navigate())
}
export function rooms(api,notice=''){
  const root=node(api.panel('Rooms'),'div')
  root.className='super-rooms'

  const status=node(root,'p',notice)
  status.setAttribute('role','status')
  const me=api.player.id,view=api.rooms.current()
  if(api.place)button(root,'Leave room',()=>navigate())
  if(!account(api.owner())||!address(me)||!api.online()){
    node(root,'p','Sign in to Launchpad and connect to open a room.')
    node(root,'a','Open Launchpad').href='/try/store/'
    return
  }
  if(view)node(root,'h3',view.name)
  const mine=view?.owner===me
  if(!mine){
    node(root,'p','Your first visit creates a room for your account. Only you can change its settings.')
    button(root,'My room',()=>navigate(me))
    const owner=field(root,'Room owner ID')
    button(root,'Enter room',()=>{
      const id=owner.value.trim()
      if(!address(id)){status.textContent='Paste the owner’s full hotel ID.';owner.focus();return}
      navigate(id)
    })
    copyField(root,'My hotel ID',me,status)
    if(view)copyField(root,'Owner ID',view.owner,status)
    return
  }
  let closed=false
  api.onClose(()=>{closed=true;root.replaceChildren()})
  api.contacts?.protect?.(true)
  const editor=node(root,'div')
  const name=field(editor,'Room name',view.name)
  name.maxLength=40
  const line=node(editor,'label')
  const open=node(line,'input')
  open.type='checkbox'
  open.checked=view.public
  line.append('Allow anyone signed in with my room address')
  node(editor,'small','Otherwise only listed people and holders of the current invite may enter. Blocks always win. Changes can disconnect visitors.')
  const allow=field(editor,'Allowed hotel IDs',view.allow.join('\n'),true)
  const block=field(editor,'Blocked hotel IDs',view.block.join('\n'),true)
  node(editor,'small','One hotel ID per line. Up to 64 people on each list.')
  const candidates=new Map()
  for(const person of api.people())if(address(person.id)&&person.id!==me)candidates.set(person.id,person.name)
  for(const id of api.contacts?.friendIDs?.()??[])if(address(id)&&id!==me&&!candidates.has(id))candidates.set(id,'Friend')
  if(candidates.size){
    const list=node(editor,'details')
    node(list,'summary','Choose from friends and visitors')
    for(const [id,publicName] of candidates){
      const row=node(list,'div')
      const label=api.contacts?.label?.({id,name:publicName})||publicName
      node(row,'span',label+' · '+id.slice(-8)+' ')
      for(const [title,input] of [['Allow',allow],['Block',block]]){
        button(row,title,()=>{
          const values=new Set(input.value.split(/[\s,]+/).filter(Boolean))
          values.add(id)
          input.value=[...values].join('\n')
          status.textContent='Review the lists, then save access.'
        })
      }
    }
  }
  async function submit(command){
    if(editor.inert||closed)return
    editor.inert=true
    status.textContent='Checking access…'
    const result=await api.rooms.request({...command,rev:view.rev})
    if(closed)return
    editor.inert=false
    if(result.error){
      status.textContent=result.error
      status.scrollIntoView({block:'nearest'})
      return
    }
    if(result.invite){
      if(document.hidden||!api.online()){api.close();return}
      const out=api.panel('Room invitation')
      api.contacts?.protect?.(true)
      node(out,'p','Anyone signed in with this link can enter unless blocked. Share privately. This is the only time the link is shown.')
      const note=node(out,'p')
      note.setAttribute('role','status')
      copyField(out,'Invite link',roomURL(location.origin,me,result.invite),note)
      button(out,'Done',()=>rooms(api))
      const conceal=e=>{if(e.type==='pagehide'||document.hidden)api.close()}
      document.addEventListener('visibilitychange',conceal)
      window.addEventListener('pagehide',conceal)
      api.onClose(()=>{document.removeEventListener('visibilitychange',conceal);window.removeEventListener('pagehide',conceal);out.replaceChildren()})
      return
    }
    rooms(api,command.op==='revoke'?'Invite revoked.':'Access saved.')
  }
  button(editor,'Save access',()=>{
    try{void submit(settings(me,name.value,open.checked,allow.value,block.value))}
    catch(error){status.textContent=error.message;status.scrollIntoView({block:'nearest'})}
  })
  const links=node(editor,'div')
  function confirm(label,op,question){
    button(links,label,()=>{
      links.replaceChildren()
      node(links,'p','Anyone relying on the old link will lose access. Unsaved list edits will be discarded.')
      button(links,question,()=>submit({op}))
      button(links,'Cancel',showLinks)
    })
  }
  function showLinks(){
    links.replaceChildren()
    if(view.invited){
      confirm('Replace invite','rotate','Confirm replacement')
      confirm('Revoke invite','revoke','Confirm revoke')
    }else button(links,'Create invite',()=>submit({op:'rotate'}))
    copyField(links,'My hotel ID',me,status)
  }
  showLinks()
}
