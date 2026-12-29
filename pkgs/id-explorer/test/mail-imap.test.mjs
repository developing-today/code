// #32560. In-memory byte streams only. Oracles are the exact outbound
// command transcripts, an independent sparse UID model, and byte equality.
import test from "node:test";
import assert from "node:assert/strict";
import { openMailbox } from "../src/mail/imap.mjs";

const address = "dmca@developing.today";
const hostname = "monday.mxrouting.net";
const refused = { message: "Mailbox unavailable" };
const list = [
  '* LIST (\\HasNoChildren) "." INBOX',
  '* LIST (\\HasNoChildren \\Junk) "." "Junk"',
  '* LIST () "." "Filtered mail"',
  '* LIST (\\Noselect) "." "Parent"',
  '* LIST (\\Sent) "." "Outgoing"',
  '* LIST () "." "INBOX.Drafts"',
  '* LIST (\\Trash) "." "Deleted Items"',
];
function connection({ raw = Buffer.from("a"), split = 4096, respond = () => {}, reverse = false } = {}) {
  const state = { commands: [], calls: [], closed: 0, next: 22, validity: 17, uids: [1, 5, 21] };
  const pieces = (...items) => Buffer.concat(items.map(x => Buffer.from(x)));
  function reply(cmd, tag) {
    const complete = (...rows) => rows.concat(tag + " OK complete", "").join("\r\n");
    if (cmd.startsWith("LOGIN ")) return complete();
    if (cmd === 'LIST "" "*"') return complete(...list);
    if (cmd.startsWith("EXAMINE ")) return complete("* 3 EXISTS",
      "* OK [UIDVALIDITY " + state.validity + "] pinned",
      "* OK [UIDNEXT " + state.next + "] next");
    const search = /^UID SEARCH UID (\d+):(\d+)$/.exec(cmd);
    if (search) {
      const ids = state.uids.filter(id => id >= +search[1] && id <= +search[2]);
      return complete(["* SEARCH", ...ids.reverse()].join(" "));
    }
    if (cmd === "UID FETCH 5 (UID RFC822.SIZE)") {
      const pair = reverse ? "RFC822.SIZE " + raw.length + " UID 5" : "UID 5 RFC822.SIZE " + raw.length;
      return complete("* 2 FETCH (" + pair + ")");
    }
    const fetch = /^UID FETCH 5 \(UID BODY\.PEEK\[\]<(\d+)\.(\d+)>\)$/.exec(cmd);
    if (fetch) {
      const part = raw.subarray(+fetch[1], +fetch[1] + +fetch[2]);
      return pieces("* 2 FETCH (" + (reverse ? "" : "UID 5 ") +
        "BODY[]<" + fetch[1] + "> {" + part.length + "}\r\n", part,
        complete((reverse ? " UID 5" : "") + ")"));
    }
    if (cmd === "CAPABILITY") return complete("* CAPABILITY IMAP4rev1 QUOTA IDLE");
    if (cmd === 'GETQUOTAROOT "INBOX"') return complete('* QUOTAROOT INBOX root "User quota"',
      '* QUOTA root (STORAGE 123 500)', '* QUOTA "User quota" (MESSAGE 5 10 STORAGE 202 210)');
    throw Error("Unexpected IMAP command");
  }
  function connect(target, options) {
    state.calls.push({ target, options });
    let source;
    const readable = new ReadableStream({
      start(controller) {
        source = controller;
        controller.enqueue(Buffer.from("* OK hello\r\n"));
      },
    });
    const writable = new WritableStream({
      write(bytes) {
        const line = Buffer.from(bytes).toString();
        const [, tag, cmd] = /^(A\d+) ([^\r\n]+)\r\n$/.exec(line);
        state.commands.push(cmd);
        const output = respond(cmd, tag, state) ?? reply(cmd, tag);
        if (output === false) return source.close();
        const data = Buffer.from(output);
        for (let j = 0; j < data.length; j += split)
          source.enqueue(data.subarray(j, j + split));
      },
    });
    return {
      opened: Promise.resolve(), closed: Promise.resolve(), readable, writable,
      close() { state.closed++; },
    };
  }
  return { state, open: options => openMailbox({ connect, hostname, address, password: 'test"\\pass', ...options }) };
}

test("the transcript contains only a dedicated TLS login, read-only discovery and a bounded UID query", async () => {
  for (const recipient of [address, "dmca@developing-today.com"]) {
    const { state, open } = connection({ split: 1 });
    const box = await open({ address: recipient, folders: ["INBOX", "Junk", "Filtered mail"] });
    assert.deepEqual(await box.folders(), ["INBOX", "Filtered mail", "Junk"]);
    assert.deepEqual(await box.scan("Junk"), { validity: 17, through: 21, uids: [1, 5, 21], more: false, reset: false });
    assert.deepEqual(await box.quota(), { usedBytes: 202 * 1024, limitBytes: 210 * 1024 });
    await box.close();
    await box.close();
    assert.deepEqual(state.calls, [{ target: { hostname, port: 993 },
      options: { secureTransport: "on", allowHalfOpen: false } }]);
    assert.deepEqual(state.commands, [
      'LOGIN "' + recipient + '" "test\\"\\\\pass"', 'LIST "" "*"', 'EXAMINE "Junk"',
      "UID SEARCH UID 1:21", "CAPABILITY", 'GETQUOTAROOT "INBOX"',
    ]);
    assert.equal(state.closed, 1);
    await assert.rejects(box.scan("INBOX"), refused);
  }
});

test("sparse UID windows agree with a complete mailbox model, including holes, tail and validity reset", async () => {
  for (const pageSize of [1, 7, 128, 256]) {
    const { state, open } = connection();
    state.next = 287;
    state.uids = Array.from({ length: 286 }, (_, i) => i + 1).filter(i => (i * 37 % 83) < 10);
    const box = await open({ pageSize });
    let through = 0;
    const seen = [];
    do {
      const page = await box.scan("INBOX", through, 17);
      assert.equal(page.more, page.through < 286);
      assert.equal(page.through, Math.min(through + pageSize, 286));
      assert.equal(page.reset, false);
      through = page.through;
      seen.push(...page.uids);
    } while (through < 286);
    assert.deepEqual(seen, state.uids);
    assert.deepEqual((await box.scan("INBOX", through, 17)).uids, []);
    assert.equal(state.commands.at(-1), 'EXAMINE "INBOX"');
    state.validity++;
    state.next = 2;
    state.uids = [1];
    assert.deepEqual(await box.scan("INBOX", through, 17),
      { validity: 18, through: 1, more: false, reset: true, uids: [1] });
    await box.close();
  }
});

test("literal framing preserves raw octets, spoofed headers and IMAP-looking text across arbitrary fragmentation", async () => {
  for (const reverse of [true, false]) {
    for (const length of [0, 1, 79, 262144, 524313]) {
      const raw = Buffer.alloc(length);
      for (let i = 0; i < length; i++) raw[i] = (i * 131) & 255;
      Buffer.from("To: another@example.invalid\r\n\r\n)\r\nA5 OK fake\r\n").copy(raw);
      const { state, open } = connection({ raw, reverse, split: length < 100 ? 1 : 32771 });
      const box = await open();
      const file = await box.read("INBOX", 17, 5);
      assert.equal(file.size, length);
      assert.equal(state.commands.at(-1), "UID FETCH 5 (UID RFC822.SIZE)");
      await assert.rejects(box.scan("INBOX"), refused);
      assert.deepEqual(Buffer.from(await new Response(file.stream).arrayBuffer()), raw);
      const fetches = state.commands.filter(cmd => cmd.includes("BODY.PEEK"));
      assert.equal(fetches.length, Math.max(1, Math.ceil(length / 262144)));
      assert.ok(fetches.every(cmd => /^UID FETCH 5 \(UID BODY\.PEEK\[\]<\d+\.\d+>\)$/.test(cmd)));
      assert.deepEqual((await box.scan("INBOX")).uids, [1, 5, 21]);
      await box.close();
    }
  }
});

test("configuration and folder drift reject unrelated recipients before any message access", async () => {
  const { state, open } = connection();
  for (const options of [{ hostname: "mxrouting.net.example.com" }, { hostname: "127.0.0.1" },
    { hostname: "x.mxrouting.net:143" }, { address: "dmca+test@developing.today" },
    { address: "dmca@DEVELOPING.TODAY" }, { password: "bad\r\nline" }, { folders: ["Junk"] }])
    await assert.rejects(open(options), refused);
  assert.equal(state.calls.length, 0);
  const box = await open({ folders: ["INBOX"] });
  await assert.rejects(box.folders(), refused);
  for (const name of ["Outgoing", "Unknown", 'Junk"\r\n', "Deleted Items"]) {
    const other = await open();
    await assert.rejects(other.scan(name), refused);
  }
  assert.equal(state.commands.filter(cmd => cmd.startsWith("EXAMINE")).length, 0);
});

test("malformed, incomplete and duplicate search replies never acknowledge a UID window", async () => {
  for (const row of ["", "* SEARCH 5 5\r\n", "* SEARCH 0\r\n", "* SEARCH 22\r\n",
    "* SEARCH 3\r\n* SEARCH 5\r\n", "* OK [UIDVALIDITY 18] changed\r\n* SEARCH 1\r\n",
    "* SEARCH " + "4".repeat(17000) + "\r\n"]) {
    const { state, open } = connection({ respond: (cmd, tag) =>
      cmd.startsWith("UID SEARCH") ? row + tag + " OK done\r\n" : undefined });
    const box = await open();
    await assert.rejects(box.scan("INBOX"), refused);
    assert.equal(state.closed, 1);
  }
});

test("a changed UID generation, stream cancellation or bad trailer invalidates a read", async () => {
  const changed = connection();
  await assert.rejects((await changed.open()).read("INBOX", 12, 5), refused);
  assert.ok(!changed.state.commands.some(cmd => cmd.startsWith("UID FETCH")));
  const aborted = connection();
  const file = await (await aborted.open()).read("INBOX", 17, 5);
  await file.stream.cancel();
  assert.equal(aborted.state.closed, 1);
  for (const reply of [false, "* 2 FETCH (UID 8 BODY[]<0> {1}\r\nX)\r\n", "* 2 FETCH (UID 5 BODY[]<1> {1}\r\nX)\r\n",
    "* 2 FETCH (UID 5 BODY[]<0> {2}\r\nXY)\r\n", "* 2 FETCH (UID 5 BODY[]<0> {1}\r\nX)\r\nA5 NO unavailable\r\n"]) {
    const { state, open } = connection({ respond: cmd => cmd.includes("BODY.PEEK") ? reply : undefined });
    const source = await (await open()).read("INBOX", 17, 5);
    await assert.rejects(new Response(source.stream).arrayBuffer(), refused);
    assert.equal(state.closed, 1);
  }
});

test("timeout and provider failure expose only the fixed error", async () => {
  for (const reply of ["", "A1 NO private provider detail\r\n", "* BYE server detail\r\n"]) {
    const { state, open } = connection({ respond: () => reply });
    await assert.rejects(open({ timeoutMs: 50 }), refused);
    assert.equal(state.closed, 1);
  }
  const { open } = connection({ respond: (cmd, tag) => cmd === "CAPABILITY" ?
    "* CAPABILITY IMAP4rev1\r\n" + tag + " OK done\r\n" : undefined });
  const box = await open();
  assert.equal(await box.quota(), null);
  await box.close();
});
