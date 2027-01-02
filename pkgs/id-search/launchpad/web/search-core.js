// Pure, dependency-free core: shared by web page, Web Worker, APK WebView, Node tests.
// No DOM/network here -> identical ranking everywhere; Python mirror in python/launchpad/.
export const SOURCES = ["catalog","history","neighbors","users","leaderboards"];
export const WEIGHTS = {catalog:1.0, history:1.6, neighbors:0.9, users:0.8, leaderboards:0.7};
export const tokenize = s => (s||"").toLowerCase().normalize("NFKD")
  .replace(/[^\p{L}\p{N}]+/gu," ").trim().split(/\s+/).filter(Boolean);
const trigrams = s => { const p=`  ${s} `,o=new Set();
  for(let i=0;i<p.length-2;i++) o.add(p.slice(i,i+3)); return o; };

export class LocalIndex {
  constructor(){ this.docs=new Map(); this.meta=new Map(); this.postings=new Map(); this.terms=[]; this.tri=new Map(); }
  add(doc){ // doc: {id,title,desc?,source,popularity?,ts?,neighbors?[],rank?}
    if(this.docs.has(doc.id)) this.remove(doc.id);
    this.docs.set(doc.id,doc);
    this.meta.set(doc.id,{lower:doc.title.toLowerCase(),
      pop:Math.log1p(doc.popularity||0)/10, board:doc.rank?1/Math.sqrt(doc.rank):0,
      weight:WEIGHTS[doc.source]??1}); // precomputed: per-keypress path stays arithmetic-only
    for(const t of new Set([...tokenize(doc.title),...tokenize(doc.desc||"")]))
      (this.postings.get(t) ?? this.postings.set(t,new Set()).get(t)).add(doc.id);
    for(const g of trigrams(doc.title.toLowerCase()))
      (this.tri.get(g) ?? this.tri.set(g,new Set()).get(g)).add(doc.id);
    this.terms=null; // lazily re-sorted on next search (background rebuild in worker)
  }
  remove(id){ const d=this.docs.get(id); if(!d) return; this.docs.delete(id); this.meta.delete(id);
    for(const s of this.postings.values()) s.delete(id);
    for(const s of this.tri.values()) s.delete(id); this.terms=null; }
  addAll(docs){ for(const d of docs) this.add(d); }
  #sortedTerms(){ if(!this.terms) this.terms=[...this.postings.keys()].sort(); return this.terms; }
  #prefixIds(q){ // binary search over sorted terms -> all terms with prefix q
    const terms=this.#sortedTerms(); let lo=0,hi=terms.length;
    while(lo<hi){const m=(lo+hi)>>1; terms[m]<q?lo=m+1:hi=m;}
    const out=new Map(); // id -> best term quality
    for(let i=lo;i<terms.length&&terms[i].startsWith(q);i++)
      for(const id of this.postings.get(terms[i]))
        out.set(id,Math.max(out.get(id)||0, terms[i]===q?1:0.75));
    return out; }
  #fuzzyIds(q){ if(q.length<4) return new Map(); const counts=new Map();
    for(const g of trigrams(q)) for(const id of this.tri.get(g)||[])
      counts.set(id,(counts.get(id)||0)+1);
    const out=new Map(); for(const [id,c] of counts) if(c>=2) out.set(id,Math.min(0.5,c/8));
    return out; }
  /** Per-keypress: synchronous, no I/O. Budget <16ms for ~50k docs (see DESIGN). */
  search(query,{limit=20,now=Date.now(),seedIds=[]}={}){
    const qs=tokenize(query); if(!qs.length) return [];
    const cand=new Map(); // id -> textScore (AND across query tokens, best per token)
    qs.forEach((q,qi)=>{
      const hits=this.#prefixIds(q);
      if(hits.size<20) for(const [id,s] of this.#fuzzyIds(q)) // fuzzy only when prefix is thin
        hits.set(id,Math.max(hits.get(id)||0,s));
      for(const [id,s] of hits){
        const cur=cand.get(id)||{sum:0,matched:0};
        if(qi===0||cur.matched===qi){cur.sum+=s;cur.matched++;cand.set(id,cur);} }
    });
    const seeds=new Set(seedIds), qlower=query.trim().toLowerCase(), scored=[];
    for(const [id,{sum,matched}] of cand){
      if(matched<qs.length) continue;
      const d=this.docs.get(id); if(!d) continue;
      const m=this.meta.get(id), text=sum/qs.length;
      const titleBoost=m.lower.startsWith(qlower)?0.5:0;
      const recency=d.ts?Math.exp(-(now-d.ts)/(30*864e5)):0;
      const neighbor=(d.neighbors||[]).some(n=>seeds.has(n))?1:0;
      const score=(text+titleBoost+0.3*m.pop+0.4*recency+0.6*neighbor+0.4*m.board)*m.weight;
      scored.push([score,id,text,titleBoost,recency,neighbor]); // lightweight; materialize top-N only
    }
    scored.sort((a,b)=>b[0]-a[0]);
    const picked=[],per={},rest=[];
    for(const row of scored){ const src=this.docs.get(row[1]).source;
      per[src]=(per[src]||0)+1; (per[src]<=5?picked:rest).push(row); }
    return [...picked,...rest].slice(0,limit).map(([score,id,text,titleBoost,recency,neighbor])=>{
      const d=this.docs.get(id), m=this.meta.get(id);
      return {...d,score,provenance:"local",
        parts:{text,titleBoost,pop:m.pop,recency,neighbor,board:m.board,source:m.weight}}; });
  }
}
/** Merge server hits over local: server wins on id, local-only kept, provenance kept. */
export function mergeResults(local,server,limit=20){
  const byId=new Map(local.map(r=>[r.id,r]));
  for(const s of server) byId.set(s.id,{...s,provenance:"server",
    score:Math.max(s.score??0, byId.get(s.id)?.score??0)});
  return [...byId.values()].sort((a,b)=>b.score-a.score).slice(0,limit);
}
/**
 * Pause/Enter server escalation. Local runs every keypress (caller);
 * server fires only after `pauseMs` of no typing OR explicit enter().
 * Superseded requests aborted; stale responses dropped by sequence number.
 */
export class ServerEscalator {
  constructor(fetchServer,{pauseMs=400,onResults=()=>{}}={}){
    Object.assign(this,{fetchServer,pauseMs,onResults,seq:0,timer:null,ctrl:null}); }
  typed(query){ clearTimeout(this.timer);
    if(query.trim()) this.timer=setTimeout(()=>this.#fire(query,"pause"),this.pauseMs); }
  enter(query){ clearTimeout(this.timer); if(query.trim()) return this.#fire(query,"enter"); }
  async #fire(query,trigger){ const seq=++this.seq; this.ctrl?.abort();
    this.ctrl=new AbortController();
    try{ const r=await this.fetchServer(query,{signal:this.ctrl.signal,trigger});
      if(seq===this.seq) this.onResults(r,{query,trigger}); return r;
    }catch(e){ if(e?.name!=="AbortError"&&seq===this.seq)
      this.onResults([],{query,trigger,error:String(e)}); } }
  cancel(){ clearTimeout(this.timer); this.ctrl?.abort(); this.seq++; }
}
