import crypto from 'node:crypto';
import fs from 'node:fs';
import {
  requireAppTarget,
  requireWasmTarget,
} from '../../lib/targets.mjs';

export const suiteMeta = {
  name: 'games',
  description: 'Tier 1 & Tier 2 E2E tests for Games & Interactive Simulations (Features #1-#13, Edge Case #15, Roc UTF-8 stress)',
};

// ---------------------------------------------------------------------------
// Shared Suite Helpers
// ---------------------------------------------------------------------------
function canonicalJson(obj) {
  if (obj === null || typeof obj !== 'object') return JSON.stringify(obj);
  if (Array.isArray(obj)) return '[' + obj.map(canonicalJson).join(',') + ']';
  const keys = Object.keys(obj).sort();
  return '{' + keys.map((k) => JSON.stringify(k) + ':' + canonicalJson(obj[k])).join(',') + '}';
}

function makeEd25519Identity() {
  const { publicKey, privateKey } = crypto.generateKeyPairSync('ed25519');
  const pubkey = publicKey.export({ type: 'spki', format: 'pem' }).toString();
  const sign = (payloadObj) => crypto.sign(null, Buffer.from(canonicalJson(payloadObj), 'utf8'), privateKey).toString('base64');
  return { pubkey, sign };
}

function requireAppsHttp(ctx) {
  const url = ctx.endpoints?.appsHttp ?? ctx.endpoints?.http;
  if (!url) {
    ctx.assert.missingArtifact('appsHttp endpoint', 'ctx.endpoints.appsHttp');
  }
  return url;
}

function requireStdioCommand(ctx, appId, cmdKey) {
  const fromMap = ctx.targets?.stdioCommands?.[cmdKey];
  if (fromMap && typeof fromMap.command === 'string') return fromMap;
  const app = ctx.targets?.apps?.[appId];
  if (app?.stdioBin && fs.existsSync(app.stdioBin)) {
    return { command: app.stdioBin, args: [], cwd: app.dir };
  }
  ctx.assert.missingArtifact(`stdio command ${cmdKey}`, `targets.stdioCommands.${cmdKey} or pkgs/id/apps/${appId}/stdio/${appId}-stdio`);
}

function assertValidAppToml(ctx, appId, { expectLineMode = null } = {}) {
  const app = requireAppTarget(ctx, appId);
  if (!app.appToml) {
    ctx.assert.missingArtifact(`${appId} app.toml`, `pkgs/id/apps/${appId}/app.toml`);
  }
  ctx.assert.assertFileExists(app.appToml, `${appId} app.toml`);
  const parsed = ctx.probes.rust.parseAppToml(fs.readFileSync(app.appToml, 'utf8'));
  ctx.assert.assert(parsed.app && typeof parsed.app.id === 'string', `${appId} app.toml missing [app].id`);
  ctx.assert.assert(parsed.platforms && Array.isArray(parsed.platforms.supported), `${appId} app.toml missing [platforms].supported`);
  if (expectLineMode !== null) {
    ctx.assert.assertEqual(parsed.platforms.line_mode, expectLineMode, `${appId} [platforms].line_mode`);
  }
  return { app, toml: parsed };
}

async function openAndValidateWebWasm(ctx, appId, seed = 42n) {
  const wasmPath = requireWasmTarget(ctx, appId, 'web');
  const val = await ctx.probes.wasm.validateWasm(wasmPath, { prefix: 'web' });
  ctx.assert.assert(val.ok, `${appId} WASM validation failed: ${JSON.stringify(val.errors)}`);
  const zi = await ctx.probes.wasm.checkZeroImports(wasmPath);
  ctx.assert.assert(zi.ok, `${appId} WASM must have zero imports: ${JSON.stringify(zi)}`);
  const exp = await ctx.probes.wasm.inspectExports(wasmPath, { prefix: 'web', requireDiagnostics: true });
  ctx.assert.assert(exp.ok && exp.hasAllWebAbiV1, `${appId} WASM missing required web_* ABI v1 exports: ${JSON.stringify(exp.missing)}`);
  const session = await ctx.probes.wasm.WasmAppSession.open(wasmPath, { prefix: 'web', seed });
  ctx.assert.assertEqual(session.abiVersion(), 1, `${appId} web_abi_version()`);
  return { wasmPath, session };
}

function assertScreenViewValid(ctx, session, appId, { expectedWidth = null, expectedHeight = null } = {}) {
  const rawView = session.view();
  ctx.assert.assertZeroEscBytes(rawView, `${appId} web_view`);
  const parsed = ctx.probes.wasm.parseView(rawView);
  ctx.assert.assertEqual(parsed.kind, 'screen', `${appId} view should be Screen JSON v1`);
  const sv = ctx.probes.wasm.validateScreenJsonV1(parsed.doc, { strictLengthKey: true });
  ctx.assert.assert(sv.ok, `${appId} Screen JSON v1 invalid: ${JSON.stringify(sv.errors)}`);
  ctx.assert.assertEqual(sv.legacyLenOnlySpans, 0, `${appId} Screen JSON v1 must use "length" not "len"`);
  if (expectedWidth !== null) ctx.assert.assertEqual(parsed.doc.width, expectedWidth, `${appId} screen width`);
  if (expectedHeight !== null) ctx.assert.assertEqual(parsed.doc.height, expectedHeight, `${appId} screen height`);
  const layoutRaw = session.layout(80, 24);
  ctx.assert.assertZeroEscBytes(layoutRaw, `${appId} web_layout`);
  return parsed.doc;
}

async function assertRoundTripAndMalformedTotal(ctx, session, appId) {
  const rt = await session.verifySnapshotRoundTrip();
  ctx.assert.assert(rt.ok, `${appId} snapshot/restore round-trip failed: ${JSON.stringify(rt.errors)}`);
  const fresh = await ctx.probes.wasm.WasmAppSession.open(session.bytes, { prefix: session.prefix, seed: 1n });
  const mr = fresh.verifyMalformedRestoreTotal();
  ctx.assert.assert(mr.ok, `${appId} malformed restore must be total without trapping: ${JSON.stringify(mr)}`);
}

// ---------------------------------------------------------------------------
// 16 Tests (8 Tier 1 + 8 Tier 2)
// ---------------------------------------------------------------------------
export function getTests() {
  return [
    // 1. Chess T1 (#1)
    {
      id: 'games.t1.chess_wasm_stdio_app_result',
      tier: 1,
      suite: 'games',
      features: [1],
      edgeCases: [],
      title: 'Chess: zero-import WASM ABI v1, players/moves/checkmate, app_result, snapshot & line-stdio',
      tags: ['games', 'chess', 'wasm', 'stdio', 'app-result'],
      async run(ctx) {
        assertValidAppToml(ctx, 'chess', { expectLineMode: true });
        const { session } = await openAndValidateWebWasm(ctx, 'chess', 101n);

        const wants = session.wants();
        ctx.assert.assertIncludes(wants.subscribe ?? [], 'players', 'chess wants must subscribe to players');

        session.sendHostEvent({ cap: 'players', event: 'joined', participant: { id: 1, name: 'Alice' } });
        session.sendHostEvent({ cap: 'players', event: 'joined', participant: { id: 2, name: 'Bob' } });

        // Fool's mate sequence: f2f3, e7e5, g2g4, d8h4
        session.update(1, 'f2f3');
        session.update(2, 'e7e5');
        await assertRoundTripAndMalformedTotal(ctx, session, 'chess');
        session.update(1, 'g2g4');
        session.update(2, 'd8h4');

        const rec = session.records();
        ctx.assert.assertEqual(rec.plies, 4, 'chess plies after 4 legal moves');
        ctx.assert.assertEqual(rec.board.length, 64, 'chess board must be 64 bytes');
        ctx.assert.assertEqual(rec.white_player, 'Alice', 'white player seated');
        ctx.assert.assertEqual(rec.black_player, 'Bob', 'black player seated');
        ctx.assert.assertEqual(rec.phase, 'checkmate', 'Fool mate reaches checkmate');
        ctx.assert.assert(rec.app_result && rec.app_result.app_id === 'chess', 'chess must emit app_result');
        ctx.assert.assertEqual(rec.app_result.result_kind, 'match', 'chess app_result.result_kind');
        ctx.assert.assertEqual(rec.app_result.outcome, 'black_wins', 'chess app_result.outcome');
        assertScreenViewValid(ctx, session, 'chess');

        // Line-stdio verification (zero ESC bytes)
        const cmd = requireStdioCommand(ctx, 'chess', 'apps_chess');
        const res = await ctx.probes.stdio.runStdioSession({
          command: cmd.command,
          args: cmd.args,
          cwd: cmd.cwd,
          lines: ['e2e4', 'e7e5', 'quit'],
          timeoutMs: 8000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(res, { expectExitCode: 0, minLines: 2, label: 'chess stdio' });
        ctx.assert.assertIncludes(res.stdoutText, 'e2e4', 'chess stdio echoes accepted move');
      },
    },

    // 2. Checkers T1 (#2)
    {
      id: 'games.t1.checkers_wasm_stdio_captures_kinging',
      tier: 1,
      suite: 'games',
      features: [2],
      edgeCases: [],
      title: 'Checkers: zero-import WASM, forced captures, crowning king, app_result & line-stdio',
      tags: ['games', 'checkers', 'wasm', 'stdio', 'app-result'],
      async run(ctx) {
        assertValidAppToml(ctx, 'checkers', { expectLineMode: true });
        const { session } = await openAndValidateWebWasm(ctx, 'checkers', 202n);

        const wants = session.wants();
        ctx.assert.assertIncludes(wants.subscribe ?? [], 'players', 'checkers wants must subscribe to players');
        session.sendHostEvent({ cap: 'players', event: 'joined', participant: { id: 1, name: 'RedPlayer' } });
        session.sendHostEvent({ cap: 'players', event: 'joined', participant: { id: 2, name: 'BlackPlayer' } });

        // Legal opening + forced capture: Red a3b4, Black d6c5, Red b4d6 (captures c5)
        session.update(1, 'a3b4');
        session.update(2, 'd6c5');
        session.update(1, 'b4d6');

        let rec = session.records();
        ctx.assert.assertEqual(rec.plies, 3, 'checkers plies after capture');
        ctx.assert.assertEqual(rec.board.length, 64, 'checkers 64-byte board');
        ctx.assert.assertEqual(rec.black, 11, 'black piece count drops to 11 after capture');
        ctx.assert.assertEqual(rec.red_player, 'RedPlayer', 'red seat name');
        await assertRoundTripAndMalformedTotal(ctx, session, 'checkers');

        // Crowning check: Red man on a7 (row 1, col 0) steps to b8 (row 0, col 1) -> crowned 'O'
        const kingSetup = '........' + 'o.......' + '........' + '........' + '........' + '........' + '........' + '........';
        session.update(1, JSON.stringify({ kind: 'SetBoard', board: kingSetup, turn: 0 }));
        session.update(1, 'a7b8');
        rec = session.records();
        ctx.assert.assertEqual(rec.board[1], 'O', 'red man reaching rank 8 crowns to O king');
        ctx.assert.assert(rec.app_result && rec.app_result.result_kind === 'match', 'checkers emits match app_result');
        assertScreenViewValid(ctx, session, 'checkers');

        // Line-stdio verification
        const cmd = requireStdioCommand(ctx, 'checkers', 'apps_checkers');
        const res = await ctx.probes.stdio.runStdioSession({
          command: cmd.command,
          args: cmd.args,
          cwd: cmd.cwd,
          lines: ['a3b4', 'quit'],
          timeoutMs: 8000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(res, { expectExitCode: 0, minLines: 1, label: 'checkers stdio' });
        ctx.assert.assertIncludes(res.stdoutText, 'a3b4', 'checkers stdio acknowledges move');
      },
    },

    // 3. Space Invaders T1 (#3)
    {
      id: 'games.t1.space_invaders_wasm_tick_formation',
      tier: 1,
      suite: 'games',
      features: [3],
      edgeCases: [],
      title: 'Space Invaders: 40x22 Screen JSON v1, time.tick:1000 smoke oracle & snapshot round-trip',
      tags: ['games', 'space-invaders', 'wasm', 'app-result'],
      async run(ctx) {
        assertValidAppToml(ctx, 'space-invaders', { expectLineMode: false });
        const { session } = await openAndValidateWebWasm(ctx, 'space-invaders', 1n);

        const wants = session.wants();
        ctx.assert.assertIncludes(wants.subscribe ?? [], 'time.tick:1000', 'space-invaders wants time.tick:1000');

        // Exact smoke oracle: "d", " ", 5 time.tick:1000 ticks -> score=10, aliens_left=31, ticks=5
        session.update(1, 'd');
        session.update(1, ' ');
        for (let i = 1; i <= 5; i++) {
          session.sendHostEvent({ cap: 'time.tick', now: i * 1000, interval: 1000 });
        }

        const rec = session.records();
        ctx.assert.assertEqual(rec.score, 10, 'score after hitting 1 alien');
        ctx.assert.assertEqual(rec.aliens_left, 31, 'aliens_left after 1 hit');
        ctx.assert.assertEqual(rec.ticks, 5, 'ticks elapsed');
        ctx.assert.assertEqual(rec.phase, 'playing', 'still playing');
        ctx.assert.assertEqual(rec.lives, 3, 'lives untouched');
        ctx.assert.assertEqual(rec.wave, 1, 'wave 1');
        ctx.assert.assert(rec.app_result && ['score', 'completion'].includes(rec.app_result.result_kind), 'space-invaders app_result');
        assertScreenViewValid(ctx, session, 'space-invaders', { expectedWidth: 40, expectedHeight: 22 });
        await assertRoundTripAndMalformedTotal(ctx, session, 'space-invaders');
      },
    },

    // 4. Tic-Tac-Toe T1 (#4)
    {
      id: 'games.t1.tic_tac_toe_wasm_stdio_replay',
      tier: 1,
      suite: 'games',
      features: [4],
      edgeCases: [],
      title: 'Tic-Tac-Toe: WASM smoke oracle 0-3-1-4-2 win, reset, snapshot & line-stdio',
      tags: ['games', 'tic-tac-toe', 'wasm', 'stdio', 'app-result'],
      async run(ctx) {
        assertValidAppToml(ctx, 'tic-tac-toe', { expectLineMode: true });
        const { session } = await openAndValidateWebWasm(ctx, 'tic-tac-toe', 0n);

        for (const move of ['0', '3', '1', '4', '2']) {
          session.update(1, move);
        }
        let rec = session.records();
        ctx.assert.assertEqual(rec.winner, 'X', 'X wins top row');
        ctx.assert.assertEqual(rec.plays, 5, '5 plies played');
        ctx.assert.assertEqual(rec.board, 'XXXOO----', 'exact board string');
        ctx.assert.assert(rec.app_result && rec.app_result.result_kind === 'match', 'tic-tac-toe app_result match');
        ctx.assert.assertEqual(rec.app_result.outcome, 'X', 'app_result outcome X');

        // Post-win move ignored
        session.update(1, '5');
        ctx.assert.assertEqual(session.records().plays, 5, 'post-win move must be ignored');
        ctx.assert.assertZeroEscBytes(session.view(), 'tic-tac-toe view');
        await assertRoundTripAndMalformedTotal(ctx, session, 'tic-tac-toe');

        // Reset
        session.update(1, 'reset');
        rec = session.records();
        ctx.assert.assertEqual(rec.board, '---------', 'reset clears board');
        ctx.assert.assertEqual(rec.plays, 0, 'reset clears plays');
        ctx.assert.assertEqual(rec.winner, '', 'reset clears winner');

        // Line-stdio replay
        const cmd = requireStdioCommand(ctx, 'tic-tac-toe', 'apps_tic_tac_toe');
        const res = await ctx.probes.stdio.runStdioSession({
          command: cmd.command,
          args: cmd.args,
          cwd: cmd.cwd,
          lines: ['0', '3', '1', '4', '2', 'quit'],
          timeoutMs: 8000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(res, { expectExitCode: 0, minLines: 5, label: 'tic-tac-toe stdio' });
        ctx.assert.assertIncludes(res.stdoutText, 'winner=X', 'tic-tac-toe stdio reports winner=X');
      },
    },

    // 5. Asteroids & Pacifism T1 (#5, #6, Edge Case #15)
    {
      id: 'games.t1.asteroids_and_pacifism_fixed_point_core',
      tier: 1,
      suite: 'games',
      features: [5, 6],
      edgeCases: ['#15'],
      title: 'Asteroids & Pacifism: fixed-point integer physics, wrap/split, gate detonation & Shepard mode',
      tags: ['games', 'asteroids', 'pacifism', 'wasm', 'fixed-point'],
      async run(ctx) {
        // --- Asteroids (#5) ---
        assertValidAppToml(ctx, 'asteroids');
        const { session: ast } = await openAndValidateWebWasm(ctx, 'asteroids', 777n);
        ctx.assert.assert(
          (ast.wants().subscribe ?? []).some((s) => String(s).startsWith('time.tick')),
          'asteroids must subscribe to time.tick',
        );
        // Anchor a stationary target directly ahead. At speed 145, the
        // projectile travels from 2050 to 2195 on the first tick and
        // contacts the large rock on the second. Repeat after cooldown
        // to split the trailing fragment, then fire away from the debris.
        const setup = JSON.parse(ast.snapshot());
        setup.asteroids = [[2440, 1000, 0, 0, 3]];
        ast.restore(JSON.stringify(setup));
        ast.update(1, ' ');
        for (let i = 1; i <= 25; i++) {
          ast.sendHostEvent({ cap: 'time.tick', now: i * 33, interval: 33 });
          if (i === 6) ast.update(1, ' ');
          if (i === 12) {
            for (let j = 0; j < 4; j++) ast.update(1, 'd');
            ast.update(1, ' ');
            ast.update(1, 'w');
          }
        }
        const astRec = ast.records();
        ctx.assert.assert(astRec.score > 0, 'asteroids score increases on splits');
        ctx.assert.assert(astRec.medium_count > 0 && astRec.small_count > 0, 'asteroids splits large->medium->small');
        ctx.assert.assert(astRec.ship_x >= 0 && astRec.ship_x < astRec.arena_w, 'asteroids toroidal X wrap');
        ctx.assert.assert(astRec.ship_y >= 0 && astRec.ship_y < astRec.arena_h, 'asteroids toroidal Y wrap');
        ctx.assert.assert(Number.isSafeInteger(astRec.ship_x) && Number.isSafeInteger(astRec.ship_vx), 'asteroids fixed-point integers');
        ctx.assert.assert(astRec.app_result && astRec.app_result.app_id === 'asteroids', 'asteroids emits app_result');
        assertScreenViewValid(ctx, ast, 'asteroids');
        await assertRoundTripAndMalformedTotal(ctx, ast, 'asteroids');

        // --- Pacifism / Shepard (#6) ---
        assertValidAppToml(ctx, 'pacifism');
        const { session: pac } = await openAndValidateWebWasm(ctx, 'pacifism', 888n);
        ctx.assert.assert(
          (pac.wants().subscribe ?? []).some((s) => String(s).startsWith('time.tick')),
          'pacifism must subscribe to time.tick',
        );
        // Move straight right from (1000,1000) into gate center (1500,1000)
        for (let i = 0; i < 5; i++) pac.update(1, 'd');
        pac.sendHostEvent({ cap: 'time.tick', now: 100, interval: 100 });
        let pacRec = pac.records();
        ctx.assert.assert(pacRec.kills >= 1, 'passing through pacifism gate detonates nearby chasers');
        ctx.assert.assert(pacRec.multiplier > 1, 'gate detonation builds multiplier');
        ctx.assert.assert(pacRec.score > 0, 'gate detonation scores points');
        ctx.assert.assertEqual(pacRec.phase, 'playing', 'passing gate center survives');
        // Toggle Shepard mode
        pac.update(1, 'shepard');
        pacRec = pac.records();
        ctx.assert.assertEqual(pacRec.mode, 'shepard', 'shepard mode toggle works');
        ctx.assert.assert(Number.isSafeInteger(pacRec.px) && Number.isSafeInteger(pacRec.py), 'pacifism fixed-point integers');
        ctx.assert.assert(pacRec.app_result && pacRec.app_result.app_id === 'pacifism', 'pacifism emits app_result');
        assertScreenViewValid(ctx, pac, 'pacifism');
        await assertRoundTripAndMalformedTotal(ctx, pac, 'pacifism');
      },
    },

    // 6. Burrow & Colony T1 (#7, #8)
    {
      id: 'games.t1.burrow_and_colony_core_loops',
      tier: 1,
      suite: 'games',
      features: [7, 8],
      edgeCases: [],
      title: 'Burrow & Colony: detour-to-exit dig/escape & two-deliveries mine/deposit/idempotency',
      tags: ['games', 'burrow', 'colony', 'wasm'],
      async run(ctx) {
        // --- Burrow (#7) ---
        assertValidAppToml(ctx, 'burrow');
        const { session: bur } = await openAndValidateWebWasm(ctx, 'burrow', 1n);
        // Start [0,1]; dig E->[1,1], dig E->[2,1], dig S->[2,2], dig E->[3,2] (exit with >=3 clears!)
        bur.update(1, JSON.stringify({ kind: 'Dig', direction: 'E', event: 'd1' }));
        ctx.assert.assertEqual(bur.records().outcome, 'cleared', 'burrow dig 1 cleared');
        bur.update(1, JSON.stringify({ kind: 'Dig', direction: 'E', event: 'd2' }));
        bur.update(1, JSON.stringify({ kind: 'Dig', direction: 'S', event: 'd3' }));
        await assertRoundTripAndMalformedTotal(ctx, bur, 'burrow');
        bur.update(1, JSON.stringify({ kind: 'Dig', direction: 'E', event: 'd4' }));
        const burRec = bur.records();
        ctx.assert.assert(burRec.cleared_count >= 3, 'burrow cleared_count >= 3');
        ctx.assert.assertEqual(burRec.phase, 'escaped', 'burrow phase escaped');
        ctx.assert.assertEqual(burRec.outcome, 'escaped', 'burrow outcome escaped');
        ctx.assert.assertEqual(burRec.app_result.result_kind, 'completion', 'burrow completion app_result');
        assertScreenViewValid(ctx, bur, 'burrow');

        // --- Colony (#8) ---
        assertValidAppToml(ctx, 'colony');
        const { session: col } = await openAndValidateWebWasm(ctx, 'colony', 1n);
        // Start worker [1,1], stockpile [0,1], ore at [2,1] & [3,1]
        col.update(1, JSON.stringify({ kind: 'Mine', direction: 'E', event: 'm1' }));
        ctx.assert.assertEqual(col.records().outcome, 'extracted', 'colony mine 1 extracted');
        ctx.assert.assertEqual(col.records().pack_ore, 1, 'pack_ore = 1');
        // Idempotent redelivery of m1
        col.update(1, JSON.stringify({ kind: 'Mine', direction: 'E', event: 'm1' }));
        ctx.assert.assertEqual(col.records().outcome, 'already-folded', 'colony duplicate event already-folded');
        col.update(1, JSON.stringify({ kind: 'Walk', direction: 'W', event: 'w1' }));
        ctx.assert.assertEqual(col.records().outcome, 'moved', 'colony walk to stockpile');
        col.update(1, JSON.stringify({ kind: 'Deposit', event: 'dep1' }));
        ctx.assert.assertEqual(col.records().outcome, 'stored', 'colony deposit 1 stored');
        ctx.assert.assertEqual(col.records().stored_ore, 1, 'stored_ore = 1');
        await assertRoundTripAndMalformedTotal(ctx, col, 'colony');
        // Second delivery: walk E->[1,1], walk E->[2,1], mine E ([3,1]), walk W->[1,1], walk W->[0,1], deposit
        col.update(1, JSON.stringify({ kind: 'Walk', direction: 'E', event: 'w2' }));
        col.update(1, JSON.stringify({ kind: 'Walk', direction: 'E', event: 'w3' }));
        col.update(1, JSON.stringify({ kind: 'Mine', direction: 'E', event: 'm2' }));
        ctx.assert.assertEqual(col.records().outcome, 'extracted', 'colony mine 2 extracted');
        col.update(1, JSON.stringify({ kind: 'Walk', direction: 'W', event: 'w4' }));
        col.update(1, JSON.stringify({ kind: 'Walk', direction: 'W', event: 'w5' }));
        col.update(1, JSON.stringify({ kind: 'Deposit', event: 'dep2' }));
        const colRec = col.records();
        ctx.assert.assertEqual(colRec.outcome, 'supply-goal-met', 'colony supply-goal-met');
        ctx.assert.assertEqual(colRec.stored_ore, 2, 'stored_ore = 2');
        ctx.assert.assertEqual(colRec.phase, 'supplied', 'colony phase supplied');
        // Deposit after supplied -> already-supplied
        col.update(1, JSON.stringify({ kind: 'Deposit', event: 'dep3' }));
        ctx.assert.assertEqual(col.records().outcome, 'already-supplied', 'post-goal deposit -> already-supplied');
        assertScreenViewValid(ctx, col, 'colony');
      },
    },

    // 7. Orbit, Cells & Territory T1 (#9, #10, #11)
    {
      id: 'games.t1.orbit_cells_territory_simulation',
      tier: 1,
      suite: 'games',
      features: [9, 10, 11],
      edgeCases: [],
      title: 'Orbit, Cells (Conway B3/S23 Glider Gen 0->4) & Territory 16x8 adjacent claims',
      tags: ['games', 'orbit', 'cells', 'territory', 'wasm'],
      async run(ctx) {
        // --- Orbit (#9) ---
        assertValidAppToml(ctx, 'orbit');
        const { session: orb } = await openAndValidateWebWasm(ctx, 'orbit', 1n);
        orb.update(1, JSON.stringify({ kind: 'QueueControls', id: 'q1', for_tick: 1, steer: 1, fire: true }));
        ctx.assert.assertEqual(orb.records().outcome, 'queued', 'orbit queued');
        const beforeRender = orb.records();
        orb.update(1, JSON.stringify({ kind: 'RenderFrames', count: 120 }));
        const afterRender = orb.records();
        ctx.assert.assertEqual(afterRender.outcome, 'presentation-only', 'RenderFrames presentation-only');
        ctx.assert.assertEqual(afterRender.tick, beforeRender.tick, 'RenderFrames mutates zero tick');
        ctx.assert.assertEqual(afterRender.score, beforeRender.score, 'RenderFrames mutates zero score');
        orb.update(1, JSON.stringify({ kind: 'Tick', number: 1, event: 't1' }));
        const orbRec = orb.records();
        ctx.assert.assertEqual(orbRec.tick, 1, 'orbit tick advanced');
        ctx.assert.assertEqual(orbRec.score, 10, 'orbit hit target +10');
        ctx.assert.assertEqual(orbRec.outcome, 'hit-T-and-clear', 'orbit hit-T-and-clear');
        ctx.assert.assertEqual(orbRec.phase, 'wave-clear', 'orbit wave-clear');
        assertScreenViewValid(ctx, orb, 'orbit');
        await assertRoundTripAndMalformedTotal(ctx, orb, 'orbit');

        // --- Cells (#10): Exact B3/S23 Moore-8 dead-exterior glider Gen 0 -> Gen 4 oracle ---
        assertValidAppToml(ctx, 'cells');
        const { session: cel } = await openAndValidateWebWasm(ctx, 'cells', 1n);
        const expectedGens = [
          [[1, 0], [2, 1], [0, 2], [1, 2], [2, 2]], // Gen 0
          [[0, 1], [2, 1], [1, 2], [2, 2], [1, 3]], // Gen 1
          [[2, 1], [0, 2], [2, 2], [1, 3], [2, 3]], // Gen 2
          [[1, 1], [2, 2], [3, 2], [1, 3], [2, 3]], // Gen 3
          [[2, 1], [3, 2], [1, 3], [2, 3], [3, 3]], // Gen 4 (+1 E, +1 S translated!)
        ];
        ctx.assert.assertDeepEqual(cel.records().live, expectedGens[0], 'Cells Gen 0 glider');
        cel.update(1, JSON.stringify({ kind: 'Step', event: 's1' }));
        ctx.assert.assertDeepEqual(cel.records().live, expectedGens[1], 'Cells Gen 1 glider');
        cel.update(1, JSON.stringify({ kind: 'Step', event: 's2' }));
        ctx.assert.assertDeepEqual(cel.records().live, expectedGens[2], 'Cells Gen 2 glider');
        // Checkpoint and reopen at Gen 2
        await assertRoundTripAndMalformedTotal(ctx, cel, 'cells');
        cel.update(1, JSON.stringify({ kind: 'Step', event: 's3' }));
        ctx.assert.assertDeepEqual(cel.records().live, expectedGens[3], 'Cells Gen 3 glider');
        cel.update(1, JSON.stringify({ kind: 'Step', event: 's4' }));
        ctx.assert.assertDeepEqual(cel.records().live, expectedGens[4], 'Cells Gen 4 glider');
        ctx.assert.assertEqual(cel.records().generation, 4, 'Cells generation 4');
        assertScreenViewValid(ctx, cel, 'cells');

        // --- Territory (#11) ---
        assertValidAppToml(ctx, 'territory');
        const { session: ter } = await openAndValidateWebWasm(ctx, 'territory', 1n);
        ctx.assert.assertIncludes(ter.wants().subscribe ?? [], 'players', 'territory wants players');
        ter.sendHostEvent({ cap: 'players', event: 'joined', participant: { id: 1, name: 'Alice' } });
        ter.update(1, JSON.stringify({ kind: 'Claim', x: 3, y: 2 }));
        ctx.assert.assertEqual(ter.records().outcome, 'claimed', 'first claim anywhere succeeds');
        ter.update(1, JSON.stringify({ kind: 'Claim', x: 4, y: 2 }));
        const terRec = ter.records();
        ctx.assert.assertEqual(terRec.outcome, 'claimed', '4-adjacent claim succeeds');
        ctx.assert.assertEqual(terRec.width, 16, 'territory width 16');
        ctx.assert.assertEqual(terRec.height, 8, 'territory height 8');
        ctx.assert.assertEqual(terRec.seats[0].mark, 'A', 'first seat mark A');
        ctx.assert.assertEqual(terRec.seats[0].cells, 2, 'seat A owns 2 cells');
        assertScreenViewValid(ctx, ter, 'territory');
        await assertRoundTripAndMalformedTotal(ctx, ter, 'territory');
      },
    },

    // 8. CHIP-8 VM & Playable Board Posts T1 (#12, #13)
    {
      id: 'games.t1.chip8_vm_and_playable_board_posts',
      tier: 1,
      suite: 'games',
      features: [12, 13],
      edgeCases: [],
      title: 'CHIP-8 64x32 pixel VM opcodes & Playable Board Posts signed turn/fork/savepoint/handoff',
      tags: ['games', 'chip8', 'board-posts', 'wasm', 'http', 'crypto'],
      async run(ctx) {
        // --- CHIP-8 (#12) ---
        assertValidAppToml(ctx, 'chip8', { expectLineMode: true });
        const { session: c8 } = await openAndValidateWebWasm(ctx, 'chip8', 1n);
        // ROM at 0x200:
        // 0x200: 00E0 (CLS)
        // 0x202: 6005 (V0 = 5)
        // 0x204: 7003 (V0 += 3 => 8)
        // 0x206: 6102 (V1 = 2)
        // 0x208: A20E (I = 0x20E, pointing to sprite byte 0xF0)
        // 0x20A: D011 (DRW V0, V1, 1 -> draws 4 pixels!)
        // 0x20C: 120C (JP 0x20C)
        // 0x20E: F000 (sprite 11110000)
        c8.update(1, JSON.stringify({ kind: 'LoadHex', hex: '00E0600570036102A20ED011120CF000' }));
        c8.update(1, JSON.stringify({ kind: 'Step', count: 6 }));
        const c8Rec = c8.records();
        ctx.assert.assertEqual(c8Rec.halted, false, 'valid CHIP-8 ROM does not halt');
        ctx.assert.assertEqual(c8Rec.error, null, 'no CHIP-8 error');
        ctx.assert.assertEqual(c8Rec.v[0], 8, 'CHIP-8 V0 == 5 + 3 == 8');
        ctx.assert.assertEqual(c8Rec.v[1], 2, 'CHIP-8 V1 == 2');
        ctx.assert.assertEqual(c8Rec.lit_pixels, 4, 'CHIP-8 DXYN lit 4 pixels');
        ctx.assert.assertEqual(c8Rec.cycles, 6, '6 cycles executed');
        assertScreenViewValid(ctx, c8, 'chip8', { expectedWidth: 64, expectedHeight: 32 });
        await assertRoundTripAndMalformedTotal(ctx, c8, 'chip8');

        // --- Playable Board Posts & Succession Saves (#13) ---
        const baseUrl = requireAppsHttp(ctx);
        const alice = makeEd25519Identity();
        const bob = makeEd25519Identity();
        const pkg = { hash: 'sha256:chess-v1-pkg', version: '1.0.0' };
        const post = {
          id: 'gp-t1-1',
          board: 'games',
          author: 'alice',
          package: pkg,
          mode: 'async-turns',
          configuration: { timeControl: 'correspondence' },
          participants: [
            { author: 'alice', role: 'white', pubkey: alice.pubkey },
            { author: 'bob', role: 'black', pubkey: bob.pubkey },
          ],
          genesis: 'initial-state',
        };
        const rPost = await ctx.probes.http.httpRequest(`${baseUrl}/api/boards/games/post`, {
          method: 'POST',
          body: { post, signature: alice.sign(post), pubkey: alice.pubkey },
        });
        ctx.assert.assertEqual(rPost.status, 200, 'GamePost accepted');

        // Bob accepts Alice's challenge
        const accPayload = { game_post: post.id, challenger: 'bob' };
        const rAcc = await ctx.probes.http.httpRequest(`${baseUrl}/api/boards/games/accept`, {
          method: 'POST',
          body: { ...accPayload, signature: bob.sign(accPayload), pubkey: bob.pubkey },
        });
        ctx.assert.assertEqual(rAcc.status, 200, 'GameChallengeAcceptance accepted');

        // Alternating signed turns (turn 0 by alice, turn 1 by bob, competing fork 1b by bob)
        const t0 = { id: 't0', board: 'games', game_post: post.id, author: 'alice', role: 'white', turn_index: 0, prev_turn: null, action: 'e2e4' };
        const rT0 = await ctx.probes.http.httpRequest(`${baseUrl}/api/boards/games/turn`, {
          method: 'POST',
          body: { turn: t0, signature: alice.sign(t0), pubkey: alice.pubkey },
        });
        ctx.assert.assertEqual(rT0.status, 200, 'turn 0 accepted');

        const t1a = { id: 't1a', board: 'games', game_post: post.id, author: 'bob', role: 'black', turn_index: 1, prev_turn: 't0', action: 'e7e5' };
        const rT1a = await ctx.probes.http.httpRequest(`${baseUrl}/api/boards/games/turn`, {
          method: 'POST',
          body: { turn: t1a, signature: bob.sign(t1a), pubkey: bob.pubkey },
        });
        ctx.assert.assertEqual(rT1a.status, 200, 'turn 1a accepted');

        const t1b = { id: 't1b', board: 'games', game_post: post.id, author: 'bob', role: 'black', turn_index: 1, prev_turn: 't0', action: 'c7c5' };
        const rT1b = await ctx.probes.http.httpRequest(`${baseUrl}/api/boards/games/turn`, {
          method: 'POST',
          body: { turn: t1b, signature: bob.sign(t1b), pubkey: bob.pubkey },
        });
        ctx.assert.assertEqual(rT1b.status, 200, 'competing fork turn 1b preserved');
        ctx.assert.assertEqual(rT1b.json().competing_forks, 2, 'both competing forks preserved');

        // Signed GameSavePoint + GameHandoff + GameFork
        const sp = { id: 'sp-1', board: 'games', game_post: post.id, author: 'alice', package: pkg, frontier: 't1a', state_hash: 'sha256:abc' };
        const rSp = await ctx.probes.http.httpRequest(`${baseUrl}/api/boards/games/save-point`, {
          method: 'POST',
          body: { save_point: sp, signature: alice.sign(sp), pubkey: alice.pubkey },
        });
        ctx.assert.assertEqual(rSp.status, 200, 'GameSavePoint accepted');

        const ho = { board: 'games', game_post: post.id, save_point: 'sp-1', author: 'alice', recipient: 'bob', terms: 'succession-pass' };
        const rHo = await ctx.probes.http.httpRequest(`${baseUrl}/api/boards/games/handoff`, {
          method: 'POST',
          body: { handoff: ho, signature: alice.sign(ho), pubkey: alice.pubkey },
        });
        ctx.assert.assertEqual(rHo.status, 200, 'GameHandoff accepted');

        const fk = { board: 'games', game_post: post.id, save_point: 'sp-1', author: 'bob', participants: post.participants };
        const rFk = await ctx.probes.http.httpRequest(`${baseUrl}/api/boards/games/fork`, {
          method: 'POST',
          body: { fork: fk, signature: bob.sign(fk), pubkey: bob.pubkey },
        });
        ctx.assert.assertEqual(rFk.status, 200, 'GameFork accepted');
      },
    },

    // 9. Chess, Checkers & Tic-Tac-Toe T2 (#1, #2, #4)
    {
      id: 'games.t2.chess_checkers_ttt_illegal_moves_and_turn_refusal',
      tier: 2,
      suite: 'games',
      features: [1, 2, 4],
      edgeCases: [],
      title: 'Chess, Checkers & Tic-Tac-Toe: illegal moves, forced captures, wrong-turn/watcher & leave->AI',
      tags: ['games', 'chess', 'checkers', 'tic-tac-toe', 'negative'],
      async run(ctx) {
        // --- Chess illegal moves, out-of-turn, watcher, leave -> AI ---
        const { session: ch } = await openAndValidateWebWasm(ctx, 'chess', 11n);
        ch.sendHostEvent({ cap: 'players', event: 'joined', participant: { id: 1, name: 'WhiteSeat' } });
        ch.sendHostEvent({ cap: 'players', event: 'joined', participant: { id: 2, name: 'BlackSeat' } });
        ch.sendHostEvent({ cap: 'players', event: 'joined', participant: { id: 3, name: 'WatcherSeat' } });

        const before = ch.records();
        // Illegal 3-square pawn teleport e2e5 as White -> MUST be refused without mutating board or turn!
        ch.update(1, 'e2e5');
        let after = ch.records();
        ctx.assert.assertEqual(after.board, before.board, 'illegal chess move must not mutate board');
        ctx.assert.assertEqual(after.plies, 0, 'illegal chess move must not increment plies');
        ctx.assert.assertEqual(after.turn, 'white', 'illegal chess move must not flip turn');

        // Out-of-turn move by Black while White to move
        ch.update(2, 'e7e5');
        ctx.assert.assertEqual(ch.records().plies, 0, 'out-of-turn black move refused');

        // Watcher (3rd participant) move ignored
        ch.update(3, 'e2e4');
        ctx.assert.assertEqual(ch.records().plies, 0, 'watcher move refused');

        // Seated white player leaves -> seat reverts immediately to AI
        ch.sendHostEvent({ cap: 'players', event: 'left', participant: { id: 1 } });
        ctx.assert.assertEqual(ch.records().white_player, 'AI', 'departing seat hands back to AI');

        // --- Checkers forced-capture refusal & backward man refusal ---
        const { session: ck } = await openAndValidateWebWasm(ctx, 'checkers', 22n);
        ck.update(1, 'a3b4');
        ck.update(2, 'd6c5');
        // Now Red MUST capture b4d6; attempting non-capture c3d4 MUST be refused!
        const ckBefore = ck.records();
        ck.update(1, 'c3d4');
        const ckAfter = ck.records();
        ctx.assert.assertEqual(ckAfter.board, ckBefore.board, 'checkers non-capture refused when capture is forced');
        ctx.assert.assertEqual(ckAfter.plies, ckBefore.plies, 'checkers plies unchanged on forced-capture refusal');
        ctx.assert.assertEqual(ckAfter.turn, 'red', 'checkers turn unchanged on refusal');

        // --- Tic-Tac-Toe occupied, OOB & non-digit refusal ---
        const { session: ttt } = await openAndValidateWebWasm(ctx, 'tic-tac-toe', 0n);
        ttt.update(1, '0');
        const tBefore = ttt.records();
        ttt.update(1, '0'); // occupied
        ttt.update(1, '9'); // OOB
        ttt.update(1, 'z'); // non-digit
        const tAfter = ttt.records();
        ctx.assert.assertEqual(tAfter.board, tBefore.board, 'tic-tac-toe invalid moves do not mutate board');
        ctx.assert.assertEqual(tAfter.plays, 1, 'tic-tac-toe plays stays 1');
      },
    },

    // 10. Asteroids & Pacifism T2 (#5, #6, Edge Case #15)
    {
      id: 'games.t2.asteroids_pacifism_deterministic_fixed_point_replay',
      tier: 2,
      suite: 'games',
      features: [5, 6],
      edgeCases: ['#15'],
      title: 'Asteroids & Pacifism (EC #15): byte-identical dual replay, mid-run restore determinism & gate-post death',
      tags: ['games', 'asteroids', 'pacifism', 'fixed-point', 'determinism'],
      async run(ctx) {
        // --- Asteroids (#5, EC #15) ---
        const astPath = requireWasmTarget(ctx, 'asteroids', 'web');
        const trace = [
          { p: 1, v: 'd' }, { p: 1, v: 'w' }, { p: 1, v: ' ' },
          { host: { cap: 'time.tick', now: 100, interval: 100 } },
          { host: { cap: 'time.tick', now: 200, interval: 100 } },
          { p: 1, v: 'h' },
          { host: { cap: 'time.tick', now: 300, interval: 100 } },
          { p: 1, v: 'a' }, { p: 1, v: 'w' },
          { host: { cap: 'time.tick', now: 400, interval: 100 } },
          { host: { cap: 'time.tick', now: 500, interval: 100 } },
          { host: { cap: 'time.tick', now: 600, interval: 100 } },
        ];
        const drive = (sess, steps) => {
          for (const st of steps) {
            if (st.host) sess.sendHostEvent(st.host);
            else sess.update(st.p, st.v);
          }
        };

        const a1 = await ctx.probes.wasm.WasmAppSession.open(astPath, { prefix: 'web', seed: 1337n });
        const a2 = await ctx.probes.wasm.WasmAppSession.open(astPath, { prefix: 'web', seed: 1337n });
        drive(a1, trace);
        drive(a2, trace);
        ctx.assert.assertEqual(a1.recordsRaw(), a2.recordsRaw(), 'Asteroids dual replay records must be byte-identical');
        ctx.assert.assertEqual(a1.snapshot(), a2.snapshot(), 'Asteroids dual replay snapshots must be byte-identical');
        ctx.assert.assertEqual(a1.view(), a2.view(), 'Asteroids dual replay views must be byte-identical');

        // Mid-run checkpoint/restore determinism: split at step 6
        const a3 = await ctx.probes.wasm.WasmAppSession.open(astPath, { prefix: 'web', seed: 1337n });
        drive(a3, trace.slice(0, 6));
        const midSnap = a3.snapshot();
        const a4 = await ctx.probes.wasm.WasmAppSession.open(astPath, { prefix: 'web', seed: 9999n });
        a4.restore(midSnap);
        drive(a4, trace.slice(6));
        ctx.assert.assertEqual(a4.recordsRaw(), a1.recordsRaw(), 'Asteroids restored mid-run trajectory MUST match continuous run byte-for-byte');
        ctx.assert.assertEqual(a4.snapshot(), a1.snapshot(), 'Asteroids restored snapshot MUST match continuous run');

        // Strict fixed-point integer verification (no float jitter / NaN / Infinity)
        const rec = a1.records();
        for (const k of ['ship_x', 'ship_y', 'ship_vx', 'ship_vy', 'angle', 'ast_x', 'ast_y', 'score', 'ticks']) {
          ctx.assert.assert(Number.isSafeInteger(rec[k]), `Asteroids field ${k} must be exact fixed-point integer, got ${rec[k]}`);
        }

        // --- Pacifism (#6, EC #15): determinism + gate post death ---
        const pacPath = requireWasmTarget(ctx, 'pacifism', 'web');
        const p1 = await ctx.probes.wasm.WasmAppSession.open(pacPath, { prefix: 'web', seed: 2026n });
        const p2 = await ctx.probes.wasm.WasmAppSession.open(pacPath, { prefix: 'web', seed: 2026n });
        const pacTrace = [
          { p: 1, v: 'd' }, { p: 1, v: 'd' }, { p: 1, v: 'd' }, { p: 1, v: 'd' }, { p: 1, v: 'd' },
          { host: { cap: 'time.tick', now: 100, interval: 100 } },
        ];
        drive(p1, pacTrace);
        drive(p2, pacTrace);
        ctx.assert.assertEqual(p1.recordsRaw(), p2.recordsRaw(), 'Pacifism dual replay byte-identical');
        ctx.assert.assertEqual(p1.snapshot(), p2.snapshot(), 'Pacifism snapshots byte-identical');

        // Gate-post collision death check: from (1000,1000), move up 2 -> (1000,800), right 5 -> (1500,800) = post1!
        const pDead = await ctx.probes.wasm.WasmAppSession.open(pacPath, { prefix: 'web', seed: 2026n });
        pDead.update(1, 'w');
        pDead.update(1, 'w');
        for (let i = 0; i < 5; i++) pDead.update(1, 'd');
        pDead.sendHostEvent({ cap: 'time.tick', now: 100, interval: 100 });
        ctx.assert.assertEqual(pDead.records().phase, 'lost', 'touching pacifism gate post MUST kill player');
        // Restart restores cleanly
        pDead.update(1, 'r');
        ctx.assert.assertEqual(pDead.records().phase, 'playing', 'pacifism restart restores playing state');
      },
    },

    // 11. Burrow & Colony T2 (#7, #8)
    {
      id: 'games.t2.burrow_blocked_rock_and_colony_pack_full',
      tier: 2,
      suite: 'games',
      features: [7, 8],
      edgeCases: [],
      title: 'Burrow blocked-rock & OOB refusal + Colony pack-full & event idempotency',
      tags: ['games', 'burrow', 'colony', 'negative'],
      async run(ctx) {
        // --- Burrow blocked-rock ---
        const { session: bur } = await openAndValidateWebWasm(ctx, 'burrow', 1n);
        bur.update(1, JSON.stringify({ kind: 'Dig', direction: 'E', event: 'd1' })); // [1,1]
        bur.update(1, JSON.stringify({ kind: 'Dig', direction: 'E', event: 'd2' })); // [2,1]
        const beforeRock = bur.records();
        bur.update(1, JSON.stringify({ kind: 'Dig', direction: 'E', event: 'd3-rock' })); // rock at [3,1]!
        const afterRock = bur.records();
        ctx.assert.assertEqual(afterRock.outcome, 'blocked-rock', 'digging rock must return blocked-rock');
        ctx.assert.assertDeepEqual(afterRock.digger, beforeRock.digger, 'digger position unchanged on blocked-rock');
        ctx.assert.assertEqual(afterRock.cleared_count, beforeRock.cleared_count, 'cleared_count unchanged on blocked-rock');
        ctx.assert.assertDeepEqual(afterRock.soil, beforeRock.soil, 'soil unchanged on blocked-rock');

        // OOB & invalid command -> refused
        bur.update(1, JSON.stringify({ kind: 'Walk', direction: 'W', event: 'w1' }));
        bur.update(1, JSON.stringify({ kind: 'Walk', direction: 'W', event: 'w2' })); // [0,1]
        bur.update(1, JSON.stringify({ kind: 'Walk', direction: 'W', event: 'oob' }));
        ctx.assert.assertEqual(bur.records().outcome, 'refused', 'OOB burrow walk refused');
        bur.update(1, 'not-valid-json');
        ctx.assert.assertEqual(bur.records().outcome, 'refused', 'bad burrow input refused');

        // --- Colony pack-full ---
        const { session: col } = await openAndValidateWebWasm(ctx, 'colony', 1n);
        col.update(1, JSON.stringify({ kind: 'Mine', direction: 'E', event: 'm1' }));
        ctx.assert.assertEqual(col.records().pack_ore, 1, 'pack now full');
        col.update(1, JSON.stringify({ kind: 'Walk', direction: 'E', event: 'w1' })); // [2,1], ore at [3,1] and [2,0]
        const beforeFull = col.records();
        col.update(1, JSON.stringify({ kind: 'Mine', direction: 'E', event: 'm2-full' }));
        const afterFull = col.records();
        ctx.assert.assertEqual(afterFull.outcome, 'pack-full', 'mining while pack full must return pack-full');
        ctx.assert.assertEqual(afterFull.pack_ore, 1, 'pack_ore stays 1');
        ctx.assert.assertDeepEqual(afterFull.ore_cells, beforeFull.ore_cells, 'ore_cells unchanged on pack-full');
      },
    },

    // 12. Orbit T2 (#9)
    {
      id: 'games.t2.orbit_idempotent_redelivery_and_tick_refusals',
      tier: 2,
      suite: 'games',
      features: [9],
      edgeCases: [],
      title: 'Orbit Arcade: already-folded, refused-occupied, refused-gap, already-advanced & refused-tick',
      tags: ['games', 'orbit', 'negative'],
      async run(ctx) {
        const { session: orb } = await openAndValidateWebWasm(ctx, 'orbit', 1n);

        orb.update(1, JSON.stringify({ kind: 'QueueControls', id: 'q1', for_tick: 1, steer: 1, fire: false }));
        ctx.assert.assertEqual(orb.records().outcome, 'queued', 'q1 queued');

        // Redeliver known ID -> already-folded
        orb.update(1, JSON.stringify({ kind: 'Redeliver', ref: 'q1' }));
        ctx.assert.assertEqual(orb.records().outcome, 'already-folded', 'redelivery idempotent');

        // Second distinct QueueControls for same tick -> refused-occupied
        orb.update(1, JSON.stringify({ kind: 'QueueControls', id: 'q1b', for_tick: 1, steer: -1, fire: true }));
        ctx.assert.assertEqual(orb.records().outcome, 'refused-occupied', 'second order for same tick refused-occupied');

        // Gap tick 3 when current tick is 0 -> refused-gap
        orb.update(1, JSON.stringify({ kind: 'Tick', number: 3, event: 't3' }));
        ctx.assert.assertEqual(orb.records().outcome, 'refused-gap', 'gap tick refused-gap');
        ctx.assert.assertEqual(orb.records().tick, 0, 'tick remains 0');

        // Advance tick 1
        orb.update(1, JSON.stringify({ kind: 'Tick', number: 1, event: 't1' }));
        ctx.assert.assertEqual(orb.records().tick, 1, 'tick now 1');

        // Duplicate tick 1 (<= current tick) -> already-advanced, tick MUST NOT advance!
        orb.update(1, JSON.stringify({ kind: 'Tick', number: 1, event: 't1-dup' }));
        const afterDup = orb.records();
        ctx.assert.assertEqual(afterDup.outcome, 'already-advanced', 'duplicate tick must return already-advanced');
        ctx.assert.assertEqual(afterDup.tick, 1, 'duplicate tick must NOT increment tick');

        // QueueControls for past/current tick 1 -> refused-tick
        orb.update(1, JSON.stringify({ kind: 'QueueControls', id: 'q-past', for_tick: 1, steer: 0, fire: false }));
        ctx.assert.assertEqual(orb.records().outcome, 'refused-tick', 'for_tick <= current tick refused-tick');
      },
    },

    // 13. Cells & Territory T2 (#10, #11)
    {
      id: 'games.t2.cells_dead_exterior_oob_and_territory_seats_cap',
      tier: 2,
      suite: 'games',
      features: [10, 11],
      edgeCases: [],
      title: 'Cells dead-exterior/OOB boundary + Territory 8-seat cap, 9th spectate, non-adjacent & reclaim',
      tags: ['games', 'cells', 'territory', 'negative'],
      async run(ctx) {
        // --- Cells dead-exterior & OOB ---
        const { session: cel } = await openAndValidateWebWasm(ctx, 'cells', 1n);
        cel.update(1, JSON.stringify({ kind: 'Clear' }));
        // Vertical blinker on right border x=4: (4,1),(4,2),(4,3). Under toroidal wrap (0,2) would be born; under dead-exterior it MUST NOT!
        cel.update(1, JSON.stringify({ kind: 'SetLive', x: 4, y: 1 }));
        cel.update(1, JSON.stringify({ kind: 'SetLive', x: 4, y: 2 }));
        cel.update(1, JSON.stringify({ kind: 'SetLive', x: 4, y: 3 }));
        cel.update(1, JSON.stringify({ kind: 'Step', event: 'edge1' }));
        const liveAfter = cel.records().live;
        ctx.assert.assertDeepEqual(liveAfter, [[3, 2], [4, 2]], 'dead-exterior must NOT wrap to x=0');
        // OOB toggle rejected
        cel.update(1, JSON.stringify({ kind: 'Toggle', x: 5, y: 0 }));
        ctx.assert.assertEqual(cel.records().outcome, 'refused', 'OOB x=5 refused');
        cel.update(1, JSON.stringify({ kind: 'Toggle', x: -1, y: 2 }));
        ctx.assert.assertEqual(cel.records().outcome, 'refused', 'OOB x=-1 refused');
        ctx.assert.assertDeepEqual(cel.records().live, [[3, 2], [4, 2]], 'OOB toggle does not mutate live cells');

        // --- Territory 8 seats A..H, 9th spectates, non-adjacent & occupied refused, rejoin reclaims ---
        const { session: ter } = await openAndValidateWebWasm(ctx, 'territory', 1n);
        for (let i = 1; i <= 8; i++) {
          ter.sendHostEvent({ cap: 'players', event: 'joined', participant: { id: i, name: `Seat-${i}` } });
        }
        // 9th participant spectates
        ter.sendHostEvent({ cap: 'players', event: 'joined', participant: { id: 9, name: 'Spectator-9' } });
        ctx.assert.assertEqual(ter.records().seats.length, 8, 'max 8 seats A..H');
        ctx.assert.assertEqual(ter.records().seats[7].mark, 'H', '8th seat is H');

        // Spectator claim mutates nothing
        const gridBeforeSpec = ter.records().grid;
        ter.update(9, JSON.stringify({ kind: 'Claim', x: 0, y: 0 }));
        ctx.assert.assertEqual(ter.records().grid, gridBeforeSpec, '9th spectator cannot claim cells');

        // Seat A claims (0,0), then non-adjacent (5,5) MUST be refused
        ter.update(1, JSON.stringify({ kind: 'Claim', x: 0, y: 0 }));
        ctx.assert.assertEqual(ter.records().seats[0].cells, 1, 'Seat A first claim succeeds');
        ter.update(1, JSON.stringify({ kind: 'Claim', x: 5, y: 5 }));
        ctx.assert.assertEqual(ter.records().outcome, 'refused-nonadjacent', 'non-adjacent claim refused');
        ctx.assert.assertEqual(ter.records().seats[0].cells, 1, 'Seat A cells unchanged');

        // Seat B trying Seat A's occupied cell (0,0) refused
        ter.update(2, JSON.stringify({ kind: 'Claim', x: 0, y: 0 }));
        ctx.assert.assertEqual(ter.records().outcome, 'refused-occupied', 'occupied cell claim refused');

        // Seat A leaves and rejoins with same name -> reclaims seat A with existing cells preserved
        ter.sendHostEvent({ cap: 'players', event: 'left', participant: { id: 1 } });
        ctx.assert.assertEqual(ter.records().seats[0].online, false, 'Seat A marked offline');
        ctx.assert.assertEqual(ter.records().seats[0].cells, 1, 'Seat A keeps cells while offline');
        ter.sendHostEvent({ cap: 'players', event: 'joined', participant: { id: 42, name: 'Seat-1' } });
        ctx.assert.assertEqual(ter.records().seats[0].online, true, 'Seat A reclaimed by same name');
        ctx.assert.assertEqual(ter.records().seats[0].cells, 1, 'Reclaimed Seat A keeps its cells');
      },
    },

    // 14. CHIP-8 T2 (#12)
    {
      id: 'games.t2.chip8_invalid_opcode_and_stack_overflow_traps',
      tier: 2,
      suite: 'games',
      features: [12],
      edgeCases: [],
      title: 'CHIP-8: clean halt diagnostics on invalid opcode, stack overflow & stack underflow',
      tags: ['games', 'chip8', 'negative'],
      async run(ctx) {
        const { session: c8 } = await openAndValidateWebWasm(ctx, 'chip8', 1n);

        // 1. Invalid opcode 0xF0FF -> clean halt with diagnostic (zero unhandled WASM trap)
        c8.update(1, JSON.stringify({ kind: 'LoadHex', hex: 'F0FF' }));
        c8.update(1, JSON.stringify({ kind: 'Step', count: 1 }));
        let rec = c8.records();
        ctx.assert.assertEqual(rec.halted, true, 'invalid opcode MUST halt VM cleanly');
        ctx.assert.assertEqual(rec.error, 'invalid_opcode', 'invalid opcode diagnostic');
        assertScreenViewValid(ctx, c8, 'chip8', { expectedWidth: 64, expectedHeight: 32 });

        // 2. Stack overflow: recursive CALL 0x200 (0x2200) x 20 steps
        c8.update(1, JSON.stringify({ kind: 'LoadHex', hex: '2200' }));
        c8.update(1, JSON.stringify({ kind: 'Step', count: 20 }));
        rec = c8.records();
        ctx.assert.assertEqual(rec.halted, true, 'stack overflow MUST halt VM cleanly');
        ctx.assert.assertEqual(rec.error, 'stack_overflow', 'stack_overflow diagnostic');
        ctx.assert.assert(rec.sp <= 16, 'SP bounded at 16');

        // 3. Stack underflow: RET (0x00EE) at SP=0
        c8.update(1, JSON.stringify({ kind: 'LoadHex', hex: '00EE' }));
        c8.update(1, JSON.stringify({ kind: 'Step', count: 1 }));
        rec = c8.records();
        ctx.assert.assertEqual(rec.halted, true, 'stack underflow MUST halt VM cleanly');
        ctx.assert.assertEqual(rec.error, 'stack_underflow', 'stack_underflow diagnostic');
      },
    },

    // 15. Playable Board Posts T2 (#13)
    {
      id: 'games.t2.board_posts_forged_signer_and_unverified_package',
      tier: 2,
      suite: 'games',
      features: [13],
      edgeCases: [],
      title: 'Playable Board Posts: reject self-accept, forged/wrong turn signer, mismatched package & badged unattested host outcome',
      tags: ['games', 'board-posts', 'crypto', 'negative'],
      async run(ctx) {
        const baseUrl = requireAppsHttp(ctx);
        const alice = makeEd25519Identity();
        const bob = makeEd25519Identity();
        const eve = makeEd25519Identity();
        const pkg = { hash: 'sha256:verified-pkg-v1', version: '1.0.0' };
        const post = {
          id: 'gp-t2-sec',
          board: 'games',
          author: 'alice',
          package: pkg,
          mode: 'async-turns',
          participants: [
            { author: 'alice', role: 'white', pubkey: alice.pubkey },
            { author: 'bob', role: 'black', pubkey: bob.pubkey },
          ],
          genesis: 'init',
        };
        const rPost = await ctx.probes.http.httpRequest(`${baseUrl}/api/boards/games/post`, {
          method: 'POST',
          body: { post, signature: alice.sign(post), pubkey: alice.pubkey },
        });
        ctx.assert.assertEqual(rPost.status, 200, 'setup GamePost');

        // 1. Self-acceptance MUST be rejected
        const selfAcc = { game_post: post.id, challenger: 'alice' };
        const rSelf = await ctx.probes.http.httpRequest(`${baseUrl}/api/boards/games/accept`, {
          method: 'POST',
          body: { ...selfAcc, signature: alice.sign(selfAcc), pubkey: alice.pubkey },
        });
        ctx.assert.assert(rSelf.status >= 400 && rSelf.status < 500, 'author cannot accept own challenge');

        // 2. Forged signature on turn 0 (Eve signs claiming author=alice) MUST be rejected!
        const forgedTurn = { id: 't-forged', board: 'games', game_post: post.id, author: 'alice', role: 'white', turn_index: 0, prev_turn: null, action: 'e2e4' };
        const rForged = await ctx.probes.http.httpRequest(`${baseUrl}/api/boards/games/turn`, {
          method: 'POST',
          body: { turn: forgedTurn, signature: eve.sign(forgedTurn), pubkey: eve.pubkey },
        });
        ctx.assert.assert(rForged.status >= 400 && rForged.status < 500, 'forged turn signer MUST be rejected');

        // 3. Wrong-turn signer (Bob signs turn_index=0 which belongs to White/Alice) MUST be rejected!
        const wrongTurn = { id: 't-wrong', board: 'games', game_post: post.id, author: 'bob', role: 'black', turn_index: 0, prev_turn: null, action: 'e7e5' };
        const rWrong = await ctx.probes.http.httpRequest(`${baseUrl}/api/boards/games/turn`, {
          method: 'POST',
          body: { turn: wrongTurn, signature: bob.sign(wrongTurn), pubkey: bob.pubkey },
        });
        ctx.assert.assert(rWrong.status >= 400 && rWrong.status < 500, 'wrong-turn signer MUST be rejected');

        // 4. Unverified / mismatched package hash on GameSavePoint MUST be rejected!
        const badSp = { id: 'sp-bad', board: 'games', game_post: post.id, author: 'alice', package: { hash: 'sha256:TAMPERED', version: '1.0.0' }, frontier: null, state_hash: 'sha256:x' };
        const rBadSp = await ctx.probes.http.httpRequest(`${baseUrl}/api/boards/games/save-point`, {
          method: 'POST',
          body: { save_point: badSp, signature: alice.sign(badSp), pubkey: alice.pubkey },
        });
        ctx.assert.assert(rBadSp.status >= 400 && rBadSp.status < 500, 'unverified package SavePoint rejected');

        // 5. Unauthorized Handoff (valid SavePoint by alice, but bob tries to issue handoff, or recipient is eve)
        const okSp = { id: 'sp-ok', board: 'games', game_post: post.id, author: 'alice', package: pkg, frontier: null, state_hash: 'sha256:ok' };
        await ctx.probes.http.httpRequest(`${baseUrl}/api/boards/games/save-point`, {
          method: 'POST',
          body: { save_point: okSp, signature: alice.sign(okSp), pubkey: alice.pubkey },
        });
        const unauthHo = { board: 'games', game_post: post.id, save_point: 'sp-ok', author: 'bob', recipient: 'alice', terms: 'steal' };
        const rUnauthHo = await ctx.probes.http.httpRequest(`${baseUrl}/api/boards/games/handoff`, {
          method: 'POST',
          body: { handoff: unauthHo, signature: bob.sign(unauthHo), pubkey: bob.pubkey },
        });
        ctx.assert.assert(rUnauthHo.status >= 400 && rUnauthHo.status < 500, 'non-author handoff rejected');

        // 6. Host-only outcome explicitly badged unattested (#2054 inv. 8)
        const rHost = await ctx.probes.http.httpRequest(`${baseUrl}/api/boards/games/host-outcome`, {
          method: 'POST',
          body: { game_post: post.id, outcome: 'white_wins', summary: 'host declared' },
        });
        ctx.assert.assertEqual(rHost.status, 200, 'host outcome recorded');
        ctx.assert.assertEqual(rHost.json().record.attested, false, 'host outcome must be attested=false');
        ctx.assert.assertEqual(rHost.json().record.badge, 'unattested', 'host outcome must carry unattested badge');
      },
    },

    // 16. Space Invaders Game Over & Roc Nightly UTF-8 Multi-Segment Stress (#1, #3, #4, #11)
    {
      id: 'games.t2.games_space_invaders_gameover_and_roc_utf8_stress',
      tier: 2,
      suite: 'games',
      features: [1, 3, 4, 11],
      edgeCases: [],
      title: 'Space Invaders game-over/clamp + Roc nightly UTF-8 (>23B, 6 segments) WASM/stdio stress',
      tags: ['games', 'space-invaders', 'utf8', 'roc-nightly'],
      async run(ctx) {
        // --- Space Invaders boundary clamp, invalid key ignored, terminal game-over & retry ---
        const { session: si } = await openAndValidateWebWasm(ctx, 'space-invaders', 1n);
        for (let i = 0; i < 30; i++) si.update(1, 'a');
        ctx.assert.assertEqual(si.records().ship_x, 1, 'ship_x clamped at left wall 1');
        si.update(1, '?'); // invalid input ignored
        for (let i = 1; i <= 65; i++) {
          si.sendHostEvent({ cap: 'time.tick', now: i * 1000, interval: 1000 });
        }
        ctx.assert.assertEqual(si.records().phase, 'lost', 'formation reaching ground triggers game-over lost');
        ctx.assert.assertEqual(si.records().lives, 0, 'lives == 0 on game-over');
        // Retry 'r'
        si.update(1, 'r');
        ctx.assert.assertEqual(si.records().phase, 'playing', 'retry restores playing');
        ctx.assert.assertEqual(si.records().lives, 3, 'retry restores 3 lives');

        // --- Roc nightly Str.to_utf8 / Str.split_on multi-segment UTF-8 stress (>23B, 2/3/4-byte UTF-8) ---
        const stressName = 'Player-Ωmega-Café-東京-🚀-seg2-seg3-tail';
        ctx.assert.assert(Buffer.byteLength(stressName, 'utf8') > 32, 'stress payload > 32 UTF-8 bytes');

        // 1. Chess WASM snapshot/restore round-trip preserving multi-segment UTF-8 player name
        const { session: ch } = await openAndValidateWebWasm(ctx, 'chess', 9n);
        ch.sendHostEvent({ cap: 'players', event: 'joined', participant: { id: 1, name: stressName } });
        ctx.assert.assertEqual(ch.records().white_player, stressName, 'chess preserves full UTF-8 name');
        const chSnap = ch.snapshot();
        const chFresh = await ctx.probes.wasm.WasmAppSession.open(ch.bytes, { prefix: 'web', seed: 9n });
        chFresh.restore(chSnap);
        ctx.assert.assertEqual(chFresh.records().white_player, stressName, 'chess restore preserves full UTF-8 name');
        ctx.assert.assertNotIncludes(chFresh.recordsRaw(), '\uFFFD', 'zero U+FFFD corruption');
        ctx.assert.assertZeroEscBytes(chFresh.recordsRaw(), 'chess UTF-8 records zero ESC');

        // 2. Territory WASM snapshot/restore preserving multi-segment UTF-8 player name
        const { session: ter } = await openAndValidateWebWasm(ctx, 'territory', 9n);
        ter.sendHostEvent({ cap: 'players', event: 'joined', participant: { id: 1, name: stressName } });
        ter.update(1, JSON.stringify({ kind: 'Claim', x: 1, y: 1 }));
        const terSnap = ter.snapshot();
        const terFresh = await ctx.probes.wasm.WasmAppSession.open(ter.bytes, { prefix: 'web', seed: 9n });
        terFresh.restore(terSnap);
        ctx.assert.assertEqual(terFresh.records().seats[0].name, stressName, 'territory restore preserves full UTF-8 name');
        ctx.assert.assertNotIncludes(terFresh.recordsRaw(), '\uFFFD', 'territory zero U+FFFD');
        ctx.assert.assertZeroEscBytes(terFresh.recordsRaw(), 'territory zero ESC');

        // 3. Tic-Tac-Toe line-stdio handles multi-segment UTF-8 invalid command cleanly without crashing
        const cmd = requireStdioCommand(ctx, 'tic-tac-toe', 'apps_tic_tac_toe');
        const res = await ctx.probes.stdio.runStdioSession({
          command: cmd.command,
          args: cmd.args,
          cwd: cmd.cwd,
          lines: ['note Café 東京 🚀 seg2 seg3 seg4 seg5', '0', 'quit'],
          timeoutMs: 8000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(res, { expectExitCode: 0, minLines: 2, label: 'ttt utf8 stdio' });
        ctx.assert.assertIncludes(res.stdoutText, 'ERR:', 'invalid UTF-8 command returns structured ERR:');
        ctx.assert.assertIncludes(res.stdoutText, 'X--------', 'session continues and accepts legal move 0');
      },
    },
  ];
}
