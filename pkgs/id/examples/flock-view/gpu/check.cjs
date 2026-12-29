// Usage: bun check.cjs NEW_FILE.html. Oracle: existing Flock.step from the same seed and Roc rows.
// WebGPU-vs-CPU Playwright parity oracle (`standalone.mjs`, `probe.mjs`,
// `../flock.mjs`); consumes text flight rows and invokes no Wasm exports
// directly (see `../../roc-web-wasm/ABI.md` for guest Wasm ABI v1).
if (process.argv.length !== 3 || !process.argv[2].endsWith(".html")) throw new Error("Usage: bun check.cjs NEW_FILE.html");
const { pathToFileURL } = require("node:url");
const { execFileSync } = require("node:child_process");
const file = process.argv[2];
const { chromium } = require("../../../e2e/node_modules/@playwright/test");
const { join } = require("node:path");

async function check() {
  execFileSync(process.execPath, [join(__dirname, "standalone.mjs"), file], { stdio: "inherit" });
  const server = Bun.serve({
    hostname: "127.0.0.1", port: 0,
    fetch(request) {
      const path = new URL(request.url).pathname;
      if (path === "/") return new Response("<title>Flight test</title>", { headers: { "Content-Type": "text/html" } });
      if (!/^\/(flock-view\/(gpu\/((probe|kernel|bench)\.mjs|index\.html)|flock\.mjs)|flock-roc\/migration\.flock)$/.test(path))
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
      // Deliberately crowded seams, extreme legal forces and signed velocities.
      const seam = new Probe(50000);
      for (let i = 0; i < seam.flock.positions.length; i += 2) {
        seam.flock.positions[i] = i % 10 ? 0 : seam.flock.side - 1;
        seam.flock.positions[i + 1] = i % 6 ? 0 : seam.flock.side - 1;
      }
      await seam.resume(options);
      for (let i = 0; i < 5; i++) {
        const result = await seam.step("FLOCK1 " + i + " 16 16 16 -8 8");
        assert(result.matched, result.reason);
      }
      seam.disconnect();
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
        // First remove the device before the next step. Then interrupt a queued upload.
        const interrupted = i ? checkStep(false) : null;
        p.backend.close();
        await lost;
        await (interrupted ?? checkStep(false));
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
    for (const [offline, cpuOnly] of [[false, false], [false, true], [true, false], [true, true]]) {
      const ui = await browser.newPage(cpuOnly ? { offline,
        viewport: { width: 360, height: 780 }, hasTouch: true,
      } : { offline });
      if (cpuOnly) await ui.addInitScript(() => Object.defineProperty(navigator, "gpu", { value: undefined }));
      const errors = [];
      ui.on("pageerror", error => errors.push(error.message));
      ui.on("request", req => {
        if (offline && !/^(file|blob):/.test(req.url())) errors.push(req.url());
      });
      await ui.goto(offline ? pathToFileURL(file).href : "http://127.0.0.1:" + server.port + "/flock-view/gpu/index.html");
      if (offline) await ui.check("#preview");
      await ui.selectOption("#ticks", "8");
      await ui.selectOption("#birds", "1000");
      if (cpuOnly) await ui.tap("button");
      else await ui.click("button");
      await ui.waitForSelector("#download:visible");
      const [result, report] = await ui.evaluate(async () => [
        [document.querySelector("#done").textContent,
          document.querySelector("#match").textContent,
          document.querySelector("#cpu").textContent,
          document.documentElement.scrollWidth <= window.innerWidth],
        await (await fetch(document.querySelector("#download").href)).json(),
      ]);
      const expected = cpuOnly ? ["8", "0", "8", true] : ["8", "8", "0", true];
      if (JSON.stringify(result) !== JSON.stringify(expected) ||
          report.count !== 1000 || report.rows.length !== 8 || report.rows.some((r, i) => r.tick !== i))
        throw new Error(JSON.stringify({ result, report }));
      if (errors.length || report.preview !== offline ||
          report.rows.filter(r => r.frame > 0).length !== (offline ? 7 : 0))
        throw new Error("Frame timing or offline check failed " + JSON.stringify(errors));
      if (offline) {
        const painted = await ui.evaluate(() =>
          document.querySelector("canvas").getContext("2d").getImageData(0, 0, 384, 384)
            .data.some((v, i) => i % 4 === 0 && v === 144));
        if (!painted) throw new Error("No birds drawn");
      }
      console.log("GPU_UI_OK", offline ? "file" : "HTTP", cpuOnly ? "touch CPU fallback" : "desktop WebGPU",
        "frame gaps", JSON.stringify(report.rows.slice(1).map(r => r.frame)));
      await ui.close();
    }
  } finally {
    await browser.close();
    server.stop(true);
  }
}
check().then(() => process.exit(0), err => { console.error(err); process.exit(1); });
