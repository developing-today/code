// Web Worker owning the LocalIndex: builds/upserts off the main thread,
// answers per-keypress queries by postMessage (structured clone of top-N only).
import {LocalIndex} from "./search-core.js";
const index=new LocalIndex();
self.onmessage=e=>{ const {type,docs,query,opts,id}=e.data;
  if(type==="upsert") index.addAll(docs);                    // catalog/history/neighbors/users/boards
  else if(type==="remove") docs.forEach(d=>index.remove(d));
  else if(type==="search") self.postMessage({type:"results",id,
    results:index.search(query,opts), size:index.docs.size});
};
