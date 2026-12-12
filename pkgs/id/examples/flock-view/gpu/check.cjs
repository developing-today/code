// No arguments. Oracle: existing Flock.step from the same seed and Roc rows.
if (process.argv.length !== 2) throw new Error("Usage: bun check.cjs");
const { chromium } = require("../../../e2e/node_modules/@playwright/test");
const { join } = require("node:path");

async function check() {
  const server = Bun.serve({
    hostname: "127.0.0.1", port: 0,
    fetch(request) {
      const path = new URL(request.url).pathname;
      if (path === "/") return new Response("<title>Flight test</title>", { headers: { "Content-Type": "text/html" } });
      if (!/^\/(flock-view\/(gpu\/(probe|kernel)\.mjs|flock\.mjs)|flock-roc\/migration\.flock)$/.test(path))
        return new Response(null, { status: 404 });
      return new Response(Bun.file(join(__dirname, "../..", path)));
    },
  });
  const browser = await chromium.launch({ args: [
    "--enable-unsafe-webgpu", "--use-angle=swiftshader", "--enable-unsafe-swiftshader",
  ] });
  try {
    const page = await browser.newPage();
    page.on("console", msg => console.log(msg.text()));
    await page.goto("http://127.0.0.1:" + server.port);
    await page.evaluate(async () => {
      const { Probe, pack } = await import("/flock-view/gpu/probe.mjs");
      const { Flock, parseRow } = await import("/flock-view/flock.mjs");
      const lines = (await (await fetch("/flock-roc/migration.flock")).text()).trim().split("\n");
      function assert(value, message) { if (!value) throw new Error(message); }
      const options = { software: true };
      for (const count of [1, 1000, 10000, 50000]) {
        for (const lanes of [64, 128]) {
          const p = new Probe(count, lanes);
          await p.resume(options);
          assert(p.backend, p.reason);
          const rows = [];
          for (const line of lines.slice(0, 8)) {
            const r = await p.step(line);
            assert(r.matched, r.reason);
            rows.push(r);
          }
          const means = {};
          for (const key of ["prepare", "uploadWait", "submit", "gpu", "queueWait", "readback", "cpu", "total"]) {
            means[key] = rows[0][key] === null ? null :
              +(rows.reduce((sum, r) => sum + r[key], 0) / rows.length).toFixed(3);
          }
          console.log("GPU_SAMPLE " + JSON.stringify({ count, lanes, ticks: rows.length,
            adapter: p.backend.adapter, size: p.backend.size, means }));
          p.disconnect();
        }
      }
      const p = new Probe(513, 64, 999n);
      const oracle = new Flock(513, 999n);
      const checkStep = async expected => {
        const stamp = p.tick;
        const row = await p.step(lines[stamp]);
        oracle.step(parseRow(lines[stamp], stamp));
        const reference = pack(oracle);
        assert(p.tick === stamp + 1 && row.tick === stamp, "wrong ack");
        assert(row.matched === expected, "wrong backend " + JSON.stringify(row));
        assert(pack(p.flock).every((v, i) => v === reference[i]), "lost or repeated action");
      };
      await p.resume({ ...options, cap: 4096 });
      assert(!p.backend && /limits/.test(p.reason), p.reason);
      await checkStep(false);
      for (let i = 0; i < 2; i++) {
        await p.resume(options);
        assert(p.backend, p.reason);
        await checkStep(true);
        const lost = p.backend.lost;
        p.backend.close();
        await lost;
        await checkStep(false);
      }
      await p.resume(options);
      assert(p.backend, p.reason);
      const predict = p.backend.predict;
      p.backend.predict = async (...args) => {
        const row = await predict(...args);
        row.state[3]++;
        return row;
      };
      await checkStep(false);
      assert(!p.backend && /Mismatch/.test(p.reason), p.reason);
      await p.resume(options);
      await checkStep(true);
      const wrong = await Promise.allSettled([p.step(lines[6]), p.step(lines[8])]);
      assert(wrong.every(r => r.status === "rejected") && p.tick === 7, "gap or repeat admitted");
      const active = checkStep(true);
      const refused = await p.step(lines[7]).then(() => false, () => true);
      await active;
      assert(refused && p.tick === 8, "overlap admitted");
      p.disconnect();
      console.log("GPU_REPLAY_OK reduced cap, device loss twice, wrong velocity, duplicate, gap, concurrent request");
    });
  } finally {
    await browser.close();
    server.stop(true);
  }
}
check().then(() => process.exit(0), err => { console.error(err); process.exit(1); });
