// Text only. Each signed-in author, room, composer and reply has its own
// slot. A tab remembers which reply it was writing independently of others.
const validReply = /^content\/raw-blake3-256\.[0-9a-f]{64}$/;
const validNonce = /^[a-zA-Z0-9_-]{12,80}$/;
const usable = draft => typeof draft?.text==="string" && draft.text.length<=32768 &&
  typeof draft.title==="string" && draft.title.length<=120 && !/[\r\n]/.test(draft.title) &&
  (draft.nonce===undefined || typeof draft.nonce==="string" && validNonce.test(draft.nonce));

export function roomDrafts(viewer,room,forum,disk=()=>localStorage,tab=()=>sessionStorage) {
  if (!viewer || typeof viewer!=="string") throw new TypeError("A signed-in account is required.");
  const scope="id-composer/v1/"+JSON.stringify([viewer,room,!!forum])+"/";
  const selected=scope+"active";
  const memory=new Map(), seen=new Map();
  function active() {
    try {
      const target=tab().getItem(selected);
      if (target && validReply.test(target)) return target;
    } catch {}
  }
  function select(target) {
    try {
      if (target) tab().setItem(selected,target);
      else tab().removeItem(selected);
    } catch {}
  }
  function read(target) {
    const key=scope+(target || "root");
    const copy=memory.get(key);
    if (copy && !copy.saved) return copy;
    try {
      const raw=disk().getItem(key);
      seen.set(key,raw);
      const draft=JSON.parse(raw);
      if (usable(draft) && !(target && draft.title)) {
        const data={text:draft.text,title:draft.title,nonce:draft.nonce,saved:true};
        memory.set(key,data);
        return data;
      }
      memory.delete(key);
    } catch {
      return copy;
    }
  }
  function write(target,text,title,nonce) {
    const key=scope+(target || "root");
    const draft={text,title:target ? "" : title,nonce};
    const conflict="Changed in another tab. Your edits are only in this tab.";
    const unavailable="Storage unavailable. Your edits are only in this tab.";
    const full=draft.text || draft.title;
    const copy={...draft,saved:false};
    memory.set(key,copy);
    try {
      const store=disk();
      // Do not replace a later draft or resurrect a sent one from a stale tab.
      if (store.getItem(key)!==(seen.get(key) ?? null)) return conflict;
      if (full && !usable(draft)) return unavailable;
      const raw=full ? JSON.stringify(draft) : null;
      if (raw===null) store.removeItem(key);
      else store.setItem(key,raw);
      seen.set(key,raw);
      copy.saved=true;
      if (!full) memory.delete(key);
      return full ? "Draft saved on this device" : "";
    } catch {
      return unavailable;
    }
  }
  function clear() {
    let hadDraft=false;
    for (const draft of memory.values()) if (draft.text || draft.title) hadDraft=true;
    seen.clear();
    memory.clear();
    select();
    try {
      const store=disk();
      for (let i=store.length-1;i>=0;i--) {
        const key=store.key(i);
        if (key?.startsWith(scope)) {
          hadDraft=true;
          store.removeItem(key);
        }
      }
    } catch {}
    return hadDraft;
  }
  return {read,write,active,select,clear};
}
