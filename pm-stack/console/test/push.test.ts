// Notifications: the message a phone receives, and when one is owed.
//
// Oracles: the test plays the browser. It makes the subscription's key
// pair itself and decrypts what the server sends with the receiving
// half of RFC 8291, written here from the RFC and not shared with the
// code under test; it verifies the VAPID signature with the server's
// public key. "Owed" is decided by a table of before and after states.
import { describe, expect, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Docs } from "../src/docs.ts";
import { fileStore } from "../src/file-store.ts";
import {
  changes,
  dashboardTroubleSink,
  NOTHING_SEEN,
  Notifier,
  type Seen,
  SUSTAINED_MS,
  TROUBLE_INTAKE_PATH,
  type TroubleBatch,
  troubleRef,
} from "../src/notify.ts";
import { contact, encrypt, endpointMark, MAX_PLAINTEXT, Push, RECORD_SIZE, validSubscription } from "../src/push.ts";
import { b64u, browser, raw } from "./support.ts";

describe("the message a phone receives", () => {
  test("only the subscribed browser can read it, and each one is sealed afresh", async () => {
    const b = await browser();
    const text = JSON.stringify({ title: "The fleet replied on #12501", body: "Done — and “quoted” ✓" });
    const one = await encrypt(b.subscription, new TextEncoder().encode(text));
    const two = await encrypt(b.subscription, new TextEncoder().encode(text));
    expect(await b.open(one)).toBe(text);
    expect(await b.open(two)).toBe(text);
    expect(b64u(one)).not.toBe(b64u(two)); // a new salt and a new sender key every time
    const other = await browser();
    await expect(other.open(one)).rejects.toThrow(); // not readable by anyone else
    const flipped = one.slice();
    flipped[flipped.length - 3] ^= 1;
    await expect(b.open(flipped)).rejects.toThrow(); // and not alterable on the way
  });

  test("plaintext is bounded to the advertised record size", async () => {
    const b = await browser();
    expect(MAX_PLAINTEXT).toBe(RECORD_SIZE - 17);
    const atBound = await encrypt(b.subscription, new Uint8Array(MAX_PLAINTEXT).fill(0x61));
    // Header (16 salt + 4 rs + 1 idlen + 65 key) + one full record.
    expect(atBound.length).toBe(86 + RECORD_SIZE);
    expect(new DataView(atBound.buffer, atBound.byteOffset).getUint32(16)).toBe(RECORD_SIZE);
    await expect(encrypt(b.subscription, new Uint8Array(MAX_PLAINTEXT + 1))).rejects.toThrow(RangeError);
  });

  test("a send is signed for the push service it goes to, and reaches every device", async () => {
    const dir = mkdtempSync(join(tmpdir(), "pm-push-"));
    try {
      const a = await browser();
      const m = await browser("updates.push.services.mozilla.com");
      const posts: { url: string; headers: Record<string, string>; body: Uint8Array }[] = [];
      const NOW = 1_800_000_000_000;
      const push = new Push(
        fileStore(join(dir, "push.json")),
        "mailto:owner@example.com",
        async (url, init) => (posts.push({ url, headers: init.headers, body: init.body }), { status: 201 }),
        () => NOW,
      );
      const status = await push.status();
      expect(raw(status.key).length).toBe(65); // an uncompressed P-256 point, as the browser expects
      expect(status.devices).toBe(0);
      await push.subscribe(a.subscription, "phone");
      await push.subscribe(a.subscription, "phone again"); // the same device is not counted twice
      expect((await push.subscribe(m.subscription, "desktop")).devices).toBe(2);
      expect(await push.send("replies", { title: "t", body: "b", url: "/console/#ask", tag: "x" })).toEqual({
        sent: 2,
        gone: 0,
        failed: 0,
      });
      expect(posts.map((p) => p.url)).toEqual([a.subscription.endpoint, m.subscription.endpoint]);
      expect(JSON.parse(await a.open(posts[0].body))).toEqual({
        title: "t",
        body: "b",
        url: "/console/#ask",
        tag: "x",
        class: "replies",
      });
      expect(JSON.parse(await m.open(posts[1].body)).class).toBe("replies");
      for (const p of posts) {
        expect(p.headers["Content-Encoding"]).toBe("aes128gcm");
        expect(Number(p.headers.TTL)).toBeGreaterThan(0);
        const [, jwt, key] = /^vapid t=([^,]+), k=(.+)$/.exec(p.headers.Authorization) ?? [];
        expect(key).toBe(status.key);
        const [head, body, sig] = jwt.split(".");
        expect(JSON.parse(Buffer.from(head, "base64url").toString())).toEqual({ typ: "JWT", alg: "ES256" });
        const claims = JSON.parse(Buffer.from(body, "base64url").toString());
        expect(claims.aud).toBe(new URL(p.url).origin); // signed for this push service and no other
        expect(claims.sub).toBe("mailto:owner@example.com");
        expect(claims.exp).toBe(NOW / 1000 + 12 * 3600); // within the 24 hours a push service allows
        const pub = await crypto.subtle.importKey("raw", raw(key), { name: "ECDSA", namedCurve: "P-256" }, false, [
          "verify",
        ]);
        expect(
          await crypto.subtle.verify(
            { name: "ECDSA", hash: "SHA-256" },
            pub,
            raw(sig),
            new TextEncoder().encode(`${head}.${body}`),
          ),
        ).toBe(true);
      }
      // The key pair and the devices survive a restart; the file is private.
      const again = new Push(fileStore(join(dir, "push.json")), "mailto:owner@example.com", async () => ({
        status: 201,
      }));
      // It still holds both devices, each known by its mark and not by its address.
      const marks = [await endpointMark(a.subscription.endpoint), await endpointMark(m.subscription.endpoint)];
      // And what came of the send above, which a restart does not lose.
      const last = {
        at: new Date(NOW).toISOString(),
        class: "replies" as const,
        sent: 2,
        gone: 0,
        failed: 0,
        refused: [],
      };
      expect(await again.status()).toEqual({ ...status, devices: 2, known: marks, last });
      expect(status.known).toEqual([]);
      expect(marks[0]).toMatch(/^[A-Za-z0-9_-]{16}$/);
      expect(marks[0]).not.toBe(marks[1]);
      expect(JSON.stringify(await again.status())).not.toContain("fcm.googleapis.com");
      expect((await again.status()).key).toBe(status.key);
      expect(JSON.parse(readFileSync(join(dir, "push.json"), "utf8")).vapid.privateJwk.d.length).toBeGreaterThan(20);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  // Oracle: RFC 8030 section 7.2. A push service takes a message of
  // 4096 bytes and may refuse a longer one, so what is posted (as it is
  // really sealed) is measured against that, and read back the way the
  // phone reads it.
  test("a message too long for one push is cut to fit, with its buttons kept; one that fits goes whole", async () => {
    const dir = mkdtempSync(join(tmpdir(), "pm-push-"));
    try {
      const a = await browser();
      const posts: Uint8Array[] = [];
      const push = new Push(
        fileStore(join(dir, "push.json")),
        "mailto:owner@example.com",
        async (_url, init) => (posts.push(init.body), { status: 201 }),
      );
      await push.subscribe(a.subscription, "phone");
      const actions = [{ action: "done", title: "I did it", kind: "hands.done", args: { ref: "o/r#2" } }];
      const said = { title: "Something needs you", url: "/console/#needs/hands", tag: "hands-o/r#2" };
      // One byte a character, two, four (a pair of code units), and one JSON writes as two.
      for (const body of ["x".repeat(20_000), "é".repeat(9_000), "𝄞".repeat(5_000), '"'.repeat(8_000)]) {
        expect(await push.send("needs", { ...said, body, actions })).toMatchObject({ sent: 1, failed: 0 });
        const posted = posts.at(-1) as Uint8Array;
        expect(posted.length).toBeLessThanOrEqual(4096);
        // No shorter than it has to be.
        expect(posted.length).toBeGreaterThan(4096 - 16);
        const got = JSON.parse(await a.open(posted)) as { body: string };
        expect(got).toMatchObject({ ...said, class: "needs", actions });
        // The start of what was said, in whole characters, and marked as cut.
        const kept = Array.from(got.body);
        expect(kept.at(-1)).toBe("…");
        expect(kept.slice(0, -1).join("")).toBe(
          Array.from(body)
            .slice(0, kept.length - 1)
            .join(""),
        );
      }
      // One that fits is not touched.
      const whole = "y".repeat(3_000);
      await push.send("needs", { ...said, body: whole, actions });
      expect(JSON.parse(await a.open(posts.at(-1) as Uint8Array))).toEqual({
        ...said,
        body: whole,
        actions,
        class: "needs",
      });
      // Buttons that could not fit beside any words at all: it goes without them, said whole.
      const many = Array.from({ length: 120 }, (_, i) => ({ action: `a${i}`, title: "x".repeat(40) }));
      await push.send("needs", { ...said, body: "Short.", actions: many });
      expect(posts.at(-1)?.length).toBeLessThanOrEqual(4096);
      expect(JSON.parse(await a.open(posts.at(-1) as Uint8Array))).toEqual({ ...said, body: "Short.", class: "needs" });
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("a device that is gone is forgotten, a class switched off sends nothing, a failure is counted", async () => {
    const dir = mkdtempSync(join(tmpdir(), "pm-push-"));
    try {
      const a = await browser();
      const b = await browser("web.push.apple.com");
      let answer: (url: string) => number = (url: string) => (url === a.subscription.endpoint ? 410 : 201);
      let posts = 0;
      // What a push service answers has a body nobody reads, and each send has a deadline.
      let letGo = 0;
      const deadlines: (AbortSignal | undefined)[] = [];
      const push = new Push(fileStore(join(dir, "push.json")), "mailto:o@example.com", async (url, init) => {
        posts++;
        deadlines.push(init.signal);
        const answered = {
          status: answer(url),
          body: {
            cancel: async () => {
              letGo++;
            },
          },
        };
        return answered;
      });
      await push.subscribe(a.subscription, "");
      await push.subscribe(b.subscription, "");
      expect(await push.send("needs", { title: "t", body: "b", url: "/" })).toEqual({ sent: 1, gone: 1, failed: 0 });
      // Each was sent under a deadline that had not run out, and its answer's body let go of.
      expect([deadlines.map((signal) => signal?.aborted), letGo]).toEqual([[false, false], 2]);
      expect((await push.status()).devices).toBe(1);
      expect(await push.setClass("needs", false)).toEqual({
        replies: true,
        needs: false,
        questions: true,
        trouble: true,
      });
      posts = 0;
      expect(await push.send("needs", { title: "t", body: "b", url: "/" })).toEqual({ sent: 0, gone: 0, failed: 0 });
      expect(posts).toBe(0);
      expect((await push.send("test", { title: "t", body: "b", url: "/" })).sent).toBe(1); // a test ignores the switches
      await push.setClass("needs", true);
      answer = () => 500;
      expect(await push.send("needs", { title: "t", body: "b", url: "/" })).toEqual({ sent: 0, gone: 0, failed: 1 });
      expect((await push.status()).devices).toBe(1); // a failure is not "gone"
      await expect(push.setClass("everything", true)).rejects.toThrow(/class/);
      expect((await push.unsubscribe(b.subscription.endpoint)).devices).toBe(0);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("what came of the last send is kept: how many it was taken for, and which push service refused", async () => {
    const dir = mkdtempSync(join(tmpdir(), "pm-push-"));
    try {
      const a = await browser(); // Google's
      const m = await browser("updates.push.services.mozilla.com");
      const w = await browser("web.push.apple.com");
      const MSG = { title: "t", body: "b", url: "/console/" };
      let answer: (url: string) => number = () => 201;
      let now = Date.parse("2026-11-23T05:00:00Z");
      const file = join(dir, "push.json");
      const make = () =>
        new Push(
          fileStore(file),
          "mailto:o@example.com",
          async (url) => {
            const status = answer(url);
            if (status < 0) throw new Error("no route to the push service");
            return { status };
          },
          () => now,
        );
      const push = make();
      expect((await push.status()).last).toBeNull(); // nothing has been sent
      await push.send("replies", MSG);
      expect((await push.status()).last).toBeNull(); // with nobody to send to, nothing was
      for (const b of [a, m, w]) await push.subscribe(b.subscription, "");
      await push.send("replies", MSG);
      expect((await push.status()).last).toEqual({
        at: "2026-11-23T05:00:00.000Z",
        class: "replies",
        sent: 3,
        gone: 0,
        failed: 0,
        refused: [],
      });
      // One service refuses, one cannot be reached, one says the device is gone.
      answer = (url) => (url === a.subscription.endpoint ? 403 : url === m.subscription.endpoint ? -1 : 410);
      now += 60_000;
      await push.send("test", MSG);
      const last = (await make().status()).last; // as a restarted service reads it back
      expect(last).toEqual({
        at: "2026-11-23T05:01:00.000Z",
        class: "test",
        sent: 0,
        gone: 1,
        failed: 2,
        refused: [
          { host: "fcm.googleapis.com", status: 403 },
          { host: "updates.push.services.mozilla.com", status: 0 },
        ],
      });
      // It names the service, never the device: no address, no key.
      for (const secret of ["abc123", a.subscription.keys.auth, a.subscription.keys.p256dh]) {
        expect(JSON.stringify(await push.status())).not.toContain(secret);
      }
      // A class that is switched off sends nothing, and the account stays as it was.
      await push.setClass("needs", false);
      now += 60_000;
      await push.send("needs", MSG);
      expect((await push.status()).last?.at).toBe("2026-11-23T05:01:00.000Z");
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("the server only posts to push services", async () => {
    const good = (await browser()).subscription;
    expect(validSubscription(good)).toEqual(good);
    // What browsers really name. The second Google host is the one a
    // Chrome off the stable channel gives (a real Chrome 153 did, when
    // this was checked against Google's service); both are in Chromium's
    // push_messaging_constants.cc.
    for (const endpoint of [
      "https://fcm.googleapis.com/fcm/send/dQw:APA91b",
      "https://fcm.googleapis.com/wp/dQw:APA91b",
      "https://jmt17.google.com/fcm/send/dQw:APA91b",
      "https://updates.push.services.mozilla.com/wpush/v2/gAAAA",
      "https://web.push.apple.com/QGx",
      "https://wns2-by3p.notify.windows.com/w/?token=AwYAAAB",
    ]) {
      expect(validSubscription({ ...good, endpoint })?.endpoint).toBe(endpoint);
    }
    for (const endpoint of [
      "https://jmt17.google.com.evil.example/fcm/send/x",
      "https://x.jmt17.google.com/fcm/send/x",
      "https://jmt18.google.com/fcm/send/x",
      "https://www.google.com/fcm/send/x",
      "https://google.com/fcm/send/x",
      "http://fcm.googleapis.com/fcm/send/x", // not https
      "https://127.0.0.1:4870/api/alerts", // this machine
      "https://fcm.googleapis.com.evil.example/x",
      "https://evil.example/fcm.googleapis.com",
      "https://user:pw@fcm.googleapis.com/x",
      "https://queue-broker.security.cab/enqueue",
      "not a url",
    ]) {
      expect(validSubscription({ ...good, endpoint })).toBeNull();
    }
    expect(validSubscription({ ...good, keys: { ...good.keys, p256dh: "AAAA" } })).toBeNull();
    expect(validSubscription({ ...good, keys: { ...good.keys, auth: "AAAA" } })).toBeNull();
    expect(validSubscription({ endpoint: good.endpoint })).toBeNull();
    expect(validSubscription(null)).toBeNull();
    const dir = mkdtempSync(join(tmpdir(), "pm-push-"));
    try {
      await expect(
        new Push(fileStore(join(dir, "p.json")), "mailto:o@example.com").subscribe(
          { ...good, endpoint: "https://127.0.0.1/x" },
          "",
        ),
      ).rejects.toThrow(/push service/);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe("when a notification is owed", () => {
  const reply = (at: string, you = false) => ({ you, at, text: "Done. #12279 is first in the queue." });
  const state = (over: Record<string, unknown> = {}) => ({
    asks: [
      { issue: 12501, replies: [reply("2026-11-22T06:00:00")] },
      { issue: 12502, replies: [] },
    ],
    census: { hands: [{ ref: "o/r#1", title: "t1", action: "Power on the host." }] },
    sessions: { waiting: [] },
    questionCount: { total: 360 },
    services: [
      { unit: "a.service", active: "active" },
      { unit: "b.service", active: "failed" },
    ],
    ...over,
  });

  test("turning notifications on takes stock and says nothing", () => {
    const first = changes(NOTHING_SEEN, state(), 1_800_000_000_000);
    expect(first.messages).toEqual([]);
    expect(first.seen).toEqual({
      primed: true,
      asks: { "12501": "2026-11-22T06:00:00" },
      hands: ["o/r#1"],
      questions: 360,
      failed: ["b.service"],
      // Already failed when notifications were turned on: counted as told.
      failing: { "b.service": { since: 1_800_000_000_000, told: true, last: 1_800_000_000_000 } },
    });
    expect(changes(first.seen, state()).messages).toEqual([]); // and nothing is said twice
  });

  test("the fleet's reply on a question is announced as its answer", () => {
    const seen: Seen = changes(NOTHING_SEEN, state()).seen;
    const out = changes(
      seen,
      state({
        asks: [
          { issue: 12601, intent: "question", replies: [reply("2026-11-22T08:00:00")] },
          { issue: 12602, intent: "directive", replies: [reply("2026-11-22T08:00:00")] },
          { issue: 12603, replies: [reply("2026-11-22T08:00:00")] },
        ],
      }),
    );
    expect(out.messages.map((m) => m.title)).toEqual([
      "The fleet answered your question (#12601)",
      "The fleet replied on #12602",
      "The fleet replied on #12603",
    ]);
  });

  test("each new thing is announced once, with where to go", () => {
    const seen: Seen = changes(NOTHING_SEEN, state()).seen;
    const later = state({
      asks: [
        { issue: 12501, replies: [reply("2026-11-22T06:00:00"), reply("2026-11-22T07:00:00")] },
        { issue: 12502, replies: [reply("2026-11-22T07:05:00", true)] },
      ],
      census: {
        hands: [
          { ref: "o/r#1", title: "t1", action: "Power on the host." },
          { ref: "o/r#2", title: "Sign the form", action: "" },
        ],
      },
      sessions: { waiting: [{ id: "porkbun", title: "Log into the main account" }] },
      questionCount: { total: 363 },
      services: [
        { unit: "a.service", active: "failed" },
        { unit: "b.service", active: "failed" },
      ],
    });
    const out = changes(seen, later);
    expect(out.messages.map((m) => [m.cls, m.title, m.body, m.url])).toEqual([
      ["replies", "The fleet replied on #12501", "Done. #12279 is first in the queue.", "/console/#ask"],
      // What to do and on what; a session waiting on him has no item to name.
      ["needs", "Something needs you", "Sign the form (o/r#2)", "/console/#needs/hands"],
      ["needs", "Something needs you", "Log into the main account", "/console/#needs/hands"],
      ["questions", "3 new questions for you", "363 open in all.", "/console/#needs/questions"],
      ["trouble", "A unit failed", "a.service", "/console/#more/services"],
    ]);
    // What can be done about each from the notification itself: an
    // action of the owner's, as the app would send it, or a screen.
    expect(
      out.messages.map((m) =>
        (m.actions ?? []).map((a) => [a.title, a.kind ?? a.url, a.args ?? null, a.reply ?? false]),
      ),
    ).toEqual([
      [
        ["Reply", "ask.reply", { issue: 12501 }, true],
        ["Close it", "ask.close", { issue: 12501 }, false],
      ],
      [
        ["I did it", "hands.done", { ref: "o/r#2" }, false],
        ["Open", "/console/#needs/hands", null, false],
      ],
      // Not an item with a label to take off: it can only be looked at.
      [["Open", "/console/#needs/hands", null, false]],
      [["Look at them", "/console/#needs/questions", null, false]],
      [
        ["Restart it", "unit.act", { unit: "a.service", action: "restart" }, false],
        ["Look", "/console/#more/services", null, false],
      ],
    ]);
    // A button that takes text says where to go where a device cannot take it.
    expect(out.messages[0].actions?.[0].url).toBe("/console/#ask");
    // Every button has a name of its own within its notification.
    for (const m of out.messages)
      expect(new Set((m.actions ?? []).map((a) => a.action)).size).toBe((m.actions ?? []).length);
    expect(changes(out.seen, later).messages).toEqual([]);
    // His own reply is not news to him; fewer questions is not news either,
    // but it lowers the mark, so the next new one is.
    const fewer = changes(out.seen, { ...later, questionCount: { total: 300 } });
    expect(fewer.messages).toEqual([]);
    expect(changes(fewer.seen, { ...later, questionCount: { total: 301 } }).messages.map((m) => m.title)).toEqual([
      "1 new question for you",
    ]);
    // Something that went away and came back needs him again.
    const gone = changes(out.seen, { ...later, census: { hands: [] }, sessions: { waiting: [] } });
    expect(changes(gone.seen, later).messages.filter((m) => m.cls === "needs").length).toBe(3);
  });

  test("a source that could not be read changes nothing", () => {
    const seen = changes(NOTHING_SEEN, state()).seen;
    const blind = changes(seen, { asks: null, census: null, sessions: null, questionCount: null, services: null });
    expect(blind.messages).toEqual([]);
    expect(blind.seen).toEqual(seen); // nothing is forgotten, so nothing is announced again when it reads once more
  });

  test("the notifier reads the sources itself, sends what is owed, and remembers across restarts", async () => {
    const dir = mkdtempSync(join(tmpdir(), "pm-notify-"));
    try {
      let now = state();
      const still = { ttlMs: 1e12, load: async () => "x" };
      const sections = {
        board: still,
        prs: still,
        priorities: still,
        done: still,
        agents: still,
        more: still,
        questions: still,
        questionSets: still,
      };
      const live = (name: string) => ({ ttlMs: 1e12, load: async () => (now as Record<string, unknown>)[name] });
      const docs = new Docs({
        ...sections,
        asks: live("asks"),
        census: live("census"),
        sessions: live("sessions"),
        questionCount: live("questionCount"),
        services: live("services"),
      });
      const sent: string[] = [];
      const b = await browser();
      const push = new Push(
        fileStore(join(dir, "push.json")),
        "mailto:o@example.com",
        async (_u, init) => (sent.push(JSON.parse(await b.open(init.body)).title), { status: 201 }),
      );
      const notifier = new Notifier(docs, push, fileStore(join(dir, "notified.json")));
      expect(await notifier.tick()).toBe(0); // no device: nothing is read, nothing is sent
      await push.subscribe(b.subscription, "phone");
      expect(await notifier.tick()).toBe(0); // first pass: take stock
      now = state({ questionCount: { total: 361 } });
      expect(await notifier.tick()).toBe(1);
      expect(sent).toEqual(["1 new question for you"]);
      const restarted = new Notifier(docs, push, fileStore(join(dir, "notified.json")));
      expect(await restarted.tick()).toBe(0);
      expect(sent.length).toBe(1);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

test("a unit on a timer is reported once it keeps failing, not for one bad run, and again when it mends", () => {
  const T0 = 1_800_000_000_000;
  const primed: Seen = { ...NOTHING_SEEN, primed: true };
  const sync = (active: string) => ({
    services: [
      { unit: "pm-git-sync.service", active, description: "pm-git-sync — keep ~/git/code on clean main" },
      { unit: "pm-git-sync.timer", active: "active" },
      { unit: "pm-console.service", active: "active" },
    ],
  });
  // One failed run: nothing is said.
  let step = changes(primed, sync("failed"), T0);
  expect(step.messages).toEqual([]);
  // The next run mends it: forgotten, and still nothing said.
  step = changes(step.seen, sync("inactive"), T0 + 60_000);
  expect(step.messages).toEqual([]);
  expect(step.seen.failing).toEqual({});
  // Now it fails run after run. Being caught in the middle of a run is not a recovery.
  step = changes(step.seen, sync("failed"), T0 + 120_000);
  step = changes(step.seen, sync("activating"), T0 + 180_000);
  expect(step.messages).toEqual([]);
  step = changes(step.seen, sync("failed"), T0 + 120_000 + SUSTAINED_MS - 1);
  expect(step.messages).toEqual([]);
  step = changes(step.seen, sync("failed"), T0 + 120_000 + SUSTAINED_MS);
  expect(step.messages.map((m) => [m.cls, m.title, m.body, m.url, m.tag])).toEqual([
    [
      "trouble",
      "A unit keeps failing",
      "pm-git-sync.service, every run for 5 minutes. pm-git-sync — keep ~/git/code on clean main",
      "/console/#more/services",
      "unit-pm-git-sync.service",
    ],
  ]);
  // Said once, however long it goes on.
  for (const active of ["failed", "activating", "failed"]) {
    step = changes(step.seen, sync(active), T0 + 20 * 60_000);
    expect(step.messages).toEqual([]);
  }
  // Mended: that is said once too.
  step = changes(step.seen, sync("inactive"), T0 + 21 * 60_000);
  expect(step.messages.map((m) => `${m.title}: ${m.body}`)).toEqual(["A unit is working again: pm-git-sync.service"]);
  expect(changes(step.seen, sync("inactive"), T0 + 22 * 60_000).messages).toEqual([]);
  // And if it starts failing again later, the count starts again.
  step = changes(step.seen, sync("failed"), T0 + 30 * 60_000);
  expect(step.messages).toEqual([]);
  expect(changes(step.seen, sync("failed"), T0 + 30 * 60_000 + SUSTAINED_MS).messages).toHaveLength(1);

  // A service with no timer is still reported the moment it is seen failed, and its recovery is not news.
  const console_ = (active: string) => ({ services: [{ unit: "pm-console.service", active }] });
  step = changes(primed, console_("failed"), T0);
  expect(step.messages.map((m) => [m.title, m.body])).toEqual([["A unit failed", "pm-console.service"]]);
  expect(changes(step.seen, console_("failed"), T0 + SUSTAINED_MS * 3).messages).toEqual([]);
  expect(changes(step.seen, console_("active"), T0 + 1_000).messages).toEqual([]);
  // A timer by another name does not make a service periodic.
  const other = {
    services: [
      { unit: "pm-console.service", active: "failed" },
      { unit: "pm-console-expose.timer", active: "active" },
    ],
  };
  expect(changes(primed, other, T0).messages.map((m) => m.title)).toEqual(["A unit failed"]);

  // A state kept from before units on timers were told apart: what was reported is not reported again.
  const older: Seen = { ...NOTHING_SEEN, primed: true, failed: ["pm-git-sync.service"] };
  step = changes(older, sync("failed"), T0);
  expect(step.messages).toEqual([]);
  expect(changes(step.seen, sync("failed"), T0 + SUSTAINED_MS * 2).messages).toEqual([]);
  // Seen failed, then not looked at for longer than the wait: what happened in between is
  // not known, so the count starts again from the next sighting.
  step = changes(primed, sync("failed"), T0);
  step = changes(step.seen, sync("failed"), T0 + SUSTAINED_MS + 1);
  expect(step.messages).toEqual([]);
  step = changes(step.seen, sync("failed"), T0 + SUSTAINED_MS * 2);
  expect(step.messages).toEqual([]);
  step = changes(step.seen, sync("failed"), T0 + SUSTAINED_MS * 2 + 1);
  expect(step.messages.map((m) => m.body)).toEqual([
    "pm-git-sync.service, every run for 5 minutes. pm-git-sync — keep ~/git/code on clean main",
  ]);
  // Caught in the middle of a run is still a sighting of the unit not being well: it joins
  // two failed sightings that would otherwise be too far apart to count as one failing.
  step = changes(primed, sync("failed"), T0);
  step = changes(step.seen, sync("activating"), T0 + 4 * 60_000);
  step = changes(step.seen, sync("failed"), T0 + 8 * 60_000);
  expect(step.messages.map((m) => m.title)).toEqual(["A unit keeps failing"]);
  // A unit that is no longer listed is forgotten, not remembered as failing.
  step = changes(primed, sync("failed"), T0);
  step = changes(step.seen, { services: [{ unit: "pm-console.service", active: "active" }] }, T0 + 1_000);
  expect(step.seen.failing).toEqual({});
  // The services could not be read: nothing changes and nothing is said.
  step = changes(primed, sync("failed"), T0);
  const blind = changes(step.seen, { services: null }, T0 + SUSTAINED_MS * 2);
  expect(blind.messages).toEqual([]);
  expect(blind.seen.failing).toEqual(step.seen.failing);
});

test("a list of units that has stopped being read cannot make one failed run look sustained", async () => {
  const now = { t: 1_800_000_000_000 };
  const units = {
    readable: true,
    list: [
      { unit: "pm-git-sync.service", active: "failed", description: "keep the checkout on main" },
      { unit: "pm-git-sync.timer", active: "active" },
    ],
  };
  const empty = { ttlMs: 1_000, load: async () => null };
  const docs = new Docs(
    {
      ...Object.fromEntries(
        [
          "board",
          "sessions",
          "census",
          "asks",
          "questionCount",
          "questions",
          "questionSets",
          "prs",
          "priorities",
          "done",
          "agents",
          "more",
        ].map((name) => [name, empty]),
      ),
      services: {
        ttlMs: 1_000,
        load: async () => {
          if (!units.readable) throw new Error("systemctl did not answer");
          return structuredClone(units.list);
        },
      },
    },
    () => now.t,
  );
  const sent: string[] = [];
  const push = {
    status: async () => ({ devices: 1 }),
    send: async (_cls: string, m: { title: string }) => void sent.push(m.title),
  };
  const kept = { text: null as string | null };
  const notifier = new Notifier(
    docs,
    push as never,
    { read: async () => kept.text, write: async (text) => void (kept.text = text) },
    () => now.t,
  );
  const pass = async (ms: number) => {
    now.t += ms;
    await notifier.tick();
  };
  await pass(0); // takes stock: the unit is already failed, and that is not news
  units.list[0].active = "inactive";
  await pass(30_000);
  // One failed run is seen, and then the units cannot be read for half an hour.
  units.list[0].active = "failed";
  await pass(30_000);
  expect(await notifier.pending()).toBe(true);
  units.readable = false;
  for (let i = 0; i < 60; i++) await pass(30_000);
  // Nothing was observed in that time, so nothing is claimed about it.
  expect(sent).toEqual([]);
  // Read again and still failing: the count goes on from what was seen, and is reported when it has been seen for five minutes.
  units.readable = true;
  await pass(30_000);
  expect(sent).toEqual([]);
  for (let i = 0; i < 10; i++) await pass(30_000);
  expect(sent).toEqual(["A unit keeps failing"]);
  expect(await notifier.pending()).toBe(false);
});

// ---------------------------------------------------------------------------
// #14084 S3: trouble reaches the dashboard's one sender as candidates.
// ---------------------------------------------------------------------------
describe("trouble goes to the dashboard's sender", () => {
  const T0 = 1_800_000_000_000;
  const unitDocs = (units: { list: { unit: string; active: string; description?: string }[] }, at: { t: number }) =>
    new Docs(
      {
        ...Object.fromEntries(
          [
            "board",
            "sessions",
            "census",
            "asks",
            "questionCount",
            "questions",
            "questionSets",
            "prs",
            "priorities",
            "done",
            "agents",
            "more",
          ].map((name) => [name, { ttlMs: 1_000, load: async () => null }]),
        ),
        services: { ttlMs: 1, load: async () => structuredClone(units.list) },
      },
      () => at.t,
    );

  test("a failed unit becomes a stable candidate, and its mending clears it", () => {
    const primed: Seen = { ...NOTHING_SEEN, primed: true };
    const failed = { services: [{ unit: "pm-aggregator.service", active: "failed", description: "the dashboard" }] };
    const first = changes(primed, failed, T0);
    expect(first.trouble.cleared).toEqual([]);
    expect(first.trouble.candidates).toEqual([
      {
        class: "trouble",
        objectRef: troubleRef.unit("pm-aggregator.service"),
        stateFingerprint: "failed",
        title: "A unit failed",
        body: "pm-aggregator.service. the dashboard",
        url: "/console/#more/services",
        observedAt: new Date(T0).toISOString(),
        breakthrough: true,
      },
    ]);
    // The same pass a minute later, from the same starting point (a batch
    // that was not accepted), names the same thing in the same state.
    const again = changes(primed, failed, T0 + 60_000);
    expect(again.trouble.candidates.map((c) => [c.objectRef, c.stateFingerprint])).toEqual([
      [troubleRef.unit("pm-aggregator.service"), "failed"],
    ]);
    // Told once: the next pass from the accepted state says nothing more.
    expect(changes(first.seen, failed, T0 + 60_000).trouble).toEqual({ candidates: [], cleared: [] });
    const mended = changes(
      first.seen,
      { services: [{ unit: "pm-aggregator.service", active: "active" }] },
      T0 + 120_000,
    );
    expect(mended.trouble).toEqual({ candidates: [], cleared: [troubleRef.unit("pm-aggregator.service")] });
    // The first pass only takes stock: no candidates and no clears.
    expect(changes(NOTHING_SEEN, failed, T0).trouble).toEqual({ candidates: [], cleared: [] });
  });

  test("tokens and Workers carry their own identities and clear when well", () => {
    const primed: Seen = { ...NOTHING_SEEN, primed: true };
    const tokens = [{ name: "turso.x", state: "soon", stores: ["queue"], expiresAt: "2026-12-10T00:00:00Z" }] as never;
    const soon = changes(primed, { tokens, workers: [{ name: "pkarr", answering: false }] }, T0);
    expect(soon.trouble.candidates.map((c) => [c.objectRef, c.stateFingerprint, c.breakthrough])).toEqual([
      [troubleRef.token("turso.x", "soon"), "soon:2026-12-10T00:00:00Z", false],
      [troubleRef.worker("pkarr"), "not-answering", true],
    ]);
    const well = changes(
      soon.seen,
      {
        tokens: [{ name: "turso.x", state: "fine", stores: ["queue"], expiresAt: "2027-12-10T00:00:00Z" }] as never,
        workers: [{ name: "pkarr", answering: true }],
      },
      T0 + 60_000,
    );
    expect(well.trouble).toEqual({
      candidates: [],
      cleared: [
        troubleRef.token("turso.x", "soon"),
        troubleRef.token("turso.x", "expired"),
        troubleRef.worker("pkarr"),
      ],
    });
  });

  test("with a sink, trouble is submitted and never pushed here; other classes still are", async () => {
    const at = { t: T0 };
    const units = { list: [{ unit: "pm-aggregator.service", active: "active" }] };
    const sent: string[] = [];
    const push = {
      status: async () => ({ devices: 1 }),
      send: async (cls: string, m: { title: string }) => void sent.push(`${cls}:${m.title}`),
    };
    const batches: TroubleBatch[] = [];
    const kept = { text: null as string | null };
    const notifier = new Notifier(
      unitDocs(units, at),
      push as never,
      { read: async () => kept.text, write: async (text) => void (kept.text = text) },
      () => at.t,
      undefined,
      undefined,
      { submit: async (batch) => void batches.push(structuredClone(batch)) },
    );
    await notifier.tick(); // takes stock
    units.list[0].active = "failed";
    at.t += 60_000;
    expect(await notifier.tick()).toBe(1);
    expect(sent).toEqual([]);
    expect(batches.map((b) => b.candidates.map((c) => c.objectRef))).toEqual([
      [troubleRef.unit("pm-aggregator.service")],
    ]);
    at.t += 60_000;
    expect(await notifier.tick()).toBe(0); // told once
    expect(batches).toHaveLength(1);
  });

  test("a batch not accepted leaves trouble unseen and is submitted again with the same identity", async () => {
    const at = { t: T0 };
    const units = { list: [{ unit: "pm-aggregator.service", active: "active" }] };
    const push = { status: async () => ({ devices: 0 }), send: async () => void 0 };
    const batches: TroubleBatch[] = [];
    let accept = false;
    const kept = { text: null as string | null };
    const notifier = new Notifier(
      unitDocs(units, at),
      push as never,
      { read: async () => kept.text, write: async (text) => void (kept.text = text) },
      () => at.t,
      undefined,
      undefined,
      {
        submit: async (batch) => {
          batches.push(structuredClone(batch));
          if (!accept) throw new Error("dashboard intake answered 503");
        },
      },
    );
    // With no device here, the pass still runs because the dashboard has its own.
    await notifier.tick();
    units.list[0].active = "failed";
    at.t += 60_000;
    expect(await notifier.tick()).toBe(0);
    expect(JSON.parse(kept.text ?? "{}").failing ?? {}).toEqual({}); // not written down as told
    at.t += 60_000;
    accept = true;
    expect(await notifier.tick()).toBe(1);
    at.t += 60_000;
    expect(await notifier.tick()).toBe(0);
    expect(batches.map((b) => b.candidates.map((c) => `${c.objectRef}|${c.stateFingerprint}`))).toEqual([
      [`${troubleRef.unit("pm-aggregator.service")}|failed`],
      [`${troubleRef.unit("pm-aggregator.service")}|failed`],
    ]);
    expect(JSON.parse(kept.text ?? "{}").failing["pm-aggregator.service"].told).toBe(true);
  });

  test("a timer unit's mending is its own item, so it is not held behind the failure", () => {
    const primed: Seen = { ...NOTHING_SEEN, primed: true };
    const sync = (active: string) => ({
      services: [
        { unit: "pm-git-sync.service", active },
        { unit: "pm-git-sync.timer", active: "active" },
      ],
    });
    let step = changes(primed, sync("failed"), T0);
    step = changes(step.seen, sync("failed"), T0 + SUSTAINED_MS);
    expect(step.trouble).toEqual({
      candidates: [
        expect.objectContaining({
          objectRef: troubleRef.unit("pm-git-sync.service"),
          stateFingerprint: "keeps-failing",
        }),
      ],
      cleared: [troubleRef.unitMended("pm-git-sync.service")],
    });
    const mended = changes(step.seen, sync("inactive"), T0 + SUSTAINED_MS + 60_000);
    expect(mended.trouble).toEqual({
      candidates: [
        expect.objectContaining({
          objectRef: troubleRef.unitMended("pm-git-sync.service"),
          stateFingerprint: "working-again",
        }),
      ],
      cleared: [troubleRef.unit("pm-git-sync.service")],
    });
  });

  test("the dashboard sink presents the bearer, splits large batches and forgets a refused bearer", async () => {
    const calls: { url: string; auth: string; body: TroubleBatch }[] = [];
    let status = 200;
    let forgotten = 0;
    const sink = dashboardTroubleSink({
      url: "http://127.0.0.1:4870",
      token: async () => "intake-bearer",
      forget: () => void (forgotten += 1),
      fetchImpl: (async (url: string, init: RequestInit) => {
        calls.push({
          url,
          auth: (init.headers as Record<string, string>).Authorization,
          body: JSON.parse(String(init.body)),
        });
        return new Response("{}", { status });
      }) as never,
    });
    const candidate = (i: number) => ({
      class: "trouble" as const,
      objectRef: troubleRef.unit(`u${i}.service`),
      stateFingerprint: "failed",
      title: "A unit failed",
      body: `u${i}.service`,
      url: "/console/#more/services",
      observedAt: new Date(T0).toISOString(),
      breakthrough: true,
    });
    await sink.submit({ candidates: Array.from({ length: 51 }, (_, i) => candidate(i)), cleared: [] });
    expect(calls.map((c) => [c.url, c.auth, c.body.candidates.length])).toEqual([
      [`http://127.0.0.1:4870${TROUBLE_INTAKE_PATH}`, "Bearer intake-bearer", 50],
      [`http://127.0.0.1:4870${TROUBLE_INTAKE_PATH}`, "Bearer intake-bearer", 1],
    ]);
    status = 401;
    await expect(sink.submit({ candidates: [], cleared: [troubleRef.unit("u0.service")] })).rejects.toThrow("401");
    expect(forgotten).toBe(1);
  });
});
