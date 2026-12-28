// Native host only. Never bundle node builtins or expose the child to a guest.
import { spawn } from "node:child_process";
import { isAbsolute } from "node:path";
import { createInterface } from "node:readline";
import { descriptor, digest } from "./pack.mjs";
import { orderedKey } from "./ordered-reads.mjs";

const exact = id => typeof id === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(id);
function check(ok) {
  if (!ok) throw Error("invalid public cache request");
}

// Host metadata is JSON. Only raw content values carry a binary tag.
// Do not deserialize executable or runtime-specific objects from disk.
function encode(value) {
  const binary = value instanceof Uint8Array;
  const data = binary ? Buffer.from(value) : Buffer.from(JSON.stringify(value));
  check(data.length < 128 * 1024);
  return (binary ? "00" : "01") + data.toString("hex");
}
function decode(hex) {
  if (hex === null) return undefined;
  check(typeof hex === "string" && /^(00|01)[0-9a-f]*$/.test(hex) && hex.length % 2 === 0);
  const data = Buffer.from(hex.slice(2), "hex");
  return hex.startsWith("00") ? new Uint8Array(data) : JSON.parse(data.toString("utf8"));
}

export function nativePublicCache({ executable, path, bytes, scope }) {
  check(isAbsolute(executable) && isAbsolute(path) && Number.isSafeInteger(bytes) && bytes >= 0);
  const keyOf = id => orderedKey(scope, "public", id);
  keyOf("");
  const child = spawn(executable, [path, String(bytes)], { stdio: ["pipe", "pipe", "ignore"] });
  const lines = createInterface({ input: child.stdout, crlfDelay: Infinity })[Symbol.asyncIterator]();
  let closed = false, failed = false, queued = 0, tail = Promise.resolve();
  const stopped = new Promise(resolve => child.once("close", code => {
    failed = true;
    resolve(code);
  }));
  function fail() {
    failed = true;
    child.kill();
  }
  child.on("error", fail);
  child.stdin.on("error", fail);
  child.stdout.on("error", fail);

  async function send(message) {
    check(!failed);
    const input = JSON.stringify(message) + "\n";
    check(Buffer.byteLength(input) <= 300000);
    const timer = setTimeout(fail, 5000);
    try {
      child.stdin.write(input);
      const line = await lines.next();
      if (line.done) throw Error("native cache unavailable");
      const result = JSON.parse(line.value);
      if (!result.ok) throw Error(result.reason);
      return result.value;
    } finally {
      clearTimeout(timer);
    }
  }
  function schedule(job) {
    check(!closed && queued < 64);
    queued++;
    const pending = tail.then(job).finally(() => queued--);
    tail = pending.catch(() => {});
    return pending;
  }
  function allowed(key) {
    const parts = JSON.parse(key);
    return Array.isArray(parts) && typeof parts[3] === "string" && keyOf(parts[3]) === key;
  }
  return Object.freeze({
    get(key) {
      if (!allowed(key)) return undefined;
      return schedule(async () => decode(await send({ op: "get", key })));
    },
    set(key, value) {
      check(allowed(key));
      const command = value === null ? { op: "delete", key } : { op: "set", key, hex: encode(value) };
      return schedule(() => send(command));
    },
    // The sole child holds the database lock. Verify this entire selection
    // without interleaving another caller's write, then commit one keep.
    keep(ids) {
      check(Array.isArray(ids) && ids.length > 0 && ids.length <= 256 && ids.every(exact));
      const selection = [...new Set(ids)];
      return schedule(async () => {
        const keys = selection.map(keyOf);
        const sizes = new Map(), files = [];
        for (const id of selection) {
          const value = decode(await send({ op: "get", key: keyOf(id) }));
          if (value === undefined) throw Error("missing");
          if (value instanceof Uint8Array) {
            check(digest(value) === id);
            sizes.set(id, value.length);
          } else {
            check(value?.file?.kind === "file" && descriptor(value.file) === id);
            files.push(value.file);
          }
        }
        // A descriptor cannot substitute for the bytes of a different
        // descriptor, even when both are selected and independently valid.
        for (const file of files) check(sizes.has(file.hash) && sizes.get(file.hash) === file.size);
        await send({ op: "keep", keys });
      });
    },
    remove(id) {
      check(exact(id));
      return schedule(() => send({ op: "remove", key: keyOf(id) }));
    },
    async close() {
      if (!closed) {
        closed = true;
        await tail;
        child.stdin.end();
      }
      return stopped;
    },
  });
}
