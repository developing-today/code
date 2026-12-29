// A signed-in profile has a separate directory and a private, account-bound
// composer. Its drafts and messages never enter public rooms or share links.
import {personID} from "../player/club/identity.mjs";
import {getSharedAudio} from "./audio.mjs";
import {subscribePrivateStream} from "./private-stream.mjs";

const OUTBOX_KEY="id.launchpad.outbox.v1";

function readOutbox(){
  try{
    const list=JSON.parse(localStorage.getItem(OUTBOX_KEY)||"[]");
    return Array.isArray(list)?list:null;
  }catch{return null;}
}
function writeOutbox(items){
  try{localStorage.setItem(OUTBOX_KEY,JSON.stringify(items));return true;}catch{return false;}
}
function enqueueDM(entry){
  const items=readOutbox()?.filter(x=>!(x?.kind==="dm" && x.viewer===entry.viewer && x.subject===entry.subject && x.nonce===entry.nonce));
  if(!items || items.length>=20)return false;
  items.push(entry);
  return writeOutbox(items);
}

function node(tag,text,cls){
  const el=document.createElement(tag);
  if(text!=null)el.textContent=text;
  if(cls)el.className=cls;
  return el;
}
function button(text,action){
  const el=node("button",text);
  el.type="button";
  el.onclick=action;
  return el;
}

export function socialPanel({viewer,subject,command,personBadge,personLabel=personBadge,openProfile,expanded,active}){
  const own=viewer===subject;
  const root=node("div",null,"id-social");
  const tools=node("div",null,"id-social-tools"),body=node("div"),status=node("small");
  status.setAttribute("role","status");
  root.append(tools,body,status);
  let generation=0,timer,current=null,showDirectory=expanded,showThread=false,activeUpdater=null,flushRunning=false;
  const valid=token=>token===generation && active() && root.isConnected && !document.hidden;
  const request=async(action,params={})=>{
    const data=await command({op:"social",owner:viewer,action,...(action==="directory"?{}:{subject}),...params});
    if(data.viewer!==viewer || (action!=="directory" && data.subject!==subject))throw Error("Refresh your profile.");
    return data;
  };
  async function flushQueuedDMs(){
    if(flushRunning || (typeof navigator!=="undefined" && navigator.onLine===false))return false;
    const all=readOutbox();
    if(!all)return false;
    const mine=all.filter(x=>x?.kind==="dm" && x.viewer===viewer && (!own ? x.subject===subject : true));
    if(!mine.length)return false;
    flushRunning=true;
    let flushed=0;
    const completed=new Set();
    try{
      for(const item of mine){
        try{
          const ack=await command({
            op:"social",owner:viewer,action:"send",subject:item.subject,
            ticket:item.ticket,text:item.text,nonce:item.nonce,
          });
          if(ack?.viewer!==viewer || ack.subject!==item.subject || ack.ticket!==item.ticket)break;
          completed.add(JSON.stringify(item));
          flushed++;
        }catch(err){
          // Only discard permanent rejections from the social endpoint.
          if(!err?.accountChanged && [400,403,422].includes(err?.status))completed.add(JSON.stringify(item));
          else break;
        }
      }
    }finally{
      flushRunning=false;
      if(completed.size){
        const latest=readOutbox();
        if(latest)writeOutbox(latest.filter(x=>!completed.has(JSON.stringify(x))));
      }
    }
    return flushed>0;
  }
  const unsubscribe=subscribePrivateStream(msg=>{
    if(!root.isConnected || !active() || document.hidden)return;
    if(msg?.type==="ready"){
      flushQueuedDMs().then(sent=>{if(sent && activeUpdater)activeUpdater();});
      return;
    }
    if(msg?.type!=="social")return;
    if(!own && msg.from!==subject && msg.subject!==subject)return;
    if(activeUpdater && msg.action==="send")activeUpdater();
    else refresh();
  });
  const onOnline=()=>{flushQueuedDMs().then(sent=>{if(sent && activeUpdater)activeUpdater();});};
  if(typeof window!=="undefined")window.addEventListener("online",onOnline);
  function clear(){
    ++generation;
    clearTimeout(timer);
    activeUpdater=null;
    tools.replaceChildren();
    body.replaceChildren();
    status.textContent="";
    current=null;
  }
  async function refresh(action=own?"directory":"status",params={}){
    clear();
    const token=generation;
    status.textContent="Checking connections…";
    try{
      await flushQueuedDMs();
      const data=await request(action,params);
      if(!valid(token))return;
      status.textContent="";
      current=data;
      if(own)directory(data);
      else controls(data);
    }catch(error){
      if(!valid(token))return;
      status.textContent=error.message;
      tools.append(button("Refresh connections",()=>refresh()));
    }
  }
  function directory({edges,pairs}){
    const incoming=pairs.filter(p=>!p.accepted && p.sender!==viewer);
    const title="Friends & messages"+(incoming.length?" · "+incoming.length+" pending":"");
    const toggle=button(title,()=>{
      showDirectory=!showDirectory;
      if(showDirectory)refresh();
      else display();
    });
    tools.append(toggle);
    function display(){
      body.replaceChildren();
      toggle.setAttribute("aria-expanded",String(showDirectory));
      if(!showDirectory)return;
      const lookup=node("input");
      lookup.setAttribute("aria-label","Full Launchpad ID");
      lookup.placeholder="Paste a full Launchpad ID";
      const find=node("div",null,"id-social-tools");
      find.append(lookup,button("View profile",()=>{
        const id=lookup.value.trim();
        if(!personID(id)){status.textContent="Paste the full u- ID from Inspect full ID.";return;}
        openProfile(id);
      }));
      body.append(find);
      const groups=[
        ["Requests",incoming],["Friends",pairs.filter(p=>p.accepted)],
        ["Sent",pairs.filter(p=>!p.accepted && p.sender===viewer)],
        ["Following",edges.filter(p=>!p.blocked)],["Blocked",edges.filter(p=>p.blocked)]
      ];
      if(!edges.length && !pairs.length)body.append(node("p","Tap a name in Chat or Forums to follow someone or send a friend request."));
      for(const [label,rows] of groups){
        if(!rows.length)continue;
        const group=node("details");
        const summary=node("summary",label+" · "+rows.length);
        group.append(summary);
        function populate(){
          if(!group.open || group.childElementCount>1)return;
          for(const {id,accepted} of rows){
            const row=node("div",null,"id-social-tools");
            const badge=personBadge(id,viewer);
            badge.onclick=()=>openProfile(id);
            row.append(badge);
            if(accepted)row.append(button("Message",()=>openProfile(id,true)));
            group.append(row);
          }
        }
        group.ontoggle=populate;
        group.open=["Requests","Friends"].includes(label);
        populate();
        body.append(group);
      }
      body.append(button("Refresh list",()=>refresh()));
    }
    display();
  }
  function controls({blocked,following,pair}){
    const change=(label,action,params={},warning)=>button(label,()=>{
      if(warning&&!confirm(warning))return;
      showThread=false;
      refresh(action,params);
    });
    const ticket=pair?.ticket;
    if(blocked)tools.append(change("Unblock","unblock"));
    else{
      tools.append(change(following?"Unfollow":"Follow",following?"unfollow":"follow"));
      if(!pair)tools.append(change("Add friend","invite"));
      else if(pair.accepted){
        const toggle=button(showThread?"Close messages":"Message",()=>{
          showThread=!showThread;
          clearTimeout(timer);
          ++generation;
          tools.replaceChildren();
          body.replaceChildren();
          status.textContent="";
          controls(current);
        });
        toggle.setAttribute("aria-expanded",String(showThread));
        tools.append(toggle);
        if(showThread)conversation(ticket);
      }else if(pair.sender===viewer)tools.append(change("Cancel request","dismiss",{ticket}));
      else tools.append(change("Accept request","accept",{ticket}),change("Decline","dismiss",{ticket}));
    }
    if(!blocked){
      if(!pair?.accepted)body.append(node("small",pair?
        (pair.sender===viewer?"Request sent. Messaging unlocks when accepted.":"Friend request. Accept to allow direct messages and reopen any previous history."):
        "Follow saves this profile privately. Friends can message each other."));
      const more=node("details");
      more.append(node("summary","Manage contact"));
      if(pair?.accepted)more.append(change("Remove friend","disconnect",{ticket},
        "End messaging? Previous messages will be available if you become friends again."));
      more.append(change("Block","block",{},"Block friend requests and direct messages from this ID? This also removes the friendship and your follow."));
      body.append(more);
    }
    body.append(button("Friends & messages",()=>openProfile(viewer,true)));
  }
  function conversation(ticket){
    const box=node("section",null,"id-dm");
    const history=node("div",null,"id-dm-history"),input=node("textarea");
    const token=generation;
    const isCurrent=()=>valid(token) && box.isConnected;
    input.placeholder="Write a direct message…";
    input.setAttribute("aria-label","Direct message");
    input.autocomplete="off";input.rows=2;input.maxLength=1500;
    for(const type of ["input","keypress","keydown","keyup","paste","copy","change"])input.addEventListener(type,e=>e.stopPropagation());
    const feedback=node("small");
    feedback.setAttribute("role","status");
    let pending,sequence=0,before=null,readingOld=false,latest=null;
    const send=button("Send",()=>{
      if(!input.value.trim() || input.disabled)return;
      if(pending?.text!==input.value)pending={text:input.value,nonce:crypto.randomUUID()};
      update("send",pending);
    });
    const earlier=button("Older",()=>update("read",{before}));
    const refresh=button("Latest",()=>update("read"));
    const nav=node("div",null,"id-social-tools");
    nav.append(earlier,refresh);
    box.append(node("small","Only you and this friend can read this chat in Launchpad. Messages are stored on the server without end-to-end encryption."),nav,history,input,send,feedback);
    body.append(box);
    earlier.hidden=true;
    async function update(action,params={},poll=false){
      if(!isCurrent() || input.disabled)return;
      const seq=++sequence;
      clearTimeout(timer);
      const sending=action==="send";
      if(sending)input.disabled=send.disabled=refresh.disabled=earlier.disabled=true;
      try{
        if(!sending)await flushQueuedDMs();
        const data=await request(action,{ticket,...params});
        if(!isCurrent() || seq!==sequence)return;
        if(data.ticket!==ticket)throw Error("Reopen the conversation.");
        const sharedAudio=getSharedAudio();
        if(sending){input.value="";pending=null;sharedAudio.play("send");}
        feedback.textContent="";
        const newest=data.messages.at(-1);
        if(poll && latest===newest?.id)return;
        if(poll && latest!=null && newest && newest.sender!==viewer)sharedAudio.play("message");
        const end=history.scrollTop+history.clientHeight>=history.scrollHeight-12;
        if(poll && !end){feedback.textContent="New messages · tap Latest";return;}
        history.replaceChildren();
        latest=newest?.id;
        readingOld=Boolean(params.before);
        before=data.before;
        earlier.hidden=!before;
        for(const row of data.messages){
          const item=node("div",null,row.sender===viewer?"id-dm-out":"id-dm-in");
          const text=node("p",row.text);
          text.dir="auto";
          const stamp=node("small");
          stamp.append(row.sender===viewer?"You":personLabel(subject,viewer), " · "+new Date(row.created).toLocaleString());
          item.append(stamp,text);
          history.append(item);
        }
        if(!data.messages.length)history.append(node("p","No messages yet."));
        history.scrollTop=history.scrollHeight;
      }catch(error){
        if(!isCurrent() || seq!==sequence)return;
        if([401,403,409].includes(error.status)){showThread=false;refreshProfile();return;}
        if(sending && (!error.status || (typeof navigator!=="undefined" && navigator.onLine===false))){
          if(!enqueueDM({kind:"dm",viewer,subject,ticket,nonce:params.nonce,text:params.text,created:Date.now()})){
            feedback.textContent="Could not queue this message. Keep this draft and retry when online.";
            return;
          }
          input.value="";
          pending=null;
          feedback.textContent="Queued offline — will send when reconnected.";
          return;
        }
        feedback.textContent=error.message;
      }finally{
        if(isCurrent() && seq===sequence){
          input.disabled=send.disabled=refresh.disabled=earlier.disabled=false;
          if(!readingOld)timer=setTimeout(()=>update("read",{},true),6000);
        }
      }
    }
    activeUpdater=()=>update("read",{},true);
    update("read");
  }
  const refreshProfile=()=>refresh();
  const destroy=()=>{clear();unsubscribe();if(typeof window!=="undefined")window.removeEventListener("online",onOnline);};
  if(!own)showThread=expanded;
  return {root,clear,refresh:refreshProfile,destroy};
}
