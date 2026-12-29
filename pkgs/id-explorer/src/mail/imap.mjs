// #32560. One private connection per dedicated mailbox. Only the host
// supplies the endpoint and login. No routing decision reads MIME headers.
const accounts = new Set(["dmca@developing.today", "dmca@developing-today.com"]);
const encode = new TextEncoder();
const decode = new TextDecoder("utf-8", { fatal: true });
const chunk = 256 * 1024;
const unavailable = () => Error("Mailbox unavailable");
function check(ok) {
  if (!ok) throw unavailable();
}
function number(n, min = 1, max = 0xffffffff) {
  check(Number.isSafeInteger(n) && n >= min && n <= max);
  return n;
}
function quote(s) {
  check(typeof s === "string" && s.length > 0 && s.length <= 1024 && !/[^\x20-\x7e]/.test(s));
  return '"' + s.replace(/["\\]/g, "\\$&") + '"';
}
function deliveryFolder(line) {
  // LIST returns wire names in modified UTF-7. Keep that spelling for
  // both EXAMINE and the permanent folder identity.
  const entry = /^\* LIST \(([^()]*)\) (?:NIL|"(?:[^"\\]|\\["\\])*") ("(?:[^"\\]|\\["\\])*"|[^\s"{}]+)$/i.exec(line);
  check(entry);
  if (entry[1].split(" ").some(flag => /^\\(?:Noselect|NonExistent|Sent|Drafts|All|Flagged|Trash)$/i.test(flag))) return;
  const name = entry[2].startsWith('"') ? entry[2].slice(1, -1).replace(/\\(["\\])/g, "$1") : entry[2];
  quote(name);
  if (/(^|[./])(?:sent(?: items| mail)?|drafts?|trash)([./]|$)/i.test(name)) return;
  return /^inbox$/i.test(name) ? "INBOX" : name;
}

export async function openMailbox({ connect, hostname, address, password, folders: pins,
  timeoutMs = 15000, pageSize = 128 }) {
  check(accounts.has(address) && typeof hostname === "string" && hostname.length <= 253 &&
    /^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+(?:mxrouting\.net|mxroute\.com)$/i.test(hostname));
  number(timeoutMs, 1, 60000);
  number(pageSize, 1, 256);
  const login = "LOGIN " + quote(address) + " " + quote(password);
  if (pins != null) {
    check(Array.isArray(pins) && pins.includes("INBOX") && pins.length <= 128 &&
      pins.length === new Set(pins).size);
    pins = pins.slice();
    pins.forEach(quote);
  }

  let socket, reader, writer, closed = false, busy = false, streaming = false;
  let tag = 0, left = new Uint8Array(), allowed;
  async function timed(promise) {
    let timer;
    try {
      return await Promise.race([promise, new Promise((_, reject) => {
        timer = setTimeout(() => reject(unavailable()), timeoutMs);
      })]);
    } finally {
      clearTimeout(timer);
    }
  }
  async function close() {
    if (closed) return;
    closed = true;
    try { await timed(socket?.close()); } catch { /* already disconnected */ }
  }
  async function operation(fn) {
    check(!closed && !busy && !streaming);
    busy = true;
    try {
      return await fn();
    } catch {
      // Neither transport errors nor server replies can escape to logs.
      await close();
      throw unavailable();
    } finally {
      busy = false;
    }
  }
  async function fill() {
    check(!closed);
    if (left.length) return;
    const { done, value } = await timed(reader.read());
    check(!done && value instanceof Uint8Array && value.length);
    left = value;
  }
  // Parse framing as bytes. A literal may contain CRLF, tagged replies,
  // invalid UTF-8 or any other binary data.
  async function line() {
    const buf = new Uint8Array(16384);
    let offset = 0;
    for (;;) {
      await fill();
      const end = left.indexOf(10);
      const count = end < 0 ? left.length : end + 1;
      check(offset + count <= buf.length);
      buf.set(left.subarray(0, count), offset);
      offset += count;
      left = left.subarray(count);
      if (end < 0) continue;
      check(offset >= 2 && buf[offset - 2] === 13);
      const text = decode.decode(buf.subarray(0, offset - 2));
      check(!/[\0\r\n]/.test(text));
      return text;
    }
  }
  async function literal(length) {
    const body = new Uint8Array(length);
    let position = 0;
    while (position < length) {
      await fill();
      const n = Math.min(left.length, length - position);
      body.set(left.subarray(0, n), position);
      left = left.subarray(n);
      position += n;
    }
    return body;
  }
  async function command(text, parse) {
    const id = "A" + ++tag;
    await timed(writer.write(encode.encode(id + " " + text + "\r\n")));
    const rows = [];
    for (let n = 0; n < 512; ++n) {
      const row = await line();
      if (row.startsWith(id + " ")) {
        check(/^OK(?: |$)/i.test(row.slice(id.length + 1)));
        return rows;
      }
      check(row.startsWith("* ") && !/^\* (?:BYE|NO|BAD)(?: |$)/i.test(row));
      if (/\{\d+\+?\}$/.test(row)) {
        check(parse);
        await parse(row);
      } else {
        if (!text.startsWith("EXAMINE ")) check(!/^\* OK \[UIDVALIDITY /i.test(row));
        rows.push(row);
      }
    }
    throw unavailable();
  }
  await operation(async () => {
    socket = connect({ hostname, port: 993 }, { secureTransport: "on", allowHalfOpen: false });
    socket.closed.catch(() => {});
    await timed(socket.opened);
    reader = socket.readable.getReader();
    writer = socket.writable.getWriter();
    reader.closed.catch(() => {});
    writer.closed.catch(() => {});
    const greeting = await line();
    check(/^\* OK(?: |$)/i.test(greeting) && !/\bLOGINDISABLED\b/i.test(greeting));
    await command(login);
  });

  // GETQUOTAROOT is read-only. STORAGE usage is in units of 1024
  // octets. With multiple constraints prefer the least free space.
  async function quota() {
    return operation(async () => {
      const features = await command("CAPABILITY");
      if (!features.some(line => /^\* CAPABILITY .*?\bQUOTA(?: |$)/i.test(line))) return null;
      const rows = await command('GETQUOTAROOT "INBOX"');
      let result = null;
      for (const row of rows) {
        const match = /^\* QUOTA (?:"(?:[^"\\]|\\["\\])*"|[^\s"{}]+) \(([^()]*)\)$/i.exec(row);
        if (!match) continue;
        const values = match[1].trim().split(/\s+/);
        for (let i = 0; i < values.length; i += 3) {
          if (values[i].toUpperCase() !== "STORAGE") continue;
          const bytes = s => {
            check(/^\d+$/.test(s));
            return number(Number(s) * 1024, 0, Number.MAX_SAFE_INTEGER);
          };
          const usedBytes = bytes(values[i + 1]), limitBytes = bytes(values[i + 2]);
          if (!result || limitBytes - usedBytes < result.limitBytes - result.usedBytes)
            result = { usedBytes, limitBytes };
        }
      }
      return result;
    });
  }

  async function discover() {
    if (allowed) return;
    const rows = await command('LIST "" "*"');
    const listed = rows.filter(row => /^\* LIST /i.test(row)).map(deliveryFolder).filter(Boolean);
    check(listed.includes("INBOX") && listed.length <= 128 && new Set(listed).size === listed.length);
    if (pins) check(pins.every(name => listed.includes(name)) && pins.length === listed.length);
    allowed = ["INBOX", ...listed.filter(name => name !== "INBOX").sort()];
  }
  async function examine(folder) {
    await discover();
    check(allowed.includes(folder));
    const rows = await command("EXAMINE " + quote(folder));
    function field(pattern) {
      const hits = rows.map(row => pattern.exec(row)).filter(Boolean);
      check(hits.length === 1);
      return number(Number(hits[0][1]));
    }
    return { validity: field(/^\* OK \[UIDVALIDITY (\d+)\]/i),
      next: field(/^\* OK \[UIDNEXT (\d+)\]/i) };
  }
  async function scan(folder, afterUid = 0, validity = 0) {
    return operation(async () => {
      number(afterUid, 0);
      number(validity ?? 0, afterUid ? 1 : 0);
      const box = await examine(folder);
      const reset = !!validity && validity !== box.validity;
      const after = reset ? 0 : afterUid;
      check(after < box.next);
      const through = Math.min(after + pageSize, box.next - 1);
      let uids = [];
      if (after < through) {
        const rows = await command("UID SEARCH UID " + (after + 1) + ":" + through);
        const result = rows.filter(row => /^\* SEARCH(?: |$)/i.test(row));
        check(result.length === 1 && /^\* SEARCH(?: [1-9]\d*)* *$/i.test(result[0]));
        const ids = result[0].slice(8).trim();
        if (ids) uids = ids.split(" ").map(s => number(Number(s), after + 1, through));
        check(uids.length === new Set(uids).size);
        uids.sort((a, b) => a - b);
      }
      return { validity: box.validity, uids, through, more: through < box.next - 1, reset };
    });
  }

  async function part(uid, offset, length) {
    let bytes;
    const request = "UID FETCH " + uid + " (UID BODY.PEEK[]<" + offset + "." + Math.max(length, 1) + ">)";
    await command(request, async row => {
      const m = /^\* [1-9]\d* FETCH \((?:UID (\d+) )?BODY\[\]<(\d+)> \{(\d+)\}$/i.exec(row);
      check(!bytes && m && Number(m[2]) === offset && Number(m[3]) === length);
      bytes = await literal(length);
      const tail = /^(?: UID (\d+))?\)$/i.exec(await line());
      check(tail && !!m[1] !== !!tail[1] && Number(m[1] ?? tail[1]) === uid);
    });
    check(bytes);
    return bytes;
  }
  async function read(folder, validity, uid) {
    return operation(async () => {
      const box = await examine(folder);
      check(box.validity === number(validity) && number(uid) < box.next);
      const rows = await command("UID FETCH " + uid + " (UID RFC822.SIZE)");
      const found = rows.map(row =>
        /^\* [1-9]\d* FETCH \((?:UID (\d+) RFC822\.SIZE (\d+)|RFC822\.SIZE (\d+) UID (\d+))\)$/i.exec(row))
        .filter(Boolean);
      check(found.length === 1 && Number(found[0][1] ?? found[0][4]) === uid);
      const size = number(Number(found[0][2] ?? found[0][3]), 0);
      let offset = 0;
      streaming = true;
      const stream = new ReadableStream({
        async pull(controller) {
          try {
            const bytes = await part(uid, offset, Math.min(chunk, size - offset));
            check(!closed);
            if (bytes.length) controller.enqueue(bytes);
            offset += bytes.length;
            if (offset === size) {
              streaming = false;
              controller.close();
            }
          } catch {
            await close();
            controller.error(unavailable());
          }
        },
        cancel: close,
      }, { highWaterMark: 0 });
      return { size, stream };
    });
  }
  return Object.freeze({
    folders: () => operation(async () => { await discover(); return allowed.slice(); }),
    scan, read, quota, close, closed: () => closed,
  });
}
