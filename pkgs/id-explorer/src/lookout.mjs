import {neighborhood,validFrame} from "../reach/protocol.mjs";

// Eight possible neighbors, independent of sector population. Use the
// ordinary read-only socket at each neighbor. These upstream sockets
// never send poses, so a cycle cannot rebroadcast itself.
export class Lookout {
  constructor(home,store) {
    this.home=home;
    this.store=store;
    this.edges=new Map();
    this.viewers=new Map();
  }
  watch(ws,p) {
    const cells=p ? [...neighborhood(p.x,p.y)].filter(z=>z!==this.home.z) : [];
    const key=cells.join(",");
    const last=this.viewers.get(ws);
    if(last?.key===key) return;
    for(const z of cells) {
      let edge=this.edges.get(z);
      if(!edge) {
        edge={z,refs:0,retry:700};
        this.edges.set(z,edge);
        void this.listen(edge);
      }
      edge.refs++;
    }
    for(const z of last?.cells??[]) {
      const edge=this.edges.get(z);
      if(--edge.refs===0) {
        this.edges.delete(z);
        clearTimeout(edge.timer);
        clearInterval(edge.alive);
        edge.socket?.close();
      }
    }
    if(p) this.viewers.set(ws,{key,cells});
    else this.viewers.delete(ws);
    if(!this.viewers.size) {
      clearTimeout(this.timer);
      this.timer=null;
      this.local=null;
    }
  }
  async listen(edge) {
    const current=()=>this.edges.get(edge.z)===edge;
    let ws,ended=false;
    const lost=()=>{
      if(ended || !current()) return;
      ended=true;
      clearInterval(edge.alive);
      edge.frame=edge.socket=null;
      this.refresh();
      edge.timer=setTimeout(()=>this.listen(edge),edge.retry+Math.random()*400);
      edge.retry=Math.min(20000,edge.retry*2);
      try { ws?.close(); } catch {}
    };
    try {
      const result=await this.store.get(this.store.idFromName("aurora:v1:"+edge.z))
        .fetch("https://reach.internal/try/reach/ws?z="+edge.z,{headers:{Upgrade:"websocket"}});
      ws=result.webSocket;
      if(!ws) { await result.body?.cancel(); lost(); return; }
      if(!current()) { ws.accept(); ws.close(); return; }
      edge.socket=ws;
      let seen=Date.now();
      ws.addEventListener("message",e=>{
        if(!current() || ended) return;
        try {
          if(typeof e.data!=="string" || e.data.length>8192) return lost();
          const f=JSON.parse(e.data);
          seen=Date.now();
          if(f?.t==="pong") return;
          if(!validFrame(f,edge.z)) return lost();
          edge.frame=e.data;
          edge.retry=700;
          this.refresh();
        } catch { lost(); }
      });
      ws.addEventListener("close",lost);
      ws.addEventListener("error",lost);
      ws.accept();
      edge.alive=setInterval(()=>{
        if(Date.now()-seen>45000) return lost();
        try { ws.send('{"t":"ping"}'); } catch { lost(); }
      },15000);
    } catch { lost(); }
  }
  // Combine snapshots arriving close together. Create each distinct
  // view once, then share the serialized bytes among its recipients.
  refresh(local) {
    if(!this.viewers.size) return;
    if(local) this.local=local;
    if(!this.local || this.timer) return;
    this.timer=setTimeout(()=>{
      this.timer=null;
      const batches=new Map();
      for(const [ws,{key,cells}] of this.viewers) {
        if(!batches.has(key)) {
          const frames=[this.local];
          for(const z of cells) {
            const frame=this.edges.get(z)?.frame;
            if(frame) frames.push(frame);
          }
          batches.set(key,'{"t":"vista","frames":['+frames.join(",")+']}');
        }
        this.home.send(ws,batches.get(key));
      }
    },65);
  }
}
