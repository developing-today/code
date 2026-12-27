// Offline, read-only export from an operator's public GRAPH SQLite backup.
// Create a fresh D1 database for each window. The seal is written last.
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

export async function snapshot(db, first, last, write) {
  if (!Number.isSafeInteger(first) || !Number.isSafeInteger(last) || first<1 || first>last)
    throw new Error("Expected a positive, inclusive sequence range");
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

if (process.argv[1] && import.meta.url===pathToFileURL(resolve(process.argv[1])).href) {
  const [file,start,end,output,...extra]=process.argv.slice(2);
  if (!output || extra.length) throw new Error("Usage: node history-snapshot.mjs GRAPH.sqlite FIRST LAST OUTPUT.sql");
  const db=new DatabaseSync(file,{readOnly:true});
  try {
    const fd=openSync(output,"wx",0o600);
    let complete=false;
    try {
      await snapshot(db,Number(start),Number(end),sql=>writeFileSync(fd,sql+"\n"));
      complete=true;
    } finally {
      closeSync(fd);
      if (!complete) unlinkSync(output);
    }
  } finally { db.close(); }
}
