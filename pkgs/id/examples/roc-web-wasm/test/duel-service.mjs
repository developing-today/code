// Test-only, forked by room-continuation.mjs. No standalone arguments.
// The child owns the only SQLite writer and all Plaza ABI v1 instances
// (`../../roc-world/ABI.md`: `plaza_init`, `plaza_update`, `plaza_view`,
// `plaza_snapshot`, `plaza_restore`). This loopback protocol and
// synthetic roster are fixtures, not a public API.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { createServer } from "node:net";
import { DatabaseSync } from "node:sqlite";
import { once } from "node:events";
import { open } from "./continuation-fixtures.mjs";

if (process.argv.length !== 2 || !process.send) process.exit(2);
process.on("disconnect", () => process.exit(1));
const [{ database, roster, cut }] = await once(process, "message");
const db = new DatabaseSync(database);
db.exec("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL");
if (roster) {
  db.exec("BEGIN; CREATE TABLE rooms (id INTEGER PRIMARY KEY, title TEXT, seq INTEGER, last TEXT, save TEXT);" +
    "CREATE TABLE clients (ticket TEXT PRIMARY KEY, room INTEGER, seat INTEGER, role TEXT);");
  const register = db.prepare("INSERT INTO clients VALUES (?, ?, ?, ?)");
  const create = db.prepare("INSERT INTO rooms VALUES (?, ?, 0, NULL, NULL)");
  for (const { id, title, clients } of roster) {
    create.run(id, title);
    for (const { ticket, seat, role } of clients) register.run(ticket, id, seat, role);
  }
  db.exec("COMMIT");
}
const lookup = db.prepare("SELECT room, seat, role FROM clients WHERE ticket = ?");
const commit = db.prepare("UPDATE rooms SET seq = ?, last = ?, save = ? WHERE id = ?");
const changes = db.prepare("SELECT total_changes() AS n");
const initial = changes.get().n;
const rooms = new Map();
const modules = new Map();
let largest = 0;
for (const row of db.prepare("SELECT * FROM rooms ORDER BY id").all()) {
  const title = row.title;
  if (!modules.has(title)) {
    const path = new URL("../../../apps/" + title + "/program/" + title + ".wasm", import.meta.url);
    modules.set(title, await readFile(path));
  }
  const game = await open({ plaza: modules.get(title) }, "plaza", row.seq ? 91 : 0);
  if (row.seq) {
    game.restore(row.save);
    assert.equal(game.snapshot(), row.save);
  }
  rooms.set(row.id, { ...row, game });
}

function digest(s) {
  return createHash("sha256").update(s).digest("hex");
}

// The two games have one shared screen. Only the parent inspector gets
// snapshots and raw guest records. A client gets its own room's screen.
function view(room, who) {
  return { room: room.id, seq: room.seq, seat: who.seat, screen: room.game.view() };
}
function command(room, who, msg) {
  const { seq, key } = msg;
  if (who.role === "watch" || (who.role === "clock") !== (key === "tick")) return { error: "role" };
  if (typeof key !== "string" || key.length > 8) return { error: "input" };
  const last = JSON.stringify([who.seat, key]);
  if (seq === room.seq) return last === room.last ? { seq, retry: true } : { error: "conflict" };
  if (seq !== room.seq + 1) return { error: "sequence" };

  room.game.update(who.seat, key);
  const save = room.game.snapshot();
  largest = Math.max(largest, Buffer.byteLength(save));
  // One autocommit makes the guest state and most recent receipt indivisible.
  // An exception here must stop the process before it can answer any client.
  assert.equal(commit.run(seq, last, save, room.id).changes, 1);
  const committedNs = process.hrtime.bigint().toString();
  Object.assign(room, { last, save, seq });
  if (seq === cut) {
    process.send({ committed: room.id, seq, committedNs });
    return null; // Intentionally lose the reply. The driver will SIGKILL us.
  }
  return { seq, state: digest(save), committedNs };
}

const server = createServer(socket => {
  socket.setNoDelay();
  socket.setEncoding("utf8");
  let who;
  let pending = "";
  socket.on("error", () => socket.destroy());
  socket.on("data", chunk => {
    pending += chunk;
    let end;
    while ((end = pending.indexOf("\n")) >= 0) {
      const line = pending.slice(0, end);
      pending = pending.slice(end + 1);
      if (line.length > 512) return socket.destroy();
      let msg;
      try { msg = JSON.parse(line); } catch { return socket.destroy(); }
      if (!msg || typeof msg !== "object") return socket.destroy();
      if (!who) {
        if (typeof msg.ticket !== "string") return socket.destroy();
        who = lookup.get(msg.ticket);
        if (!who) return socket.destroy();
      }
      let reply;
      if (msg.room !== who.room) reply = { error: "room" };
      else if (msg.op === "view") reply = view(rooms.get(who.room), who);
      else if (msg.op === "input") reply = command(rooms.get(who.room), who, msg);
      else reply = { error: "request" };
      // Bound the queue per reader. A paused socket cannot delay other rooms.
      if (reply && !socket.write(JSON.stringify(reply) + "\n")) return socket.destroy();
    }
    if (pending.length > 512) socket.destroy();
  });
});

process.on("message", request => {
  const info = {
    writes: changes.get().n - initial,
    maxRSSKiB: process.resourceUsage().maxRSS,
    largest,
  };
  if (request === "inspect") {
    info.rooms = Array.from(rooms.values(), ({ id, seq, game }) => ({
      id, seq, save: game.snapshot(), records: game.recordsRaw(), wants: game.wantsRaw(),
    }));
  }
  process.send({ info });
});
server.listen(0, "127.0.0.1", () => process.send({ port: server.address().port }));
