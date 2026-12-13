// Public sockets carry hints only. Reads still go through the graph API with
// the current session, filters and sequence cursor. A reconnect races with
// an initial GET, so the ready handshake always requests a catch-up read.
export function followChat({room, enabled, invalidate, badge, signal, socket = url => new WebSocket(url)}) {
  let channel, timer, fallback, deadline, failures = 0, away = false, live = false;
  const visible = () => !away && !signal.aborted && enabled();
  function label(state,text) {
    badge.dataset.state = state;
    badge.textContent = text;
  }
  function disconnect(keepFallback=false) {
    const old = channel;
    channel = null;
    live = false;
    clearTimeout(timer);
    clearTimeout(deadline);
    timer = deadline = undefined;
    if (!keepFallback) { clearInterval(fallback); fallback=undefined; }
    old?.close();
  }
  function standby() {
    if (!visible()) return;
    label("polling","Checking for messages");
    // Keep using the bounded read pool when upgrades are blocked. The
    // pool owns cancellation, concurrency, request timeout and Retry-After.
    fallback ??= setInterval(()=>{ if (visible()) invalidate(); else sync(); }, 2400);
  }
  function retry() {
    disconnect(visible());
    if (!visible()) return;
    standby();
    const delay = Math.min(30000, 1000 * 2 ** Math.min(failures++,5));
    timer = setTimeout(()=>{ timer=undefined; sync(); },delay + Math.floor(Math.random()*500));
  }
  function sync() {
    if (!visible()) {
      disconnect();
      label("paused",navigator.onLine === false ? "Offline" : "Paused");
      return;
    }
    if (channel || timer !== undefined) return;
    standby();
    if (room==="sprites" || typeof WebSocket==="undefined") return;
    const url = new URL("/try/graph/live",location.origin);
    url.protocol = location.protocol==="https:" ? "wss:" : "ws:";
    url.searchParams.set("room",room);
    if (!failures) label("connecting","Connecting…");
    let ws;
    try { channel=ws=socket(url); } catch { retry(); return; }
    deadline = setTimeout(()=>{ if (ws===channel) retry(); },8000);
    ws.onclose = ws.onerror = ()=>{ if (ws===channel) retry(); };
    ws.onmessage = event=>{
      if (ws!==channel) return;
      if (!visible()) return sync();
      if (typeof event.data!=="string" || event.data.length>128) return;
      let type;
      try { type=JSON.parse(event.data)?.type; } catch { return; }
      if (type==="ready") {
        clearTimeout(deadline);
        clearInterval(fallback);
        fallback = undefined;
        failures = 0;
        live = true;
        label("live","Live");
      } else if (type!=="changed" || !live) return;
      invalidate();
    };
  }
  const wake = ()=>{ away=false; sync(); if (visible()) invalidate(); };
  window.addEventListener("pagehide",()=>{away=true;sync();},{signal});
  window.addEventListener("pageshow",event=>{if (event.persisted) wake();},{signal});
  window.addEventListener("online",wake,{signal});
  window.addEventListener("offline",sync,{signal});
  document.addEventListener("visibilitychange",()=>document.hidden ? sync() : wake(),{signal});
  signal.addEventListener("abort",()=>disconnect(),{once:true});
  sync();
  return {sync};
}

// A bounded, oldest-first timeline. Preserve the reader's place when
// paging backward or when new posts arrive while they read history.
export function chatTimeline(list, jump, signal) {
  let following=true, unread=0;
  const end = ()=>list.scrollHeight-list.scrollTop-list.clientHeight<36;
  function reset() {
    unread=0;
    jump.hidden=true;
  }
  function latest() {
    following=true;
    reset();
    list.scrollTop=list.scrollHeight;
  }
  jump.onclick=latest;
  list.addEventListener("scroll",()=>{
    following=end();
    if (following) reset();
  },{signal});
  // A large photo or an expanded message can change height after insertion.
  const resize = new ResizeObserver(()=>{ if (following) latest(); });
  resize.observe(list);
  signal.addEventListener("abort",()=>resize.disconnect(),{once:true});
  function watch(row) { resize.observe(row); }
  function drop(row) { resize.unobserve(row); row.remove(); }
  function clear() {
    for (const row of list.children) resize.unobserve(row);
    list.replaceChildren();
    following=true;
    reset();
  }
  function install(rows,parent) {
    clear();
    if (parent) rows.push(parent);
    list.append(...rows.reverse());
    for (const row of rows) watch(row);
    latest();
  }
  function previous(rows,thread) {
    const before=list.scrollHeight;
    const top=list.scrollTop;
    const anchor=thread ? list.firstElementChild?.nextElementSibling : list.firstElementChild;
    const batch=document.createDocumentFragment();
    for (const row of rows.reverse()) { watch(row); batch.append(row); }
    following=false;
    list.insertBefore(batch,anchor || null);
    list.scrollTop=top+list.scrollHeight-before;
  }
  function append(rows,thread,own) {
    // Preserve expanded cards, selection and the draft on empty polls.
    if (!rows.length) return;
    const tail=following || own;
    const top=list.scrollTop;
    const height=list.scrollHeight;
    list.append(...rows);
    for (const row of rows) watch(row);
    let before;
    while (list.childElementCount>160) {
      const first=thread ? list.firstElementChild.nextElementSibling : list.firstElementChild;
      drop(first);
      before=Number((thread ? list.firstElementChild.nextElementSibling : list.firstElementChild).dataset.seq);
    }
    if (tail) latest();
    else {
      // Account only for removed rows, leaving the original scroll position
      // unchanged for the common append-only path.
      if (before) {
        const added=list.lastElementChild.getBoundingClientRect().bottom-rows[0].getBoundingClientRect().top;
        list.scrollTop=Math.max(0,top+list.scrollHeight-height-added);
      }
      unread+=rows.length;
      jump.textContent=unread+" new "+(unread===1?"message":"messages")+" ↓";
      jump.hidden=false;
    }
    return before;
  }
  return {install,previous,append,clear,latest};
}
