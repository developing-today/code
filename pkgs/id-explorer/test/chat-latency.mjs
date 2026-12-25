// Usage: node test/chat-latency.mjs [--guests 2,96] [--messages N]
// #27795: times chat delivery at the protocol level, with no browser input,
// polling or paint. Real WebSocket upgrades to a disposable workerd + SQLite
// Super world; every client runs in this Node process, so one clock times
// the send, the sender's own echo and every peer's receipt. Numbers include
// the Node driver and workerd on the same machine. Server-side stamps are not
// used: workerd freezes the clock while a request runs, so a world could not
// time its own receipt and durable write apart.
import { parseArgs } from "node:util";
import { setTimeout as delay } from "node:timers/promises";
import { acquireTarget, openWebSocket } from "./super-e2e/harness/clients.mjs";

const { values } = parseArgs({
  options: { guests: { type: "string", default: "2,96" }, messages: { type: "string" } },
  strict: true,
});
const sizes = values.guests.split(",").map(Number);
if (!sizes.every(n => Number.isInteger(n) && n >= 2 && n <= 128)) throw new Error("--guests takes sizes from 2 to 128");
const fixedMessages = values.messages === undefined ? null : Number(values.messages);
if (fixedMessages !== null && !(Number.isInteger(fixedMessages) && fixedMessages > 0 && fixedMessages <= 1000))
  throw new Error("--messages takes 1 to 1000");

function stats(samples) {
  const data = samples.slice().sort((a, b) => a - b);
  const at = p => data.length ? Math.round(data[Math.min(data.length - 1, Math.ceil(p * data.length) - 1)] * 100) / 100 : null;
  return { n: data.length, p50: at(0.5), p95: at(0.95), p99: at(0.99), max: at(1) };
}

async function join(target, i) {
  const ws = await openWebSocket(target, "/api/super/world");
  ws.sendJson({ type: "hi", key: crypto.randomUUID(), name: "Guest " + i, color: "#74f3c5" });
  const welcome = await ws.nextJson("welcome", 15000);
  return { ws, id: welcome.player.id };
}

async function run(target, guests) {
  const clients = [];
  for (let i = 0; i < guests; i++) clients.push(await join(target, i));
  await delay(1000);
  // The world allows each guest five messages in ten seconds, one per 900 ms,
  // and 24 per second for the room. Rotate senders well inside those limits.
  const gapMs = guests === 2 ? 1100 : 125;
  const messages = fixedMessages ?? (guests === 2 ? 40 : 2 * guests);
  const sent = [];
  for (let m = 0; m < messages; m++) {
    const sender = m % guests;
    const text = `latency ${guests} ${m} ${crypto.randomUUID().slice(0, 8)}`;
    sent.push({ text, sender, at: performance.now() });
    clients[sender].ws.sendJson({ type: "chat", text });
    await delay(gapMs);
  }
  await delay(3000);
  const echo = [], peer = [], spread = [], refused = [], slow = [];
  let missing = 0;
  for (const s of sent) {
    const times = clients.map(c => c.ws.frames.find(f => f.json?.type === "chat" && f.json.text === s.text)?.receivedAt);
    const own = times[s.sender];
    if (own === undefined) refused.push(s.text);
    else {
      echo.push(own - s.at);
      slow.push({ m: sent.indexOf(s), ms: Math.round((own - s.at) * 100) / 100 });
    }
    const others = times.filter((_, i) => i !== s.sender);
    const got = others.filter(t => t !== undefined);
    missing += others.length - got.length;
    for (const t of got) peer.push(t - s.at);
    if (got.length) spread.push(Math.max(...got) - Math.min(...got));
  }
  const notices = clients.flatMap(c => c.ws.frames.filter(f => f.json?.type === "safety").map(f => f.json.notice));
  for (const c of clients) c.ws.close(1000, "done");
  return {
    guests, messages, gapMs,
    deliveries: { expected: messages * (guests - 1), received: messages * (guests - 1) - missing },
    refused: refused.length, safetyNotices: notices.length,
    echoMs: stats(echo), peerMs: stats(peer), fanoutSpreadMs: stats(spread),
    // The message numbers of the slowest echoes show whether the tail is
    // warm-up or periodic.
    slowestEchoes: slow.sort((a, b) => b.ms - a.ms).slice(0, 6),
  };
}

const target = await acquireTarget({ target: "miniflare" });
const results = [];
try {
  for (const guests of sizes) {
    const result = await run(target, guests);
    results.push(result);
    console.log(JSON.stringify(result));
  }
} finally {
  await target.dispose();
}
const incomplete = results.filter(r => r.refused || r.deliveries.received !== r.deliveries.expected);
if (incomplete.length) {
  console.error("Some chat messages were refused or not delivered", JSON.stringify(incomplete.map(r => r.guests)));
  process.exitCode = 1;
}
