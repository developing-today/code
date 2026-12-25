// Permanent chat archive for Super.
//
// Chat used to live only in the Durable Object's rolling `events` window
// (trimmed to the newest 65536 events of every kind) and in each client's
// last-40 bubble list, so there was no way to view chat logs and nothing
// was kept permanently. This module is the archive: every accepted chat
// message is copied into `chat_log` in the same Cloudflare Durable Object
// SQLite database, which is never trimmed. The only exceptions are the
// moderation ones Drewry asked for: a message a mod blocks is scrubbed
// from the archive, and a muted user's messages are neither broadcast nor
// archived.
//
// Scopes: each entry carries its chat level (global/room/say/yell/whisper)
// and its cabinet (the game id the speaker was playing, or 'super' for
// the arcade itself), so logs can be read per cabinet and per level.
// Whispers are archived but only readable by their author and by mods.
export const CHAT_LOG_LEVELS=Object.freeze(['global','room','say','yell','whisper','cabinet'])
const address=id=>typeof id==='string'&&/^[ug]-[a-f0-9]{32}$/.test(id)
export const normalizeChatLevel=value=>CHAT_LOG_LEVELS.includes(value)?value:null
export function normalizeCabinet(value){
  if(typeof value!=='string')return null
  const cabinet=value.trim().toLowerCase()
  return /^[a-z0-9][a-z0-9_-]{0,79}$/.test(cabinet)?cabinet:null
}
export const clampChatLogLimit=value=>Number.isSafeInteger(value)?Math.min(100,Math.max(1,value)):50

export function openChatLog(sql){
  const run=(q,...args)=>sql.exec(q,...args)
  const first=(...args)=>[...run(...args)][0]
  run(`CREATE TABLE IF NOT EXISTS chat_log(
    seq INTEGER PRIMARY KEY, at INTEGER NOT NULL, actor TEXT NOT NULL,
    alias TEXT NOT NULL DEFAULT '', channel TEXT NOT NULL DEFAULT 'say',
    cabinet TEXT NOT NULL DEFAULT 'super', room TEXT NOT NULL DEFAULT '',
    text TEXT, blocked INTEGER NOT NULL DEFAULT 0, blocked_by TEXT)`)
  run('CREATE INDEX IF NOT EXISTS chat_log_scope ON chat_log(cabinet,channel,seq)')
  run('CREATE INDEX IF NOT EXISTS chat_log_actor ON chat_log(actor,seq)')
  run(`CREATE TABLE IF NOT EXISTS chat_mutes(
    actor TEXT PRIMARY KEY, muted_by TEXT NOT NULL, at INTEGER NOT NULL,
    expires INTEGER)`)
  // Backfill whatever chat the rolling events window still holds, so the
  // archive starts from everything that has not already been trimmed.
  // INSERT OR IGNORE keeps restarts and already-archived rows untouched,
  // including rows a mod has since scrubbed.
  try{
    run(`INSERT OR IGNORE INTO chat_log(seq,at,actor,alias,channel,cabinet,room,text)
      SELECT seq,at,actor,
        coalesce(json_extract(payload,'$.alias'),''),
        coalesce(json_extract(payload,'$.channel'),'say'),
        'super','',json_extract(payload,'$.text')
      FROM events WHERE kind='chat' AND json_extract(payload,'$.text') IS NOT NULL`)
  }catch{ /* events table not created yet on a brand-new room */ }
  function isMuted(actor,now=Date.now()){
    if(!address(actor))return false
    const row=first('SELECT expires FROM chat_mutes WHERE actor=?',actor)
    if(!row)return false
    if(row.expires!=null&&row.expires<=now){
      run('DELETE FROM chat_mutes WHERE actor=?',actor)
      return false
    }
    return true
  }
  function append({seq,at,actor,alias='',channel='say',cabinet='super',room='',text}){
    if(!Number.isSafeInteger(seq)||!address(actor)||typeof text!=='string'||!text)return false
    if(isMuted(actor,at))return false
    run('INSERT OR IGNORE INTO chat_log(seq,at,actor,alias,channel,cabinet,room,text) VALUES(?,?,?,?,?,?,?,?)',
      seq,at,actor,String(alias).slice(0,64),normalizeChatLevel(channel)??'say',
      normalizeCabinet(cabinet)??'super',String(room).slice(0,32),text)
    return true
  }
  // Newest-first page. Blocked rows never appear; whispers only to their
  // author or a mod. `before` is an exclusive seq cursor for older pages.
  function page({actor=null,mod=false,channel=null,cabinet=null,before=null,limit=50}={}){
    const where=['blocked=0','text IS NOT NULL'],args=[]
    const level=normalizeChatLevel(channel)
    if(level){where.push('channel=?');args.push(level)}
    const cab=normalizeCabinet(cabinet)
    if(cab){where.push('cabinet=?');args.push(cab)}
    if(Number.isSafeInteger(before)&&before>0){where.push('seq<?');args.push(before)}
    if(!mod){where.push("(channel<>'whisper' OR actor=?)");args.push(address(actor)?actor:'')}
    const rows=[...run(
      `SELECT seq,at,actor,alias,channel,cabinet,room,text FROM chat_log
       WHERE ${where.join(' AND ')} ORDER BY seq DESC LIMIT ?`,
      ...args,clampChatLogLimit(limit)+1)]
    const more=rows.length>clampChatLogLimit(limit)
    const entries=rows.slice(0,clampChatLogLimit(limit))
    return {entries,next:beforeCursor(entries,more)}
  }
  function beforeCursor(entries,more){
    return more&&entries.length?entries.at(-1).seq:null
  }
  // A mod blocking a message removes it from the permanent archive (text
  // scrubbed, row kept as a tombstone so seq cursors stay stable) and from
  // the rolling events copy. Returns the author, or null if unknown.
  function blockMessage(seq,by){
    if(!Number.isSafeInteger(seq)||!address(by))return null
    const row=first('SELECT actor,blocked FROM chat_log WHERE seq=?',seq)
    if(!row)return null
    if(!row.blocked){
      run("UPDATE chat_log SET blocked=1,blocked_by=?,text=NULL WHERE seq=?",by,seq)
      try{
        run(`UPDATE events SET payload=json_set(payload,'$.text','[blocked by a mod]')
             WHERE seq=? AND kind='chat'`,seq)
      }catch{ /* events copy is best-effort; the archive is authoritative */ }
    }
    return row.actor
  }
  function mute(actor,by,now=Date.now(),minutes=null){
    if(!address(actor)||!address(by)||actor===by)return false
    const expires=Number.isFinite(minutes)&&minutes>0
      ?now+Math.min(minutes,60*24*30)*60000:null
    run('INSERT OR REPLACE INTO chat_mutes(actor,muted_by,at,expires) VALUES(?,?,?,?)',
      actor,by,now,expires)
    return true
  }
  function unmute(actor){
    if(!address(actor))return false
    const before=first('SELECT count(*) AS n FROM chat_mutes WHERE actor=?',actor)?.n??0
    run('DELETE FROM chat_mutes WHERE actor=?',actor)
    return before>0
  }
  function listMutes(now=Date.now()){
    return [...run('SELECT actor,muted_by,at,expires FROM chat_mutes WHERE expires IS NULL OR expires>? ORDER BY at DESC LIMIT 100',now)]
  }
  function counts(){
    const row=first(`SELECT count(*) AS total,
      sum(CASE WHEN blocked=1 THEN 1 ELSE 0 END) AS blocked FROM chat_log`)
    return {total:row?.total??0,blocked:row?.blocked??0}
  }
  return {append,page,blockMessage,mute,unmute,isMuted,listMutes,counts}
}

const LEVEL_LABELS={global:'Global',room:'Room',say:'Say',yell:'Yell',whisper:'Whisper',cabinet:'Cabinet'}
// Easy chat-log viewing: pick a level and/or cabinet, page backwards
// through the permanent archive. Mods (server says so in the page reply)
// also get block-message / mute-author controls on each entry.
export function chatLogPanel(api,{panel,add,button}){
  const root=panel('Chat logs')
  add(root,'p','Every chat level is kept permanently in Cloudflare. Filter by level or cabinet; whispers stay private to their author and mods.')
  const level=add(root,'select','')
  level.setAttribute('aria-label','Chat level')
  for(const [value,label] of [['','All levels'],...CHAT_LOG_LEVELS.map(id=>[id,LEVEL_LABELS[id]])]){
    const option=add(level,'option',label);option.value=value
  }
  const cabinet=add(root,'input','')
  cabinet.placeholder='Cabinet (blank = all, super = the arcade)'
  cabinet.setAttribute('aria-label','Cabinet')
  cabinet.maxLength=80
  const status=add(root,'small','')
  const list=add(root,'div','')
  let cursor=null,mod=false,busy=false
  async function load(older=false){
    if(busy||!api.chatLog)return
    busy=true
    status.textContent='Loading…'
    const reply=await api.chatLog({
      op:'page',
      ...(level.value?{channel:level.value}:{}),
      ...(cabinet.value.trim()?{cabinet:cabinet.value.trim()}:{}),
      ...(older&&cursor?{before:cursor}:{}),
      limit:50,
    })
    busy=false
    if(!reply||reply.error){
      status.textContent=reply?.error??'Chat logs unavailable. Reconnect and try again.'
      return
    }
    mod=reply.mod===true
    cursor=reply.next??null
    if(!older)list.replaceChildren()
    const entries=[...(reply.entries??[])].reverse()
    if(!entries.length&&!older)add(list,'p','No chat logged here yet.')
    const target=older&&typeof DocumentFragment==='function'?new DocumentFragment():list
    for(const entry of entries){
      const when=new Date(entry.at).toLocaleString()
      const scope=entry.cabinet&&entry.cabinet!=='super'?entry.cabinet:'super'
      const row=add(target,'p',
        `${when} · ${LEVEL_LABELS[entry.channel]??entry.channel} · ${scope} · ${entry.alias||'Visitor'}: ${entry.text}`)
      if(mod){
        button(row,'Block message',async()=>{
          const done=await api.chatLog({op:'block-message',seq:entry.seq})
          if(done&&!done.error){row.remove();status.textContent='Message blocked and removed from the archive.'}
          else status.textContent=done?.error??'Could not block that message.'
        })
        button(row,'Mute author',async()=>{
          const done=await api.chatLog({op:'mute',peer:entry.actor})
          status.textContent=done&&!done.error
            ?'Author muted. Their chat will not be broadcast or archived.'
            :done?.error??'Could not mute that author.'
        })
      }
    }
    if(target!==list&&typeof list.prepend==='function')list.prepend(target)
    status.textContent=cursor?'Showing the newest page.':'End of the log.'
    olderButton.disabled=!cursor
  }
  button(root,'View logs',()=>load(false))
  const olderButton=button(root,'Older messages',()=>load(true))
  olderButton.disabled=true
  level.onchange=()=>load(false)
  void load(false)
  return root
}
