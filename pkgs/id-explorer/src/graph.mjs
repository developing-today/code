// Public-only graph. A descriptor ID never encodes where its bytes live.
// Access to the release bucket, Explorer and arbitrary URLs is intentionally absent.
import { descriptor, digest, pack, unpack } from "../graph/pack.mjs";

const utf8 = new TextEncoder();
const INLINE = 4096, MAX_PACK = 8 << 20, MAX_OBJECTS = 250;
const common = {"cache-control":"no-store","x-content-type-options":"nosniff"};
// Allow cross-origin reads of public data without session credentials.
// Signed-in requests never get a CORS grant.
function anonymous(response) {
  response.headers.set("Access-Control-Allow-Origin","*");
  return response;
}
const json = (body, status=200) => Response.json(body,{status,headers:common});
const binary = bytes => new Response(bytes,{headers:{...common,
  "content-type":"application/octet-stream","content-disposition":"attachment",
  "content-security-policy":"default-src 'none'; sandbox"}});
class Problem extends Error {
  constructor(message,status) { super(message); this.status = status; }
}
function check(ok,message,status=400) { if (!ok) throw new Problem(message,status); }
function id(value) {
  check(typeof value==="string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(value),"Invalid graph ID");
  return value;
}
function room(value) {
  check(typeof value==="string" && /^[a-z0-9][a-z0-9_-]{0,47}$/.test(value),"Invalid public room");
  return value;
}
function number(value,max) {
  const n=Number(value);
  check(/^[1-9]\d*$/.test(value) && Number.isSafeInteger(n) && n<=max,"Invalid page parameter");
  return n;
}

// DDL is idempotent. Memoize successful initialization only within this isolate.
const ready = new WeakSet();
async function init(db) {
  if (ready.has(db)) return;
  await db.batch([
    `CREATE TABLE IF NOT EXISTS objects(
      seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, body TEXT NOT NULL, hash TEXT,
      src TEXT, dst TEXT, symmetric INTEGER, subject TEXT, actor TEXT NOT NULL, created INTEGER NOT NULL)`,
    "CREATE INDEX IF NOT EXISTS outgoing ON objects(src,seq) WHERE src IS NOT NULL",
    "CREATE INDEX IF NOT EXISTS incoming ON objects(dst,seq) WHERE dst IS NOT NULL",
    "CREATE INDEX IF NOT EXISTS properties ON objects(subject,seq) WHERE subject IS NOT NULL",
    "CREATE INDEX IF NOT EXISTS by_hash ON objects(hash,seq) WHERE hash IS NOT NULL",
    "CREATE TABLE IF NOT EXISTS blobs(hash TEXT PRIMARY KEY, size INTEGER NOT NULL, data BLOB)",
    `CREATE TABLE IF NOT EXISTS events(
      seq INTEGER PRIMARY KEY, room TEXT NOT NULL, id TEXT NOT NULL, actor TEXT NOT NULL,
      created INTEGER NOT NULL, reply TEXT, UNIQUE(room,id,actor))`,
    "CREATE INDEX IF NOT EXISTS timeline ON events(room,seq)",
    "CREATE INDEX IF NOT EXISTS room_replies ON events(room,reply,seq)",
    "CREATE INDEX IF NOT EXISTS event_object ON events(id,seq)",
    "CREATE TABLE IF NOT EXISTS members(root TEXT, member TEXT, PRIMARY KEY(root,member)) WITHOUT ROWID",
    "CREATE INDEX IF NOT EXISTS containing ON members(member,root)",
  ].map(sql=>db.prepare(sql)));
  ready.add(db);
}

const key = hash => "public/v1/"+hash;
function addObject(db,batch,oid,obj,actor,created) {
  batch.push(db.prepare(`INSERT INTO objects(id,body,hash,src,dst,symmetric,subject,actor,created)
    VALUES(?,?,?,?,?,?,?,?,?) ON CONFLICT(id) DO NOTHING`).bind(oid,JSON.stringify(obj),
    obj.hash??null,obj.from??null,obj.to??null,obj.undirected?1:0,obj.subject??null,actor,created));
}
async function saveBlobs(db,bucket,batch,blobs) {
  // pack() and unpack() both verify the digest and exact length. Blobs
  // missing from a metadata-only pack never reserve or poison a hash.
  for (const [hash,bytes] of blobs) {
    const external=bytes.length>INLINE;
    if (external) await bucket.put(key(hash),bytes,{onlyIf:{etagDoesNotMatch:"*"}});
    batch.push(db.prepare("INSERT INTO blobs(hash,size,data) VALUES(?,?,?) ON CONFLICT(hash) DO NOTHING")
      .bind(hash,bytes.length,external?null:bytes.slice().buffer));
  }
}
async function loadBlob(bucket,obj,row) {
  check(row.size===obj.size,"Content unavailable for this descriptor",404);
  const value = row.data===null ? await (await bucket.get(key(obj.hash)))?.arrayBuffer() : row.data;
  check(value!=null,"Content temporarily unavailable",503);
  const bytes=new Uint8Array(value);
  check(bytes.length===obj.size && digest(bytes)===obj.hash,"Stored content failed verification",503);
  return bytes;
}

async function publish(request,db,bucket,actor,url) {
  const type = request.headers.get("content-type")?.split(";")[0];
  const isPack=type==="application/octet-stream";
  check(isPack || type==="application/json","Expected a graph pack or JSON",415);
  const length=Number(request.headers.get("content-length"));
  check(length>0 && length<=(isPack?MAX_PACK:200000),"Missing or excessive request size",413);
  const bytes=new Uint8Array(await request.arrayBuffer());
  check(bytes.length===length,"Length mismatch");
  const created=Date.now(), batch=[];
  let root, channel, reply=null, blobs;
  if (isPack) {
    channel=room(url.searchParams.get("room"));
    check(channel==="connections","Use the connections room for graph packs");
    let graph;
    try { graph=unpack(bytes); } catch { throw new Problem("Invalid graph pack or damaged content",400); }
    check(graph.objects.size>0 && graph.objects.size<=MAX_OBJECTS,"Expected 1–250 graph objects",413);
    const metadata=pack(graph,false);
    root=digest(metadata);
    addObject(db,batch,root,{kind:"pack",label:graph.objects.size+" objects",size:metadata.length},actor,created);
    for (const [oid,obj] of graph.objects) {
      addObject(db,batch,oid,obj,actor,created);
      batch.push(db.prepare("INSERT OR IGNORE INTO members(root,member) VALUES(?,?)").bind(root,oid));
    }
    blobs=graph.blobs;
  } else {
    let msg;
    try { msg=JSON.parse(new TextDecoder("utf-8",{fatal:true}).decode(bytes)); }
    catch { throw new Problem("Invalid JSON",400); }
    check(msg && typeof msg==="object" && Object.keys(msg).every(k=>["room","text","replyTo","nonce"].includes(k)),
      "Expected a public message");
    channel=room(msg.room);
    check(channel!=="connections","Use a graph pack for Connections");
    check(typeof msg.nonce==="string" && /^[a-zA-Z0-9_-]{12,80}$/.test(msg.nonce),"Supply a unique message nonce");
    check(typeof msg.text==="string" && msg.text.trim() && !/[\ud800-\udfff]/u.test(msg.text),"Expected non-empty UTF-8 text");
    const content=utf8.encode(msg.text);
    check(content.length<=32768,"Message exceeds 32 KiB",413);
    if (msg.replyTo!=null) {
      reply=id(msg.replyTo);
      check(await db.prepare("SELECT 1 FROM events WHERE room=? AND id=?").bind(channel,reply).first(),
        "Reply target not found in this room",404);
    }
    const obj={kind:"file",format:"text",hash:digest(content),size:content.length,
      label:channel+" / "+msg.nonce,sources:["id:public/"+actor+"/"+channel+"/"+msg.nonce+(reply?"/"+reply:"")]};
    root=descriptor(obj);
    addObject(db,batch,root,obj,actor,created);
    if (reply) {
      const link={kind:"link",from:root,to:reply,relation:"reply",note:""};
      addObject(db,batch,descriptor(link),link,actor,created);
    }
    blobs=new Map([[obj.hash,content]]);
  }
  await saveBlobs(db,bucket,batch,blobs);
  batch.push(db.prepare(`INSERT INTO events(room,id,actor,created,reply) VALUES(?,?,?,?,?)
    ON CONFLICT(room,id,actor) DO NOTHING`).bind(channel,root,actor,created,reply));
  await db.batch(batch);
  return json({id:root});
}

async function download(db,bucket,root,full) {
  const {results}=await db.prepare(`SELECT o.id,o.body${full?",b.data,b.size":""} FROM members m
    JOIN objects o ON o.id=m.member ${full?"LEFT JOIN blobs b ON b.hash=o.hash":""}
    WHERE m.root=?`).bind(root).all();
  check(results.length,"Unknown graph pack",404);
  const graph={objects:new Map(),blobs:new Map()};
  for (const row of results) graph.objects.set(row.id,JSON.parse(row.body));
  const metadata=pack(graph,false);
  check(digest(metadata)===root,"Stored graph failed verification",503);
  if (!full) return binary(metadata);
  let total=metadata.length;
  for (const row of results) {
    const obj=graph.objects.get(row.id);
    if (obj.kind!=="file" || graph.blobs.has(obj.hash)) continue;
    check(row.size===obj.size,"Only references are available for some files",409);
    total+=obj.size;
    check(total<=MAX_PACK,"Full pack exceeds 8 MiB",413);
    graph.blobs.set(obj.hash,await loadBlob(bucket,obj,row));
  }
  return binary(pack(graph,true));
}

function item(row) {
  const {seq,id,actor,created,reply,body}=row, object=JSON.parse(body);
  const result={seq,id,actor,created,object};
  if (reply) result.replyTo=reply;
  if (row.children!=null) result.hasReplies=!!row.children;
  if (object.format==="text" && row.data!=null && row.size===object.size) {
    const bytes=new Uint8Array(row.data);
    if (digest(bytes)===object.hash) result.text=new TextDecoder("utf-8",{ignoreBOM:true}).decode(bytes);
  }
  return result;
}

// The room event (not a raw object or link) is the authority for membership.
// Only direct children are fetched. Opening a nested reply costs one page,
// independent of the depth or age of the conversation.
const roomRows = `SELECT e.*,o.body,b.data,b.size,
    EXISTS(SELECT 1 FROM events c WHERE c.room=e.room AND c.reply=e.id) AS children
  FROM events e JOIN objects o ON e.id=o.id
  LEFT JOIN blobs b ON o.hash=b.hash WHERE e.room=?`;

async function read(db,bucket,p,viewer) {
  const modes=["pack","blob","id","node","hash","room","subject","member"].filter(k=>p.has(k));
  check(modes.length<=1,"Choose one graph query");
  const mode=modes[0]??"room";
  for (const key of ["room","topics","thread","before","after","limit"]) {
    check(p.getAll(key).length<=1,"Duplicate page parameter");
  }
  const topics=p.has("topics"), thread=p.has("thread"), newer=p.has("after");
  check(mode==="room" || !(topics || thread || newer),"Expected a room query");
  check(!topics || (!thread && p.get("topics")==="1"),"Choose topics=1 or thread");
  check(!newer || !p.has("before"),"Choose before or after");
  const query=mode==="room"?room(p.get("room")??"general"):id(p.get(mode));
  if (mode==="pack") {
    check(["0","1",null].includes(p.get("full")),"Choose full=0 or full=1");
    return download(db,bucket,query,p.get("full")==="1");
  }
  if (mode==="blob" || mode==="id") {
    const row=await db.prepare(`SELECT o.*,b.data,b.size,
      (SELECT reply FROM events WHERE id=o.id ORDER BY seq LIMIT 1) AS reply
      FROM objects o LEFT JOIN blobs b ON o.hash=b.hash WHERE o.id=?`).bind(query).first();
    check(row,"Unknown graph object",404);
    if (mode==="id") return json(item(row));
    const obj=JSON.parse(row.body);
    check(obj.kind==="file","Expected a file",404);
    return binary(await loadBlob(bucket,obj,row));
  }
  const limit=number(p.get("limit")??"25",50);
  const before=number(p.get("before")??String(Number.MAX_SAFE_INTEGER),Number.MAX_SAFE_INTEGER);
  let statement, parent;
  if (mode==="room") {
    let sql=roomRows;
    const args=[query];
    if (thread) {
      const target=id(p.get("thread"));
      const row=await db.prepare(roomRows+" AND e.id=? LIMIT 1").bind(query,target).first();
      check(row,"Post not found in this room",404);
      parent=item(row);
      sql+=" AND e.reply=?";
      args.push(target);
    } else if (topics) {
      sql+=" AND e.reply IS NULL";
    }
    sql+=newer ? " AND e.seq>? ORDER BY e.seq ASC LIMIT ?" : " AND e.seq<? ORDER BY e.seq DESC LIMIT ?";
    statement=db.prepare(sql).bind(...args,newer?number(p.get("after"),Number.MAX_SAFE_INTEGER):before,limit+1);
  } else {
    const direction=p.get("direction")??"both";
    check(["in","out","both"].includes(direction),"Expected in, out or both");
    const where={
      node:`((src=?1 ${direction==="in"?"AND symmetric=1":""}) OR (dst=?1 ${direction==="out"?"AND symmetric=1":""}))`,
      subject:"subject=?1",hash:"hash=?1",member:"id IN (SELECT root FROM members WHERE member=?1)",
    }[mode];
    statement=db.prepare(`SELECT * FROM objects WHERE ${where} AND seq<?2 ORDER BY seq DESC LIMIT ?3`)
      .bind(query,before,limit+1);
  }
  const {results}=await statement.all();
  return json({parent,items:results.slice(0,limit).map(item),next:results.length>limit?results[limit-1].seq:null,viewer});
}

export async function graphResponse(request,env,actor=null,admit=null) {
  try {
    const url=new URL(request.url), viewer=actor && !actor.guest?actor.id:null;
    const write=request.method==="POST";
    check(write || request.method==="GET","Use GET or POST",405);
    if (write) {
      check(request.headers.get("origin")===url.origin,"Same-origin publishing required",403);
      check(viewer && admit,"Sign in at Launchpad to publish",401);
      // A cookie can change in another tab after a composer is opened.
      // The optional viewer is a precondition, never an identity credential.
      const expected=request.headers.get("X-ID-Viewer");
      check(expected===null || expected===viewer,"Account changed. Refresh before posting.",409);
      check(admit(viewer),"Public posting temporarily limited. Try again in a minute.",429);
    }
    check(env.GRAPH && env.GRAPH_BLOBS,"Public graph unavailable",503);
    await init(env.GRAPH);
    if (write) return await publish(request,env.GRAPH,env.GRAPH_BLOBS,viewer,url);
    const result = await read(env.GRAPH,env.GRAPH_BLOBS,url.searchParams,viewer);
    return actor ? result : anonymous(result);
  } catch (e) {
    if (e instanceof Problem) return json({error:e.message},e.status);
    console.error("Public graph storage operation failed",e.name);
    return json({error:"Public graph temporarily unavailable"},503);
  }
}
