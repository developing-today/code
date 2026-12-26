// One owner per optional room. The default route always targets the hotel.
// Keep Streamer Mode masking self-contained so Super's unpersonalized offline
// shell never pulls store/account.mjs auth/linking code into sw.mjs.
const STREAMER_MODE_KEY='id.streamerMode'
export function isStreamerMode(){
  try{
    const raw=localStorage.getItem(STREAMER_MODE_KEY)
    return raw==='1'||raw==='true'
  }catch{return false}
}
export function maskId(){return ''}
export function maskName(nickname){return nickname||'Player'}

export const OBSCURED_INSTANCE_PLACEHOLDER='••••••••'
export function generateObscuredInstanceName(bytes=null){
  const raw=bytes instanceof Uint8Array && bytes.length>=4
    ? bytes.subarray(0,4)
    : crypto.getRandomValues(new Uint8Array(4))
  return 'room-'+Array.from(raw,b=>b.toString(16).padStart(2,'0')).join('')
}
export function formatInstanceName(name,revealed=false){
  if(revealed===true)return typeof name==='string'?name:''
  return OBSCURED_INSTANCE_PLACEHOLDER
}
export function createRevealState(initialRevealed=false){
  let revealed=initialRevealed===true
  return {
    isRevealed:()=>revealed,
    reveal:()=>{revealed=true;return revealed},
    hide:()=>{revealed=false;return revealed},
    toggle:()=>{revealed=!revealed;return revealed},
    display:value=>formatInstanceName(value,revealed),
  }
}
export function formatRoomIdentity(id,name='',streamerMode=isStreamerMode()){
  if(streamerMode){
    return {id:maskId(id),name:maskName(name,id),masked:true}
  }
  return {id,name,masked:false}
}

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
const RECENT_ROOMS_KEY='recentRooms.v1'
export function recordRecentRoom(api,owner,name=''){
  if(!address(owner)||!api?.local||!api?.save)return
  const raw=api.local(RECENT_ROOMS_KEY,[])
  const list=Array.isArray(raw)?raw.filter(r=>r&&address(r.id)):[]
  const cleanName=typeof name==='string'&&name.trim()?name.trim().slice(0,40):'Side room'
  const next=[{id:owner,name:cleanName},...list.filter(r=>r.id!==owner)].slice(0,12)
  api.save(RECENT_ROOMS_KEY,next)
}
export function listRecentRooms(api){
  const raw=api?.local?.(RECENT_ROOMS_KEY,[])
  return Array.isArray(raw)?raw.filter(r=>r&&address(r.id)):[]
}
export function pickRandomRoom(candidates,currentOwner='',rand=Math.random){
  const current=address(currentOwner)?currentOwner:''
  const pool=(Array.isArray(candidates)?candidates:[]).filter(r=>r&&typeof r.id==='string'&&r.id!==current)
  if(!pool.length)return null
  const idx=Math.min(pool.length-1,Math.max(0,Math.floor(rand()*pool.length)))
  return pool[idx]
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
export const ROOM_REFUSAL_LABELS=Object.freeze({
  blocked:'You are blocked from this room.',
  invalid_actor:'Your account ID is not valid for this room.',
  not_listed:'This room is invite-only.',
  password_required:'A room password is required.',
  password_invalid:'Incorrect room password.',
  password_changed:'The room password changed. Rejoin with the current password.',
  group_required:'This room is restricted to members of the owner’s group.',
  coins_required:'More coins are required to enter this room.',
  achievement_required:'A required achievement is missing.',
  title_required:'A required title is missing.',
  place_deleted:'This room was deleted by its owner.',
  place_inactive:'This room is currently closed.',
  place_transferred:'This room was transferred to a new owner.',
  place_rollback:'This room transfer was rolled back. Please reconnect.',
  npc_forbidden:'Automated accounts cannot enter private rooms.',
  role_denied:'Access denied for your current role.',
})
export function settings(owner,name,open,allowed,blocked,extra={}){
  name=name.trim()
  if(!validName(name))throw Error('Enter a room name of 1 to 40 printable characters.')
  const allow=list(allowed,owner),block=list(blocked,owner)
  if(allow.some(id=>block.includes(id)))throw Error('A person cannot appear on both lists.')
  const out={op:'configure',name,public:open===true,allow,block}
  if(extra&&typeof extra==='object'){
    if(extra.groupId!==undefined)out.groupId=extra.groupId||null
    if(extra.minCoins!==undefined){
      const coins=Number(extra.minCoins)
      if(!Number.isSafeInteger(coins)||coins<0||coins>1e9)throw Error('Enter a whole number of coins (0 or more).')
      out.minCoins=coins
    }
    if(extra.requiredAchievements!==undefined)out.requiredAchievements=[...new Set(extra.requiredAchievements.filter(Boolean))]
    if(extra.requiredTitles!==undefined)out.requiredTitles=[...new Set(extra.requiredTitles.filter(Boolean))]
  }
  return out
}
function metadata(raw,owner,me){
  if(raw?.owner!==owner||!validName(raw.name)||typeof raw.public!=='boolean'||
     !Number.isSafeInteger(raw.rev)||raw.rev<0)return null
  const view={owner,name:raw.name,public:raw.public,rev:raw.rev}
  if(raw.status)view.status=raw.status
  if(raw.passwordProtected===true)view.passwordProtected=true
  if(typeof raw.groupId==='string')view.groupId=raw.groupId
  if(Number.isSafeInteger(raw.minCoins)&&raw.minCoins>0)view.minCoins=raw.minCoins
  if(Array.isArray(raw.requiredAchievements))view.requiredAchievements=raw.requiredAchievements.slice()
  if(Array.isArray(raw.requiredTitles))view.requiredTitles=raw.requiredTitles.slice()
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
    const allowedOps=['rotate','revoke','configure','setPassword','clearPassword','delete','deactivate','restore','transfer']
    if(!owner||!online()||!current||me!==owner||pending||command.rev!==current.rev||
       !allowedOps.includes(command.op))
      return Promise.resolve({error:'Check the connection and reopen Rooms to review the latest access list.'})
    let body={op:command.op}
    if(command.op==='configure'){
      try{
        body=settings(owner,command.name,command.public,command.allow.join(' '),command.block.join(' '),{
          ...(Object.hasOwn(command,'groupId')?{groupId:command.groupId}:{}),
          ...(Object.hasOwn(command,'minCoins')?{minCoins:command.minCoins}:{}),
          ...(Object.hasOwn(command,'requiredAchievements')?{requiredAchievements:command.requiredAchievements}:{}),
          ...(Object.hasOwn(command,'requiredTitles')?{requiredTitles:command.requiredTitles}:{}),
        })
      }catch{return Promise.resolve({error:'Check the room settings and try again.'})}
    }else if(command.op==='setPassword'){
      if(typeof command.password!=='string'||command.password.length<4||command.password.length>128)
        return Promise.resolve({error:'Password must be 4 to 128 characters.'})
      body={op:'setPassword',password:command.password}
    }else if(command.op==='transfer'){
      if(!address(command.nextOwner)||command.nextOwner===owner)
        return Promise.resolve({error:'Enter a valid target hotel ID.'})
      body={op:'transfer',nextOwner:command.nextOwner}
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
    hello(){return owner?{place:owner,...(route.invite?{invite:route.invite}:{}),...(route.password?{password:route.password}:{}),...(route.reasons?{reasons:1}:{})}:{}},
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
function copyField(root,label,text,status,obscure=false,revealLabel='Show',hideLabel='Hide'){
  const maskedText=address(text)||account(text)?maskId(text):OBSCURED_INSTANCE_PLACEHOLDER
  let revealed=!obscure
  const el=field(root,label,revealed?text:maskedText)
  el.readOnly=true
  el.style.maxWidth='100%'
  if(obscure){
    const toggle=button(root,revealLabel,()=>{
      revealed=!revealed
      el.value=revealed?text:maskedText
      toggle.textContent=revealed?hideLabel:revealLabel
    })
  }
  button(root,'Copy '+label.toLowerCase(),async()=>{
    try{
      await navigator.clipboard.writeText(text)
      status.textContent=label+' copied.'
    }catch{
      el.value=text;el.focus();el.select()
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
  const streamer=isStreamerMode()

  const status=node(root,'p',notice)
  status.setAttribute('role','status')
  const me=api.player.id,view=api.rooms.current()
  const currentOwner=address(api.place?.owner)?api.place.owner:(address(view?.owner)?view.owner:'')
  if(view?.owner)recordRecentRoom(api,view.owner,view.name)
  const roomSelectSection=node(root,'div')
  roomSelectSection.className='super-room-select'
  node(roomSelectSection,'h3','Room select')
  const selectLabel=node(roomSelectSection,'label')
  selectLabel.append('Choose a room ')
  const select=node(selectLabel,'select')
  select.setAttribute('aria-label','Choose a room')
  let roomOptions=[{id:'',name:'Super Hotel (Main)'}]
  function populateRooms(extra=[]){
    const seen=new Set([''])
    const list=[{id:'',name:'Super Hotel (Main)'}]
    for(const item of [...extra,...listRecentRooms(api)]){
      const id=address(item?.id)?item.id:address(item?.owner)?item.owner:''
      if(!id||seen.has(id))continue
      seen.add(id)
      const label=typeof item?.name==='string'&&item.name.trim()?item.name.trim():'Side room'
      list.push({id,name:streamer?OBSCURED_INSTANCE_PLACEHOLDER:label})
    }
    roomOptions=list
    select.replaceChildren()
    for(const entry of list){
      const opt=node(select,'option',entry.name)
      opt.value=entry.id
      if(entry.id===currentOwner)opt.selected=true
    }
  }
  populateRooms()
  button(roomSelectSection,'Go to room',()=>{
    const target=select.value
    if(target===currentOwner){status.textContent='Already in this room.';return}
    if(!target)navigate()
    else navigate(target)
  })
  button(roomSelectSection,'Random room',()=>{
    const pick=pickRandomRoom(roomOptions,currentOwner)
    if(!pick){status.textContent='No other public rooms open right now.';return}
    if(!pick.id)navigate()
    else navigate(pick.id)
  })
  if(api.online()&&typeof api.rooms?.list==='function'){
    let listClosed=false
    api.onClose?.(()=>{listClosed=true})
    Promise.resolve(api.rooms.list()).then(res=>{
      if(listClosed||!res||!Array.isArray(res.rooms))return
      const publicList=res.rooms.filter(r=>r&&!r.official&&address(r.id))
      populateRooms(publicList)
    }).catch(()=>{})
  }
  if(api.place)button(root,'Leave room',()=>navigate())
  if(!account(api.owner())||!address(me)||!api.online()){
    node(root,'p','Sign in to Launchpad and connect to open a room.')
    node(root,'a','Open Launchpad').href='/try/store/'
    return
  }
  if(view){
    if(streamer){
      const heading=node(root,'h3',OBSCURED_INSTANCE_PLACEHOLDER)
      const nameReveal=createRevealState(false)
      const toggleHeading=button(root,'Show instance name',()=>{
        const shown=nameReveal.toggle()
        heading.textContent=nameReveal.display(view.name)
        toggleHeading.textContent=shown?'Hide instance name':'Show instance name'
      })
    }else{
      node(root,'h3',view.name)
    }
  }
  const mine=view?.owner===me
  if(!mine){
    node(root,'p','Your first visit creates a room for your account. Only you can change its settings.')
    const pendingName=generateObscuredInstanceName()
    const instanceReveal=createRevealState(false)
    const createBox=node(root,'div')
    createBox.className='super-instance-create'
    const instanceInput=field(createBox,'New instance name',instanceReveal.display(pendingName))
    instanceInput.readOnly=true
    instanceInput.setAttribute('aria-label','New instance name')
    const revealBtn=button(createBox,'Show instance name',()=>{
      const shown=instanceReveal.toggle()
      instanceInput.value=instanceReveal.display(pendingName)
      revealBtn.textContent=shown?'Hide instance name':'Show instance name'
    })
    button(createBox,'Copy instance name',async()=>{
      try{
        await navigator.clipboard.writeText(pendingName)
        status.textContent='Instance name copied.'
      }catch{
        status.textContent='Reveal the instance name to copy it.'
      }
    })
    button(root,'My room',()=>navigate(me))
    const owner=field(root,'Room owner ID')
    button(root,'Enter room',()=>{
      const id=owner.value.trim()
      if(!address(id)){status.textContent='Paste the owner’s full hotel ID.';owner.focus();return}
      navigate(id)
    })
    copyField(root,'My hotel ID',me,status,streamer,'Show ID','Hide ID')
    if(view)copyField(root,'Owner ID',view.owner,status,streamer,'Show ID','Hide ID')
    return
  }
  let closed=false
  const concealEditor=e=>{if(e.type==='pagehide'||document.hidden)api.close()}
  document.addEventListener('visibilitychange',concealEditor)
  window.addEventListener('pagehide',concealEditor)
  api.onClose(()=>{
    closed=true
    document.removeEventListener('visibilitychange',concealEditor)
    window.removeEventListener('pagehide',concealEditor)
    root.replaceChildren()
  })
  api.contacts?.protect?.(true)
  const editor=node(root,'div')
  const name=field(editor,'Room name',view.name)
  name.maxLength=40
  const nameFieldReveal=createRevealState(false)
  name.type='password'
  const toggleNameField=button(editor,'Show instance name',()=>{
    const shown=nameFieldReveal.toggle()
    name.type=shown?'text':'password'
    toggleNameField.textContent=shown?'Hide instance name':'Show instance name'
  })
  const line=node(editor,'label')
  const open=node(line,'input')
  open.type='checkbox'
  open.checked=view.public
  line.append('Allow anyone signed in with my room address')
  const friendsLine=node(editor,'label')
  const friendsOnly=node(friendsLine,'input')
  friendsOnly.type='checkbox'
  friendsOnly.checked=view.groupId==='friends'
  friendsLine.append(' Allow mutual friends group (live membership)')
  const coinsField=field(editor,'Minimum coins required',String(view.minCoins??0))
  coinsField.type='number'
  coinsField.min='0'
  const achField=field(editor,'Required achievement IDs (comma-separated)',(view.requiredAchievements??[]).join(', '))
  const titleField=field(editor,'Required titles (comma-separated)',(view.requiredTitles??[]).join(', '))
  node(editor,'small','Otherwise only listed people and holders of the current invite may enter. Blocks always win. Changes can disconnect visitors.')
  const listHost=streamer?node(editor,'details'):editor
  if(streamer)node(listHost,'summary','Manage ID lists (hidden in Streamer mode)')
  const allow=field(listHost,'Allowed hotel IDs',view.allow.join('\n'),true)
  const block=field(listHost,'Blocked hotel IDs',view.block.join('\n'),true)
  node(listHost,'small','One hotel ID per line. Up to 64 people on each list.')
  const candidates=new Map()
  for(const person of api.people())if(address(person.id)&&person.id!==me)candidates.set(person.id,person.name)
  for(const id of api.contacts?.friendIDs?.()??[])if(address(id)&&id!==me&&!candidates.has(id))candidates.set(id,'Friend')
  if(candidates.size){
    const list=node(editor,'details')
    node(list,'summary','Choose from friends and visitors')
    for(const [id,publicName] of candidates){
      const row=node(list,'div')
      const rawLabel=api.contacts?.label?.({id,name:publicName})||publicName
      const shown=formatRoomIdentity(id,rawLabel,streamer)
      node(row,'span',shown.name+' ')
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
      copyField(out,'Invite link',roomURL(location.origin,me,result.invite),note,true,'Show invite link','Hide invite link')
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
    try{
      const extra={
        groupId:friendsOnly.checked?'friends':null,
        minCoins:Number(coinsField.value||0),
        requiredAchievements:achField.value.split(',').map(s=>s.trim()).filter(Boolean),
        requiredTitles:titleField.value.split(',').map(s=>s.trim()).filter(Boolean),
      }
      void submit(settings(me,name.value,open.checked,allow.value,block.value,extra))
    }catch(error){status.textContent=error.message;status.scrollIntoView({block:'nearest'})}
  })
  const pwBox=node(editor,'div')
  const pwField=field(pwBox,view.passwordProtected?'Replace room password':'Set room password','')
  pwField.type='password'
  button(pwBox,'Set password',()=>void submit({op:'setPassword',password:pwField.value}))
  if(view.passwordProtected)button(pwBox,'Clear password',()=>void submit({op:'clearPassword'}))
  const links=node(editor,'div')
  function confirm(label,op,question,msg='Anyone relying on the old link will lose access. Unsaved list edits will be discarded.'){
    button(links,label,()=>{
      links.replaceChildren()
      node(links,'p',msg)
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
    if(view.status==='deleted'){
      confirm('Restore room','restore','Confirm restore','This reopens your room directory entry.')
    }else{
      confirm('Delete room','delete','Confirm delete','Deleting disconnects all visitors and tombstones this room until restored.')
    }
    copyField(links,'My hotel ID',me,status,streamer,'Show ID','Hide ID')
  }
  showLinks()
}
