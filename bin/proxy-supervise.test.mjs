// Tests for proxy-supervise.mjs — hash-keyed A/B supervision.
// Run: node --test bin/proxy-supervise.test.mjs
//
// The integration tests run a fake "proxy" (a tiny node HTTP server
// answering /health like the fleet proxies) under a real supervisor
// config in a temp dir, and drive the reconcile state machine:
// start -> no-op -> hash change -> A/B roll; swap strategy; a broken
// new build keeping the old instance; adoption of a foreign instance.
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

import {
  computeHash,
  expandPath,
  loadConfig,
  otherPort,
  pidAlive,
  reconcile,
  resolveEnv,
} from './proxy-supervise.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const FAKE = (marker) => `
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
const port = Number(process.env.FAKE_PROXY_PORT);
// Mimic the fleet proxies: publish a minimal endpoint.json on listen
// and UNLINK it on graceful exit (codex-proxy.mjs does exactly this —
// it is why the supervisor must rewrite the record after a roll).
const ep = process.env.FAKE_ENDPOINT;
if (ep) {
  fs.mkdirSync(path.dirname(ep), { recursive: true });
  fs.writeFileSync(ep, JSON.stringify({ host: '127.0.0.1', port, pid: process.pid, url: 'http://127.0.0.1:' + port }));
  process.on('SIGTERM', () => { try { fs.unlinkSync(ep); } catch {} process.exit(0); });
}
http.createServer((req, res) => {
  if (req.url === '/health') { res.writeHead(200, {'content-type':'application/json'}); res.end(JSON.stringify({status:'ok', marker:${JSON.stringify(marker)}, build:process.env.BUILD, args:process.argv.slice(2)})); }
  else { res.writeHead(404); res.end(); }
}).listen(port, '127.0.0.1');
`;

const FAKE_FAIL_ON_PORT = (marker, port) => FAKE(marker).replace(
  'const port = Number(process.env.FAKE_PROXY_PORT);',
  `const port = Number(process.env.FAKE_PROXY_PORT);\nif (port === ${port}) process.exit(3);`,
);

const FAKE_FAIL_ON_RECOVERY = (marker, canonicalPort, altPort, counterFile) => FAKE(marker).replace(
  'const port = Number(process.env.FAKE_PROXY_PORT);',
  `const port = Number(process.env.FAKE_PROXY_PORT);\nif (port === ${canonicalPort}) process.exit(3);\nif (port === ${altPort}) { const countFile = ${JSON.stringify(counterFile)}; let count = 0; try { count = Number(fs.readFileSync(countFile, 'utf8')); } catch {} fs.writeFileSync(countFile, String(count + 1)); if (count > 0) process.exit(3); }`,
);

const useBuild = (w, name, script) => {
  const file = path.join(w.root, name);
  fs.writeFileSync(file, script);
  w.proxy.command = [process.execPath, file];
  w.proxy.hashFiles = [file];
};

const getHealth = (port) =>
  new Promise((resolve) => {
    const req = http.get({ host: '127.0.0.1', port, path: '/health', timeout: 1500 }, (res) => {
      let b = '';
      res.on('data', (c) => (b += c));
      res.on('end', () => resolve({ status: res.statusCode, body: b }));
    });
    req.on('error', () => resolve({ status: 0, body: '' }));
    req.on('timeout', () => { req.destroy(); resolve({ status: 0, body: '' }); });
  });

const spawnedPids = new Set();
const track = (pid) => { if (pid) spawnedPids.add(pid); };
test.after(() => {
  for (const pid of spawnedPids) { try { process.kill(pid, 'SIGKILL'); } catch { /* gone */ } }
});

let portBase = 31400;
const makeWorld = async (t, { strategy = 'ab', script = FAKE('v1') } = {}) => {
  portBase += 10;
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'proxy-supervise-test-'));
  const stateDir = path.join(root, 'state');
  const endpointDir = path.join(root, 'endpoints');
  const scriptPath = path.join(root, 'fake-proxy.mjs');
  fs.writeFileSync(scriptPath, script);
  const canonicalPort = portBase;
  const configPath = path.join(root, 'config.json');
  fs.writeFileSync(configPath, JSON.stringify({
    stateDir,
    endpointDir,
    drainSeconds: 1,
    healthTimeoutSeconds: 12,
    proxies: [{
      name: 'fake-proxy',
      canonicalPort,
      altPortOffset: 1000,
      strategy,
      command: [process.execPath, scriptPath],
      portEnv: 'FAKE_PROXY_PORT',
      hashFiles: [scriptPath],
      env: { FAKE_ENDPOINT: path.join(endpointDir, 'fake-proxy', 'endpoint.json') },
    }],
  }));
  const cfg = loadConfig(configPath);
  const proxy = cfg.proxies[0];
  const quiet = { log: () => {} };
  const run = async () => {
    const r = await reconcile(cfg, proxy, quiet);
    const st = JSON.parse(fs.readFileSync(path.join(stateDir, 'fake-proxy.json'), 'utf8'));
    track(st?.current?.pid);
    return r;
  };
  t.after(() => {
    try {
      const st = JSON.parse(fs.readFileSync(path.join(stateDir, 'fake-proxy.json'), 'utf8'));
      if (st?.current?.pid) track(st.current.pid);
    } catch { /* no state */ }
  });
  return { root, stateDir, endpointDir, scriptPath, canonicalPort, altPort: canonicalPort + 1000, cfg, proxy, run };
};

test('expandPath expands $VAR, ${VAR} and ~', () => {
  assert.equal(expandPath('$FOO/bar', { FOO: '/x' }), '/x/bar');
  assert.equal(expandPath('${FOO}bar', { FOO: '/x' }), '/xbar');
  assert.equal(expandPath('~/a', { HOME: '/h' }), '/h/a');
  assert.equal(expandPath('~', { HOME: '/h' }), '/h');
  assert.equal(expandPath('/plain', {}), '/plain');
});

test('expandPath refuses ~ when HOME is unset or empty (home-resolution contract)', () => {
  for (const env of [{}, { HOME: '' }]) {
    assert.throws(() => expandPath('~/a', env), (err) => err.name === 'HomeUnsetError' && /HOME is not set or is empty: proxy-supervise/.test(err.message));
  }
});

test('otherPort flips between canonical and alternate', () => {
  const p = { canonicalPort: 18744, altPortOffset: 1000 };
  assert.equal(otherPort(p, 18744), 19744);
  assert.equal(otherPort(p, 19744), 18744);
});

test('computeHash is stable, and changes with content, env, backend port', async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'proxy-supervise-hash-'));
  const f = path.join(root, 'a.mjs');
  fs.writeFileSync(f, 'one');
  const proxy = { command: [process.execPath, f], hashFiles: [f], hashEnv: ['K'], backends: [{ name: 'be', env: 'BE_PORT' }] };
  const env = { K: 'v' };
  const h1 = computeHash(proxy, env, { be: 18744 });
  assert.equal(h1, computeHash(proxy, env, { be: 18744 }));
  fs.writeFileSync(f, 'two');
  assert.notEqual(h1, computeHash(proxy, env, { be: 18744 }));
  fs.writeFileSync(f, 'one');
  assert.notEqual(h1, computeHash(proxy, { K: 'other' }, { be: 18744 }));
  assert.notEqual(h1, computeHash(proxy, env, { be: 19744 }));
});

test('resolveEnv injects backend ports', () => {
  const proxy = { env: { A: '1' }, backends: [{ name: 'codex-proxy', env: 'CODEX_PROXY_PORT' }] };
  const env = resolveEnv(proxy, { BASE: 'x' }, { 'codex-proxy': 19744 });
  assert.equal(env.CODEX_PROXY_PORT, '19744');
  assert.equal(env.A, '1');
  assert.equal(env.BASE, 'x');
});

// ---------- loadConfig validation (#1952) ----------

const loadBad = (config) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'proxy-supervise-badcfg-'));
  const configPath = path.join(root, 'config.json');
  fs.writeFileSync(configPath, JSON.stringify(config));
  let err = null;
  try {
    loadConfig(configPath);
  } catch (e) {
    err = e;
  }
  assert.ok(err, `expected loadConfig to reject ${JSON.stringify(config)}`);
  assert.ok(!(err instanceof TypeError), `error must not be an opaque TypeError: ${err.message}`);
  assert.ok(err.message.includes(configPath), `error must name the config file: ${err.message}`);
  return err.message;
};

const validProxy = { name: 'p1', command: ['/bin/true'], canonicalPort: 18742, portEnv: 'P1_PORT' };

test('loadConfig accepts an omitted proxies list and a valid minimal proxy', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'proxy-supervise-okcfg-'));
  const emptyPath = path.join(root, 'empty.json');
  fs.writeFileSync(emptyPath, JSON.stringify({}));
  assert.deepEqual(loadConfig(emptyPath).proxies, []);
  const okPath = path.join(root, 'ok.json');
  fs.writeFileSync(okPath, JSON.stringify({ proxies: [validProxy] }));
  const cfg = loadConfig(okPath);
  assert.equal(cfg.proxies[0].name, 'p1');
  assert.equal(cfg.drainSeconds, 5);
  assert.equal(cfg.healthTimeoutSeconds, 45);
  assert.equal(cfg.lockTimeoutSeconds, 900);
});

test('loadConfig rejects malformed top-level and entry shapes, naming the field', () => {
  assert.match(loadBad([]), /top-level value must be an object/);
  assert.match(loadBad({ proxies: {} }), /field 'proxies' must be an array/);
  assert.match(loadBad({ proxies: ['nope'] }), /proxies\[0\]: entry must be an object/);
  assert.match(loadBad({ proxies: [{ name: 'p1', canonicalPort: 18742, portEnv: 'P' }] }), /proxies\[0\] \('p1'\): field 'command' is required/);
  assert.match(loadBad({ proxies: [{ ...validProxy, command: 'run' }] }), /field 'command' must be an array/);
  assert.match(loadBad({ proxies: [{ ...validProxy, command: [] }] }), /field 'command' must be a non-empty array/);
  assert.match(loadBad({ proxies: [{ ...validProxy, command: ['/bin/true', 7] }] }), /field 'command\[1\]' must be a non-empty string/);
  assert.match(loadBad({ proxies: [{ command: ['/bin/true'], canonicalPort: 18742, portEnv: 'P' }] }), /field 'name' is required/);
  assert.match(loadBad({ proxies: [validProxy, validProxy] }), /field 'name' duplicates/);
  assert.match(loadBad({ proxies: [{ name: 'p1', command: ['/bin/true'], canonicalPort: 18742 }] }), /field 'portEnv' is required/);
});

test('loadConfig rejects bad ports and altPortOffset values', () => {
  assert.match(loadBad({ proxies: [{ ...validProxy, canonicalPort: 'abc' }] }), /field 'canonicalPort' must be an integer in 1\.\.=65535/);
  assert.match(loadBad({ proxies: [{ ...validProxy, canonicalPort: 0 }] }), /field 'canonicalPort'/);
  assert.match(loadBad({ proxies: [{ ...validProxy, canonicalPort: 65536 }] }), /field 'canonicalPort'/);
  assert.match(loadBad({ proxies: [{ ...validProxy, canonicalPort: 18742.5 }] }), /field 'canonicalPort'/);
  assert.match(loadBad({ proxies: [{ ...validProxy, altPortOffset: 0 }] }), /field 'altPortOffset' must be a positive integer/);
  assert.match(loadBad({ proxies: [{ ...validProxy, altPortOffset: -5 }] }), /field 'altPortOffset'/);
  assert.match(loadBad({ proxies: [{ ...validProxy, canonicalPort: 65000, altPortOffset: 1000 }] }), /field 'altPortOffset' makes canonicalPort \+ altPortOffset exceed 65535/);
});

test('loadConfig rejects port collisions between proxies on the same host (#4094)', () => {
  const other = { name: 'p2', command: ['/bin/true'], canonicalPort: 19742, portEnv: 'P2_PORT' };
  const loadOk = (config) => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'proxy-supervise-okcfg-'));
    const configPath = path.join(root, 'config.json');
    fs.writeFileSync(configPath, JSON.stringify(config));
    return loadConfig(configPath);
  };
  // canonical vs canonical (validProxy claims 18742 and, by the default
  // offset, 19742 — so `other` at 19742 is also canonical vs alternate).
  assert.match(loadBad({ proxies: [validProxy, { ...other, canonicalPort: 18742 }] }), /field 'canonicalPort' port 18742 on host '127\.0\.0\.1' is already claimed by proxy 'p1' as its canonicalPort/);
  assert.match(loadBad({ proxies: [validProxy, other] }), /port 19742 .* already claimed by proxy 'p1' as its altPort/);
  // alternate vs alternate: 18742+500 and 19000+242 are both 19242.
  assert.match(
    loadBad({ proxies: [{ ...validProxy, altPortOffset: 500 }, { ...other, canonicalPort: 19000, altPortOffset: 242 }] }),
    /field 'altPort' port 19242 .* already claimed by proxy 'p1' as its altPort/,
  );
  // The same ports on a different host are different claims and stay valid,
  // as does a fully distinct port set on the same host.
  assert.equal(loadOk({ proxies: [validProxy, { ...other, canonicalPort: 18742, host: '127.0.0.2' }] }).proxies.length, 2);
  assert.equal(loadOk({ proxies: [validProxy, { ...other, canonicalPort: 20742 }] }).proxies.length, 2);
});

test('loadConfig rejects out-of-range or non-integer timeouts', () => {
  assert.match(loadBad({ drainSeconds: 'soon', proxies: [] }), /field 'drainSeconds' must be an integer in 0\.\.=3600/);
  assert.match(loadBad({ drainSeconds: -1, proxies: [] }), /field 'drainSeconds'/);
  assert.match(loadBad({ drainSeconds: 3601, proxies: [] }), /field 'drainSeconds'/);
  assert.match(loadBad({ healthTimeoutSeconds: -5, proxies: [] }), /field 'healthTimeoutSeconds' must be an integer in 1\.\.=3600/);
  assert.match(loadBad({ healthTimeoutSeconds: 0, proxies: [] }), /field 'healthTimeoutSeconds'/);
  assert.match(loadBad({ lockTimeoutSeconds: -1, proxies: [] }), /field 'lockTimeoutSeconds' must be an integer in 1\.\.=86400/);
  assert.match(loadBad({ lockTimeoutSeconds: 86401, proxies: [] }), /field 'lockTimeoutSeconds'/);
  assert.match(loadBad({ lockTimeoutSeconds: 1.5, proxies: [] }), /field 'lockTimeoutSeconds'/);
});

test('loadConfig rejects bad hashFiles/hashEnv/backends/env shapes', () => {
  assert.match(loadBad({ proxies: [{ ...validProxy, hashFiles: 'x' }] }), /field 'hashFiles' must be an array/);
  assert.match(loadBad({ proxies: [{ ...validProxy, hashFiles: [42] }] }), /field 'hashFiles\[0\]'/);
  assert.match(loadBad({ proxies: [{ ...validProxy, hashEnv: 'HOME' }] }), /field 'hashEnv' must be an array/);
  assert.match(loadBad({ proxies: [{ ...validProxy, backends: {} }] }), /field 'backends' must be an array/);
  assert.match(loadBad({ proxies: [{ ...validProxy, backends: [{ name: 'b1' }] }] }), /field 'backends\[0\]\.env' is required/);
  assert.match(loadBad({ proxies: [{ ...validProxy, env: [] }] }), /field 'env' must be an object/);
  assert.match(loadBad({ proxies: [{ ...validProxy, env: { A: 1 } }] }), /field 'env\.A' must be a string/);
  assert.match(loadBad({ proxies: [{ ...validProxy, strategy: 'sideways' }] }), /field 'strategy' must be one of/);
});

test('reconcile starts, then no-ops on unchanged hash', async (t) => {
  const w = await makeWorld(t);
  const r1 = await w.run();
  assert.equal(r1.action, 'started');
  assert.equal(r1.port, w.canonicalPort);
  const h1 = await getHealth(w.canonicalPort);
  assert.equal(h1.status, 200);
  const pid1 = r1.pid;
  assert.ok(pidAlive(pid1));
  const r2 = await w.run();
  assert.equal(r2.action, 'noop');
  assert.equal(r2.pid, pid1, 'no-op must not touch the running process');
  const ep = JSON.parse(fs.readFileSync(path.join(w.endpointDir, 'fake-proxy', 'endpoint.json'), 'utf8'));
  assert.equal(ep.port, w.canonicalPort);
  assert.equal(ep.pid, pid1);
  assert.ok(ep.hash, 'endpoint record carries the hash');
});

test('hash change rolls A/B: new port serves, old drained, endpoint flipped', async (t) => {
  const w = await makeWorld(t);
  const r1 = await w.run();
  fs.writeFileSync(w.scriptPath, FAKE('v2'));
  const r2 = await w.run();
  assert.equal(r2.action, 'rolled');
  assert.equal(r2.port, w.altPort);
  assert.notEqual(r2.pid, r1.pid);
  assert.equal(pidAlive(r1.pid), false, 'old instance drained');
  assert.equal((await getHealth(w.canonicalPort)).status, 0, 'canonical no longer serving');
  const h = await getHealth(w.altPort);
  assert.equal(h.status, 200);
  assert.match(h.body, /v2/);
  const ep = JSON.parse(fs.readFileSync(path.join(w.endpointDir, 'fake-proxy', 'endpoint.json'), 'utf8'));
  assert.equal(ep.port, w.altPort);
  assert.equal(ep.previousPort, w.canonicalPort);
  assert.ok(ep.hash, 'endpoint record survives the roll in extended shape (old instance unlinks it on exit; supervisor rewrites)');
  // And back again on the next change (roles of the ports swap).
  fs.writeFileSync(w.scriptPath, FAKE('v3'));
  const r3 = await w.run();
  assert.equal(r3.action, 'rolled');
  assert.equal(r3.port, w.canonicalPort);
  assert.match((await getHealth(w.canonicalPort)).body, /v3/);
});

test('swap strategy validates on alt but settles on canonical', async (t) => {
  const w = await makeWorld(t, { strategy: 'swap' });
  const r1 = await w.run();
  assert.equal(r1.port, w.canonicalPort);
  fs.writeFileSync(w.scriptPath, FAKE('v2'));
  const r2 = await w.run();
  assert.equal(r2.action, 'rolled');
  assert.equal(r2.port, w.canonicalPort, 'swap settles on canonical');
  assert.equal(pidAlive(r1.pid), false);
  assert.match((await getHealth(w.canonicalPort)).body, /v2/);
  const r3 = await w.run();
  assert.equal(r3.action, 'noop');
  assert.equal(r3.pid, r2.pid);
});

test('swap final-start failure restarts the previous build on canonical', async (t) => {
  const w = await makeWorld(t, { strategy: 'swap' });
  const oldFile = path.join(w.root, 'old-build.mjs');
  fs.copyFileSync(w.scriptPath, oldFile);
  w.proxy.command = [process.execPath, oldFile];
  w.proxy.hashFiles = [oldFile];
  const r1 = await w.run();

  useBuild(w, 'new-build.mjs', FAKE_FAIL_ON_PORT('v2', w.canonicalPort));
  const r2 = await w.run();
  assert.equal(r2.action, 'swap-failed-old-restarted');
  assert.equal(r2.port, w.canonicalPort);
  assert.notEqual(r2.pid, r1.pid);
  assert.ok(pidAlive(r2.pid));
  assert.match((await getHealth(w.canonicalPort)).body, /v1/);
  assert.equal((await getHealth(w.altPort)).status, 0);

  const state = JSON.parse(fs.readFileSync(path.join(w.stateDir, 'fake-proxy.json'), 'utf8'));
  assert.equal(state.current.pid, r2.pid);
  assert.equal(state.current.port, w.canonicalPort);
  assert.equal(state.lastError.targetPort, w.canonicalPort);
  const endpoint = JSON.parse(fs.readFileSync(path.join(w.endpointDir, 'fake-proxy', 'endpoint.json'), 'utf8'));
  assert.equal(endpoint.port, w.canonicalPort);
  assert.equal(endpoint.pid, r2.pid);
});

test('swap recovery preserves the previous hash environment', async (t) => {
  const w = await makeWorld(t, { strategy: 'swap' });
  const oldFile = path.join(w.root, 'old-build.mjs');
  fs.copyFileSync(w.scriptPath, oldFile);
  w.proxy.command = [process.execPath, oldFile];
  w.proxy.hashFiles = [oldFile];
  w.proxy.hashEnv = ['BUILD'];
  w.proxy.env.BUILD = 'old';
  const first = await w.run();
  const oldHash = JSON.parse(fs.readFileSync(path.join(w.stateDir, 'fake-proxy.json'), 'utf8')).current.hash;

  w.proxy.env.BUILD = 'new';
  useBuild(w, 'new-build.mjs', FAKE_FAIL_ON_PORT('v2', w.canonicalPort));
  const recovered = await w.run();
  assert.equal(recovered.action, 'swap-failed-old-restarted');
  assert.notEqual(recovered.pid, first.pid);
  const health = JSON.parse((await getHealth(w.canonicalPort)).body);
  assert.equal(health.build, 'old');
  const state = JSON.parse(fs.readFileSync(path.join(w.stateDir, 'fake-proxy.json'), 'utf8'));
  assert.equal(state.current.hash, oldHash);
});

test('swap recovery preserves empty command arguments', async (t) => {
  const w = await makeWorld(t, { strategy: 'swap' });
  const oldFile = path.join(w.root, 'old-build.mjs');
  fs.copyFileSync(w.scriptPath, oldFile);
  w.proxy.command = [process.execPath, oldFile, '', 'after-empty'];
  w.proxy.hashFiles = [oldFile];
  await w.run();

  useBuild(w, 'new-build.mjs', FAKE_FAIL_ON_PORT('v2', w.canonicalPort));
  const recovered = await w.run();
  assert.equal(recovered.action, 'swap-failed-old-restarted');
  const health = JSON.parse((await getHealth(w.canonicalPort)).body);
  assert.deepEqual(health.args, ['', 'after-empty']);
});

test('missing previous executable spawn falls back to the validated candidate', async (t) => {
  const w = await makeWorld(t, { strategy: 'swap' });
  const oldFile = path.join(w.root, 'old-build');
  fs.writeFileSync(oldFile, `#!/usr/bin/env node\n${FAKE('v1')}`);
  fs.chmodSync(oldFile, 0o755);
  w.proxy.command = [oldFile];
  w.proxy.hashFiles = [oldFile];
  await w.run();

  fs.unlinkSync(oldFile);
  useBuild(w, 'new-build.mjs', FAKE_FAIL_ON_PORT('v2', w.canonicalPort));
  const recovered = await w.run();
  assert.equal(recovered.action, 'swap-failed-new-on-alternate');
  assert.equal(recovered.port, w.altPort);
  assert.match((await getHealth(w.altPort)).body, /v2/);
  assert.equal((await getHealth(w.canonicalPort)).status, 0);
});

test('swap final-start failure falls back to the validated build on alternate', async (t) => {
  const w = await makeWorld(t, { strategy: 'swap' });
  const oldFile = path.join(w.root, 'old-build.mjs');
  fs.copyFileSync(w.scriptPath, oldFile);
  w.proxy.command = [process.execPath, oldFile];
  w.proxy.hashFiles = [oldFile];
  await w.run();

  // The old process has already loaded its original contents, but its
  // immutable command path now represents a previous build that cannot
  // restart on canonical. The validated new build remains healthy on alt.
  fs.writeFileSync(oldFile, FAKE_FAIL_ON_PORT('old-restart-fails', w.canonicalPort));
  useBuild(w, 'new-build.mjs', FAKE_FAIL_ON_PORT('v2', w.canonicalPort));
  const r = await w.run();
  assert.equal(r.action, 'swap-failed-new-on-alternate');
  assert.equal(r.port, w.altPort);
  assert.match((await getHealth(w.altPort)).body, /v2/);
  assert.equal((await getHealth(w.canonicalPort)).status, 0);

  const state = JSON.parse(fs.readFileSync(path.join(w.stateDir, 'fake-proxy.json'), 'utf8'));
  assert.equal(state.current.pid, r.pid);
  assert.equal(state.current.port, w.altPort);
  const endpoint = JSON.parse(fs.readFileSync(path.join(w.endpointDir, 'fake-proxy', 'endpoint.json'), 'utf8'));
  assert.equal(endpoint.port, w.altPort);
  assert.equal(endpoint.pid, r.pid);
});

test('swap failure marks current explicitly when every recovery start fails', async (t) => {
  const w = await makeWorld(t, { strategy: 'swap' });
  const oldFile = path.join(w.root, 'old-build.mjs');
  fs.copyFileSync(w.scriptPath, oldFile);
  w.proxy.command = [process.execPath, oldFile];
  w.proxy.hashFiles = [oldFile];
  await w.run();

  fs.writeFileSync(oldFile, FAKE_FAIL_ON_PORT('old-restart-fails', w.canonicalPort));
  const counterFile = path.join(w.root, 'alternate-start-count');
  useBuild(w, 'new-build.mjs', FAKE_FAIL_ON_RECOVERY('v2', w.canonicalPort, w.altPort, counterFile));
  const result = await w.run();
  assert.equal(result.action, 'swap-failed-unrecovered');
  assert.equal((await getHealth(w.canonicalPort)).status, 0);
  assert.equal((await getHealth(w.altPort)).status, 0);

  const state = JSON.parse(fs.readFileSync(path.join(w.stateDir, 'fake-proxy.json'), 'utf8'));
  assert.equal(state.current.failed, true);
  assert.equal(state.current.port, w.altPort);
  assert.equal(state.lastError.targetPort, w.canonicalPort);
  assert.equal(fs.existsSync(path.join(w.endpointDir, 'fake-proxy', 'endpoint.json')), false);
});

test('interrupted swap failure restarts the desired build on alternate', async (t) => {
  const w = await makeWorld(t, { strategy: 'ab' });
  await w.run();
  useBuild(w, 'new-build.mjs', FAKE_FAIL_ON_PORT('v2', w.canonicalPort));
  const candidate = await w.run();
  assert.equal(candidate.port, w.altPort);
  assert.match((await getHealth(w.altPort)).body, /v2/);

  w.proxy.strategy = 'swap';
  const recovered = await w.run();
  assert.equal(recovered.action, 'swap-failed-kept-on-alternate');
  assert.equal(recovered.port, w.altPort);
  assert.match((await getHealth(w.altPort)).body, /v2/);
  assert.equal((await getHealth(w.canonicalPort)).status, 0);

  const state = JSON.parse(fs.readFileSync(path.join(w.stateDir, 'fake-proxy.json'), 'utf8'));
  assert.equal(state.current.pid, recovered.pid);
  assert.equal(state.current.port, w.altPort);
  assert.equal(state.lastError.targetPort, w.canonicalPort);
  const endpoint = JSON.parse(fs.readFileSync(path.join(w.endpointDir, 'fake-proxy', 'endpoint.json'), 'utf8'));
  assert.equal(endpoint.port, w.altPort);
  assert.equal(endpoint.pid, recovered.pid);
});

test('wedged recorded instance (live PID, 503 health) is reaped and the roll succeeds (#14423)', async (t) => {
  const w = await makeWorld(t);
  // A wedged process: holds the canonical port, answers 503 on /health.
  const wedgedPath = path.join(w.root, 'wedged.mjs');
  fs.writeFileSync(wedgedPath, `
import http from 'node:http';
const port = Number(process.env.FAKE_PROXY_PORT);
http.createServer((req, res) => {
  if (req.url === '/health') { res.writeHead(503, {'content-type':'application/json'}); res.end(JSON.stringify({status:'wedged'})); }
  else { res.writeHead(404); res.end(); }
}).listen(port, '127.0.0.1');
`);
  const wedged = spawn(process.execPath, [wedgedPath], {
    env: { ...process.env, FAKE_PROXY_PORT: String(w.canonicalPort) },
    detached: true,
    stdio: 'ignore',
  });
  wedged.unref();
  track(wedged.pid);
  for (let i = 0; i < 50 && (await getHealth(w.canonicalPort)).status !== 503; i++) {
    await new Promise((r) => setTimeout(r, 100));
  }
  assert.equal((await getHealth(w.canonicalPort)).status, 503, 'wedged stub is serving 503 on the canonical port');
  assert.ok(pidAlive(wedged.pid));
  // Record it as the supervisor's current instance, with a stale hash.
  fs.mkdirSync(w.stateDir, { recursive: true });
  fs.writeFileSync(path.join(w.stateDir, 'fake-proxy.json'), JSON.stringify({
    current: { port: w.canonicalPort, hash: 'wedged-stale-hash', pid: wedged.pid, startedAt: new Date().toISOString() },
  }));

  const r = await w.run();
  // Oracle: the wedged pid is gone and state.current.pid is the new pid.
  assert.equal(pidAlive(wedged.pid), false, 'oracle: wedged pid is gone after reconcile');
  assert.ok(['started', 'rolled'].includes(r.action), `roll succeeds instead of roll-failed-old-kept, got ${r.action}`);
  assert.notEqual(r.pid, wedged.pid);
  const state = JSON.parse(fs.readFileSync(path.join(w.stateDir, 'fake-proxy.json'), 'utf8'));
  assert.equal(state.current.pid, r.pid, 'oracle: state.current.pid is the new pid');
  assert.equal(state.current.port, w.canonicalPort);
  assert.ok(pidAlive(state.current.pid));
  assert.equal((await getHealth(w.canonicalPort)).status, 200, 'replacement serves healthy on the canonical port');
  assert.match((await getHealth(w.canonicalPort)).body, /v1/);
});

test('broken new build keeps the old instance serving', async (t) => {
  const w = await makeWorld(t);
  const r1 = await w.run();
  fs.writeFileSync(w.scriptPath, 'process.exit(3);\n');
  const r2 = await w.run();
  assert.equal(r2.action, 'roll-failed-old-kept');
  assert.ok(pidAlive(r1.pid), 'old instance untouched');
  assert.match((await getHealth(w.canonicalPort)).body, /v1/);
});

test('foreign healthy instance is adopted, not duplicated', async (t) => {
  const w = await makeWorld(t);
  // Simulate a systemd-started instance: spawn the fake directly and
  // publish a fleet-shaped endpoint.json, like the real proxies do.
  const child = spawn(process.execPath, [w.scriptPath], {
    env: { ...process.env, FAKE_PROXY_PORT: String(w.canonicalPort) },
    detached: true,
    stdio: 'ignore',
  });
  child.unref();
  track(child.pid);
  const epDir = path.join(w.endpointDir, 'fake-proxy');
  fs.mkdirSync(epDir, { recursive: true });
  fs.writeFileSync(path.join(epDir, 'endpoint.json'), JSON.stringify({ host: '127.0.0.1', port: w.canonicalPort, pid: child.pid, url: `http://127.0.0.1:${w.canonicalPort}` }));
  for (let i = 0; i < 50 && (await getHealth(w.canonicalPort)).status !== 200; i++) {
    await new Promise((r) => setTimeout(r, 100));
  }
  const r = await w.run();
  assert.equal(r.action, 'adopt');
  assert.equal(r.pid, child.pid);
  const r2 = await w.run();
  assert.equal(r2.action, 'noop');
  assert.equal(r2.pid, child.pid);
});

test('module under test is the worktree copy', () => {
  assert.ok(fs.existsSync(path.join(here, 'proxy-supervise.mjs')));
});

test('CLI: rejects unknown arguments before proxy side effects', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'proxy-supervise-argv-'));
  try {
    const stateDir = path.join(root, 'state');
    const endpointDir = path.join(root, 'endpoints');
    const marker = path.join(root, 'spawned');
    const scriptPath = path.join(root, 'fake-proxy.mjs');
    const configPath = path.join(root, 'config.json');
    fs.writeFileSync(scriptPath, `import fs from 'node:fs'; fs.writeFileSync(${JSON.stringify(marker)}, 'spawned');`);
    fs.writeFileSync(configPath, JSON.stringify({
      stateDir,
      endpointDir,
      drainSeconds: 1,
      healthTimeoutSeconds: 1,
      proxies: [{
        name: 'fake-proxy',
        canonicalPort: 43991,
        command: [process.execPath, scriptPath],
        portEnv: 'FAKE_PROXY_PORT',
        hashFiles: [scriptPath],
      }],
    }));

    const script = path.join(here, 'proxy-supervise.mjs');
    for (const [args, named] of [
      [['--config', configPath, '--dry-rnu'], '--dry-rnu'],
      [['--config', configPath, '--bogus-flag'], '--bogus-flag'],
      [['--config', configPath, '--statuz'], '--statuz'],
      [['--config', configPath, '--only'], '--only'],
      [['--config', configPath, '--only', '--status'], '--only'],
      [['--config'], '--config'],
      [['--config', '--status'], '--config'],
    ]) {
      const result = spawnSync(process.execPath, [script, ...args], { encoding: 'utf8', timeout: 5000 });
      assert.equal(result.status, 2, `${args}: ${result.stdout}\n${result.stderr}`);
      assert.ok(result.stderr.includes(named), `${args}: stderr must name ${named}: ${result.stderr}`);
      assert.equal(fs.existsSync(marker), false, 'invalid argv must not spawn the configured proxy');
      assert.equal(fs.existsSync(stateDir), false, 'invalid argv must not create state or a lock');
      assert.equal(fs.existsSync(endpointDir), false, 'invalid argv must not create endpoint state');
    }

    const unknownBeforeRead = spawnSync(process.execPath, [
      script, '--config', path.join(root, 'missing.json'), '--statuz',
    ], { encoding: 'utf8', timeout: 5000 });
    assert.equal(unknownBeforeRead.status, 2, `${unknownBeforeRead.stdout}\n${unknownBeforeRead.stderr}`);
    assert.match(unknownBeforeRead.stderr, /--statuz/);
    assert.doesNotMatch(unknownBeforeRead.stderr, /ENOENT/);

    const dryRun = spawnSync(process.execPath, [
      script, '--config', configPath, '--only', 'fake-proxy', '--dry-run',
    ], { encoding: 'utf8', timeout: 5000 });
    assert.equal(dryRun.status, 0, `${dryRun.stdout}\n${dryRun.stderr}`);
    assert.match(dryRun.stdout, /"action":"would-start"/);
    assert.equal(fs.existsSync(marker), false, 'a valid dry run must not spawn the configured proxy');
    assert.equal(fs.existsSync(stateDir), false, 'a valid dry run must not create state or a lock');
    assert.equal(fs.existsSync(endpointDir), false, 'a valid dry run must not create endpoint state');

    const bare = spawnSync(process.execPath, [script], { encoding: 'utf8', timeout: 5000 });
    assert.equal(bare.status, 2, `${bare.stdout}\n${bare.stderr}`);
    assert.match(bare.stderr, /missing required --config/);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test('CLI entry point still runs when invoked through a symlinked path (#2083)', async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'proxy-supervise-symlink-'));
  try {
    const link = path.join(root, 'proxy-supervise-link.mjs');
    fs.symlinkSync(path.join(here, 'proxy-supervise.mjs'), link);
    const cfgFile = path.join(root, 'config.json');
    fs.writeFileSync(
      cfgFile,
      JSON.stringify({
        stateDir: path.join(root, 'state'),
        endpointDir: path.join(root, 'endpoints'),
        proxies: [
          { name: 'ghost-proxy', canonicalPort: 19999, portEnv: 'GHOST_PROXY_PORT', command: ['/bin/true'], hashFiles: [] },
        ],
      }),
    );
    const out = await new Promise((resolve, reject) => {
      const child = spawn(process.execPath, [link, '--config', cfgFile, '--only', 'ghost-proxy', '--status']);
      let buf = '';
      child.stdout.on('data', (d) => (buf += d));
      child.on('error', reject);
      child.on('close', () => resolve(buf));
    });
    // With the old string-compare guard, main() never ran through a
    // symlink and this printed nothing at all.
    assert.match(out, /"name":"ghost-proxy"/);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});
