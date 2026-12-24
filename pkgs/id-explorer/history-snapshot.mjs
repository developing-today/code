// Offline, read-only export from an operator's public GRAPH SQLite backup.
// Create a fresh D1 database for each window. The seal is written last.
//
// Optionally also writes the statements that let the primary give up the
// sealed range: an archived_windows anchor holding the range's boundary
// events, so checkMirror() can still verify the mirror once the primary rows
// are gone, and with --prune-sealed the deletes themselves. Each delete only
// runs while the matching anchor stands, so a refused or differing anchor
// leaves every primary row in place. Bind and verify the mirror before
// applying the prune: pruned events no longer block a repeat of the same
// (room,id,actor), and their posts are served only from the mirror.
import { closeSync, openSync, unlinkSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { pathToFileURL } from "node:url";
import { readFeed } from "./src/graph.mjs";

function literal(value) {
  if (value == null) return "NULL";
  if (Number.isSafeInteger(value)) return String(value);
  if (typeof value !== "string") throw new Error("Unexpected feed data");
  // Keep each statement on one line. Even NULs, quotes and embedded SQL
  // remain data when the file is parsed by an import tool.
  return "CAST(X'"+Buffer.from(value).toString("hex")+"' AS TEXT)";
}

function checkRange(first, last) {
  if (!Number.isSafeInteger(first) || !Number.isSafeInteger(last) || first<1 || first>last)
    throw new Error("Expected a positive, inclusive sequence range");
}

// The fields checkMirror() compares, in its order.
const BOUNDARY="seq,room,id,actor,created,reply";

export function anchorSql(db, first, last, {prune=false}={}) {
  checkRange(first, last);
  const {count}=db.prepare("SELECT count(*) AS count FROM events WHERE seq BETWEEN ? AND ?").get(first,last);
  if (count!==last-first+1) throw new Error("Incomplete event range");
  const rows=db.prepare("SELECT "+BOUNDARY+" FROM events WHERE seq IN (?,?) ORDER BY seq").all(first,last);
  const json=row=>literal(JSON.stringify(Object.fromEntries(BOUNDARY.split(",").map(k=>[k,row[k]]))));
  const [low,high]=[json(rows[0]),json(rows.at(-1))];
  const out=[
    "CREATE TABLE IF NOT EXISTS archived_windows(first_seq INTEGER NOT NULL, last_seq INTEGER NOT NULL, first_json TEXT NOT NULL, last_json TEXT NOT NULL, PRIMARY KEY(first_seq,last_seq)) WITHOUT ROWID;",
    "INSERT OR IGNORE INTO archived_windows VALUES("+[first,last,low,high].join(",")+");",
  ];
  if (prune) {
    const anchored="EXISTS(SELECT 1 FROM archived_windows WHERE first_seq="+first+" AND last_seq="+last+
      " AND first_json="+low+" AND last_json="+high+")";
    const range=" WHERE seq BETWEEN "+first+" AND "+last+" AND "+anchored+";";
    // The context rows go first: the anchor guard still holds for both.
    out.push("DELETE FROM post_context"+range, "DELETE FROM events"+range);
  }
  return out;
}

export async function snapshot(db, first, last, write) {
  checkRange(first, last);
  const reader={prepare:sql=>({bind:(...args)=>({all:()=>({results:db.prepare(sql).all(...args)})})})};
  const params=new URLSearchParams({feed:"recent",limit:"50"});
  db.exec("BEGIN");
  try {
    write("CREATE TABLE events(seq INTEGER PRIMARY KEY, room TEXT NOT NULL, id TEXT NOT NULL, actor TEXT NOT NULL, created INTEGER NOT NULL, reply TEXT, target TEXT, category TEXT, image TEXT, quote_id TEXT, preview TEXT, pack_label TEXT);");
    let expected=last;
    // Use the live projection to keep the exact truncation and digest
    // checks, with at most 51 joined results resident at once.
    for (;;) {
      const {items,next}=await readFeed(reader,params,null,{first,last});
      for (const row of items) {
        if (row.seq!==expected--) throw new Error("Gap in event sequence");
        const values=[row.seq,row.room,row.id,row.actor,row.created,row.replyTo,
          row.target,row.category,row.image,row.quote,row.text,row.label];
        write("INSERT INTO events VALUES("+values.map(literal).join(",")+");");
      }
      if (next===null) break;
      params.set("before",String(next));
    }
    if (expected!==first-1) throw new Error("Incomplete event range");
    write("CREATE INDEX timeline ON events(room,seq);");
    write("CREATE INDEX event_actor ON events(actor,seq);");
    write("CREATE INDEX by_target ON events(target,seq) WHERE target IS NOT NULL;");
    write("CREATE TABLE sealed_window(first_seq INTEGER NOT NULL,last_seq INTEGER NOT NULL);");
    write("INSERT INTO sealed_window SELECT min(seq),max(seq) FROM events HAVING count(*)="+(last-first+1)+";");
  } finally {
    db.exec("ROLLBACK");
  }
}

const USAGE="Usage: node history-snapshot.mjs GRAPH.sqlite FIRST LAST OUTPUT.sql [--emit-anchor-sql ANCHOR.sql [--prune-sealed]]";

export function parseArgs(argv) {
  const [file,start,end,output,...rest]=argv;
  if (!output || [file,start,end,output].some(a=>a.startsWith("--"))) throw new Error(USAGE);
  const range=[start,end].map(Number);
  if (![start,end].every(a=>/^[1-9][0-9]*$/.test(a))) throw new Error(USAGE);
  let anchor=null, prune=false;
  for (let i=0;i<rest.length;i++) {
    if (rest[i]==="--emit-anchor-sql" && anchor===null && rest[i+1] && !rest[i+1].startsWith("--")) anchor=rest[++i];
    else if (rest[i]==="--prune-sealed" && !prune) prune=true;
    else throw new Error(USAGE);
  }
  if (prune && anchor===null) throw new Error("--prune-sealed needs --emit-anchor-sql");
  return {file,first:range[0],last:range[1],output,anchor,prune};
}

async function writeNew(path, fill) {
  const fd=openSync(path,"wx",0o600);
  let complete=false;
  try {
    await fill(sql=>writeFileSync(fd,sql+"\n"));
    complete=true;
  } finally {
    closeSync(fd);
    if (!complete) unlinkSync(path);
  }
}

if (process.argv[1] && import.meta.url===pathToFileURL(resolve(process.argv[1])).href) {
  const {file,first,last,output,anchor,prune}=parseArgs(process.argv.slice(2));
  const db=new DatabaseSync(file,{readOnly:true});
  try {
    await writeNew(output,write=>snapshot(db,first,last,write));
    if (anchor!==null) {
      try {
        await writeNew(anchor,write=>{ for (const sql of anchorSql(db,first,last,{prune})) write(sql); });
      } catch (err) { unlinkSync(output); throw err; }
    }
  } finally { db.close(); }
}
