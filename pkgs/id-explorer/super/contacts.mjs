// Private display metadata. Never attach these fields to a pose, recipient,
// score, replay, room snapshot, or the public name of a visitor.
const key='contacts.v1',limit=64
const actor=id=>typeof id==='string'&&/^[ug]-[a-f0-9]{32}$/.test(id)
function petname(value){
  if(typeof value!=='string'||value.length>80)return null
  const text=value.normalize('NFC').trim().replace(/ +/g,' ')
  if(!text)return ''
  return Array.from(text).length<=20&&/^[\p{L}\p{N}][\p{L}\p{M}\p{N} _'’-]*$/u.test(text)?text:null
}

export function contacts(api,conceal=()=>{}){
  const scope=api.owner(),guest=scope==='guest'
  let owner,rows,source,protectedView=false
  const valid=()=>api.online()&&!globalThis.document?.hidden&&api.owner()===scope&&
    actor(api.player.id)&&api.player.id.startsWith(guest?'g-':'u-')&&(!owner||owner===api.player.id)
  function unlock(){
    if(!valid())return false
    if(rows)return true
    owner=api.player.id
    const saved=api.local(key,null)
    source=JSON.stringify(saved)
    rows=new Map()
    if(saved?.owner===owner&&Array.isArray(saved.rows)){
      for(const entry of saved.rows.slice(0,limit)){
        if(!actor(entry?.id)||entry.id===owner||typeof entry.friend!=='boolean')continue
        const pet=petname(entry.pet)
        if(pet!==null&&(pet||entry.friend))rows.set(entry.id,{id:entry.id,pet,friend:entry.friend})
      }
    }
    return true
  }
  function protect(force=false){
    if(!unlock()||(!force&&!rows.size)||protectedView)return
    protectedView=true
    api.onClose(()=>{protectedView=false})
  }
  function lock(){
    if(!rows)return
    rows=source=null
    conceal()
    if(protectedView)api.close()
  }
  function poll(){
    if(rows&&!valid())lock()
  }
  function visible(id){return id!==owner&&actor(id)&&!api.safety.hidden(id)}
  function get(id){
    if(!unlock()||!visible(id))return
    const row=rows.get(id)
    if(row)return {...row}
  }
  function label(p,compact=false){
    if(!p||!unlock())return p?.name
    const row=rows.get(p.id)
    if(!row||!visible(p.id))return p.name
    const name=row.pet?'“'+row.pet+'”'+(compact?'':' · '+p.name):p.name
    return (row.friend?'★ ':'')+name
  }
  function list(){
    if(!unlock())return []
    return [...rows.values()].filter(row=>visible(row.id)).map(row=>({...row}))
  }
  // Local selectors may offer these IDs. This grants no entry or mail rights.
  const friendIDs=()=>list().filter(row=>row.friend&&row.id.startsWith('u-')).map(row=>row.id)
  function commit(next){
    if(!valid())return 'Reconnect with the same profile.'
    if(JSON.stringify(api.local(key,null))!==source){
      lock()
      return 'Contacts changed in another tab. Reopen to refresh.'
    }
    const data={owner,rows:[...next.values()]}
    api.save(key,data)
    const encoded=JSON.stringify(data)
    if(JSON.stringify(api.local(key,null))!==encoded)return 'Could not save. Check browser storage.'
    rows=next
    source=encoded
    conceal()
    return ''
  }
  function set(id,value,friend){
    if(!unlock()||!visible(id)||typeof friend!=='boolean')return 'Contact unavailable.'
    const pet=petname(value)
    if(pet===null)return 'Use up to 20 letters, digits, spaces, hyphens, underscores or apostrophes.'
    const next=new Map(rows)
    if(!pet&&!friend)next.delete(id)
    else{
      if(!next.has(id)){
        if(!api.people().some(p=>p.id===id))return 'Visitor has left.'
        if(next.size>=limit)return 'Contact list full. Forget a contact before adding another.'
      }
      next.set(id,{id,pet,friend})
    }
    return commit(next)
  }
  function page(cursor='',pageSize=limit){
    const cap=Math.max(1,Math.min(100,Number.isInteger(pageSize)?pageSize:limit))
    const after=typeof cursor==='string'?cursor:''
    const sorted=list().sort((a,b)=>a.id<b.id?-1:a.id>b.id?1:0).filter(r=>r.id>after)
    const items=sorted.slice(0,cap)
    return {items,nextCursor:sorted.length>cap?items.at(-1).id:null}
  }
  function exportJsonl(){
    if(!unlock())return ''
    return [...rows.values()].filter(r=>visible(r.id)&&r.pet&&r.id.startsWith('u-'))
      .sort((a,b)=>a.id<b.id?-1:a.id>b.id?1:0)
      .map(r=>JSON.stringify({owner,peer:r.id,pet:r.pet}))
      .join('\n')
  }
  function importJsonl(jsonl){
    if(!unlock()||typeof jsonl!=='string')return 'Reconnect with the same profile.'
    const lines=jsonl.split('\n').map(l=>l.trim()).filter(Boolean)
    if(lines.length>limit)return 'Import exceeds local contact cap.'
    const next=new Map(rows)
    for(const line of lines){
      let obj
      try{obj=JSON.parse(line)}catch{return 'Malformed JSONL line.'}
      if(!obj||typeof obj!=='object'||Array.isArray(obj))return 'Malformed JSONL line.'
      if(obj.owner!==owner)return 'Owner mismatch.'
      const id=obj.peer
      if(!actor(id)||id===owner)return 'Invalid contact ID.'
      const pet=petname(obj.pet)
      if(pet===null)return 'Invalid petname.'
      if(!pet){
        const existing=next.get(id)
        if(existing?.friend)next.set(id,{id,pet:'',friend:true})
        else next.delete(id)
      }else{
        if(!next.has(id)&&next.size>=limit)return 'Contact list full.'
        next.set(id,{id,pet,friend:next.get(id)?.friend??false})
      }
    }
    return commit(next)
  }
  async function syncPetnames(){
    if(!unlock()||guest||typeof api.friends!=='function')return {error:'Sign in and connect to sync petnames.'}
    const jsonl=exportJsonl()
    return api.friends({op:'import_petnames',jsonl})
  }
  async function pullFriends(cursor=''){
    if(!unlock()||guest||typeof api.friends!=='function')return {error:'Sign in and connect to view server friends.'}
    return api.friends({op:'list',cursor,limit:64})
  }
  function has(id){return Boolean(unlock()&&visible(id)&&rows.has(id))}
  function count(){return list().length}
  function forget(id){
    if(!unlock()||!visible(id))return 'Contact unavailable.'
    if(!rows.has(id))return ''
    const next=new Map(rows)
    next.delete(id)
    return commit(next)
  }
  function clear(){return unlock()?commit(new Map()):'Reconnect with the same profile.'}
  function storage(e){if(e.key===null||e.key==='super.'+scope+'.'+key)lock()}
  return {get,has,count,list,page,friendIDs,label,set,forget,clear,unlock,protect,poll,lock,storage,exportJsonl,importJsonl,syncPetnames,pullFriends,any:()=>unlock()&&rows.size>0}
}

function add(root,tag,text=''){
  const element=document.createElement(tag)
  element.textContent=text
  root.append(element)
  return element
}
function action(root,text,fn){
  const button=add(root,'button',text)
  button.type='button'
  button.onclick=fn
  return button
}

export function editContact(api,back,peer){
  const book=api.contacts
  if(!book.unlock()||api.safety.hidden(peer.id))return back()
  const root=api.panel('Private contact'),entry=book.get(peer.id)
  book.protect(true)
  add(root,'p',peer.name+' · '+peer.id.slice(-8))
  add(root,'small','Names can change. This visitor’s room ID is '+peer.id+'.')
  const label=add(root,'label','Petname ')
  const input=add(label,'input')
  input.setAttribute('aria-label','Petname')
  input.autocomplete='off'
  input.spellcheck=false
  input.maxLength=40
  input.value=entry?.pet||''
  const toggle=add(root,'p'),friend=add(toggle,'label'),check=add(friend,'input')
  check.type='checkbox'
  check.checked=entry?.friend??false
  friend.append(' Add to my friends')
  add(root,'small','Stored in this browser. Quotation marks identify your petname. A star marks your friends. No notification or invitation is sent.')
  const status=add(root,'p')
  status.setAttribute('role','status')
  function save(pet,star){
    const error=book.set(peer.id,pet,star)
    if(error)status.textContent=error
    else back()
  }
  action(root,'Save contact',()=>save(input.value,check.checked))
  if(entry?.pet)action(root,'Clear petname',()=>save('',entry.friend))
  if(entry)action(root,'Forget contact',()=>save('',false))
  action(root,'Cancel',back)
}

export function friends(api,back){
  const book=api.contacts
  if(!book.unlock())return back()
  const root=api.panel('My friends')
  book.protect(true)
  add(root,'small','Private to this browser profile. Guest IDs may change. Room blocks hide saved contacts. Postcard permissions are separate.')
  const roster=new Map(api.people().map(p=>[p.id,p]))
  const entries=book.list()
  for(const group of [true,false]){
    const people=entries.filter(e=>e.friend===group)
    if(!group&&!people.length)continue
    add(root,'h3',(group?'Friends':'Other petnames')+' · '+people.length)
    if(!people.length)add(root,'p','Choose Private contact beside a visitor in the hotel menu.')
    for(const {id} of people){
      const visitor=roster.get(id),peer=visitor??{id,name:'Away'}
      const row=add(root,'div',book.label(peer)+' · '+id.slice(-8)+' ')
      row.className='people'
      if(visitor)add(row,'small',api.room(peer.x,peer.y))
      action(row,'Edit',()=>editContact(api,()=>friends(api,back),peer))
    }
  }
  action(root,'Back',back)
  if(book.any()){
    const remove=action(root,'Clear all contacts',()=>{
      remove.textContent='Confirm clear all'
      const status=add(root,'p','This removes all friends and petnames, including hidden contacts. Blocks stay in place.')
      status.setAttribute('role','status')
      remove.onclick=()=>{
        const error=book.clear()
        if(error)status.textContent=error
        else back()
      }
    })
  }
}
