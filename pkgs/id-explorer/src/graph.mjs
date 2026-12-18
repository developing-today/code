// Public-only graph. A descriptor ID never encodes where its bytes live.
// Catalog references resolve only through the host's trusted inventory.
import { descriptor, digest, pack, unpack } from "../graph/pack.mjs";
import { activity, appVerb, targets, relations, subjectOf } from "../community/action-record.mjs";
import { normalizeTarget, normalizeCategory } from "../community/discussion.mjs";
import { decodeRaster, rasterType, MAX_IMAGE } from "./graph-media.mjs";
import { encode, hex, validName } from "../../id/packages/id-sprites/web/codec.mjs";
import { catalogSprite, catalogVersion } from "./sprite-catalog.mjs";

const utf8 = new TextEncoder();
const INLINE = 4096, MAX_PACK = 8 << 20, MAX_OBJECTS = 250;
const MAX_SPRITE = 1 << 20;
const CATALOG = "id:catalog";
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

function normalized(parse,value) {
  try { return parse(value); }
  catch { throw new Problem("Invalid discussion link or category",400); }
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
    "CREATE INDEX IF NOT EXISTS symmetric_outgoing ON objects(src,seq) WHERE src IS NOT NULL AND symmetric=1",
    "CREATE INDEX IF NOT EXISTS symmetric_incoming ON objects(dst,seq) WHERE dst IS NOT NULL AND symmetric=1",
    "CREATE INDEX IF NOT EXISTS properties ON objects(subject,seq) WHERE subject IS NOT NULL",
    "CREATE INDEX IF NOT EXISTS by_hash ON objects(hash,seq) WHERE hash IS NOT NULL",
    "CREATE TABLE IF NOT EXISTS blobs(hash TEXT PRIMARY KEY, size INTEGER NOT NULL, data BLOB)",
    `CREATE TABLE IF NOT EXISTS events(
      seq INTEGER PRIMARY KEY, room TEXT NOT NULL, id TEXT NOT NULL, actor TEXT NOT NULL,
      created INTEGER NOT NULL, reply TEXT, UNIQUE(room,id,actor))`,
    "CREATE INDEX IF NOT EXISTS timeline ON events(room,seq)",
    "CREATE INDEX IF NOT EXISTS event_actor ON events(actor,seq)",
    "CREATE INDEX IF NOT EXISTS room_replies ON events(room,reply,seq)",
    "CREATE INDEX IF NOT EXISTS event_object ON events(id,seq)",
    // Only canonical, authenticated publications and verified catalog material
    // populate this index. Imported packs and chat messages are untrusted.
    `CREATE TABLE IF NOT EXISTS sprite_index(
      seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, name TEXT NOT NULL, slot TEXT NOT NULL,
      sha256 TEXT NOT NULL, width INTEGER NOT NULL, height INTEGER NOT NULL, frames INTEGER NOT NULL,
      parent TEXT)`,
    "CREATE INDEX IF NOT EXISTS sprite_name ON sprite_index(name,seq)",
    "CREATE INDEX IF NOT EXISTS sprite_slot ON sprite_index(slot,seq)",
    "CREATE INDEX IF NOT EXISTS sprite_sha256 ON sprite_index(sha256,seq)",
    "CREATE INDEX IF NOT EXISTS sprite_compat ON sprite_index(slot,width,height,frames,seq)",
    // Only the trusted resolver writes aliases. A new inventory revision
    // refreshes the alias without invalidating references to older bytes.
    `CREATE TABLE IF NOT EXISTS sprite_refs(
      version TEXT NOT NULL, name TEXT NOT NULL, id TEXT NOT NULL,
      PRIMARY KEY(version,name)) WITHOUT ROWID`,
    // Optional extension keyed by the authoritative event. Old rows need
    // no rewrite, and importing pack links can never manufacture a post.
    `CREATE TABLE IF NOT EXISTS post_context(
      seq INTEGER PRIMARY KEY, target TEXT, category TEXT, quote_id TEXT, image TEXT, preview TEXT)`,
    "CREATE INDEX IF NOT EXISTS by_target ON post_context(target,seq) WHERE target IS NOT NULL",
    "CREATE INDEX IF NOT EXISTS by_category ON post_context(category,seq) WHERE category IS NOT NULL",
    "CREATE INDEX IF NOT EXISTS by_quote ON post_context(quote_id,seq) WHERE quote_id IS NOT NULL",
    "CREATE INDEX IF NOT EXISTS with_image ON post_context(seq) WHERE image IS NOT NULL",
    "CREATE TABLE IF NOT EXISTS members(root TEXT, member TEXT, PRIMARY KEY(root,member)) WITHOUT ROWID",
    "CREATE INDEX IF NOT EXISTS containing ON members(member,root)",
    // Publication authority stays separate from general user-importable links.
    "CREATE TABLE IF NOT EXISTS publication_actions(seq INTEGER PRIMARY KEY,id TEXT UNIQUE NOT NULL,verb TEXT NOT NULL,body TEXT NOT NULL,edge TEXT UNIQUE NOT NULL)",
    "CREATE TABLE IF NOT EXISTS publication_refs(ref TEXT NOT NULL,seq INTEGER NOT NULL,PRIMARY KEY(ref,seq)) WITHOUT ROWID",
  ].map(sql=>db.prepare(sql)));
  try {
    await db.batch([
      "CREATE VIRTUAL TABLE IF NOT EXISTS objects_fts USING fts5(oid UNINDEXED, body, preview)",
      `CREATE TRIGGER IF NOT EXISTS objects_fts_ai AFTER INSERT ON objects BEGIN
        INSERT INTO objects_fts(oid, body, preview) VALUES (
          new.id,
          new.body,
          COALESCE((SELECT CAST(b.data AS TEXT) FROM blobs b
            WHERE b.hash = new.hash AND b.data IS NOT NULL
              AND json_extract(new.body, '$.format') IN ('text', 'json') LIMIT 1), '')
        );
      END`,
      `CREATE TRIGGER IF NOT EXISTS blobs_fts_ai AFTER INSERT ON blobs WHEN new.data IS NOT NULL BEGIN
        INSERT INTO objects_fts(oid, body, preview)
          SELECT o.id, '', CAST(new.data AS TEXT) FROM objects o
          WHERE o.hash = new.hash AND json_extract(o.body, '$.format') IN ('text', 'json');
      END`,
      `CREATE TRIGGER IF NOT EXISTS post_context_fts_ai AFTER INSERT ON post_context WHEN new.preview IS NOT NULL BEGIN
        INSERT INTO objects_fts(oid, body, preview)
          SELECT e.id, '', new.preview FROM events e WHERE e.seq = new.seq;
      END`,
      `INSERT INTO objects_fts(oid, body, preview)
        SELECT o.id, o.body, COALESCE(
          (SELECT c.preview FROM events e JOIN post_context c ON c.seq = e.seq WHERE e.id = o.id AND c.preview IS NOT NULL LIMIT 1),
          CASE WHEN b.data IS NOT NULL AND json_extract(o.body, '$.format') IN ('text', 'json') THEN CAST(b.data AS TEXT) ELSE '' END
        )
        FROM objects o LEFT JOIN blobs b ON b.hash = o.hash
        WHERE NOT EXISTS (SELECT 1 FROM objects_fts LIMIT 1)`,
    ].map(sql=>db.prepare(sql)));
  } catch { /* Environments without FTS5 fall back to LIKE scans in searchGraph(). */ }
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

async function publicRaster(db,bucket,file) {
  const row=await db.prepare(`SELECT o.body,b.size,b.data FROM objects o
    JOIN blobs b ON b.hash=o.hash WHERE o.id=?`).bind(file).first();
  check(row,"Image not found",404);
  const obj=JSON.parse(row.body);
  check(obj.format==="bytes" && obj.size<=MAX_IMAGE,"Use a PNG or JPEG file up to 512 KiB",415);
  const bytes=await loadBlob(bucket,obj,row), type=rasterType(bytes);
  check(type,"Invalid or oversized raster",415);
  return {bytes,type};
}

async function contextFor(db,bucket,msg,channel,reply,add,blobs) {
  let target=msg.target==null?null:normalized(normalizeTarget,msg.target);
  let category=msg.category==null?null:normalized(normalizeCategory,msg.category);
  if (reply) {
    const parent=await db.prepare(`SELECT c.target,c.category FROM events e
      LEFT JOIN post_context c ON c.seq=e.seq WHERE e.room=? AND e.id=?`).bind(channel,reply).first();
    check(parent,"Reply target not found in this room",404);
    check((target===null || target===parent.target) && (category===null || category===parent.category),
      "A reply must stay on the same link and in the same category",409);
    target=parent.target;
    category=parent.category;
  }
  const quote=msg.quote==null?null:id(msg.quote);
  if (quote) check(await db.prepare("SELECT 1 FROM events WHERE id=?").bind(quote).first(),
    "Quoted public post not found",404);

  function file(bytes,label,format) {
    const hash=digest(bytes);
    blobs.set(hash,bytes);
    return add({kind:"file",format,hash,size:bytes.length,label,sources:[]});
  }
  let subject=target;
  if (target?.startsWith("content/")) {
    check(await db.prepare("SELECT 1 FROM objects WHERE id=?").bind(id(target)).first(),
      "Public graph object not found",404);
  } else if (target) {
    // Every spelling of the same normalized URL shares one graph node.
    // Persist the reference as plain text. The Worker never resolves it.
    subject=file(utf8.encode(target),"Discussion target","text");
  }

  let image=msg.image==null?null:id(msg.image);
  if (msg.imageData!=null) {
    check(!image,"Choose an image ID or an upload");
    const bytes=decodeRaster(msg.imageData);
    check(bytes,"Use a static PNG or JPEG up to 512 KiB, 4096 per side and 12 MP",415);
    image=file(bytes,"Discussion image","bytes");
  } else if (image) await publicRaster(db,bucket,image);

  return {target,category,quote,image,subject};
}

async function publishSprite(db,bucket,msg,actor,created) {
  check(msg && typeof msg==="object" && !Array.isArray(msg) &&
    Object.keys(msg).every(key=>key==="sprite" || key==="parent"),"Expected a sprite and optional parent");
  const {sprite,parent=null}=msg;
  let content;
  // Rebuild the canonical data. Editor state, import paths and caller-supplied
  // metadata never enter the graph or determine authorship.
  try { content=encode(sprite); } catch { throw new Problem("Invalid sprite data",400); }
  check(content.byteLength<=MAX_SPRITE,"Sprite exceeds 1 MiB",413);
  // Distinct, server-selected provenance prevents a signed copy from
  // preempting a catalog ID, even when its name and bytes are identical.
  const catalog=actor===CATALOG;
  const sources=catalog?["id:sprite/v1","id:sprite/v1/catalog"]:["id:sprite/v1"];
  const file={kind:"file",format:"json",hash:digest(content),label:sprite.name,
    size:content.byteLength,sources};
  const root=descriptor(file);
  const lookup=oid=>db.prepare("SELECT parent FROM sprite_index WHERE id=?").bind(oid);
  if (parent!=null) {
    check(id(parent)!==root,"A sprite cannot remix itself");
    check(await lookup(parent).first(),"Original sprite not found",404);
  }
  function published(row) {
    check(parent===null || row.parent===parent,"This sprite already has different provenance",409);
    return root;
  }
  const existing=await lookup(root).first();
  const alias=()=>db.prepare("INSERT OR IGNORE INTO sprite_refs(version,name,id) VALUES(?,?,?)")
    .bind(catalogVersion,sprite.name,root);
  if (existing) {
    if (catalog) await alias().run();
    return published(existing);
  }

  const batch=[];
  addObject(db,batch,root,file,actor,created);
  const sha=await crypto.subtle.digest("SHA-256",content);
  const metadata={
    sha256:Array.from(new Uint8Array(sha),b=>b.toString(16).padStart(2,"0")).join(""),
    slot:sprite.slot,width:sprite.width,height:sprite.height,frames:sprite.frames.length,
  };
  for (const [key,value] of Object.entries(metadata)) {
    const prop={kind:"property",subject:root,key,value};
    addObject(db,batch,descriptor(prop),prop,actor,created);
  }
  await saveBlobs(db,bucket,batch,[[file.hash,content]]);
  // D1 batches are atomic. Concurrent retries, even from another user, can
  // never replace the first publisher or attach a second parent to this ID.
  batch.push(db.prepare(`INSERT INTO events(room,id,actor,created)
    SELECT 'sprites',?,?,? WHERE NOT EXISTS (SELECT 1 FROM sprite_index WHERE id=?)`)
    .bind(root,actor,created,root));
  batch.push(db.prepare(`INSERT INTO sprite_index(seq,id,name,slot,sha256,width,height,frames,parent)
    SELECT seq,id,?,?,?,?,?,?,? FROM events WHERE room='sprites' AND id=? AND actor=?
    ON CONFLICT(id) DO NOTHING`).bind(sprite.name,metadata.slot,metadata.sha256,metadata.width,
      metadata.height,metadata.frames,parent,root,actor));
  if (parent) {
    const link={kind:"link",from:root,to:parent,relation:"remix-of",note:""};
    batch.push(db.prepare(`INSERT INTO objects(id,body,src,dst,symmetric,actor,created)
      SELECT ?,?,?,?,0,?,? WHERE EXISTS(SELECT 1 FROM sprite_index WHERE id=? AND parent=?)
      ON CONFLICT(id) DO NOTHING`).bind(descriptor(link),JSON.stringify(link),root,parent,actor,created,root,parent));
  }
  if (catalog) batch.push(alias());
  batch.push(lookup(root));
  const results=await db.batch(batch);
  return published(results.at(-1).results[0]);
}

// Global aliases are durable. Limit in-flight work within a single graph
// isolate as well, sharing only the scalar ID across concurrent requests.
const pendingRefs=new WeakMap();
async function resolveCatalog(env,name) {
  const db=env.GRAPH;
  const cached=await db.prepare("SELECT id FROM sprite_refs WHERE version=? AND name=?")
    .bind(catalogVersion,name).first();
  if (cached) return cached.id;
  let art;
  try { art=await catalogSprite(name,env); }
  catch (error) {
    if (error?.status===413) throw new Problem("Catalog image is too large. Choose a smaller sprite or tile.",413);
    if (error?.status===404) throw new Problem("Unknown catalog sprite. Check its exact name.",404);
    if (error?.status===415 || error?.status===422)
      throw new Problem("This item cannot be converted to a sprite. Choose a supported raster image.",422);
    throw new Problem("Catalog source unavailable. Retry in a moment or choose another asset.",503);
  }
  check(art,"Unknown catalog sprite. Check its exact name.",404);
  check(art.name===name,"Catalog name mismatch. Refresh the catalog and try again.",409);
  return publishSprite(db,env.GRAPH_BLOBS,{sprite:art},CATALOG,Date.now());
}

async function referenceSprite(request,env) {
  check(request.headers.get("content-type")?.split(";")[0]==="application/json","Expected a catalog reference as JSON",415);
  const length=Number(request.headers.get("content-length"));
  check(length>0 && length<=1024,"Expected a catalog name up to 240 characters",413);
  const bytes=await request.arrayBuffer();
  check(bytes.byteLength===length,"Length mismatch");
  let data;
  try { data=JSON.parse(new TextDecoder("utf-8",{fatal:true}).decode(bytes)); }
  catch { throw new Problem("Invalid JSON",400); }
  check(data && Object.keys(data).length===1 && Object.hasOwn(data,"reference") && validName(data.reference),
    "Supply only the exact catalog name in reference");
  const name=data.reference;
  if (!pendingRefs.has(env.GRAPH)) pendingRefs.set(env.GRAPH,new Map());
  const inflight=pendingRefs.get(env.GRAPH);
  if (!inflight.has(name)) {
    check(inflight.size<24,"Catalog busy. Retry in a moment.",429);
    inflight.set(name,resolveCatalog(env,name).finally(()=>inflight.delete(name)));
  }
  return json({id:await inflight.get(name)});
}

async function publish(request,db,bucket,actor,url,committed) {
  const type = request.headers.get("content-type")?.split(";")[0];
  const isPack=type==="application/octet-stream";
  check(isPack || type==="application/json","Expected a graph pack or JSON",415);
  const isSprite=url.searchParams.get("room")==="sprites";
  check(url.searchParams.getAll("room").length<=1,"Duplicate room");
  check(!isSprite || !isPack,"Expected a JSON sprite",415);
  const length=Number(request.headers.get("content-length"));
  const maxLength=isPack?MAX_PACK:isSprite?MAX_SPRITE+4096:900000;
  check(length>0 && length<=maxLength,"Missing or excessive request size",413);
  const bytes=new Uint8Array(await request.arrayBuffer());
  check(bytes.length===length,"Length mismatch");
  const created=Date.now(), batch=[];
  let root, channel, reply=null, blobs, context, actionFields={verb:"collection"};
  function add(obj) {
    const oid=descriptor(obj);
    addObject(db,batch,oid,obj,actor,created);
    return oid;
  }
  if (isPack) {
    channel=room(url.searchParams.get("room"));
    check(channel==="connections","Use the connections room for graph packs");
    let graph;
    try { graph=unpack(bytes); } catch { throw new Problem("Invalid graph pack or damaged content",400); }
    check(graph.objects.size>0 && graph.objects.size<=MAX_OBJECTS,"Expected 1–250 graph objects",413);
    const metadata=pack(graph,false);
    root=digest(metadata);
    const label=graph.objects.size===1?"1 object":graph.objects.size+" objects";
    addObject(db,batch,root,{kind:"pack",label,size:metadata.length},actor,created);
    for (const [oid,obj] of graph.objects) {
      addObject(db,batch,oid,obj,actor,created);
      batch.push(db.prepare("INSERT OR IGNORE INTO members(root,member) VALUES(?,?)").bind(root,oid));
    }
    blobs=graph.blobs;
  } else {
    let msg;
    try { msg=JSON.parse(new TextDecoder("utf-8",{fatal:true}).decode(bytes)); }
    catch { throw new Problem("Invalid JSON",400); }
    if (isSprite) return json({id:await publishSprite(db,bucket,msg,actor,created)});
    const fields=["room","text","replyTo","nonce","target","category","quote","image","imageData","viewer","verb","refs"];
    check(msg && typeof msg==="object" && !Array.isArray(msg) && Object.keys(msg).every(k=>fields.includes(k)),
      "Expected a public message");
    check(!Object.hasOwn(msg,"viewer") || msg.viewer===actor,"Account changed. Refresh before posting.",409);
    channel=room(msg.room);
    check(channel!=="connections","Use a graph pack for Connections");
    check(channel!=="sprites","Use Sprite Studio to publish artwork");
    check(typeof msg.nonce==="string" && /^[a-zA-Z0-9_-]{12,80}$/.test(msg.nonce),"Supply a unique message nonce");
    check(typeof msg.text==="string" && msg.text.trim() && !/[\ud800-\udfff]/u.test(msg.text),"Expected non-empty UTF-8 text");
    const content=utf8.encode(msg.text);
    check(content.length<=32768,"Message exceeds 32 KiB",413);
    reply=msg.replyTo==null?null:id(msg.replyTo);
    blobs=new Map();
    const {target,category,quote,image,subject}=await contextFor(db,bucket,msg,channel,reply,add,blobs);
    const custom=Object.hasOwn(msg,"verb") || Object.hasOwn(msg,"refs");
    const refs=Object.hasOwn(msg,"refs")?msg.refs:[];
    check(Array.isArray(refs) && refs.length<=8 && new Set(refs).size===refs.length,
      "Use up to eight distinct public references");
    if (refs.length) {
      const found=await db.prepare("SELECT count(*) AS n FROM objects WHERE id IN ("+refs.map(()=>"?").join(",")+")")
        .bind(...refs.map(id)).first();
      check(found.n===refs.length,"Unknown public reference",404);
    }
    const verb=custom?msg.verb:reply?"reply":quote?"quote":target?"comment":"post";
    check(!custom || (typeof verb==="string" && appVerb.test(verb) && target),
      "Use an app.* verb and explicit target for an app action");
    actionFields={verb,target,subject,category,quote,image,replyTo:reply,refs};
    const rich=!!(target || category || quote || image);
    // Preserve every legacy ID, but commit rich messages to the entire
    // normalized context, including the image descriptor (not upload form).
    const suffix=rich?"/context/"+digest(utf8.encode(JSON.stringify(custom?[target,category,quote,image,verb,refs]:[target,category,quote,image]))):"";
    const hash=digest(content);
    root=add({kind:"file",format:"text",hash,size:content.length,label:channel+" / "+msg.nonce,
      sources:["id:public/"+actor+"/"+channel+"/"+msg.nonce+(reply?"/"+reply:"")+suffix]});
    blobs.set(hash,content);
    // A quote of a long post should not trigger one R2 read per card.
    if (rich || content.length>INLINE) context=[target,category,quote,image,
      content.length>INLINE?preview(msg.text):null];
  }
  const action=activity({actor,room:channel,object:root,...actionFields});
  add(action.object);
  blobs.set(action.object.hash,action.bytes);
  const edges=relations(root,action.value,action.id);
  for (const edge of edges) add(edge.object);
  await saveBlobs(db,bucket,batch,blobs);
  const eventIndex=batch.length;
  batch.push(db.prepare(`INSERT INTO events(room,id,actor,created,reply) VALUES(?,?,?,?,?)
    ON CONFLICT(room,id,actor) DO NOTHING`).bind(channel,root,actor,created,reply));
  if (context) batch.push(db.prepare(`INSERT OR IGNORE INTO post_context(seq,target,category,quote_id,image,preview)
    SELECT seq,?,?,?,?,? FROM events WHERE room=? AND id=? AND actor=?`).bind(...context,channel,root,actor));
  batch.push(db.prepare(`INSERT OR IGNORE INTO publication_actions(seq,id,verb,body,edge)
    SELECT seq,?,?,?,? FROM events WHERE room=? AND id=? AND actor=?`)
    .bind(action.id,action.value.verb,JSON.stringify(action.value),edges.at(-1).id,channel,root,actor));
  const referenced=targets(action.value);
  batch.push(db.prepare(`INSERT OR IGNORE INTO publication_refs(ref,seq)
    SELECT j.value,a.seq FROM publication_actions a,json_each(?) j WHERE a.id=?`)
    .bind(JSON.stringify(referenced),action.id));
  const result=await db.batch(batch);
  // The UNIQUE event insert is the idempotency boundary. Replaying a
  // nonce returns the original receipt without waking all readers again.
  if (!isPack && committed && result[eventIndex].meta.changes>0) {
    try { committed(channel); } catch { console.warn("Public chat notice unavailable"); }
  }
  return json(url.searchParams.get("details")==="1"?
    {id:root,action:action.id,image:action.value.image}:{id:root});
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

function preview(text) {
  const chars=Array.from(text);
  return chars.length>320?chars.slice(0,320).join("")+"…":text;
}

function inlineText(object,data,size) {
  if (object.format==="text" && data!=null && size===object.size) {
    const bytes=new Uint8Array(data);
    if (digest(bytes)===object.hash) return new TextDecoder("utf-8",{ignoreBOM:true}).decode(bytes);
  }
}

function item(row) {
  const {seq,id,actor,created,reply,body}=row, object=JSON.parse(body);
  const result={seq,id,actor,created,object};
  if (reply) result.replyTo=reply;
  if (row.children!=null) result.hasReplies=!!row.children;
  const text=inlineText(object,row.data,row.size);
  if (text!=null) result.text=text;
  for (const field of ["room","target","category","image","action"]) {
    if (row[field]!=null) result[field]=row[field];
  }
  if (row.in_forum) result.hasForumQuotes=true;
  if (row.quote_id && row.qactor) {
    result.quote=row.quote_id;
    const quoted={id:row.quote_id,room:row.qroom,actor:row.qactor};
    if (row.qtarget) quoted.target=row.qtarget;
    const source=row.qpreview ?? inlineText(JSON.parse(row.qbody),row.qdata,row.qsize);
    if (source!=null) quoted.text=preview(source);
    result.quoted=quoted;
  }
  return result;
}

// Rich metadata is opt-in so strict graph clients can keep verifying their
// original item schema. For a pack published more than once, attribute its
// first publication. A quote never expands a quote of its own.
const detailFields=`,(SELECT id FROM publication_actions WHERE seq=e.seq) AS action,e.room,c.target,c.category,c.image,c.quote_id,
    EXISTS(SELECT 1 FROM post_context ref JOIN events f ON f.seq=ref.seq
      WHERE ref.quote_id=e.id AND f.room='forum') AS in_forum,
    q.room AS qroom,q.actor AS qactor,qc.target AS qtarget,qc.preview AS qpreview,
    qo.body AS qbody,qb.data AS qdata,qb.size AS qsize`;
const quoteJoins=`
  LEFT JOIN events q ON q.seq=(SELECT seq FROM events WHERE id=c.quote_id ORDER BY seq LIMIT 1)
  LEFT JOIN post_context qc ON qc.seq=q.seq
  LEFT JOIN objects qo ON qo.id=q.id
  LEFT JOIN blobs qb ON qb.hash=qo.hash`;

// The room event (not a raw object or link) is the authority for membership.
// Only direct children are fetched. Opening a nested reply costs one page,
// independent of the depth or age of the conversation.
function roomRows(details,filtered) {
  const context=filtered?" JOIN post_context c ON c.seq=e.seq":
    details?" LEFT JOIN post_context c ON c.seq=e.seq":"";
  return `SELECT e.seq,e.id,e.actor,e.created,e.reply,o.body,b.data,b.size,
    EXISTS(SELECT 1 FROM events child WHERE child.room=e.room AND child.reply=e.id) AS children
    ${details?detailFields:""}
  FROM events e JOIN objects o ON e.id=o.id
  LEFT JOIN blobs b ON o.hash=b.hash${context}${details?quoteJoins:""} WHERE e.room=?`;
}

async function spritePage(db,p,viewer,limit,before) {
  // Filter the metadata index before loading any blob. Literal substring
  // matching leaves '_' in identifiers intact. Exact filters compose with q.
  let sql=`SELECT e.seq,e.id,e.actor,e.created,o.body,
    s.parent,s.sha256,s.slot,s.width,s.height,s.frames
    FROM sprite_index s JOIN events e ON e.seq=s.seq AND e.id=s.id
    JOIN objects o ON o.id=s.id WHERE e.room='sprites'`;
  const args=[];
  for (const key of ["sprite","name","slot","sha256","origin","q","width","height","frames"]) {
    if (!p.has(key)) continue;
    check(p.getAll(key).length===1,"Duplicate sprite filter");
    const value=p.get(key);
    if (key==="origin") {
      check(value==="catalog" || value==="user","Expected origin catalog or user");
      sql+=value==="catalog"?" AND e.actor=?":" AND e.actor<>?";
      args.push(CATALOG);
      continue;
    }
    if (key==="q") {
      const term=value.trim().toLowerCase();
      check(term.length>0 && term.length<=240 && !/[\u0000-\u001f]/u.test(term),"Invalid catalog search");
      sql+=" AND (instr(lower(s.name),?)>0 OR instr(lower(s.slot),?)>0)";
      args.push(term,term);
      continue;
    }
    if (key==="width" || key==="height" || key==="frames") {
      sql+=" AND s."+key+"=?";
      args.push(number(value,key==="frames"?120:512));
      continue;
    }
    if (key==="sprite") id(value);
    else check(key==="sha256"?hex.test(value):validName(value),"Invalid sprite filter");
    sql+=" AND s."+(key==="sprite"?"id":key)+"=?";
    args.push(value);
  }
  const newer=p.has("after");
  sql+=newer ? " AND s.seq>? ORDER BY s.seq ASC LIMIT ?" : " AND s.seq<? ORDER BY s.seq DESC LIMIT ?";
  const {results}=await db.prepare(sql).bind(...args,
    newer?number(p.get("after"),Number.MAX_SAFE_INTEGER):before,limit+1).all();
  const items=results.slice(0,limit).map(row=>{
    const {parent,sha256,slot,width,height,frames}=row;
    const origin=row.actor===CATALOG?"catalog":"user";
    return {...item(row),sprite:{parent,sha256,slot,width,height,frames,origin}};
  });
  return json({items,next:results.length>limit?items[limit-1].seq:null,viewer});
}


// Resolve only authoritative publication fields. This works for messages
// published before the action index as well as new application actions.
async function pull(db,bucket,key) {
  const row=await db.prepare(`SELECT o.id,o.body,b.size,b.data,e.actor,e.room,e.reply,
    c.target,c.category,c.quote_id,c.image,a.id AS aid,a.body AS action
    FROM objects o LEFT JOIN blobs b ON b.hash=o.hash
    LEFT JOIN events e ON e.seq=coalesce(
      (SELECT seq FROM publication_actions WHERE id=?1),
      (SELECT seq FROM events WHERE id=?1 ORDER BY seq LIMIT 1))
    LEFT JOIN post_context c ON c.seq=e.seq
    LEFT JOIN publication_actions a ON a.seq=e.seq
    WHERE o.id=coalesce((SELECT e.id FROM events e JOIN publication_actions a ON a.seq=e.seq WHERE a.id=?1),?1)`)
    .bind(key).first();
  check(row,"Unknown graph object",404);
  const result={id:row.id,object:JSON.parse(row.body),edges:[],refs:[]};
  if (result.object.format==="text" && result.object.size<=32768 && row.size===result.object.size) {
    result.text=new TextDecoder("utf-8",{fatal:true,ignoreBOM:true}).decode(await loadBlob(bucket,result.object,row));
  }
  if (!row.room) return json(result);
  let value={object:row.id,replyTo:row.reply,subject:subjectOf(row.target),category:row.category,
    quote:row.quote_id,image:row.image,refs:[]};
  if (row.aid) {
    const {id,object,value:stored}=activity(JSON.parse(row.action));
    check(id===row.aid && stored.actor===row.actor && stored.room===row.room && stored.object===row.id,
      "Stored action failed verification",503);
    result.action={id,object,value:stored};
    value=stored;
  }
  result.edges=relations(row.id,value,row.aid);
  const ids=targets(value).filter(x=>x!==row.id);
  if (ids.length) {
    const {results}=await db.prepare("SELECT id,body FROM objects WHERE id IN ("+ids.map(()=>"?").join(",")+")")
      .bind(...ids).all();
    check(results.length===ids.length,"Missing referenced object",503);
    result.refs=results.map(r=>({id:r.id,object:JSON.parse(r.body)}));
    if (value.image) result.image=result.refs.find(r=>r.id===value.image);
  }
  return json(result);
}

async function actionsFor(db,ref,p) {
  const limit=number(p.get("limit")??"25",50);
  const newer=p.has("after");
  const cursor=newer?number(p.get("after"),Number.MAX_SAFE_INTEGER):
    number(p.get("before")??String(Number.MAX_SAFE_INTEGER),Number.MAX_SAFE_INTEGER);
  const args=[ref];
  let sql=`SELECT r.seq,a.id,a.body,e.created FROM publication_refs r
    JOIN publication_actions a ON a.seq=r.seq JOIN events e ON e.seq=r.seq WHERE r.ref=?`;
  if (p.has("verb")) {
    const verb=p.get("verb");
    check(appVerb.test(verb)||["post","reply","quote","comment","collection"].includes(verb),"Invalid verb");
    sql+=" AND a.verb=?";
    args.push(verb);
  }
  sql+=newer?" AND r.seq>? ORDER BY r.seq ASC LIMIT ?":" AND r.seq<? ORDER BY r.seq DESC LIMIT ?";
  const {results}=await db.prepare(sql).bind(...args,cursor,limit+1).all();
  return json({items:results.slice(0,limit).map(r=>({id:r.id,seq:r.seq,created:r.created,value:JSON.parse(r.body)})),
    next:results.length>limit?results[limit-1].seq:null});
}

// Resolve the cursor and scope in one index before looking up descriptors.
// A feed contains public *events*. Pack members and arbitrary imported links
// cannot claim authorship or create a publication in another room.
export function feedQuery(p,viewer=null,range=null) {
  const feed=p.get("feed");
  check(["recent","forum","chat","links","connections","room","mine","target"].includes(feed),
    "Unknown public feed");
  const allowed=new Set(["feed","limit","before","after"]);
  if (feed==="room" || feed==="target") allowed.add(feed);
  if (feed==="mine") allowed.add("target");
  for (const key of p.keys()) check(allowed.delete(key),"Unexpected or duplicate feed parameter");
  const newer=p.has("after");
  check(!newer || !p.has("before"),"Choose before or after");
  const limit=number(p.get("limit")??"10",50);
  // Optional inclusive bounds come from the trusted shard catalog only.
  // Intersect before binding so SQLite can seek straight into a sparse
  // archive even when the cursor lies outside that archive's interval.
  let first=1,last=Number.MAX_SAFE_INTEGER;
  if (range) {
    check(Number.isSafeInteger(range.first) && Number.isSafeInteger(range.last) &&
      range.first>0 && range.first<=range.last,"Invalid graph archive interval",503);
    first=range.first;
    last=range.last;
  }
  if (newer) {
    const after=number(p.get("after"),Number.MAX_SAFE_INTEGER);
    if (after>=last) last=0;
    else first=Math.max(first,after+1);
  } else if (p.has("before")) last=Math.min(last,number(p.get("before"),Number.MAX_SAFE_INTEGER)-1);
  const order=newer?"ASC":"DESC";
  const compact=range?.format==="preview-v1";
  let source="events", scope="";
  const args=[];
  if (feed==="target") {
    source=compact?"events INDEXED BY by_target":"post_context INDEXED BY by_target";
    scope="target=? AND ";
    args.push(normalized(normalizeTarget,p.get("target")));
  } else if (feed==="mine") {
    check(viewer,"Sign in at Launchpad to view your public history",401);
    if (p.has("target"))
      return ownTarget(viewer,normalized(normalizeTarget,p.get("target")),first,last,order,limit,compact);
    source="events INDEXED BY event_actor";
    scope="actor=? AND ";
    args.push(viewer);
  } else if (feed!=="recent") {
    source="events INDEXED BY timeline";
    scope="room=? AND ";
    args.push(feed==="room"?room(p.get("room")):feed);
  }
  args.push(first,last,limit+1);
  // A compact immutable snapshot has only public card fields. It can
  // satisfy a page directly from one range without touching payloads.
  if (compact) return {sql:`SELECT id,seq,room,actor,created,reply,
      target,category,image,quote_id,preview,pack_label FROM ${source}
      WHERE ${scope}seq BETWEEN ? AND ? ORDER BY seq ${order} LIMIT ?`,args,limit};
  const sql=`SELECT e.id,e.seq,e.room,e.actor,e.created,e.reply,
      c.target,c.category,c.image,c.quote_id,c.preview,o.body,b.data,b.size
    FROM (SELECT seq FROM ${source} WHERE ${scope}seq BETWEEN ? AND ?
      ORDER BY seq ${order} LIMIT ?) page
    CROSS JOIN events e ON e.seq=page.seq
    LEFT JOIN post_context c ON c.seq=e.seq
    LEFT JOIN objects o ON o.id=e.id AND c.preview IS NULL
    LEFT JOIN blobs b ON b.hash=o.hash
    ORDER BY page.seq ${order}`;
  return {sql,args,limit};
}

// Filter a fixed slice of this account's public event index. Resolve only
// matching cards. The progress row survives even if none matched. An actor
// cannot be chosen by a request and the target is compared as data only.
function ownTarget(viewer,target,first,last,order,limit,compact) {
  const budget=256;
  const context=compact?"":"CROSS JOIN post_context x NOT INDEXED ON x.seq=page.seq";
  const column=compact?"page.target":"x.target";
  const fields=compact?"e.target,e.category,e.image,e.quote_id,e.preview,e.pack_label":
    "c.target,c.category,c.image,c.quote_id,c.preview,o.body,b.data,b.size";
  const joins=compact?"":`LEFT JOIN post_context c ON c.seq=e.seq
    LEFT JOIN objects o ON o.id=e.id AND c.preview IS NULL
    LEFT JOIN blobs b ON b.hash=o.hash`;
  // Fetch just keys 256 and 257. With a lookahead, clamp the second
  // actor seek to key 256 inclusive. Both seeks use the same statement
  // snapshot. The target probe can stop on the first limit + 1 matches.
  const newer=order==="ASC";
  const edge="COALESCE((SELECT scanned FROM progress),?)";
  const span=newer?"? AND "+edge:edge+" AND ?";
  const sql=`WITH progress AS MATERIALIZED (
      SELECT CASE WHEN count(*)=2 THEN ${newer?"min":"max"}(seq) END AS scanned
      FROM (SELECT seq FROM events INDEXED BY event_actor
        WHERE actor=? AND seq BETWEEN ? AND ?
        ORDER BY seq ${order} LIMIT 2 OFFSET ${budget-1})
    ), matched AS MATERIALIZED (
      SELECT page.seq FROM events page INDEXED BY event_actor
      ${context}
      WHERE page.actor=? AND page.seq BETWEEN ${span} AND ${column}=?
      ORDER BY page.seq ${order} LIMIT ?
    )
    SELECT progress.scanned,e.id,e.seq,e.room,e.actor,e.created,e.reply,${fields}
    FROM progress LEFT JOIN matched ON 1
    LEFT JOIN events e ON e.seq=matched.seq
    ${joins}
    ORDER BY matched.seq ${order}`;
  return {sql,args:[viewer,first,last,viewer,first,last,target,limit+1],limit,intersection:target};
}

function feedItem(row) {
  const {id,seq,room,actor,created}=row, result={id,seq,room,actor,created};
  for (const name of ["target","category","image"]) {
    if (row[name]!=null) result[name]=row[name];
  }
  if (row.reply) result.replyTo=row.reply;
  if (row.quote_id) result.quote=row.quote_id;
  // Use the bounded preview saved on publication for large files. Never
  // fetch external bytes, quote bodies, thumbnails or pack members here.
  if (row.pack_label!=null) result.label=row.pack_label;
  if (row.preview!=null) result.text=preview(row.preview);
  else if (row.body!=null) {
    const object=JSON.parse(row.body);
    if (object.kind==="pack") result.label=object.label;
    const text=inlineText(object,row.data,row.size);
    if (text!=null) result.text=preview(text);
  }
  return result;
}

export async function readFeed(db,p,viewer=null,range=null) {
  const {sql,args,limit,intersection}=feedQuery(p,viewer,range);
  // Mirrors and scoped intersections require pre-existing indexes. Never
  // initialize or rebuild a large database on an intersection request.
  if (!range && !intersection) await init(db);
  const {results}=await db.prepare(sql).bind(...args).all();
  if (intersection) {
    const hits=results.filter(r=>r.seq!=null);
    check(hits.every(r=>r.actor===viewer && r.target===intersection),"Graph scope mismatch",503);
    return {items:hits.slice(0,limit).map(feedItem),
      next:hits.length>limit?hits[limit-1].seq:(results[0]?.scanned??null)};
  }
  return {items:results.slice(0,limit).map(feedItem),next:results.length>limit?results[limit-1].seq:null};
}

// Optional read-only D1 mirrors of consecutive, sealed public event ranges.
// Never derive binding names, cutoffs or the primary from request parameters.
function historyRanges(env) {
  const invalid = "Invalid graph history configuration";
  let catalog;
  try { catalog = JSON.parse(env.GRAPH_HISTORY); }
  catch { throw new Problem(invalid,503); }
  check(Array.isArray(catalog) && catalog.length<=128,invalid,503);
  const ranges=[], seen=new Set([env.GRAPH]);
  let first=1;
  for (const entry of catalog) {
    const {binding,through,format}=entry ?? {};
    check(format===undefined || format==="preview-v1",invalid,503);
    check(typeof binding==="string" && /^GRAPH_LOG_[A-Z0-9_]{1,32}$/.test(binding) &&
      Number.isSafeInteger(through) && through>=first && through<Number.MAX_SAFE_INTEGER,invalid,503);
    const db=env[binding];
    check(db && typeof db.prepare==="function" && !seen.has(db),invalid,503);
    seen.add(db);
    ranges.push({db,first,last:through,format});
    first=through+1;
  }
  ranges.push({db:env.GRAPH,first,last:Number.MAX_SAFE_INTEGER});
  return ranges;
}

// Sealed mirrors are immutable and the primary is append-only. Validate
// both endpoint events on first use, without counting an entire interval
// on the request path. Operators verify the full snapshot before binding.
const checkedMirrors=new WeakMap();
async function checkMirror(primary,{db,first,last,format}) {
  const cached=checkedMirrors.get(db);
  if (cached?.primary===primary && cached.first===first && cached.last===last && cached.format===format) return;
  if (format==="preview-v1") {
    const seal=await db.prepare("SELECT first_seq,last_seq FROM sealed_window").first();
    check(seal && seal.first_seq===first && seal.last_seq===last,"Incomplete graph history",503);
  }
  const boundaries=async source=>(await source.prepare(
    "SELECT seq,room,id,actor,created,reply FROM events WHERE seq IN (?,?) ORDER BY seq"
  ).bind(first,last).all()).results;
  const [expected,actual]=await Promise.all([boundaries(primary),boundaries(db)]);
  const keys=["seq","room","id","actor","created","reply"];
  check(expected.length===(first===last?1:2) && actual.length===expected.length &&
    expected.every((row,i)=>keys.every(k=>row[k]===actual[i][k])),"Graph history mismatch",503);
  checkedMirrors.set(db,{primary,first,last,format});
}

async function historyPage(env,p,viewer) {
  if (env.GRAPH_HISTORY===undefined) return readFeed(env.GRAPH,p,viewer);
  // Validate scope, viewer and cursors before consulting any archive.
  const {limit,intersection}=feedQuery(p,viewer);
  const newer=p.has("after");
  const cursor=Number(p.get(newer?"after":"before") ?? (newer?0:Infinity));
  const catalog=historyRanges(env);
  if (!intersection) await init(env.GRAPH);
  if (catalog.length>1) {
    const head=await env.GRAPH.prepare("SELECT seq FROM events ORDER BY seq DESC LIMIT 1").first();
    check(head && head.seq>=catalog.at(-2).last,"Graph history ahead of primary",503);
  }
  const ranges=catalog.filter(r=>newer?r.last>cursor:r.first<cursor);
  if (!newer) ranges.reverse();
  const items=[];
  const query=new URLSearchParams(p);
  for (const [i,range] of ranges.entries()) {
    if (range.db!==env.GRAPH) await checkMirror(env.GRAPH,range);
    query.set("limit",String(limit-items.length));
    const page=await readFeed(range.db,query,viewer,range);
    items.push(...page.items);
    if (page.next!==null) return {items,next:page.next};
    if (i===ranges.length-1) break;
    // A sparse room can skip at most four windows per request. Even an
    // empty page then has an exclusive cursor at the last covered boundary.
    if (items.length===limit || i===3) return {items,next:newer?range.last:range.first};
  }
  return {items,next:null};
}

// Sorting an OR over all incident edges is expensive for a hub. Take a
// page from each ordered index, union by sequence (including self-loops
// just once), and fetch full objects only for the final page.
export function adjacencyQuery(direction,activity=false) {
  // Keep legacy incoming lists stable. Filter before taking the page so
  // pagination and ordered index seeks still agree on high-degree nodes.
  const visible = activity ? "" : "AND NOT EXISTS(SELECT 1 FROM publication_actions WHERE edge=objects.id)";
  check(["in","out","both"].includes(direction),"Expected in, out or both");
  const side=(field,index,symmetric)=>`SELECT seq FROM (
    SELECT seq FROM objects INDEXED BY ${symmetric?"symmetric_":""}${index}
    WHERE ${field}=?1 ${symmetric?"AND symmetric=1":""} AND seq<?2 ${field==="dst" ? visible : ""} ORDER BY seq DESC LIMIT ?3)`;
  return `SELECT o.* FROM (
    ${side("src","outgoing",direction==="in")}
    UNION
    ${side("dst","incoming",direction==="out")}
    ORDER BY seq DESC LIMIT ?3
  ) page CROSS JOIN objects o ON o.seq=page.seq ORDER BY page.seq DESC`;
}

const escapeLike = (s) => s.replaceAll("\\", "\\\\").replaceAll("%", "\\%").replaceAll("_", "\\_");

function searchResult(row) {
  const object = JSON.parse(row.body);
  let text = row.preview != null ? preview(row.preview) : undefined;
  if (text === undefined) {
    const inline = inlineText(object, row.data, row.size);
    if (inline != null) text = preview(inline);
  }
  return {
    id: row.id,
    seq: row.seq,
    object,
    actor: row.actor,
    created: row.created,
    ...(row.room != null ? { room: row.room } : {}),
    ...(row.reply != null ? { replyTo: row.reply } : {}),
    ...(text !== undefined ? { text } : {}),
  };
}

export async function searchGraph(db, rawQuery, { room: filterRoom = null, limit = 20, forceLike = false } = {}) {
  check(typeof rawQuery === "string", "Enter a search query.");
  const q = rawQuery.trim().normalize("NFC");
  check(q.length >= 1 && q.length <= 128 && !/[\0\ud800-\udfff]/u.test(q), "Search query must be 1–128 characters.");
  const boundedLimit = Math.min(Math.max(1, Number(limit) || 20), 50);
  await init(db);
  const tokens = [...q.matchAll(/[\p{L}\p{N}_-]+/gu)].map((m) => m[0]).slice(0, 8);
  const roomClause = filterRoom ? "AND e.room = ? " : "";
  if (!forceLike && tokens.length) {
    const ftsQuery = tokens.map((t) => `"${t}"*`).join(" ");
    const sql = `SELECT o.seq, o.id, o.body, b.data, b.size,
      COALESCE(e.actor, o.actor) AS actor, COALESCE(e.created, o.created) AS created,
      e.room, e.reply, c.preview
      FROM (SELECT oid, min(bm25(objects_fts)) AS rank
        FROM objects_fts WHERE objects_fts MATCH ? GROUP BY oid ORDER BY rank, oid LIMIT 100) hit
      JOIN objects o ON o.id = hit.oid
      LEFT JOIN blobs b ON o.hash = b.hash
      LEFT JOIN events e ON e.seq = (SELECT seq FROM events WHERE id = o.id ORDER BY seq LIMIT 1)
      LEFT JOIN post_context c ON c.seq = e.seq
      WHERE 1=1 ${roomClause}ORDER BY hit.rank, o.seq DESC LIMIT ?`;
    const args = filterRoom ? [ftsQuery, filterRoom, boundedLimit] : [ftsQuery, boundedLimit];
    try {
      const { results } = await db.prepare(sql).bind(...args).all();
      return { query: q, items: results.map(searchResult), next: null };
    } catch { /* Fall back cleanly if FTS5 is unavailable on this SQLite handle. */ }
  }
  const terms = tokens.length ? tokens : [q];
  const termClauses = terms.map(() => `(lower(o.body) LIKE ? ESCAPE '\\' OR lower(COALESCE(c.preview,'')) LIKE ? ESCAPE '\\' OR lower(CASE WHEN b.data IS NOT NULL AND json_extract(o.body, '$.format') IN ('text', 'json') THEN CAST(b.data AS TEXT) ELSE '' END) LIKE ? ESCAPE '\\')`);
  const sql = `SELECT o.seq, o.id, o.body, b.data, b.size,
    COALESCE(e.actor, o.actor) AS actor, COALESCE(e.created, o.created) AS created,
    e.room, e.reply, c.preview
    FROM objects o
    LEFT JOIN blobs b ON o.hash = b.hash
    LEFT JOIN events e ON e.seq = (SELECT seq FROM events WHERE id = o.id ORDER BY seq LIMIT 1)
    LEFT JOIN post_context c ON c.seq = e.seq
    WHERE ${termClauses.join(" AND ")} ${roomClause}ORDER BY o.seq DESC LIMIT ?`;
  const args = [];
  for (const term of terms) {
    const pattern = "%" + escapeLike(term.toLowerCase()) + "%";
    args.push(pattern, pattern, pattern);
  }
  if (filterRoom) args.push(filterRoom);
  args.push(boundedLimit);
  const { results } = await db.prepare(sql).bind(...args).all();
  return { query: q, items: results.map(searchResult), next: null };
}

async function read(db,bucket,p,viewer) {
  const keys=["pull","actionsFor","pack","blob","image","id","node","hash","room","subject","member"];
  const hasSearch=p.has("q") && p.get("room")!=="sprites";
  const modes=keys.filter(k=>p.has(k));
  if (hasSearch) {
    check(modes.length===0 || (modes.length===1 && modes[0]==="room"),"Choose one graph query");
    for (const key of ["q","room","limit"]) check(p.getAll(key).length<=1,"Duplicate page parameter");
    for (const key of p.keys()) check(["q","room","limit"].includes(key),"Unexpected search parameter");
    const filterRoom=p.has("room")?room(p.get("room")):null;
    const limit=number(p.get("limit")??"20",50);
    return json(await searchGraph(db,p.get("q")??"",{room:filterRoom,limit}));
  }
  check(modes.length<=1,"Choose one graph query");
  const mode=modes[0]??"room";
  for (const key of [...keys,"verb","activity","topics","thread","before","after","limit","target","category","images","details","quoting"]) {
    check(p.getAll(key).length<=1,"Duplicate page parameter");
  }
  const topics=p.has("topics"), thread=p.has("thread"), newer=p.has("after");
  const filtered=p.has("target") || p.has("category") || p.has("images") || p.has("quoting"), details=p.has("details");
  check(mode==="room" || !(topics || thread || (newer && mode!=="actionsFor") || filtered),"Expected a room query");
  check(!p.has("verb") || mode==="actionsFor","Expected actionsFor with verb");
  check(!p.has("activity") || (mode==="node" && p.get("activity")==="1"),"Expected activity=1 on a node");
  check(!(p.has("quoting") && thread),"Choose quoting or thread");
  check(!p.has("images") || p.get("images")==="1","Expected images=1");
  check(!details || (p.get("details")==="1" && (mode==="id" || mode==="room")),"Expected details=1 on a room or object");
  check(!topics || (!thread && p.get("topics")==="1"),"Choose topics=1 or thread");
  check(!newer || !p.has("before"),"Choose before or after");
  const query=mode==="room"?room(p.get("room")??"general"):id(p.get(mode));
  if (mode==="pull") return pull(db,bucket,query);
  if (mode==="actionsFor") return actionsFor(db,query,p);
  if (mode==="pack") {
    check(["0","1",null].includes(p.get("full")),"Choose full=0 or full=1");
    return download(db,bucket,query,p.get("full")==="1");
  }
  if (mode==="image") {
    const {bytes,type}=await publicRaster(db,bucket,query);
    return new Response(bytes,{headers:{...common,"content-type":type,
      "cross-origin-resource-policy":"same-origin","content-security-policy":"default-src 'none'; sandbox"}});
  }
  if (mode==="blob" || mode==="id") {
    // An imported descriptor might predate the user's actual post. Use
    // the publisher and timestamp from events for any signed publication.
    const row=await db.prepare(`SELECT o.seq,o.id,o.body,b.data,b.size,e.reply,
      COALESCE(e.actor,o.actor) AS actor,COALESCE(e.created,o.created) AS created
      ${details?detailFields:""}
      FROM objects o LEFT JOIN blobs b ON o.hash=b.hash
      LEFT JOIN events e ON e.seq=(SELECT seq FROM events WHERE id=o.id ORDER BY seq LIMIT 1)
      ${details?"LEFT JOIN post_context c ON c.seq=e.seq"+quoteJoins:""} WHERE o.id=?`).bind(query).first();
    check(row,"Unknown graph object",404);
    if (mode==="id") return json(item(row));
    const obj=JSON.parse(row.body);
    check(obj.kind==="file","Expected a file",404);
    return binary(await loadBlob(bucket,obj,row));
  }
  const limit=number(p.get("limit")??"25",50);
  const before=number(p.get("before")??String(Number.MAX_SAFE_INTEGER),Number.MAX_SAFE_INTEGER);
  let statement, parent;
  if (mode==="room" && query==="sprites") {
    check(!thread && !filtered && !details,"Expected a sprite gallery query");
    return spritePage(db,p,viewer,limit,before);
  }
  if (mode==="room") {
    let sql=roomRows(details,filtered);
    const args=[query];
    for (const [name,parse] of [["target",normalizeTarget],["category",normalizeCategory]]) {
      if (!p.has(name)) continue;
      sql+=" AND c."+name+"=?";
      args.push(normalized(parse,p.get(name)));
    }
    if (p.has("quoting")) {
      sql+=" AND c.quote_id=?";
      args.push(id(p.get("quoting")));
    }
    if (thread) {
      const target=id(p.get("thread"));
      const original=p.has("images") && !p.has("target") && !p.has("category")?roomRows(details,false):sql;
      const row=await db.prepare(original+" AND e.id=? LIMIT 1").bind(...args,target).first();
      check(row,"Post not found in this room",404);
      parent=item(row);
      sql+=" AND e.reply=?";
      args.push(target);
    } else if (topics) {
      sql+=" AND e.reply IS NULL";
    }
    // Keep the original post visible even when only replies have images.
    if (p.has("images")) sql+=" AND c.image IS NOT NULL";
    sql+=newer ? " AND e.seq>? ORDER BY e.seq ASC LIMIT ?" : " AND e.seq<? ORDER BY e.seq DESC LIMIT ?";
    statement=db.prepare(sql).bind(...args,newer?number(p.get("after"),Number.MAX_SAFE_INTEGER):before,limit+1);
  } else {
    const direction=p.get("direction")??"both";
    check(["in","out","both"].includes(direction),"Expected in, out or both");
    const where={
      subject:"subject=?1",hash:"hash=?1",member:"id IN (SELECT root FROM members WHERE member=?1)",
    }[mode];
    const sql=mode==="node"?adjacencyQuery(direction,p.has("activity")):
      `SELECT * FROM objects WHERE ${where} AND seq<?2 ORDER BY seq DESC LIMIT ?3`;
    statement=db.prepare(sql).bind(query,before,limit+1);
  }
  const {results}=await statement.all();
  return json({parent,items:results.slice(0,limit).map(item),next:results.length>limit?results[limit-1].seq:null,viewer});
}

export async function graphResponse(request,env,actor=null,admit=null,committed=null) {
  try {
    const url=new URL(request.url), viewer=actor && !actor.guest?actor.id:null;
    const write=request.method==="POST";
    const reference=url.searchParams.has("reference");
    check(write || request.method==="GET","Use GET or POST",405);
    if (reference) {
      const p=url.searchParams;
      check(write && p.get("reference")==="1" && p.get("room")==="sprites" && [...p].length===2,
        "Use POST with room=sprites and reference=1");
    }
    if (write) {
      check(!url.searchParams.has("feed"),"Use GET to read a feed",405);
      check(request.headers.get("origin")===url.origin,"Same-origin publishing required",403);
      if (reference) {
        check(admit && admit("catalog"),"Too many catalog requests. Try again in a minute.",429);
      } else {
        check(viewer && viewer!==CATALOG && admit,"Sign in at Launchpad to publish",401);
        const expected=request.headers.get("X-ID-Viewer");
        check(expected===null || expected===viewer,"Account changed. Refresh before posting.",409);
        check(admit(viewer),"Public posting temporarily limited. Try again in a minute.",429);
      }
    }
    check(env.GRAPH,"Public graph unavailable",503);
    if (url.searchParams.has("feed")) {
      const result=json(await historyPage(env,url.searchParams,viewer));
      return actor?result:anonymous(result);
    }
    check(env.GRAPH_BLOBS,"Public graph unavailable",503);
    await init(env.GRAPH);
    if (reference) return await referenceSprite(request,env);
    if (write) return await publish(request,env.GRAPH,env.GRAPH_BLOBS,viewer,url,committed);
    const result = await read(env.GRAPH,env.GRAPH_BLOBS,url.searchParams,viewer);
    return actor || url.searchParams.has("image") ? result : anonymous(result);
  } catch (e) {
    if (e instanceof Problem) return json({error:e.message},e.status);
    console.error("Public graph storage operation failed",e.name);
    return json({error:"Public graph temporarily unavailable"},503);
  }
}
