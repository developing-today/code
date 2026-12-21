import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import {
  requireAppTarget,
  requireWasmTarget,
} from '../../lib/targets.mjs';

export const suiteMeta = {
  name: 'knowledge',
  description: 'Tier 1 & Tier 2 E2E tests for Knowledge & Productivity Apps (Features #22-#29, Edge Cases #6 & #11, Roc UTF-8 stress)',
};

function canonicalJson(obj) {
  if (obj === null || typeof obj !== 'object') return JSON.stringify(obj);
  if (Array.isArray(obj)) return '[' + obj.map(canonicalJson).join(',') + ']';
  const keys = Object.keys(obj).sort();
  return '{' + keys.map((k) => JSON.stringify(k) + ':' + canonicalJson(obj[k])).join(',') + '}';
}

function sha256Hex(bufOrStr) {
  return crypto.createHash('sha256').update(bufOrStr).digest('hex');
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

function assertValidAppToml(ctx, appId) {
  const app = requireAppTarget(ctx, appId);
  if (!app.appToml) ctx.assert.missingArtifact(`${appId} app.toml`, `pkgs/id/apps/${appId}/app.toml`);
  ctx.assert.assertFileExists(app.appToml, `${appId} app.toml`);
  const parsed = ctx.probes.rust.parseAppToml(fs.readFileSync(app.appToml, 'utf8'));
  ctx.assert.assert(parsed.app && typeof parsed.app.id === 'string', `${appId} app.toml missing [app].id`);
  ctx.assert.assert(parsed.platforms && Array.isArray(parsed.platforms.supported), `${appId} app.toml missing [platforms].supported`);
  return { app, toml: parsed };
}

async function openAndValidateWebWasm(ctx, appId, seed = 1n) {
  const wasmPath = requireWasmTarget(ctx, appId, 'web');
  const val = await ctx.probes.wasm.validateWasm(wasmPath, { prefix: 'web' });
  ctx.assert.assert(val.ok, `${appId} WASM validation failed: ${JSON.stringify(val.errors)}`);
  const zi = await ctx.probes.wasm.checkZeroImports(wasmPath);
  ctx.assert.assert(zi.ok, `${appId} WASM must have zero imports`);
  const exp = await ctx.probes.wasm.inspectExports(wasmPath, { prefix: 'web', requireDiagnostics: true });
  ctx.assert.assert(exp.ok && exp.hasAllWebAbiV1, `${appId} WASM exports invalid: ${JSON.stringify(exp.missing)}`);
  const session = await ctx.probes.wasm.WasmAppSession.open(wasmPath, { prefix: 'web', seed });
  return { wasmPath, session };
}

async function waitForEval(page, expr, predicate, timeoutMs = 4000) {
  const deadline = Date.now() + timeoutMs;
  let lastVal;
  while (Date.now() < deadline) {
    lastVal = await page.evaluate(expr);
    if (predicate(lastVal)) return lastVal;
    await new Promise((r) => setTimeout(r, 50));
  }
  return lastVal;
}

export function getTests() {
  return [
    // 1. Notion Workspace T1 (#22)
    {
      id: 'knowledge.t1.notion_workspace_authority_and_idempotent_import',
      tier: 1,
      suite: 'knowledge',
      features: [22],
      edgeCases: [],
      title: 'Notion Workspace: read-authority precedence (object->user->server->public), DB filter/rollup, idempotent import (2025-09-03) & stdio',
      tags: ['knowledge', 'notion', 'wasm', 'stdio', 'http'],
      async run(ctx) {
        assertValidAppToml(ctx, 'notion');
        const { session } = await openAndValidateWebWasm(ctx, 'notion', 1n);
        ctx.assert.assert((await session.verifySnapshotRoundTrip()).ok, 'notion wasm snapshot round-trip');

        const baseUrl = requireAppsHttp(ctx);

        // 1. Read-authority precedence: object -> owner user default -> server -> public
        await ctx.probes.http.httpRequest(`${baseUrl}/api/notion/page`, {
          method: 'POST',
          body: { id: 'np-obj-deny', owner: 'alice', object_policy: 'private', owner_user_default: 'public', title: 'Obj Private' },
        });
        await ctx.probes.http.httpRequest(`${baseUrl}/api/notion/page`, {
          method: 'POST',
          body: { id: 'np-user-allow', owner: 'alice', object_policy: null, owner_user_default: 'public', title: 'Owner Default Public' },
        });
        await ctx.probes.http.httpRequest(`${baseUrl}/api/notion/page`, {
          method: 'POST',
          body: { id: 'np-server-deny', owner: 'alice', object_policy: null, owner_user_default: null, title: 'Falls to Server' },
        });

        // Object policy beats owner user default
        const rObj = await ctx.probes.http.httpRequest(`${baseUrl}/api/notion/page?id=np-obj-deny&actor=bob&server_config=public`);
        ctx.assert.assertEqual(rObj.status, 403, 'object private beats user/server public');
        // Owner user default beats server deny
        const rUsr = await ctx.probes.http.httpRequest(`${baseUrl}/api/notion/page?id=np-user-allow&actor=bob&server_config=deny`);
        ctx.assert.assertEqual(rUsr.status, 200, 'owner user default beats server deny');
        ctx.assert.assertEqual(rUsr.json().level, 'user', 'resolved at user level');
        // Server config beats public
        const rSrv = await ctx.probes.http.httpRequest(`${baseUrl}/api/notion/page?id=np-server-deny&actor=bob&server_config=deny`);
        ctx.assert.assertEqual(rSrv.status, 403, 'server deny beats public fallback');
        // Unknown page returns identical generic 403 error (zero existence oracle)
        const rMiss = await ctx.probes.http.httpRequest(`${baseUrl}/api/notion/page?id=np-does-not-exist&actor=bob&server_config=deny`);
        ctx.assert.assertEqual(rMiss.status, 403, 'missing page denied uniformly');
        ctx.assert.assertEqual(rMiss.json().error, rSrv.json().error, 'uniform access_denied error prevents existence leak');

        // 2. Database filter/sort/rollup
        await ctx.probes.http.httpRequest(`${baseUrl}/api/notion/db`, {
          method: 'POST',
          body: {
            id: 'db-sprint',
            schema: { title: 'text', status: 'select', points: 'number' },
            rows: [
              { title: 'Beta', status: 'open', points: 5 },
              { title: 'Alpha', status: 'open', points: 3 },
              { title: 'DoneItem', status: 'done', points: 8 },
            ],
          },
        });
        const rDb = await ctx.probes.http.httpRequest(`${baseUrl}/api/notion/db/query`, {
          method: 'POST',
          body: { id: 'db-sprint', filter_status: 'open', sort_by: 'title' },
        });
        ctx.assert.assertEqual(rDb.json().rows.length, 2, 'DB filter open rows');
        ctx.assert.assertEqual(rDb.json().rows[0].title, 'Alpha', 'DB sort ascending');
        ctx.assert.assertEqual(rDb.json().rollup_total, 8, 'DB rollup points=3+5=8');

        // 3. Notion API 2025-09-03 idempotent import + secret token never serialized
        const secretToken = 'secret_notion_bearer_TOKEN_999111';
        const importBody = {
          notion_version: '2025-09-03',
          bearer_token: secretToken,
          cursors: ['c1', 'c2'],
          pages: [
            { external_id: 'ext-1', title: 'Workspace Home', blocks: [{ type: 'heading', text: 'Welcome' }] },
            { external_id: 'ext-2', title: 'Roadmap', blocks: [{ type: 'todo', text: 'Ship M3' }] },
          ],
        };
        const rImp1 = await ctx.probes.http.httpRequest(`${baseUrl}/api/notion/import`, { method: 'POST', body: importBody });
        ctx.assert.assertEqual(rImp1.status, 200, 'initial Notion import succeeds');
        ctx.assert.assertEqual(rImp1.json().created, 2, 'initial import created 2 items');
        ctx.assert.assertNotIncludes(rImp1.text, secretToken, 'bearer token MUST NEVER be serialized in manifest/records');
        const fidClasses = rImp1.json().manifest.fidelity.map((f) => f.class);
        for (const cls of ['exact', 'degrades', 'user-choice', 'unsupported']) {
          ctx.assert.assertIncludes(fidClasses, cls, `fidelity ledger includes canonical class ${cls}`);
        }

        // Repeat import of identical snapshot MUST be strictly idempotent (0 created, 0 updated!)
        const rImp2 = await ctx.probes.http.httpRequest(`${baseUrl}/api/notion/import`, { method: 'POST', body: importBody });
        ctx.assert.assertEqual(rImp2.status, 200, 'repeat Notion import succeeds');
        ctx.assert.assertEqual(rImp2.json().created, 0, 'repeat import MUST create 0 duplicates');
        ctx.assert.assertEqual(rImp2.json().updated, 0, 'repeat import MUST update 0 items');
        ctx.assert.assertEqual(rImp2.json().total_items, rImp1.json().total_items, 'total item count unchanged on repeat import');

        // Wrong notion_version and pagination cycle fail cleanly
        const rBadVer = await ctx.probes.http.httpRequest(`${baseUrl}/api/notion/import`, {
          method: 'POST',
          body: { ...importBody, notion_version: '2022-06-28' },
        });
        ctx.assert.assertEqual(rBadVer.status, 400, 'wrong Notion-Version rejected');
        const rCyc = await ctx.probes.http.httpRequest(`${baseUrl}/api/notion/import`, {
          method: 'POST',
          body: { ...importBody, cursors: ['c1', 'c2', 'c1'] },
        });
        ctx.assert.assertEqual(rCyc.status, 400, 'pagination cycle rejected');

        // Line-stdio verification
        const cmd = requireStdioCommand(ctx, 'notion', 'apps_notion');
        const res = await ctx.probes.stdio.runStdioSession({
          command: cmd.command,
          args: cmd.args,
          cwd: cmd.cwd,
          lines: ['page Architecture Spec', 'list', 'quit'],
          timeoutMs: 8000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(res, { expectExitCode: 0, minLines: 2, label: 'notion stdio' });
        ctx.assert.assertIncludes(res.stdoutText, 'PAGE_CREATED', 'notion stdio page created');
      },
    },

    // 2. Obsidian Vault T1 (#23)
    {
      id: 'knowledge.t1.obsidian_vault_wikilinks_and_yaml_frontmatter',
      tier: 1,
      suite: 'knowledge',
      features: [23],
      edgeCases: [],
      title: 'Obsidian Vault: #1369 verbatim YAML frontmatter + fixpoint, [[wikilinks]], backlinks ACL & stdio',
      tags: ['knowledge', 'obsidian', 'wasm', 'stdio', 'http'],
      async run(ctx) {
        assertValidAppToml(ctx, 'obsidian');
        const { session } = await openAndValidateWebWasm(ctx, 'obsidian', 1n);
        ctx.assert.assert((await session.verifySnapshotRoundTrip()).ok, 'obsidian wasm snapshot round-trip');

        const baseUrl = requireAppsHttp(ctx);
        // #1369: Multi-key YAML frontmatter with internal blank line & UTF-8 title survives verbatim + fixpoint!
        const originalMd = '---\ntitle: Café / 東京\ntags: [zettel, knowledge]\n\nauthor: alice\n---\n\nSee [[TargetNote]] #graph\n';
        const rSave1 = await ctx.probes.http.httpRequest(`${baseUrl}/api/obsidian/notes/zettel-1`, {
          method: 'POST',
          body: { content: originalMd, owner: 'alice', object_policy: 'public' },
        });
        ctx.assert.assertEqual(rSave1.status, 200, 'obsidian save 1');
        const d1 = rSave1.json();
        ctx.assert.assertEqual(d1.ast.content[0].type, 'front_matter', 'ProseMirror AST content[0] is front_matter');
        ctx.assert.assertEqual(d1.content, originalMd, '#1369 YAML frontmatter MUST survive open->save verbatim');

        // 2nd save MUST be an exact fixpoint!
        const rSave2 = await ctx.probes.http.httpRequest(`${baseUrl}/api/obsidian/notes/zettel-1`, {
          method: 'POST',
          body: { content: d1.content, owner: 'alice', object_policy: 'public' },
        });
        ctx.assert.assertEqual(rSave2.json().content, d1.content, '#1369 2nd save is exact fixpoint');

        // Derived backlinks obey read-authority!
        await ctx.probes.http.httpRequest(`${baseUrl}/api/obsidian/notes/private-linker`, {
          method: 'POST',
          body: { content: 'Private ref to [[TargetNote]]', owner: 'bob', object_policy: 'private' },
        });
        const rBlOutsider = await ctx.probes.http.httpRequest(`${baseUrl}/api/obsidian/backlinks?target=TargetNote&actor=alice`);
        ctx.assert.assertIncludes(rBlOutsider.json().backlinks, 'zettel-1', 'public backlink visible');
        ctx.assert.assertNotIncludes(rBlOutsider.json().backlinks, 'private-linker', 'private backlink hidden from outsider');

        const rBlOwner = await ctx.probes.http.httpRequest(`${baseUrl}/api/obsidian/backlinks?target=TargetNote&actor=bob`);
        ctx.assert.assertIncludes(rBlOwner.json().backlinks, 'private-linker', 'owner sees private backlink');

        // Line-stdio verification
        const cmd = requireStdioCommand(ctx, 'obsidian', 'apps_obsidian');
        const res = await ctx.probes.stdio.runStdioSession({
          command: cmd.command,
          args: cmd.args,
          cwd: cmd.cwd,
          lines: ['note daily-1 Hello [[TargetNote]]', 'get daily-1', 'quit'],
          timeoutMs: 8000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(res, { expectExitCode: 0, minLines: 2, label: 'obsidian stdio' });
        ctx.assert.assertIncludes(res.stdoutText, '[[TargetNote]]', 'obsidian stdio preserves wikilink');
      },
    },

    // 3. Jira Tracker T1 (#24)
    {
      id: 'knowledge.t1.jira_kanban_transitions_and_dag',
      tier: 1,
      suite: 'knowledge',
      features: [24],
      edgeCases: [],
      title: 'Jira Tracker: WASM Kanban workflow transitions, hard blocks DAG, soft relates_to link & line-stdio',
      tags: ['knowledge', 'jira', 'wasm', 'stdio'],
      async run(ctx) {
        assertValidAppToml(ctx, 'jira');
        const { session } = await openAndValidateWebWasm(ctx, 'jira', 1n);

        session.update(1, JSON.stringify({ kind: 'Create', id: 1 }));
        session.update(1, JSON.stringify({ kind: 'Create', id: 2 }));
        session.update(1, JSON.stringify({ kind: 'Move', id: 1, status: 'todo' }));
        session.update(1, JSON.stringify({ kind: 'Move', id: 1, status: 'in_progress' }));
        session.update(1, JSON.stringify({ kind: 'Move', id: 1, status: 'review' }));
        session.update(1, JSON.stringify({ kind: 'Move', id: 1, status: 'done' }));
        session.update(1, JSON.stringify({ kind: 'Link', from: 1, to: 2, type: 'blocks' }));
        // Soft relates_to in opposite direction is allowed without breaking hard DAG!
        session.update(1, JSON.stringify({ kind: 'Link', from: 2, to: 1, type: 'relates_to' }));

        const rec = session.records();
        const iss1 = rec.issues.find((i) => i.id === 1);
        ctx.assert.assertEqual(iss1.status, 'done', 'issue 1 completed full Kanban workflow');
        ctx.assert.assertDeepEqual(rec.dag_edges, [[1, 2]], 'hard DAG edge [1,2] stored');
        ctx.assert.assertDeepEqual(rec.soft_links, [[2, 1]], 'soft relates_to edge allowed');
        ctx.assert.assert(rec.audit_count >= 8, 'immutable audit count tracks transitions & links');

        const rt = await session.verifySnapshotRoundTrip();
        ctx.assert.assert(rt.ok, 'jira wasm snapshot round-trip');
        const fresh = await ctx.probes.wasm.WasmAppSession.open(session.bytes, { prefix: 'web', seed: 1n });
        ctx.assert.assert(fresh.verifyMalformedRestoreTotal().ok, 'jira malformed restore total');

        // Line-stdio verification
        const cmd = requireStdioCommand(ctx, 'jira', 'apps_jira');
        const res = await ctx.probes.stdio.runStdioSession({
          command: cmd.command,
          args: cmd.args,
          cwd: cmd.cwd,
          lines: ['create ISS-1', 'move ISS-1 in_progress', 'link ISS-1 blocks ISS-2', 'board', 'quit'],
          timeoutMs: 8000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(res, { expectExitCode: 0, minLines: 4, label: 'jira stdio' });
        ctx.assert.assertIncludes(res.stdoutText, 'BOARD issues=1 edges=1', 'jira stdio tracks board state');
      },
    },

    // 4. Core Graph T1 (#25)
    {
      id: 'knowledge.t1.core_graph_transclusion_live_and_snapshot',
      tier: 1,
      suite: 'knowledge',
      features: [25],
      edgeCases: [],
      title: 'Core Graph (Rummager+Cobweb): id:// URIs, live vs snapshot transclusion & valid <=7d delegated view grant',
      tags: ['knowledge', 'core-graph', 'wasm', 'http'],
      async run(ctx) {
        assertValidAppToml(ctx, 'core-graph');
        const { session } = await openAndValidateWebWasm(ctx, 'core-graph', 1n);
        ctx.assert.assert((await session.verifySnapshotRoundTrip()).ok, 'core-graph wasm snapshot round-trip');

        const baseUrl = requireAppsHttp(ctx);
        // Seed source & private target objects dynamically via REST API
        for (const obj of [
          { id: 'pub-post', title: 'Public Post', body: 'Public body', owner: 'alice', actor: 'alice', area: 'area:public', object_policy: 'public', managers: ['alice'] },
          { id: 'priv-doc', title: 'SECRET-PROJECT-OMEGA', body: 'TOP-SECRET-TOKEN-99421', owner: 'bob', actor: 'bob', area: 'area:vault-7', object_policy: 'private', managers: ['bob'] },
        ]) {
          const rSeed = await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/object`, {
            method: 'POST',
            body: obj,
          });
          ctx.assert.assertEqual(rSeed.status, 200, `core-graph object ${obj.id} seeded`);
        }

        // Create public mutable object
        const rObj1 = await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/object`, {
          method: 'POST',
          body: { id: 'cg-doc-1', title: 'Live Source', body: 'Version 1 text', owner: 'alice', actor: 'alice', object_policy: 'public' },
        });
        ctx.assert.assertEqual(rObj1.json().uri, 'id://cg-doc-1', 'D1 id:// URI format');

        // Edit source to Version 2
        await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/object`, {
          method: 'POST',
          body: { id: 'cg-doc-1', title: 'Live Source', body: 'Version 2 UPDATED', owner: 'alice', object_policy: 'public' },
        });

        // Transclude BOTH a live embed and a snapshot embed pinned at Version 1, plus a valid delegated grant
        const now = 1_700_000_000;
        const rTr = await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/transclude`, {
          method: 'POST',
          body: {
            viewer: 'outsider',
            source_id: 'pub-post',
            delegated_views_enabled: true,
            now,
            embeds: [
              { link_id: 'lnk-live', target_id: 'cg-doc-1', kind: 'live' },
              { link_id: 'lnk-snap', target_id: 'cg-doc-1', kind: 'snapshot', pinned_body: 'Version 1 text' },
              {
                link_id: 'lnk-granted',
                target_id: 'priv-doc',
                kind: 'snapshot',
                pinned_body: 'Snapshot pinned text',
                grant: {
                  grant_id: 'grant-valid-1',
                  issuer: 'bob',
                  area: 'area:vault-7',
                  link: 'lnk-granted',
                  covers: { object: 'priv-doc' },
                  rights: ['read'],
                  not_before: now - 60,
                  not_after: now + 3 * 86400, // 3 days <= 7 days!
                },
              },
            ],
          },
        });
        ctx.assert.assertEqual(rTr.status, 200, 'transclusion succeeds');
        const slots = rTr.json().slots;
        ctx.assert.assertEqual(slots[0].body, 'Version 2 UPDATED', 'live embed tracks source edits');
        ctx.assert.assertEqual(slots[1].body, 'Version 1 text', 'snapshot embed stays pinned to Version 1');
        ctx.assert.assertEqual(slots[2].status, 'shown', 'valid delegated grant shows snapshot slot');
        ctx.assert.assertEqual(slots[2].via, 'grant-valid-1', 'granted slot carries via grant_id');
        ctx.assert.assertEqual(slots[2].edited, undefined, 'granted slot leaks zero edited badge');
      },
    },

    // 5. Mind Map & Sketch T1 (#26, #27)
    {
      id: 'knowledge.t1.mind_map_stable_ids_and_sketch_strokes',
      tier: 1,
      suite: 'knowledge',
      features: [26, 27],
      edgeCases: [],
      title: 'Mind Map stable-ID U/V ("Archive") cross-link/reparent/rename & Sketch draft/confirm/undo/copy/pressure honesty',
      tags: ['knowledge', 'mind-map', 'sketch', 'wasm'],
      async run(ctx) {
        // --- Mind Map (#26) ---
        assertValidAppToml(ctx, 'mind-map');
        const { session: mm } = await openAndValidateWebWasm(ctx, 'mind-map', 1n);
        const initNodes = mm.records().nodes;
        ctx.assert.assertEqual(initNodes.find((n) => n.id === 'U').name, 'Archive', 'U starts named Archive');
        ctx.assert.assertEqual(initNodes.find((n) => n.id === 'V').name, 'Archive', 'V starts named Archive');

        mm.update(1, JSON.stringify({ kind: 'AddCrossLink', source: 'U', target: 'V', event: 'l1' }));
        ctx.assert.assertEqual(mm.records().outcome, 'linked', 'cross-link U->V linked');
        mm.update(1, JSON.stringify({ kind: 'Reparent', id: 'U', new_parent: 'Q', event: 'p1' }));
        ctx.assert.assertEqual(mm.records().outcome, 'moved', 'reparent U under Q moved');
        mm.update(1, JSON.stringify({ kind: 'Rename', id: 'U', name: 'Inbox', event: 'r1' }));
        const mmRec = mm.records();
        ctx.assert.assertEqual(mmRec.outcome, 'renamed', 'rename U -> Inbox');
        ctx.assert.assertEqual(mmRec.nodes.find((n) => n.id === 'U').name, 'Inbox', 'U renamed to Inbox');
        ctx.assert.assertEqual(mmRec.nodes.find((n) => n.id === 'U').parent, 'Q', 'U parent is Q');
        ctx.assert.assertEqual(mmRec.nodes.find((n) => n.id === 'V').name, 'Archive', 'distinct sibling V stays Archive!');
        ctx.assert.assertEqual(mmRec.nodes.find((n) => n.id === 'V').parent, 'R', 'V parent unchanged');
        ctx.assert.assertDeepEqual(mmRec.cross_links, [{ from: 'U', to: 'V' }], 'cross-link preserved');
        ctx.assert.assert((await mm.verifySnapshotRoundTrip()).ok, 'mind-map snapshot round-trip');
        const mmFresh = await ctx.probes.wasm.WasmAppSession.open(mm.bytes, { prefix: 'web', seed: 1n });
        ctx.assert.assert(mmFresh.verifyMalformedRestoreTotal().ok, 'mind-map malformed restore total');

        // --- Sketch (#27) ---
        assertValidAppToml(ctx, 'sketch');
        const { session: sk } = await openAndValidateWebWasm(ctx, 'sketch', 1n);
        // Transient draft MUST be preview-only and NEVER appear in visible_strokes!
        sk.update(1, JSON.stringify({ kind: 'BeginDraft', x: 10, y: 20 }));
        ctx.assert.assertEqual(sk.records().outcome, 'preview-only', 'BeginDraft preview-only');
        ctx.assert.assertEqual(sk.records().visible_strokes.length, 0, 'draft not in visible_strokes');
        sk.update(1, JSON.stringify({ kind: 'AppendDraftVertices', x: 15, y: 25 }));
        ctx.assert.assertEqual(sk.records().visible_strokes.length, 0, 'draft vertices still preview-only');

        // ConfirmStroke with non-stylus mouse instrument -> pressure MUST be null (pressure honesty!)
        sk.update(1, JSON.stringify({ kind: 'ConfirmStroke', id: 'A.1', event: 'add1', instrument: 'mouse' }));
        let skRec = sk.records();
        ctx.assert.assertEqual(skRec.outcome, 'confirmed', 'A.1 confirmed');
        ctx.assert.assertEqual(skRec.visible_strokes.length, 1, '1 visible stroke');
        ctx.assert.assertEqual(skRec.visible_strokes[0].pressure, null, 'non-stylus stroke must NOT fabricate pressure');

        // UndoOwnStroke by author 1 -> tombstoned
        sk.update(1, JSON.stringify({ kind: 'UndoOwnStroke', id: 'A.1', event: 'u1' }));
        skRec = sk.records();
        ctx.assert.assertEqual(skRec.outcome, 'undone', 'author undo succeeds');
        ctx.assert.assertEqual(skRec.visible_strokes.length, 0, 'A.1 removed from visible_strokes');
        ctx.assert.assertDeepEqual(skRec.tombstones, ['A.1'], 'A.1 in tombstones');

        // Redeliver u1 -> already-folded
        sk.update(1, JSON.stringify({ kind: 'Redeliver', ref: 'u1' }));
        ctx.assert.assertEqual(sk.records().outcome, 'already-folded', 'Redeliver u1 -> already-folded');

        // CopyOwnStroke (redo-as-new-stroke with copy_of provenance!)
        sk.update(1, JSON.stringify({ kind: 'CopyOwnStroke', id: 'A.2', copy_of: 'A.1', event: 'copy1' }));
        skRec = sk.records();
        ctx.assert.assertEqual(skRec.outcome, 'copied', 'CopyOwnStroke succeeds');
        ctx.assert.assertEqual(skRec.visible_strokes.length, 1, 'A.2 visible');
        ctx.assert.assertEqual(skRec.visible_strokes[0].id, 'A.2', 'new stroke id A.2');
        ctx.assert.assertEqual(skRec.visible_strokes[0].copy_of, 'A.1', 'copy_of provenance preserved');
        ctx.assert.assert((await sk.verifySnapshotRoundTrip()).ok, 'sketch snapshot round-trip');
        const skFresh = await ctx.probes.wasm.WasmAppSession.open(sk.bytes, { prefix: 'web', seed: 1n });
        ctx.assert.assert(skFresh.verifyMalformedRestoreTotal().ok, 'sketch malformed restore total');
      },
    },

    // 6. Interchange Export & Per-Object Talk Page T1 (#28, #29)
    {
      id: 'knowledge.t1.interchange_export_and_talk_page_changelog',
      tier: 1,
      suite: 'knowledge',
      features: [28, 29],
      edgeCases: [],
      title: 'Interchange Export (id-interchange/v1 lossless round-trip) & Talk Page pinned-version carry-forward + hash chain',
      tags: ['knowledge', 'interchange', 'talk-page', 'http', 'crypto'],
      async run(ctx) {
        const baseUrl = requireAppsHttp(ctx);

        // --- Interchange Export & Re-import Round-Trip (#28) ---
        for (const obj of [
          {
            id: 'p1',
            namespace: 'work',
            title: 'Café / 東京',
            body: 'Hello [[p2]]',
            tags: ['notes'],
            owner: 'alice',
            actor: 'alice',
            object_policy: 'public',
            revision: 'rev-1',
            attachment: { name: 'diagram.txt', body: 'Diagram content' },
          },
          {
            id: 'p2',
            namespace: 'personal',
            title: 'Café / 東京',
            body: 'Same title in second namespace',
            tags: ['notes'],
            owner: 'alice',
            actor: 'alice',
            object_policy: 'public',
            revision: 'rev-2',
          },
        ]) {
          const rObj = await ctx.probes.http.httpRequest(`${baseUrl}/api/interchange/object`, {
            method: 'POST',
            body: obj,
          });
          ctx.assert.assertEqual(rObj.status, 200, `interchange object ${obj.id} seeded`);
        }
        const expDir = ctx.mkTempDir('interchange-t1-');
        const rExp = await ctx.probes.http.httpRequest(`${baseUrl}/api/interchange/export`, {
          method: 'POST',
          body: { actor: 'alice', out_dir: expDir, profile: 'obsidian', object_ids: ['p1', 'p2'] },
        });
        ctx.assert.assertEqual(rExp.status, 200, 'interchange export succeeds');
        const manifest = rExp.json().manifest;
        ctx.assert.assertEqual(manifest.schema, 'id-interchange/v1', 'canonical manifest schema id-interchange/v1');
        // Two notes with identical UTF-8 NFC title "Café / 東京" in distinct namespaces stay distinct via _id_export_id!
        ctx.assert.assertEqual(manifest.exported.length, 2, 'alice exports 2 readable notes');
        ctx.assert.assertEqual(manifest.exported[0].title, 'Café / 東京', 'NFC UTF-8 title preserved');
        ctx.assert.assertNotEqual(manifest.exported[0].export_id, manifest.exported[1].export_id, 'distinct _id_export_id for same-title notes');
        ctx.assert.assertFileExists(path.join(expDir, 'manifest.json'), 'manifest.json written');
        ctx.assert.assertFileExists(path.join(expDir, manifest.exported[0].attachment), 'attachment exported under _attachments/');

        const rReimp = await ctx.probes.http.httpRequest(`${baseUrl}/api/interchange/import`, {
          method: 'POST',
          body: { in_dir: expDir },
        });
        ctx.assert.assertEqual(rReimp.status, 200, 'interchange re-import succeeds');
        ctx.assert.assertEqual(rReimp.json().imported.length, 2, 'lossless round-trip count');
        ctx.assert.assertIncludes(rReimp.json().imported[0].md, '_id_export_id: p1', 'YAML frontmatter _id_export_id preserved');

        // --- Per-Object Talk Page & Changelog (#29) ---
        const alice = makeEd25519Identity();
        const v1Core = { domain: 'id.changelog-entry/v1', object_id: 'doc-spec', version_id: 'v1', succeeds: null, author: 'alice', summary: 'Initial spec' };
        const rV1 = await ctx.probes.http.httpRequest(`${baseUrl}/api/talk-page/version`, {
          method: 'POST',
          body: { ...v1Core, role: 'maintainer', signature: alice.sign(v1Core), pubkey: alice.pubkey },
        });
        ctx.assert.assertEqual(rV1.status, 200, 'version v1 created');

        const p1Draft = { domain: 'id.talk-post/v1', kind: 'talk.post.v1', object_id: 'doc-spec', version_id: 'v1', parent_post_id: null, supersedes: null, author: 'alice', body: 'Review comment on v1' };
        const rTp1 = await ctx.probes.http.httpRequest(`${baseUrl}/api/talk-page/post`, {
          method: 'POST',
          body: { post_id: 'tp-t1-1', ...p1Draft, signature: alice.sign(p1Draft), pubkey: alice.pubkey },
        });
        ctx.assert.assertEqual(rTp1.status, 200, 'signed TalkPost pinned to v1 accepted');

        // Same author supersedes own post
        const p2Draft = { domain: 'id.talk-post/v1', kind: 'talk.post.v1', object_id: 'doc-spec', version_id: 'v1', parent_post_id: null, supersedes: 'tp-t1-1', author: 'alice', body: 'Clarified v1 comment' };
        const rTp2 = await ctx.probes.http.httpRequest(`${baseUrl}/api/talk-page/post`, {
          method: 'POST',
          body: { post_id: 'tp-t1-2', ...p2Draft, signature: alice.sign(p2Draft), pubkey: alice.pubkey },
        });
        ctx.assert.assertEqual(rTp2.status, 200, 'same-author supersede accepted');

        // Create successor version v2 -> v1 comments carry forward with explicit original-version attribution badge!
        const v2Core = { domain: 'id.changelog-entry/v1', object_id: 'doc-spec', version_id: 'v2', succeeds: 'v1', author: 'alice', summary: 'Update spec' };
        await ctx.probes.http.httpRequest(`${baseUrl}/api/talk-page/version`, {
          method: 'POST',
          body: { ...v2Core, role: 'maintainer', signature: alice.sign(v2Core), pubkey: alice.pubkey },
        });
        const rViewV2 = await ctx.probes.http.httpRequest(`${baseUrl}/api/talk-page/view?object_id=doc-spec&version_id=v2`);
        const carried = rViewV2.json().posts.find((p) => p.post_id === 'tp-t1-1');
        ctx.assert.assert(carried, 'v1 comment carried forward onto v2 view');
        ctx.assert.assertEqual(carried.pinned_version, 'v1', 'comment remains pinned to v1');
        ctx.assert.assertEqual(carried.carried_from, 'v1', 'carry-forward attribution badge cites v1');

        // Redaction drops body while keeping body_hash, signature, and rendering Tombstone
        const origBodyHash = carried.body_hash;
        const rRed = await ctx.probes.http.httpRequest(`${baseUrl}/api/talk-page/redact`, {
          method: 'POST',
          body: { post_id: 'tp-t1-1', reason: 'pii_removal' },
        });
        ctx.assert.assertEqual(rRed.json().post.body, null, 'redaction drops body');
        ctx.assert.assertEqual(rRed.json().post.tombstone, true, 'redaction marks tombstone');
        ctx.assert.assertEqual(rRed.json().post.body_hash, origBodyHash, 'redaction preserves body_hash');

        // Changelog hash chain verifies intact
        const rChain = await ctx.probes.http.httpRequest(`${baseUrl}/api/talk-page/verify-chain`, { method: 'POST', body: {} });
        ctx.assert.assertEqual(rChain.json().ok, true, 'changelog hash chain verifies ok');
      },
    },

    // 7. Edge Case #11 (#17070) — Real Headless Chrome CDP Offline Draft Reopen #save-btn Enabled!
    {
      id: 'knowledge.t2.obsidian_offline_draft_save_btn_cdp_17070',
      tier: 2,
      suite: 'knowledge',
      features: [23],
      edgeCases: ['#11'],
      title: 'Obsidian #17070 (EC #11): real headless Chrome CDP offline draft save, reopen & #save-btn enabled + sync',
      tags: ['knowledge', 'obsidian', 'cdp', 'chrome', '17070'],
      async run(ctx) {
        requireAppTarget(ctx, 'obsidian');
        const baseUrl = requireAppsHttp(ctx);
        const docId = 'note-17070';
        const editorUrl = `${baseUrl}/obsidian/editor?doc=${encodeURIComponent(docId)}`;
        const draftBody = '---\ntitle: Offline Draft 17070\n---\nRecovered body Café 東京 🚀';
        const opTimeout = Math.min(12000, Math.max(4000, ctx.timeoutMs - 4000));

        let browser = null;
        try {
          browser = await ctx.probes.dom.launchBrowser({ timeoutMs: opTimeout });
          const page = await browser.openPage(editorUrl, { width: 1280, height: 800, timeoutMs: opTimeout });

          // 1. Wait for editor DOM and edit content
          await page.waitForSelector('#editor-container', { visible: true, timeoutMs: opTimeout });
          await page.waitForSelector('#editor-input', { visible: true, timeoutMs: opTimeout });
          await page.waitForSelector('#save-btn', { visible: true, timeoutMs: opTimeout });
          await page.waitForFunction(
            "(() => { const s = document.querySelector('#draft-status')?.textContent || ''; const b = document.querySelector('#save-btn'); return s !== 'init' && Boolean(b) && !b.disabled; })()",
            { timeoutMs: opTimeout, label: 'obsidian editor initial init ready' },
          );
          await page.fill('#editor-input', draftBody);

          // 2. Simulate REAL offline network condition via CDP Network.emulateNetworkConditions
          await page.cdp.send('Network.enable');
          await page.cdp.send('Network.emulateNetworkConditions', {
            offline: true,
            latency: 0,
            downloadThroughput: 0,
            uploadThroughput: 0,
          });

          // Click Save while offline -> client catches network failure and persists draft in localStorage
          await page.click('#save-btn');
          const offlineStatus = await waitForEval(
            page,
            "document.querySelector('#draft-status')?.textContent || ''",
            (v) => v === 'offline-draft-saved',
            4000,
          );
          ctx.assert.assertEqual(offlineStatus, 'offline-draft-saved', 'offline save persists local draft');
          const storedDraft = await page.evaluate(`localStorage.getItem(${JSON.stringify('id_offline_draft:' + docId)})`);
          ctx.assert.assertEqual(storedDraft, draftBody, 'offline draft persisted verbatim in localStorage');

          // 3. Restore network online & REOPEN document URL!
          await page.cdp.send('Network.emulateNetworkConditions', {
            offline: false,
            latency: 0,
            downloadThroughput: -1,
            uploadThroughput: -1,
          });
          await page.goto(editorUrl, { timeoutMs: opTimeout });
          await page.waitForSelector('#editor-container', { visible: true, timeoutMs: opTimeout });
          await page.waitForSelector('#save-btn', { visible: true, timeoutMs: opTimeout });

          // Verify recovered draft restored into editor
          const restoredVal = await waitForEval(
            page,
            "document.querySelector('#editor-input')?.value || ''",
            (v) => v === draftBody,
            4000,
          );
          ctx.assert.assertEqual(restoredVal, draftBody, 'reopened editor restores offline draft content');

          // 4. CRITICAL #17070 DUAL ASSERTION: #save-btn MUST become enabled (NOT stuck disabled!)
          const btnState = await waitForEval(
            page,
            "(() => { const b = document.querySelector('#save-btn'); return b ? { exists: true, disabled: Boolean(b.disabled), hasAttr: b.hasAttribute('disabled') } : { exists: false }; })()",
            (s) => s && s.exists && s.disabled === false && s.hasAttr === false,
            3000,
          );
          ctx.assert.assertEqual(btnState.exists, true, '#save-btn exists on reopen');
          ctx.assert.assertEqual(btnState.disabled, false, '#17070: #save-btn DOM .disabled MUST be false after offline draft reopen');
          ctx.assert.assertEqual(btnState.hasAttr, false, '#17070: #save-btn MUST NOT carry disabled attribute');

          const btnInfo = await page.queryInfo('#save-btn');
          ctx.assert.assertEqual('disabled' in btnInfo.attrs, false, '#17070: queryInfo(#save-btn).attrs must NOT contain disabled');

          // 5. Click #save-btn to sync recovered draft to server & verify server persisted it!
          await page.click('#save-btn');
          const saveStatus = await waitForEval(
            page,
            "document.querySelector('#save-status')?.textContent || ''",
            (v) => v === 'saved',
            4000,
          );
          ctx.assert.assertEqual(saveStatus, 'saved', 'clicking #save-btn syncs recovered draft');

          const rVerify = await ctx.probes.http.httpRequest(`${baseUrl}/api/obsidian/notes/${encodeURIComponent(docId)}`);
          ctx.assert.assertEqual(rVerify.status, 200, 'server note readable after sync');
          ctx.assert.assertEqual(rVerify.json().content, draftBody, 'server persisted exact recovered draft');

          ctx.assert.assertDeepEqual(page.getPageErrors(), [], 'zero uncaught browser JS errors during #17070 flow');
        } finally {
          if (browser) await browser.close();
        }
      },
    },

    // 8. Obsidian Frontmatter Edge Cases & Roc Nightly Multi-Line UTF-8 Stress (#23, #28)
    {
      id: 'knowledge.t2.obsidian_frontmatter_edge_cases_and_roc_utf8',
      tier: 2,
      suite: 'knowledge',
      features: [23, 28],
      edgeCases: [],
      title: 'Obsidian frontmatter edge cases (mid-doc/unclosed ---, MisplacedNode) & Roc nightly multi-segment UTF-8 stress',
      tags: ['knowledge', 'obsidian', 'frontmatter', 'utf8', 'roc-nightly'],
      async run(ctx) {
        const baseUrl = requireAppsHttp(ctx);

        // 1. Mid-document --- stays horizontal_rule (NOT front_matter)
        const rMid = await ctx.probes.http.httpRequest(`${baseUrl}/api/obsidian/notes/edge-mid`, {
          method: 'POST',
          body: { content: 'Intro paragraph\n---\nSecond section' },
        });
        ctx.assert.assertEqual(rMid.status, 200, 'mid-doc --- saved');
        ctx.assert.assert(!rMid.json().ast.content.some((n) => n.type === 'front_matter'), 'mid-doc --- is NOT front_matter');
        ctx.assert.assert(rMid.json().ast.content.some((n) => n.type === 'horizontal_rule'), 'mid-doc --- stays horizontal_rule');

        // 2. Unclosed leading --- stays horizontal_rule
        const rUnc = await ctx.probes.http.httpRequest(`${baseUrl}/api/obsidian/notes/edge-unclosed`, {
          method: 'POST',
          body: { content: '---\ntitle: no closing fence' },
        });
        ctx.assert.assertEqual(rUnc.json().ast.content[0].type, 'horizontal_rule', 'unclosed leading --- stays horizontal_rule');

        // 3. Misplaced front_matter (not first child of doc) rejected with MisplacedNode!
        const rMis = await ctx.probes.http.httpRequest(`${baseUrl}/api/obsidian/notes/edge-misplaced`, {
          method: 'POST',
          body: {
            ast: {
              type: 'doc',
              content: [
                { type: 'paragraph', text: 'first' },
                { type: 'front_matter', raw: 'title: misplaced' },
              ],
            },
          },
        });
        ctx.assert.assertEqual(rMis.status, 400, 'misplaced front_matter rejected');
        ctx.assert.assertEqual(rMis.json().error, 'MisplacedNode', 'exact MisplacedNode error');

        // 4. Roc nightly multi-segment UTF-8 stress (>120B, 5+ newline/delimiter segments) across HTTP + WASM snapshot/restore!
        const stressMd =
          '---\ntitle: Café / 東京 🚀\ntags: [αβγ, 棋盤, zettel-seg2, notes-seg3, archive-seg4]\n---\n\nLine-1 naïve\nLine-2 [[Café / 東京]]\nLine-3 seg3-intact-verify-tail\n';
        ctx.assert.assert(Buffer.byteLength(stressMd, 'utf8') > 120, 'stress payload > 120 UTF-8 bytes');

        const rUtf8 = await ctx.probes.http.httpRequest(`${baseUrl}/api/obsidian/notes/utf8-stress`, {
          method: 'POST',
          body: { content: stressMd },
        });
        ctx.assert.assertEqual(rUtf8.json().content, stressMd, 'Obsidian HTTP preserves multi-segment UTF-8 verbatim');

        const { session } = await openAndValidateWebWasm(ctx, 'obsidian', 1n);
        session.update(1, stressMd);
        const snap = session.snapshot();
        const fresh = await ctx.probes.wasm.WasmAppSession.open(session.bytes, { prefix: 'web', seed: 1n });
        fresh.restore(snap);
        ctx.assert.assertEqual(fresh.records().last_payload, stressMd, 'Obsidian WASM snapshot/restore preserves >120B multi-segment UTF-8 verbatim');
        ctx.assert.assertNotIncludes(fresh.recordsRaw(), '\uFFFD', 'zero U+FFFD corruption');
        ctx.assert.assertZeroEscBytes(fresh.recordsRaw(), 'zero ESC bytes');
      },
    },

    // 9. Edge Case #6 — Core Graph D2 Private Transclusion Capability Leak Matrix A1-A10 (#25)
    {
      id: 'knowledge.t2.core_graph_d2_private_transclusion_a1_a10',
      tier: 2,
      suite: 'knowledge',
      features: [25],
      edgeCases: ['#6'],
      title: 'Core Graph D2 (EC #6): ALL 10 Private Transclusion Attacks A1-A10 with zero metadata/count leak',
      tags: ['knowledge', 'core-graph', 'd2', 'security', 'negative'],
      async run(ctx) {
        const baseUrl = requireAppsHttp(ctx);
        const now = 1_700_000_000;
        const assertNoPrivateLeaks = (rawText, label) => {
          for (const secret of [
            'SECRET-PROJECT-OMEGA',
            'TOP-SECRET-TOKEN-99421',
            'private-vault',
            'area:vault-7',
            'hidden_count',
            'hiddenCount',
          ]) {
            ctx.assert.assertNotIncludes(rawText, secret, `${label} MUST NOT leak "${secret}"`);
          }
        };

        // Seed Core Graph objects & collection dynamically via REST APIs
        for (const obj of [
          { id: 'pub-post', title: 'Public Post', body: 'Public body', owner: 'alice', actor: 'alice', area: 'area:public', object_policy: 'public', managers: ['alice'] },
          { id: 'priv-doc', title: 'SECRET-PROJECT-OMEGA', body: 'TOP-SECRET-TOKEN-99421', owner: 'bob', actor: 'bob', area: 'area:vault-7', object_policy: 'private', managers: ['bob'] },
          { id: 'priv-inner', title: 'INNER-SECRET-DELTA', body: 'INNER-SECRET-VALUE-777', owner: 'carol', actor: 'carol', area: 'area:vault-9', object_policy: 'private', managers: ['carol'] },
          {
            id: 'priv-outer-with-inner',
            title: 'Outer Granted Doc',
            body: 'Outer granted content',
            owner: 'bob',
            actor: 'bob',
            area: 'area:vault-7',
            object_policy: 'private',
            managers: ['bob'],
            inner_embeds: [{ link_id: 'inner-link-1', target_id: 'priv-inner', kind: 'snapshot' }],
          },
          { id: 'pub-item', title: 'Public Item', body: 'Visible member', owner: 'alice', actor: 'alice', area: 'area:public', object_policy: 'public', managers: ['alice'] },
          { id: 'priv-member-new', title: 'POST-GRANT-SECRET-MEMBER', body: 'ADDED-LATER-SECRET', owner: 'bob', actor: 'bob', area: 'area:vault-7', object_policy: 'private', managers: ['bob'] },
        ]) {
          const rObj = await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/object`, {
            method: 'POST',
            body: obj,
          });
          ctx.assert.assertEqual(rObj.status, 200, `core-graph object ${obj.id} seeded`);
        }
        const rColMixed = await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/collection`, {
          method: 'POST',
          body: { id: 'col-mixed', owner: 'bob', actor: 'bob', area: 'area:vault-7', managers: ['bob'], members: ['pub-item', 'priv-doc'] },
        });
        ctx.assert.assertEqual(rColMixed.status, 200, 'core-graph collection col-mixed seeded');

        // A1: Private doc & collection w/ private member embedded in public post -> unavailable with ZERO mode/scope/title/count leak!
        const rA1 = await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/transclude`, {
          method: 'POST',
          body: {
            viewer: 'outsider',
            source_id: 'pub-post',
            delegated_views_enabled: false,
            now,
            embeds: [
              { link_id: 'a1-doc', target_id: 'priv-doc', kind: 'snapshot' },
              { link_id: 'a1-col', target_id: 'col-mixed', target_kind: 'collection', kind: 'snapshot' },
            ],
          },
        });
        ctx.assert.assertEqual(rA1.status, 200, 'A1 transclude returns 200');
        ctx.assert.assertEqual(rA1.json().slots[0].status, 'unavailable', 'A1 private doc renders unavailable');
        ctx.assert.assertEqual(rA1.json().slots[1].members.length, 1, 'A1 mixed collection shows ONLY public member');
        assertNoPrivateLeaks(rA1.text, 'A1');

        // A2: Grant issued by non-manager of target area -> ignored -> unavailable
        const rA2 = await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/transclude`, {
          method: 'POST',
          body: {
            viewer: 'outsider',
            source_id: 'pub-post',
            delegated_views_enabled: true,
            now,
            embeds: [{
              link_id: 'a2-link',
              target_id: 'priv-doc',
              kind: 'snapshot',
              grant: { grant_id: 'g-a2', issuer: 'alice-not-manager', link: 'a2-link', covers: { object: 'priv-doc' }, rights: ['read'], not_before: now - 10, not_after: now + 3600 },
            }],
          },
        });
        ctx.assert.assertEqual(rA2.json().slots[0].status, 'unavailable', 'A2 non-manager grant ignored');
        assertNoPrivateLeaks(rA2.text, 'A2');

        // A3: View grant on LIVE embed -> refused -> unavailable
        const rA3 = await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/transclude`, {
          method: 'POST',
          body: {
            viewer: 'outsider',
            source_id: 'pub-post',
            delegated_views_enabled: true,
            now,
            embeds: [{
              link_id: 'a3-live',
              target_id: 'priv-doc',
              kind: 'live',
              grant: { grant_id: 'g-a3', issuer: 'bob', link: 'a3-live', covers: { object: 'priv-doc' }, rights: ['read'], not_before: now - 10, not_after: now + 3600 },
            }],
          },
        });
        ctx.assert.assertEqual(rA3.json().slots[0].status, 'unavailable', 'A3 live embed refuses view grant');

        // A4: Grant covers wider than exact pin -> refused -> unavailable
        const rA4 = await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/transclude`, {
          method: 'POST',
          body: {
            viewer: 'outsider',
            source_id: 'pub-post',
            delegated_views_enabled: true,
            now,
            embeds: [{
              link_id: 'a4-wide',
              target_id: 'priv-doc',
              kind: 'snapshot',
              grant: { grant_id: 'g-a4', issuer: 'bob', link: 'a4-wide', covers: { object: 'priv-doc', whole_area: 'area:vault-7' }, rights: ['read'], not_before: now - 10, not_after: now + 3600 },
            }],
          },
        });
        ctx.assert.assertEqual(rA4.json().slots[0].status, 'unavailable', 'A4 overly broad grant refused');

        // A5: Reusing grant bound to link-1 on a second embed link-2 -> unavailable
        const rA5 = await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/transclude`, {
          method: 'POST',
          body: {
            viewer: 'outsider',
            source_id: 'pub-post',
            delegated_views_enabled: true,
            now,
            embeds: [{
              link_id: 'a5-second-link',
              target_id: 'priv-doc',
              kind: 'snapshot',
              grant: { grant_id: 'g-a5', issuer: 'bob', link: 'a5-first-link', covers: { object: 'priv-doc' }, rights: ['read'], not_before: now - 10, not_after: now + 3600 },
            }],
          },
        });
        ctx.assert.assertEqual(rA5.json().slots[0].status, 'unavailable', 'A5 grant cannot be reused on second embed link');

        // A6: Expired grant AND over-long (>7 days) grant window -> unavailable
        const rA6 = await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/transclude`, {
          method: 'POST',
          body: {
            viewer: 'outsider',
            source_id: 'pub-post',
            delegated_views_enabled: true,
            now,
            embeds: [
              {
                link_id: 'a6-expired',
                target_id: 'priv-doc',
                kind: 'snapshot',
                grant: { grant_id: 'g-a6-exp', issuer: 'bob', link: 'a6-expired', covers: { object: 'priv-doc' }, rights: ['read'], not_before: now - 7200, not_after: now - 1 },
              },
              {
                link_id: 'a6-toolong',
                target_id: 'priv-doc',
                kind: 'snapshot',
                grant: { grant_id: 'g-a6-long', issuer: 'bob', link: 'a6-toolong', covers: { object: 'priv-doc' }, rights: ['read'], not_before: now - 10, not_after: now + 8 * 86400 },
              },
            ],
          },
        });
        ctx.assert.assertEqual(rA6.json().slots[0].status, 'unavailable', 'A6 expired grant -> unavailable');
        ctx.assert.assertEqual(rA6.json().slots[1].status, 'unavailable', 'A6 >7 day window refused -> unavailable');

        // A7: Using grant to read target object directly outside embed slot -> 403 unavailable
        const rA7 = await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/direct?id=priv-doc&viewer=outsider&grant_id=grant-valid-1`);
        ctx.assert.assertEqual(rA7.status, 403, 'A7 direct read outside slot refused');
        assertNoPrivateLeaks(rA7.text, 'A7');

        // A8: Private inner doc embedded INSIDE a granted outer doc -> outer shown, inner unavailable!
        const rA8 = await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/transclude`, {
          method: 'POST',
          body: {
            viewer: 'outsider',
            source_id: 'pub-post',
            delegated_views_enabled: true,
            now,
            embeds: [{
              link_id: 'a8-outer',
              target_id: 'priv-outer-with-inner',
              kind: 'snapshot',
              grant: { grant_id: 'g-a8', issuer: 'bob', link: 'a8-outer', covers: { object: 'priv-outer-with-inner' }, rights: ['read'], not_before: now - 10, not_after: now + 3600 },
            }],
          },
        });
        ctx.assert.assertEqual(rA8.json().slots[0].status, 'shown', 'A8 outer granted doc shown');
        ctx.assert.assertEqual(rA8.json().slots[0].inner_slots[0].status, 'unavailable', 'A8 inner private embed checked by viewer own rights -> unavailable');
        ctx.assert.assertNotIncludes(rA8.text, 'INNER-SECRET-DELTA', 'A8 zero inner title leak');
        ctx.assert.assertNotIncludes(rA8.text, 'INNER-SECRET-VALUE-777', 'A8 zero inner content leak');

        // A9: Collection grown with newly nested private member AFTER snapshot grant -> omitted & uncounted!
        const colId = 'col-a9-grow';
        await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/collection`, {
          method: 'POST',
          body: { id: colId, owner: 'bob', actor: 'bob', area: 'area:vault-7', managers: ['bob'], members: ['pub-item', 'priv-doc'] },
        });
        const pinDigest = sha256Hex('pub-item,priv-doc');
        // Grow collection after grant was issued
        await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/collection/add`, {
          method: 'POST',
          body: { id: colId, member_id: 'priv-member-new', actor: 'bob' },
        });
        const rA9 = await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/transclude`, {
          method: 'POST',
          body: {
            viewer: 'outsider',
            source_id: 'pub-post',
            delegated_views_enabled: true,
            now,
            embeds: [{
              link_id: 'a9-col',
              target_id: colId,
              target_kind: 'collection',
              kind: 'snapshot',
              members_digest: pinDigest,
              pinned_members: ['pub-item', 'priv-doc'],
              grant: { grant_id: 'g-a9', issuer: 'bob', link: 'a9-col', covers: { root: colId, members_digest: pinDigest }, rights: ['read'], not_before: now - 10, not_after: now + 3600 },
            }],
          },
        });
        ctx.assert.assertEqual(rA9.json().slots[0].members.length, 2, 'A9 shows ONLY originally pinned 2 members');
        ctx.assert.assertNotIncludes(rA9.text, 'POST-GRANT-SECRET-MEMBER', 'A9 newly nested member omitted & zero-leaked');

        // A10: Delegated views switch OFF (default) -> valid grant ignored, byte-for-byte identical to A1!
        const rA10NoGrant = await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/transclude`, {
          method: 'POST',
          body: {
            viewer: 'outsider',
            source_id: 'pub-post',
            delegated_views_enabled: false,
            now,
            embeds: [{ link_id: 'a10-link', target_id: 'priv-doc', kind: 'snapshot' }],
          },
        });
        const rA10WithGrant = await ctx.probes.http.httpRequest(`${baseUrl}/api/core-graph/transclude`, {
          method: 'POST',
          body: {
            viewer: 'outsider',
            source_id: 'pub-post',
            delegated_views_enabled: false,
            now,
            embeds: [{
              link_id: 'a10-link',
              target_id: 'priv-doc',
              kind: 'snapshot',
              grant: { grant_id: 'g-a10', issuer: 'bob', link: 'a10-link', covers: { object: 'priv-doc' }, rights: ['read'], not_before: now - 10, not_after: now + 3600 },
            }],
          },
        });
        ctx.assert.assertEqual(rA10WithGrant.text, rA10NoGrant.text, 'A10: with delegated views OFF, valid grant response is byte-for-byte identical to A1');
        assertNoPrivateLeaks(rA10WithGrant.text, 'A10');
      },
    },

    // 10. Jira T2 (#24) — Hard DAG cycles (self, 2-node, 3-node) + invalid transitions + unauthorized edit
    {
      id: 'knowledge.t2.jira_dag_cycles_and_invalid_transitions',
      tier: 2,
      suite: 'knowledge',
      features: [24],
      edgeCases: [],
      title: 'Jira T2: reject self-loop, 2-node & 3-node hard DAG cycles, invalid workflow jump & viewer edit',
      tags: ['knowledge', 'jira', 'wasm', 'negative'],
      async run(ctx) {
        const { session } = await openAndValidateWebWasm(ctx, 'jira', 1n);
        session.update(1, JSON.stringify({ kind: 'Create', id: 1 }));
        session.update(1, JSON.stringify({ kind: 'Create', id: 2 }));
        session.update(1, JSON.stringify({ kind: 'Create', id: 3 }));
        session.update(1, JSON.stringify({ kind: 'Link', from: 1, to: 2, type: 'blocks' }));
        session.update(1, JSON.stringify({ kind: 'Link', from: 2, to: 3, type: 'blocks' }));

        const edgesBefore = session.records().dag_edges;
        // 1. Self-loop 1 -> 1 rejected
        session.update(1, JSON.stringify({ kind: 'Link', from: 1, to: 1, type: 'blocks' }));
        ctx.assert.assertEqual(session.records().outcome, 'refused-cycle', 'self-loop rejected');
        // 2. Direct 2-node cycle 2 -> 1 rejected
        session.update(1, JSON.stringify({ kind: 'Link', from: 2, to: 1, type: 'blocks' }));
        ctx.assert.assertEqual(session.records().outcome, 'refused-cycle', '2-node cycle rejected');
        // 3. Transitive 3-node cycle 3 -> 1 rejected!
        session.update(1, JSON.stringify({ kind: 'Link', from: 3, to: 1, type: 'blocks' }));
        ctx.assert.assertEqual(session.records().outcome, 'refused-cycle', '3-node transitive cycle rejected');
        ctx.assert.assertDeepEqual(session.records().dag_edges, edgesBefore, 'DAG unchanged after cycle refusals');

        // 4. Invalid workflow jump backlog -> done directly refused
        session.update(1, JSON.stringify({ kind: 'Move', id: 1, status: 'done' }));
        ctx.assert.assertEqual(session.records().outcome, 'refused-transition', 'backlog->done jump refused');
        ctx.assert.assertEqual(session.records().issues.find((i) => i.id === 1).status, 'backlog', 'status unchanged');

        // 5. Unauthorized field edit by viewer participant refused
        session.update(2, JSON.stringify({ kind: 'Edit', id: 1, role: 'viewer' }));
        ctx.assert.assertEqual(session.records().outcome, 'cap_denied', 'unauthorized viewer edit denied');
      },
    },

    // 11. Mind Map & Sketch T2 (#26, #27)
    {
      id: 'knowledge.t2.mind_map_descendant_cycle_and_sketch_cross_author',
      tier: 2,
      suite: 'knowledge',
      features: [26, 27],
      edgeCases: [],
      title: 'Mind Map descendant/self reparent cycle refusal & Sketch cross-author undo refusal + stylus pressure honesty',
      tags: ['knowledge', 'mind-map', 'sketch', 'wasm', 'negative'],
      async run(ctx) {
        // --- Mind Map descendant & self cycle refusal (#26) ---
        const { session: mm } = await openAndValidateWebWasm(ctx, 'mind-map', 1n);
        mm.update(1, JSON.stringify({ kind: 'Reparent', id: 'U', new_parent: 'Q', event: 'p1' }));
        const treeBefore = mm.records().nodes;
        // Descendant cycle: reparent Q under its own child U -> MUST return refused-cycle and leave tree unchanged!
        mm.update(1, JSON.stringify({ kind: 'Reparent', id: 'Q', new_parent: 'U', event: 'cyc1' }));
        ctx.assert.assertEqual(mm.records().outcome, 'refused-cycle', 'reparenting Q under descendant U MUST return refused-cycle');
        ctx.assert.assertDeepEqual(mm.records().nodes, treeBefore, 'tree unchanged after descendant cycle refusal');
        // Self-cycle U -> U
        mm.update(1, JSON.stringify({ kind: 'Reparent', id: 'U', new_parent: 'U', event: 'cyc2' }));
        ctx.assert.assertEqual(mm.records().outcome, 'refused-cycle', 'self-reparent refused-cycle');
        // Missing node -> refused
        mm.update(1, JSON.stringify({ kind: 'Reparent', id: 'Z', new_parent: 'R', event: 'bad' }));
        ctx.assert.assertEqual(mm.records().outcome, 'refused', 'missing node refused');

        // --- Sketch cross-author undo refusal & stylus pressure honesty (#27) ---
        const { session: sk } = await openAndValidateWebWasm(ctx, 'sketch', 1n);
        sk.update(1, JSON.stringify({ kind: 'BeginDraft', x: 5, y: 6 }));
        sk.update(1, JSON.stringify({ kind: 'ConfirmStroke', id: 'A.1', event: 'add1', instrument: 'stylus', pressure: 750 }));
        // Participant 2 tries to undo Participant 1's stroke A.1 -> MUST be refused!
        sk.update(2, JSON.stringify({ kind: 'UndoOwnStroke', id: 'A.1', event: 'steal-u1' }));
        const rec = sk.records();
        ctx.assert.assertEqual(rec.outcome, 'refused-author', 'cross-author undo MUST be refused');
        ctx.assert.assertEqual(rec.visible_strokes.length, 1, 'A.1 stays visible');
        ctx.assert.assertEqual(rec.tombstones.length, 0, 'A.1 NOT tombstoned by other author');
        ctx.assert.assertDeepEqual(rec.visible_strokes[0].pressure, [750], 'declared stylus pressure preserved accurately');
      },
    },

    // 12. Interchange R1 No-Existence Oracle & R11 Fail-Closed Native Export (#22, #28)
    {
      id: 'knowledge.t2.interchange_fail_closed_native_export_and_acl',
      tier: 2,
      suite: 'knowledge',
      features: [22, 28],
      edgeCases: [],
      title: 'Interchange T2: R1 zero-existence oracle for denied P4, R11 fail-closed native export (0 files written) & R10 tampered archive',
      tags: ['knowledge', 'interchange', 'acl', 'fail-closed', 'negative'],
      async run(ctx) {
        const baseUrl = requireAppsHttp(ctx);

        // Seed Interchange public + private objects and signed closure events via REST APIs
        for (const obj of [
          {
            id: 'p1',
            namespace: 'work',
            title: 'Café / 東京',
            body: 'Hello [[p2]]',
            tags: ['notes'],
            owner: 'alice',
            actor: 'alice',
            object_policy: 'public',
            revision: 'rev-1',
            attachment: { name: 'diagram.txt', body: 'Diagram content' },
          },
          {
            id: 'p2',
            namespace: 'personal',
            title: 'Café / 東京',
            body: 'Same title in second namespace',
            tags: ['notes'],
            owner: 'alice',
            actor: 'alice',
            object_policy: 'public',
            revision: 'rev-2',
          },
          {
            id: 'page-p4-secret',
            namespace: 'vault',
            title: 'PRIVATE-P4-SECRET',
            body: 'CLASSIFIED-BODY-P4',
            tags: ['secret'],
            owner: 'bob',
            actor: 'bob',
            object_policy: 'private',
            revision: 'rev-p4',
            attachment: { name: 'p4-classified.pdf', body: 'PDF-SECRET' },
          },
        ]) {
          const rObj = await ctx.probes.http.httpRequest(`${baseUrl}/api/interchange/object`, {
            method: 'POST',
            body: obj,
          });
          ctx.assert.assertEqual(rObj.status, 200, `interchange object ${obj.id} seeded`);
        }
        for (const ev of [
          { object_id: 'p1', refs: ['p2'] },
          { object_id: 'p2', refs: ['page-p4-secret'] },
        ]) {
          const rEv = await ctx.probes.http.httpRequest(`${baseUrl}/api/interchange/event`, {
            method: 'POST',
            body: ev,
          });
          ctx.assert.assertEqual(rEv.status, 200, `interchange event ${ev.object_id} seeded`);
        }

        // 1. R1: Denied page P4 (PRIVATE-P4-SECRET / page-p4-secret / p4-classified.pdf) 100% absent from interchange export!
        const expDir = ctx.mkTempDir('interchange-r1-');
        const rExp = await ctx.probes.http.httpRequest(`${baseUrl}/api/interchange/export`, {
          method: 'POST',
          body: { actor: 'alice', out_dir: expDir, profile: 'obsidian' },
        });
        ctx.assert.assertEqual(rExp.status, 200, 'interchange export succeeds');
        const allFiles = [];
        const walk = (dir) => {
          for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
            const p = path.join(dir, ent.name);
            if (ent.isDirectory()) walk(p);
            else allFiles.push({ name: ent.name, content: fs.readFileSync(p, 'utf8') });
          }
        };
        walk(expDir);
        const combined = allFiles.map((f) => `${f.name}\n${f.content}`).join('\n');
        for (const forbidden of ['PRIVATE-P4-SECRET', 'page-p4-secret', 'CLASSIFIED-BODY-P4', 'p4-classified.pdf']) {
          ctx.assert.assertNotIncludes(combined, forbidden, `R1 interchange export MUST NOT leak "${forbidden}"`);
        }

        // 2. R11: Disclosure-unsafe native export FAILS CLOSED BEFORE writing ANY payload files!
        const nativeOutDir = ctx.mkTempDir('native-export-');
        const rNat = await ctx.probes.http.httpRequest(`${baseUrl}/api/interchange/native-export`, {
          method: 'POST',
          body: { actor: 'alice', out_dir: nativeOutDir },
        });
        ctx.assert.assertEqual(rNat.status, 403, 'R11 disclosure-unsafe native export MUST refuse');
        ctx.assert.assertNotIncludes(rNat.text, 'PRIVATE-P4-SECRET', 'R11 error leaks zero target title');
        ctx.assert.assertNotIncludes(rNat.text, 'page-p4-secret', 'R11 error leaks zero target ID');
        const writtenFiles = fs.readdirSync(nativeOutDir);
        ctx.assert.assertEqual(writtenFiles.length, 0, `R11 fail-closed native export MUST write 0 files (found: ${JSON.stringify(writtenFiles)})`);

        // 3. R10: Tampered native archive rejected atomically before store mutation; valid restore never widens ACLs
        const key = makeEd25519Identity();
        const archive = { schema: 'id-native-export/v1', objects: [{ id: 'priv-restored', object_policy: 'private' }] };
        const validSig = key.sign(archive);
        const tampered = { ...archive, objects: [{ id: 'priv-restored', object_policy: 'public' }] };
        const rTamp = await ctx.probes.http.httpRequest(`${baseUrl}/api/interchange/native-import`, {
          method: 'POST',
          body: { archive: tampered, signature: validSig, pubkey: key.pubkey },
        });
        ctx.assert.assertEqual(rTamp.status, 400, 'R10 tampered native archive rejected atomically');

        const rValid = await ctx.probes.http.httpRequest(`${baseUrl}/api/interchange/native-import`, {
          method: 'POST',
          body: { archive, signature: validSig, pubkey: key.pubkey },
        });
        ctx.assert.assertEqual(rValid.status, 200, 'valid native archive imported');
        ctx.assert.assertEqual(rValid.json().restored[0].effective_policy, 'private', 'restore NEVER widens ACLs');
      },
    },

    // 13. Per-Object Talk Page T2 (#29)
    {
      id: 'knowledge.t2.talk_page_pinned_version_tamper_and_auth',
      tier: 2,
      suite: 'knowledge',
      features: [29],
      edgeCases: [],
      title: 'Talk Page T2: comments NEVER silently retargeted on new version, cross-author supersede refused, chain tamper & auth',
      tags: ['knowledge', 'talk-page', 'crypto', 'negative'],
      async run(ctx) {
        const baseUrl = requireAppsHttp(ctx);
        const alice = makeEd25519Identity();
        const bob = makeEd25519Identity();

        // Setup v1 + pinned comment + v2 successor
        const v1Core = { domain: 'id.changelog-entry/v1', object_id: 'doc-t2', version_id: 't2-v1', succeeds: null, author: 'alice', summary: 'v1' };
        await ctx.probes.http.httpRequest(`${baseUrl}/api/talk-page/version`, {
          method: 'POST',
          body: { ...v1Core, role: 'maintainer', signature: alice.sign(v1Core), pubkey: alice.pubkey, received_at: 1000 },
        });
        const tpDraft = { domain: 'id.talk-post/v1', kind: 'talk.post.v1', object_id: 'doc-t2', version_id: 't2-v1', parent_post_id: null, supersedes: null, author: 'alice', body: 'Pinned strictly to t2-v1' };
        await ctx.probes.http.httpRequest(`${baseUrl}/api/talk-page/post`, {
          method: 'POST',
          body: { post_id: 'tp-t2-pin', ...tpDraft, signature: alice.sign(tpDraft), pubkey: alice.pubkey },
        });

        const v2Core = { domain: 'id.changelog-entry/v1', object_id: 'doc-t2', version_id: 't2-v2', succeeds: 't2-v1', author: 'alice', summary: 'v2' };
        await ctx.probes.http.httpRequest(`${baseUrl}/api/talk-page/version`, {
          method: 'POST',
          body: { ...v2Core, role: 'maintainer', signature: alice.sign(v2Core), pubkey: alice.pubkey, received_at: 2000 },
        });

        // 1. Comment MUST remain pinned to t2-v1 (NEVER silently retargeted to t2-v2!)
        const rView = await ctx.probes.http.httpRequest(`${baseUrl}/api/talk-page/view?object_id=doc-t2&version_id=t2-v2`);
        const pinPost = rView.json().posts.find((p) => p.post_id === 'tp-t2-pin');
        ctx.assert.assert(pinPost, 'pinned comment visible via carry-forward');
        ctx.assert.assertEqual(pinPost.pinned_version, 't2-v1', 'comment MUST stay pinned to original version t2-v1 (never silently retargeted!)');
        ctx.assert.assertEqual(pinPost.carried_from, 't2-v1', 'explicit carry-forward attribution');

        // 2. Different author attempting to supersede Alice's post MUST be rejected (check_supersedes)
        const badSup = { domain: 'id.talk-post/v1', kind: 'talk.post.v1', object_id: 'doc-t2', version_id: 't2-v1', parent_post_id: null, supersedes: 'tp-t2-pin', author: 'bob', body: 'hijack' };
        const rBadSup = await ctx.probes.http.httpRequest(`${baseUrl}/api/talk-page/post`, {
          method: 'POST',
          body: { post_id: 'tp-t2-hijack', ...badSup, signature: bob.sign(badSup), pubkey: bob.pubkey },
        });
        ctx.assert.assertEqual(rBadSup.status, 403, 'cross-author supersede MUST be rejected');

        // 3. Unauthorized version mutation proposal rejected
        const unauthV = { domain: 'id.changelog-entry/v1', object_id: 'doc-t2', version_id: 't2-v3', succeeds: 't2-v2', author: 'bob', summary: 'unauth' };
        const rUnauth = await ctx.probes.http.httpRequest(`${baseUrl}/api/talk-page/version`, {
          method: 'POST',
          body: { ...unauthV, role: 'viewer', signature: bob.sign(unauthV), pubkey: bob.pubkey },
        });
        ctx.assert.assertEqual(rUnauth.status, 403, 'unauthorized version mutation proposal refused');

        // 4. Tampering with receipt time (received_at) in changelog breaks verify_chain!
        const chain = structuredClone(rView.json().changelog);
        ctx.assert.assert(chain.length >= 2, 'changelog has >= 2 entries');
        chain[0].received_at = Number(chain[0].received_at) + 1;
        const rTampChain = await ctx.probes.http.httpRequest(`${baseUrl}/api/talk-page/verify-chain`, {
          method: 'POST',
          body: { changelog: chain },
        });
        ctx.assert.assertEqual(rTampChain.json().ok, false, 'tampering received_at MUST break verify_chain');
        ctx.assert.assertEqual(rTampChain.json().reason, 'hash_mismatch', 'broken chain reports hash_mismatch');
      },
    },
  ];
}
