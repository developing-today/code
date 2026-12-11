import crypto from 'node:crypto';
import fs from 'node:fs';
import {
  requireAppTarget,
  requireWasmTarget,
} from '../../lib/targets.mjs';

export const suiteMeta = {
  name: 'social',
  description: 'Tier 1 & Tier 2 E2E tests for Social & Communications Apps (Features #14-#21, Roc UTF-8 stress)',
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

async function openAndValidateWasm(ctx, appId, kind = 'web', seed = 1n) {
  const wasmPath = requireWasmTarget(ctx, appId, kind);
  const val = await ctx.probes.wasm.validateWasm(wasmPath, { prefix: kind });
  ctx.assert.assert(val.ok, `${appId}:${kind} WASM validation failed: ${JSON.stringify(val.errors)}`);
  const zi = await ctx.probes.wasm.checkZeroImports(wasmPath);
  ctx.assert.assert(zi.ok, `${appId}:${kind} WASM must have zero imports`);
  const exp = await ctx.probes.wasm.inspectExports(wasmPath, { prefix: kind, requireDiagnostics: true });
  ctx.assert.assert(exp.ok, `${appId}:${kind} WASM exports invalid: ${JSON.stringify(exp.missing)}`);
  const session = await ctx.probes.wasm.WasmAppSession.open(wasmPath, { prefix: kind, seed });
  return { wasmPath, session };
}

// Valid minimal PNG, JPEG, GIF magic-byte payloads
const VALID_PNG = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52]);
const VALID_JPEG = Buffer.from([0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01]);
const VALID_GIF = Buffer.from('GIF89a\x01\x00\x01\x00\x00\x00\x00;', 'binary');

export function getTests() {
  return [
    // 1. IRC T1 (#14)
    {
      id: 'social.t1.irc_chat_commands_links_and_stdio',
      tier: 1,
      suite: 'social',
      features: [14],
      edgeCases: [],
      title: 'IRC / ID Chat: WASM ABI v1, /join /say /reply /quote /attach /hist, cross-app reply & line-stdio',
      tags: ['social', 'irc', 'wasm', 'stdio', 'http'],
      async run(ctx) {
        assertValidAppToml(ctx, 'irc');
        const { session } = await openAndValidateWasm(ctx, 'irc', 'web', 1n);
        session.update(1, '/say hello-wasm');
        ctx.assert.assertEqual(session.records().events, 1, 'irc wasm records event');
        const rt = await session.verifySnapshotRoundTrip();
        ctx.assert.assert(rt.ok, 'irc wasm snapshot round-trip');

        const baseUrl = requireAppsHttp(ctx);
        const rJoin = await ctx.probes.http.httpRequest(`${baseUrl}/api/irc/command`, {
          method: 'POST',
          body: { channel: '#t1-room', author: 'alice', text: '/join #t1-room' },
        });
        ctx.assert.assertEqual(rJoin.status, 200, 'irc /join succeeds');
        ctx.assert.assertIncludes(rJoin.json().roster, 'alice', 'alice in presence roster');

        const rSay = await ctx.probes.http.httpRequest(`${baseUrl}/api/irc/command`, {
          method: 'POST',
          body: { channel: '#t1-room', author: 'alice', cap_write: true, object_id: 'msg-1', text: 'hello room' },
        });
        ctx.assert.assertEqual(rSay.status, 200, 'irc /say with write cap succeeds');

        // D3 reply with context { root, previous }
        const rRep = await ctx.probes.http.httpRequest(`${baseUrl}/api/irc/command`, {
          method: 'POST',
          body: {
            channel: '#t1-room',
            author: 'bob',
            cap_write: true,
            object_id: 'msg-2',
            text: 'replying to msg-1',
            link: { verb: 'reply', target: 'msg-1', context: { root: 'msg-1', previous: ['msg-1'] } },
          },
        });
        ctx.assert.assertEqual(rRep.status, 200, 'D3 reply succeeds');

        // D3 quote with snapshot.digest + unfetched attach placeholder + cross-app reply to global forum ID
        const rQuote = await ctx.probes.http.httpRequest(`${baseUrl}/api/irc/command`, {
          method: 'POST',
          body: {
            channel: '#t1-room',
            author: 'alice',
            cap_write: true,
            object_id: 'msg-3',
            text: 'quoting',
            link: { verb: 'quote', target: 'msg-1', snapshot: { digest: sha256Hex('hello room') } },
          },
        });
        ctx.assert.assertEqual(rQuote.status, 200, 'D3 quote succeeds');

        const rAttach = await ctx.probes.http.httpRequest(`${baseUrl}/api/irc/command`, {
          method: 'POST',
          body: {
            channel: '#t1-room',
            author: 'alice',
            cap_write: true,
            object_id: 'msg-4',
            text: 'attaching',
            link: { verb: 'attach', target: 'media-remote-9', fetched: false },
          },
        });
        ctx.assert.assertEqual(rAttach.status, 200, 'unfetched attachment accepted');
        ctx.assert.assertEqual(rAttach.json().stored.attachment_render.status, 'placeholder', 'unfetched attachment renders placeholder');

        const rCross = await ctx.probes.http.httpRequest(`${baseUrl}/api/irc/command`, {
          method: 'POST',
          body: {
            channel: '#t1-room',
            author: 'bob',
            cap_write: true,
            object_id: 'msg-5',
            text: 'cross-app reply',
            link: { verb: 'reply', target: 'forum-topic-global-42', context: { root: 'forum-topic-global-42', previous: ['forum-topic-global-42'] } },
          },
        });
        ctx.assert.assertEqual(rCross.status, 200, 'cross-app reply succeeds');
        ctx.assert.assertEqual(rCross.json().stored.link.target, 'forum-topic-global-42', 'global ID preserved without remapping');

        // /hist 16
        const rHist = await ctx.probes.http.httpRequest(`${baseUrl}/api/irc/command`, {
          method: 'POST',
          body: { channel: '#t1-room', author: 'alice', history_count: 16 },
        });
        ctx.assert.assertEqual(rHist.status, 200, 'chat.history count=16 succeeds');
        ctx.assert.assert(rHist.json().messages.length >= 5, 'history returns causal stream');

        // Line-stdio verification
        const cmd = requireStdioCommand(ctx, 'irc', 'apps_irc');
        const res = await ctx.probes.stdio.runStdioSession({
          command: cmd.command,
          args: cmd.args,
          cwd: cmd.cwd,
          lines: ['/join #general', '/say hello-stdio', '/hist 4', '/quit'],
          timeoutMs: 8000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(res, { expectExitCode: 0, minLines: 3, label: 'irc stdio' });
        ctx.assert.assertIncludes(res.stdoutText, 'JOINED #general', 'irc stdio joined');
        ctx.assert.assertIncludes(res.stdoutText, 'hello-stdio', 'irc stdio echoed message');
      },
    },

    // 2. phpBB Forums T1 (#15)
    {
      id: 'social.t1.phpbb_forums_nest_replies_themes_freshness',
      tier: 1,
      suite: 'social',
      features: [15],
      edgeCases: [],
      title: 'phpBB Forums: native HTML, sub-board nest, SocialObject replies/quotes/edits, data-only themes & FreshnessToken',
      tags: ['social', 'phpbb', 'wasm', 'http', 'html'],
      async run(ctx) {
        assertValidAppToml(ctx, 'phpbb');
        const { session } = await openAndValidateWasm(ctx, 'phpbb', 'web', 1n);
        ctx.assert.assert((await session.verifySnapshotRoundTrip()).ok, 'phpbb wasm snapshot round-trip');

        const baseUrl = requireAppsHttp(ctx);
        // Native semantic HTML route (zero WASM, zero ESC)
        const rHtml = await ctx.probes.http.httpRequest(`${baseUrl}/phpbb/board/general`);
        ctx.assert.assertEqual(rHtml.status, 200, 'phpBB HTML route 200');
        ctx.probes.http.assertNativeSemanticHtmlNoWasm(rHtml.text);

        // Sub-board nest
        const rBoard = await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/board`, {
          method: 'POST',
          body: { id: 'sub-games', name: 'Games Board', parent: 'general' },
        });
        ctx.assert.assertEqual(rBoard.status, 200, 'sub-board nest created');
        ctx.assert.assertEqual(rBoard.json().board.parent, 'general', 'sub-board parent preserved');

        // Registration-free topic + comment + quote + supersede edit
        const modId = makeEd25519Identity();
        const rTop = await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/topic`, {
          method: 'POST',
          body: { object_id: 'top-t1', board: 'sub-games', author: 'author-pubkey-1', title: 'First Topic', body: 'Hello forum' },
        });
        ctx.assert.assertEqual(rTop.status, 200, 'topic created registration-free');
        ctx.assert.assertEqual(rTop.json().topic.profile, 'topic', 'SocialObject profile=topic');

        const rP1 = await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/post`, {
          method: 'POST',
          body: { topic_id: 'top-t1', object_id: 'p-t1-1', author: 'author-pubkey-2', body: 'First reply' },
        });
        ctx.assert.assertEqual(rP1.status, 200, 'reply created');

        const rP2 = await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/post`, {
          method: 'POST',
          body: {
            topic_id: 'top-t1',
            object_id: 'p-t1-2',
            author: 'author-pubkey-2',
            parent_ref: 'p-t1-1',
            succeeds_ref: 'p-t1-1',
            quote_digest: sha256Hex('First reply'),
            body: 'Edited with quote',
          },
        });
        ctx.assert.assertEqual(rP2.status, 200, 'quote+supersede post created');

        // Moderation (pin) with signed moderator credential -> append-only audit log
        const modPayload = { topic_id: 'top-t1', post_id: null, action: 'pin', moderator: 'mod-1' };
        const rMod = await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/moderate`, {
          method: 'POST',
          body: { ...modPayload, role: 'moderator', signature: modId.sign(modPayload), pubkey: modId.pubkey },
        });
        ctx.assert.assertEqual(rMod.status, 200, 'signed moderator pin accepted');

        // Data-only theme accepted
        const rTheme = await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/theme`, {
          method: 'POST',
          body: { name: 'solarized-data', tokens: { bg: '#002b36', fg: '#eee8d5' }, layout: 'two-col', assets: [] },
        });
        ctx.assert.assertEqual(rTheme.status, 200, 'data-only theme accepted');
        ctx.assert.assertEqual(rTheme.json().theme.executable, false, 'theme is data-only');

        // FreshnessToken: nothing-new then delta after new post!
        const rView = await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/view?topic_id=top-t1`);
        ctx.assert.assertEqual(rView.status, 200, 'topic view 200');
        const tok = rView.json().freshness_token;
        ctx.assert.assert(tok && typeof tok.signature === 'string', 'FreshnessToken signed');
        ctx.assert.assert(rView.json().audit_log.length >= 1, 'append-only moderation audit log visible');

        const rPoll1 = await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/poll`, { method: 'POST', body: { token: tok } });
        ctx.assert.assertEqual(rPoll1.json().status, 'nothing-new', 'unchanged frontier -> nothing-new');

        await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/post`, {
          method: 'POST',
          body: { topic_id: 'top-t1', author: 'author-pubkey-3', body: 'New post triggers delta' },
        });
        const rPoll2 = await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/poll`, { method: 'POST', body: { token: tok } });
        ctx.assert.assertEqual(rPoll2.json().status, 'delta', 'new post -> delta');
      },
    },

    // 3. Twitter / Microblog & ATProto T1 (#16)
    {
      id: 'social.t1.twitter_microblog_quotes_and_atproto_verify',
      tier: 1,
      suite: 'social',
      features: [16],
      edgeCases: [],
      title: 'Twitter / Microblog: timeline merge order, petname override, hashtags & verified ATProto CAR/DID/MST',
      tags: ['social', 'twitter', 'atproto', 'wasm', 'http', 'crypto'],
      async run(ctx) {
        assertValidAppToml(ctx, 'twitter');
        const { session } = await openAndValidateWasm(ctx, 'twitter', 'web', 1n);
        ctx.assert.assert((await session.verifySnapshotRoundTrip()).ok, 'twitter wasm snapshot round-trip');

        const baseUrl = requireAppsHttp(ctx);
        // Compose posts + quote + hashtag search + deterministic (source_append_seq, source_id) merge
        await ctx.probes.http.httpRequest(`${baseUrl}/api/twitter/post`, {
          method: 'POST',
          body: { id: 'tw-b', author: 'bob', source_append_seq: 10, source_id: 'src-b', body: 'Hello #idworld from Bob' },
        });
        await ctx.probes.http.httpRequest(`${baseUrl}/api/twitter/post`, {
          method: 'POST',
          body: { id: 'tw-a', author: 'alice', source_append_seq: 10, source_id: 'src-a', body: 'Hello #idworld from Alice', quote: { target: 'tw-b', digest: sha256Hex('Hello #idworld from Bob') } },
        });
        const rTl = await ctx.probes.http.httpRequest(`${baseUrl}/api/twitter/timeline?hashtag=idworld`);
        ctx.assert.assertEqual(rTl.status, 200, 'timeline fetch 200');
        const items = rTl.json().items;
        ctx.assert.assert(items.length >= 2, 'hashtag filter returns matching posts');
        const idxA = items.findIndex((x) => x.id === 'tw-a');
        const idxB = items.findIndex((x) => x.id === 'tw-b');
        ctx.assert.assert(idxA >= 0 && idxB >= 0 && idxA < idxB, 'tie-break (source_append_seq, source_id) puts src-a before src-b');

        // Viewer petname overrides self-claimed display name (#9128 §4)
        const rSetProf = await ctx.probes.http.httpRequest(`${baseUrl}/api/twitter/profile`, {
          method: 'POST',
          body: { did: 'did:plc:alice', display_name: 'SelfClaimedAlice' },
        });
        ctx.assert.assertEqual(rSetProf.status, 200, 'twitter profile upsert succeeds');
        await ctx.probes.http.httpRequest(`${baseUrl}/api/twitter/petname`, {
          method: 'POST',
          body: { viewer: 'bob', target_did: 'did:plc:alice', petname: 'Alice (Verified Peer)' },
        });
        const rProf = await ctx.probes.http.httpRequest(`${baseUrl}/api/twitter/profile?viewer=bob&did=did:plc:alice`);
        ctx.assert.assertEqual(rProf.json().self_claimed_name, 'SelfClaimedAlice', 'self-claimed profile preserved');
        ctx.assert.assertEqual(rProf.json().rendered_name, 'Alice (Verified Peer)', 'viewer petname overrides self-claimed display name');
        ctx.assert.assertEqual(rProf.json().is_petname, true, 'petname flag set');

        // Verified ATProto CAR v1 + did:plc audit log + Ed25519 commit signature + MST + unknown lexicon verbatim
        const repoKey = makeEd25519Identity();
        const customRec = { $type: 'app.custom.unknown.lexicon', text: 'Preserve verbatim!', extra: [1, 2, 3] };
        const blkBytes = Buffer.from(JSON.stringify(customRec), 'utf8');
        const commit = { did: 'did:plc:alice123', rev: 5, data: sha256Hex(blkBytes) };
        const rAtp = await ctx.probes.http.httpRequest(`${baseUrl}/api/twitter/atproto/verify`, {
          method: 'POST',
          body: {
            did: 'did:plc:alice123',
            pubkey: repoKey.pubkey,
            audit_log: [{ op: 'create', cid: 'bafy1' }],
            commit,
            commit_sig: repoKey.sign(commit),
            car_blocks: [{ cid_sha256: sha256Hex(blkBytes), bytes_b64: blkBytes.toString('base64') }],
            mst_valid: true,
            prev_rev: 4,
          },
        });
        ctx.assert.assertEqual(rAtp.status, 200, 'verified ATProto CAR accepted');
        ctx.assert.assertEqual(rAtp.json().verified, true, 'ATProto verified=true');
        ctx.assert.assertDeepEqual(rAtp.json().records[0], customRec, 'unknown ATProto lexicon preserved verbatim');
      },
    },

    // 4. Instagram / Photo & Media Feed T1 (#17)
    {
      id: 'social.t1.instagram_media_blake3_albums_and_mime',
      tier: 1,
      suite: 'social',
      features: [17],
      edgeCases: [],
      title: 'Instagram Media Feed: magic-byte PNG/JPEG/GIF verification, hash MediaRef, nosniff header & line-stdio',
      tags: ['social', 'instagram', 'media', 'wasm', 'stdio', 'http'],
      async run(ctx) {
        assertValidAppToml(ctx, 'instagram');
        const { session } = await openAndValidateWasm(ctx, 'instagram', 'web', 1n);
        ctx.assert.assert((await session.verifySnapshotRoundTrip()).ok, 'instagram wasm snapshot round-trip');

        const baseUrl = requireAppsHttp(ctx);
        for (const [id, mime, buf] of [
          ['img-png-1', 'image/png', VALID_PNG],
          ['img-jpg-1', 'image/jpeg', VALID_JPEG],
          ['img-gif-1', 'image/gif', VALID_GIF],
        ]) {
          const digest = sha256Hex(buf);
          const rUp = await ctx.probes.http.httpRequest(`${baseUrl}/api/instagram/media`, {
            method: 'POST',
            body: {
              id,
              media_type: mime,
              bytes_b64: buf.toString('base64'),
              expected_hash: digest,
              caption: `Caption for ${id}`,
              album: 'album-vacation',
            },
          });
          ctx.assert.assertEqual(rUp.status, 200, `upload valid ${mime}`);
          const ref = rUp.json().media_ref;
          ctx.assert.assertEqual(ref.sort, 'image', 'MediaRef sort=image');
          ctx.assert.assertEqual(ref.content, digest, 'MediaRef digest matches content');
          ctx.assert.assertEqual(ref.size, buf.length, 'MediaRef size matches');

          const rGet = await ctx.probes.http.httpRequest(`${baseUrl}/api/instagram/media/${id}`);
          ctx.assert.assertEqual(rGet.status, 200, `fetch ${id}`);
          ctx.assert.assertEqual(rGet.headers['x-content-type-options'], 'nosniff', 'X-Content-Type-Options: nosniff');
          ctx.assert.assertEqual(Buffer.compare(rGet.bytes, buf), 0, 'fetched media bytes match verbatim');
        }

        // Line-stdio caption/metadata verification
        const cmd = requireStdioCommand(ctx, 'instagram', 'apps_instagram');
        const res = await ctx.probes.stdio.runStdioSession({
          command: cmd.command,
          args: cmd.args,
          cwd: cmd.cwd,
          lines: ['caption Sunset over Tokyo 東京', 'list', 'quit'],
          timeoutMs: 8000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(res, { expectExitCode: 0, minLines: 2, label: 'instagram stdio' });
        ctx.assert.assertIncludes(res.stdoutText, 'CAPTION_OK', 'instagram stdio caption ok');
      },
    },

    // 5. Generic AppResult Stream & Sticky Notes + Did-It T1 (#18, #19)
    {
      id: 'social.t1.app_result_stream_and_sticky_didit_trust',
      tier: 1,
      suite: 'social',
      features: [18, 19],
      edgeCases: [],
      title: 'AppResult Stream (score/completion/match + witness + reply) & Sticky-DidIt WriterSet trust oracle',
      tags: ['social', 'app-result', 'sticky-didit', 'wasm', 'http', 'crypto'],
      async run(ctx) {
        assertValidAppToml(ctx, 'sticky-didit');
        const { session } = await openAndValidateWasm(ctx, 'sticky-didit', 'web', 1n);
        ctx.assert.assert((await session.verifySnapshotRoundTrip()).ok, 'sticky-didit wasm round-trip');

        const baseUrl = requireAppsHttp(ctx);
        // --- AppResult Stream (#18) ---
        const witness = makeEd25519Identity();
        for (const kind of ['score', 'completion', 'match']) {
          const ar = { app_id: 'chess', result_kind: kind, players: ['alice', 'bob'], score: 100, outcome: 'alice_wins', summary: `kind=${kind}` };
          const sigPayload = { app_id: ar.app_id, result_kind: ar.result_kind, outcome: ar.outcome, score: ar.score };
          const rPub = await ctx.probes.http.httpRequest(`${baseUrl}/api/stream`, {
            method: 'POST',
            body: {
              id: `ar-${kind}`,
              kind: 'app_result',
              author: 'alice',
              app_result: { ...ar, witnesses: [{ pubkey: witness.pubkey, signature: witness.sign(sigPayload) }] },
            },
          });
          ctx.assert.assertEqual(rPub.status, 200, `publish attested app_result (${kind})`);
          ctx.assert.assertEqual(rPub.json().item.app_result.attested, true, 'witnessed app_result attested=true');
          ctx.assert.assertEqual(rPub.json().item.app_result.badge, 'verified', 'witnessed app_result verified badge');
        }
        // Cross-app reply targeting StreamItem id
        const rRep = await ctx.probes.http.httpRequest(`${baseUrl}/api/stream`, {
          method: 'POST',
          body: { kind: 'reply', parent_id: 'ar-match', author: 'bob', body: 'GG!' },
        });
        ctx.assert.assertEqual(rRep.status, 200, 'cross-app reply to StreamItem succeeds');

        // --- Sticky Notes + Did-It WriterSet Oracle (#19, #2031/#3790) ---
        const rN1 = await ctx.probes.http.httpRequest(`${baseUrl}/api/sticky-didit/note`, {
          method: 'POST',
          body: { note_id: 'n-linear', rev_id: 'r1', author: 'A', body: 'Draft 1' },
        });
        ctx.assert.assertEqual(rN1.json().heads.length, 1, '1 head initially');
        const rN2 = await ctx.probes.http.httpRequest(`${baseUrl}/api/sticky-didit/note`, {
          method: 'POST',
          body: { note_id: 'n-linear', rev_id: 'r2', supersedes: 'r1', author: 'A', body: 'Draft 2' },
        });
        ctx.assert.assertEqual(rN2.json().heads.length, 1, 'linear supersede advances single head');
        ctx.assert.assertEqual(rN2.json().heads[0].rev_id, 'r2', 'head is r2');

        // 3-count expectation with writers A, B (trusted) and C (untrusted)
        await ctx.probes.http.httpRequest(`${baseUrl}/api/sticky-didit/expectation`, {
          method: 'POST',
          body: { id: 'exp-3', target_count: 3 },
        });
        const rawC = Buffer.from([0xa2, 0x62, 0x69, 0x64, 0x63, 0x72, 0x65, 0x63, 0x64, 0x64, 0x61, 0x74, 0x61, 0x03]); // canonical CBOR bytes
        for (const [recId, author, rawBytes] of [
          ['rec-a', 'A', Buffer.from('cbor-A-bytes')],
          ['rec-b', 'B', Buffer.from('cbor-B-bytes')],
          ['rec-c', 'C', rawC],
        ]) {
          const idKey = makeEd25519Identity();
          const payload = { id: recId, expectation_id: 'exp-3', author, raw_cbor_b64: rawBytes.toString('base64') };
          const rRec = await ctx.probes.http.httpRequest(`${baseUrl}/api/sticky-didit/record`, {
            method: 'POST',
            body: { ...payload, pubkey: idKey.pubkey, signature: idKey.sign(payload) },
          });
          ctx.assert.assertEqual(rRec.status, 200, `didit record ${recId} accepted`);
        }

        // Viewer trusts {A, B} ONLY (excludes C): listed=3, counts_for_me=2, verdict='due'!
        const rEvalAB = await ctx.probes.http.httpRequest(`${baseUrl}/api/sticky-didit/evaluate`, {
          method: 'POST',
          body: { expectation_id: 'exp-3', trusted_writers: ['A', 'B'] },
        });
        const evAB = rEvalAB.json();
        ctx.assert.assertEqual(evAB.listed, 3, 'listed must include all 3 valid stored records');
        ctx.assert.assertEqual(evAB.counts_for_me, 2, 'counts_for_me must count only trusted {A,B}');
        ctx.assert.assertEqual(evAB.verdict, 'due', 'expectation remains due with only 2 trusted');
        const rowC = evAB.rows.find((r) => r.author === 'C');
        ctx.assert.assert(rowC && rowC.counted === false, 'untrusted writer C marked counted=false');

        // Control evaluation trusting {A, B, C}: counts_for_me=3, verdict='satisfied'!
        const rEvalABC = await ctx.probes.http.httpRequest(`${baseUrl}/api/sticky-didit/evaluate`, {
          method: 'POST',
          body: { expectation_id: 'exp-3', trusted_writers: ['A', 'B', 'C'] },
        });
        ctx.assert.assertEqual(rEvalABC.json().counts_for_me, 3, 'control evaluation counts all 3');
        ctx.assert.assertEqual(rEvalABC.json().verdict, 'satisfied', 'control evaluation satisfied');

        // Untrusted writer C's canonical CBOR body remains retrievable byte-exact on demand!
        const rRawC = await ctx.probes.http.httpRequest(`${baseUrl}/api/sticky-didit/records/rec-c/raw`);
        ctx.assert.assertEqual(rRawC.status, 200, 'untrusted record raw CBOR retrievable');
        ctx.assert.assertEqual(Buffer.compare(rRawC.bytes, rawC), 0, 'untrusted record CBOR matches byte-exact');
      },
    },

    // 6. Lounge (web+plaza parity) & External Chat Proxy T1 (#20, #21)
    {
      id: 'social.t1.lounge_presence_and_external_chat_proxy',
      tier: 1,
      suite: 'social',
      features: [20, 21],
      edgeCases: [],
      title: 'Lounge (roc-web-wasm + roc-world plaza parity, UTF-8) & External Chat Proxy mapped adapter contract',
      tags: ['social', 'lounge', 'proxy', 'wasm', 'plaza', 'http'],
      async run(ctx) {
        // --- Lounge (#20): BOTH web AND plaza WASM parity ---
        assertValidAppToml(ctx, 'lounge');
        const { session: webS } = await openAndValidateWasm(ctx, 'lounge', 'web', 1n);
        const { session: plazaS } = await openAndValidateWasm(ctx, 'lounge', 'plaza', 1n);

        const utf8Name = 'Alice-Café-東京-🚀-seg2-seg3-tail';
        for (const [label, s] of [['web', webS], ['plaza', plazaS]]) {
          const w0 = s.wants();
          ctx.assert.assertIncludes(w0.subscribe ?? [], 'players', `lounge:${label} subscribes to players`);
          ctx.assert.assertIncludes(w0.subscribe ?? [], 'time.tick:5000', `lounge:${label} subscribes to time.tick:5000`);

          s.sendHostEvent({ cap: 'players', event: 'joined', participant: { id: 1, name: utf8Name } });
          const w1 = s.wants();
          ctx.assert.assertEqual(w1.requests.length, 1, `lounge:${label} emits chat.say request`);
          ctx.assert.assertEqual(w1.requests[0].cap, 'chat.say', `lounge:${label} request cap chat.say`);
          ctx.assert.assertIncludes(
            w1.requests[0].args?.text ?? w1.requests[0].text,
            utf8Name,
            `lounge:${label} preserves full UTF-8 player name`,
          );
          s.sendHostEvent({ cap: 'result', id: w1.requests[0].id, ok: true });

          s.sendHostEvent({ cap: 'time.tick', now: 5000, interval: 5000 });
          const w2 = s.wants();
          ctx.assert.assertEqual(w2.requests[0].cap, 'time.now', `lounge:${label} tick emits time.now`);
          s.sendHostEvent({ cap: 'result', id: w2.requests[0].id, ok: true, value: { now: 5000 } });

          const rt = await s.verifySnapshotRoundTrip();
          ctx.assert.assert(rt.ok, `lounge:${label} snapshot round-trip`);
          const fresh = await ctx.probes.wasm.WasmAppSession.open(s.bytes, { prefix: label, seed: 1n });
          ctx.assert.assert(fresh.verifyMalformedRestoreTotal().ok, `lounge:${label} malformed restore total`);
        }

        // Strict web <-> plaza parity check
        ctx.assert.assertDeepEqual(webS.records(), plazaS.records(), 'lounge web and plaza records MUST match');
        ctx.assert.assertEqual(webS.view(), plazaS.view(), 'lounge web and plaza views MUST match');
        ctx.assert.assertEqual(webS.view(), 'lounge joins=1 denied=0 last=5000', 'exact lounge view string');

        // --- External Chat Proxy Adapter (#21) ---
        const baseUrl = requireAppsHttp(ctx);
        const rReg = await ctx.probes.http.httpRequest(`${baseUrl}/api/proxy/adapters`, {
          method: 'POST',
          body: {
            name: 'zulip-bridge-t1',
            version: '1.0.0',
            shape: 'proxy',
            identity_binding: 'mapped',
            levels: { send: 'none', receive: 'read' },
            custody: 'operator-hosted',
            translation_boundary: 'zulip-stream-to-id-room',
            platform_trust: 'zulip-org-token',
            authority_ceiling: { allowed_scopes: ['stream:general'] },
            delivery: 'at-least-once',
            metering: { unit: 'messages' },
          },
        });
        ctx.assert.assertEqual(rReg.status, 200, 'compliant proxy adapter registered');
        ctx.assert.assertEqual(rReg.json().adapter.identity_binding, 'mapped', 'proxy uses mapped identity binding');

        const rIn = await ctx.probes.http.httpRequest(`${baseUrl}/api/proxy/inbound`, {
          method: 'POST',
          body: {
            adapter_name: 'zulip-bridge-t1',
            envelope: { channel: 'general', sender: 'zulip:u42', text: 'hello via proxy', reply_route: 'zulip-bridge-t1:general' },
          },
        });
        ctx.assert.assertEqual(rIn.status, 200, 'inbound bridged envelope accepted');
        ctx.assert.assertEqual(rIn.json().identity_binding, 'mapped', 'carrier headers never confer cryptographic identity');
        ctx.assert.assertEqual(rIn.json().cryptographic_proof, false, 'mapped identity is not cryptographic proof');
        ctx.assert.assertEqual(rIn.json().route.send_adapter, 'zulip-bridge-t1', 'route send_adapter tracked');
        ctx.assert.assertEqual(rIn.json().reply_route, 'zulip-bridge-t1:general', 'reply_route tracked');
      },
    },

    // 7. IRC T2 (#14) — cap_denied, bad_args, supersede refused, unknown verb skipped, Roc UTF-8 + zero ESC
    {
      id: 'social.t2.irc_cap_denied_unknown_verb_and_roc_utf8',
      tier: 2,
      suite: 'social',
      features: [14],
      edgeCases: [],
      title: 'IRC T2: cap_denied, bad_args, chat supersede refusal, unknown verb skip & Roc UTF-8 / zero-ESC check',
      tags: ['social', 'irc', 'negative', 'utf8', 'roc-nightly'],
      async run(ctx) {
        const baseUrl = requireAppsHttp(ctx);

        // 1. Missing room write capability -> cap_denied (never silent drop!)
        const rNoCap = await ctx.probes.http.httpRequest(`${baseUrl}/api/irc/command`, {
          method: 'POST',
          body: { channel: '#t2-room', author: 'untrusted', cap_write: false, text: 'unauthorized write' },
        });
        ctx.assert.assertEqual(rNoCap.status, 403, 'missing write cap MUST return 403');
        ctx.assert.assertEqual(rNoCap.json().error, 'cap_denied', 'explicit cap_denied error');

        // 2. chat.history invalid counts -> bad_args
        for (const badCnt of [0, -1, 65]) {
          const rBadH = await ctx.probes.http.httpRequest(`${baseUrl}/api/irc/command`, {
            method: 'POST',
            body: { channel: '#t2-room', history_count: badCnt },
          });
          ctx.assert.assertEqual(rBadH.status, 400, `history_count=${badCnt} rejected`);
          ctx.assert.assertEqual(rBadH.json().error, 'bad_args', 'bad_args error');
        }

        // 3. D3 §8: chat CANNOT create supersede link
        const rSup = await ctx.probes.http.httpRequest(`${baseUrl}/api/irc/command`, {
          method: 'POST',
          body: { channel: '#t2-room', author: 'alice', cap_write: true, text: 'retract', link: { verb: 'supersede', target: 'msg-1' } },
        });
        ctx.assert.assertEqual(rSup.status, 403, 'chat cannot create supersede');

        // 4. D3 reader rule 2: unknown verb preserved in store and skipped cleanly in view
        const rUnk = await ctx.probes.http.httpRequest(`${baseUrl}/api/irc/command`, {
          method: 'POST',
          body: { channel: '#t2-room', author: 'alice', cap_write: true, object_id: 'unk-1', text: 'future', link: { verb: 'x-future-verb', target: 'x' } },
        });
        ctx.assert.assertEqual(rUnk.status, 200, 'unknown verb stored without crashing');
        const rView = await ctx.probes.http.httpRequest(`${baseUrl}/api/irc/view?channel=%23t2-room`);
        ctx.assert.assertEqual(rView.status, 200, 'view succeeds with unknown verb in store');
        ctx.assert.assert(!rView.json().messages.some((m) => m.object_id === 'unk-1'), 'unknown verb skipped in view');
        ctx.assert.assert(rView.json().store_count >= 1, 'unknown verb preserved in store');

        // 5. Roc nightly multi-segment UTF-8 stress (>60B, 6 segments) + strict zero-ESC check on line-stdio!
        const stressCmd = '/say #general Café 東京 🚀 alpha-seg2 beta-seg3 gamma-seg4 delta-seg5';
        const rUtf8 = await ctx.probes.http.httpRequest(`${baseUrl}/api/irc/command`, {
          method: 'POST',
          body: { channel: '#t2-room', author: 'alice', cap_write: true, text: stressCmd },
        });
        ctx.assert.assertEqual(rUtf8.status, 200, 'UTF-8 multi-segment chat accepted');
        ctx.assert.assertEqual(rUtf8.json().stored.text, stressCmd, 'HTTP preserves all UTF-8 segments verbatim');

        const cmd = requireStdioCommand(ctx, 'irc', 'apps_irc');
        const res = await ctx.probes.stdio.runStdioSession({
          command: cmd.command,
          args: cmd.args,
          cwd: cmd.cwd,
          lines: ['/join #general', stressCmd, '/quit'],
          timeoutMs: 8000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(res, { expectExitCode: 0, minLines: 2, label: 'irc utf8 stdio' });
        for (const seg of ['Café', '東京', '🚀', 'alpha-seg2', 'beta-seg3', 'gamma-seg4', 'delta-seg5']) {
          ctx.assert.assertIncludes(res.stdoutText, seg, `stdio preserved UTF-8 segment ${seg}`);
        }
        ctx.assert.assertNotIncludes(res.stdoutText, '\uFFFD', 'zero U+FFFD replacement chars');
      },
    },

    // 8. phpBB T2 (#15) — tombstones no renumber, depth cap <= 32, cycle-safe, auth & executable theme rejected
    {
      id: 'social.t2.phpbb_tombstones_no_renumber_depth_and_themes',
      tier: 2,
      suite: 'social',
      features: [15],
      edgeCases: [],
      title: 'phpBB T2: tombstones hide WITHOUT renumbering (#13096), depth cap <= 32, bad mod auth & XSS theme rejected',
      tags: ['social', 'phpbb', 'negative'],
      async run(ctx) {
        const baseUrl = requireAppsHttp(ctx);
        const modKey = makeEd25519Identity();
        const eveKey = makeEd25519Identity();

        await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/topic`, {
          method: 'POST',
          body: { object_id: 'top-t2', board: 'general', author: 'alice', title: 'Tombstone Test', body: 'root' },
        });
        await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/post`, {
          method: 'POST',
          body: { topic_id: 'top-t2', object_id: 'p1', author: 'alice', body: 'Post #1' },
        });
        await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/post`, {
          method: 'POST',
          body: { topic_id: 'top-t2', object_id: 'p2', author: 'bob', body: 'Post #2 (will tombstone)' },
        });
        await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/post`, {
          method: 'POST',
          body: { topic_id: 'top-t2', object_id: 'p3', author: 'carol', body: 'Post #3 (MUST stay #3!)' },
        });

        // Hide post #2 with valid moderator signature
        const hidePayload = { topic_id: 'top-t2', post_id: 'p2', action: 'hide', moderator: 'mod-1' };
        const rHide = await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/moderate`, {
          method: 'POST',
          body: { ...hidePayload, role: 'moderator', signature: modKey.sign(hidePayload), pubkey: modKey.pubkey },
        });
        ctx.assert.assertEqual(rHide.status, 200, 'moderator hide accepted');

        // Default view hides #2 WITHOUT renumbering #3 -> #2!
        const rView = await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/view?topic_id=top-t2`);
        const posts = rView.json().posts;
        ctx.assert.assertEqual(posts.length, 2, 'tombstoned post #2 hidden in default view');
        ctx.assert.assertEqual(posts[0].object_id, 'p1', 'first visible is p1');
        ctx.assert.assertEqual(posts[0].post_number, 1, 'p1 remains #1');
        ctx.assert.assertEqual(posts[1].object_id, 'p3', 'second visible is p3');
        ctx.assert.assertEqual(posts[1].post_number, 3, 'p3 MUST keep original number #3 (NO renumbering!)');

        // Deep chain (>32 levels) capped at display_depth <= 32
        let prev = 'p3';
        for (let d = 1; d <= 36; d++) {
          const pid = `deep-${d}`;
          await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/post`, {
            method: 'POST',
            body: { topic_id: 'top-t2', object_id: pid, parent_ref: prev, author: 'alice', body: `depth ${d}` },
          });
          prev = pid;
        }
        const rDeep = await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/view?topic_id=top-t2`);
        const deepest = rDeep.json().posts.find((p) => p.object_id === 'deep-36');
        ctx.assert.assert(deepest && deepest.display_depth <= 32, 'max display depth capped at <= 32');

        // Unauthorized moderator role & forged signature refused
        const rNoRole = await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/moderate`, {
          method: 'POST',
          body: { ...hidePayload, role: 'member', signature: modKey.sign(hidePayload), pubkey: modKey.pubkey },
        });
        ctx.assert.assertEqual(rNoRole.status, 403, 'non-moderator refused');

        const rBadSig = await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/moderate`, {
          method: 'POST',
          body: { ...hidePayload, role: 'moderator', signature: eveKey.sign(hidePayload), pubkey: modKey.pubkey },
        });
        ctx.assert.assertEqual(rBadSig.status, 403, 'invalid moderator signature refused');

        // Executable HTML/JS theme rejected; missing theme degrades to safe default
        const rXss = await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/theme`, {
          method: 'POST',
          body: { name: 'evil-theme', tokens: { banner: '<script>alert(1)</script>' } },
        });
        ctx.assert.assertEqual(rXss.status, 400, 'executable theme rejected');

        const rMiss = await ctx.probes.http.httpRequest(`${baseUrl}/api/phpbb/theme?name=nonexistent-theme`);
        ctx.assert.assertEqual(rMiss.status, 200, 'missing theme degrades cleanly');
        ctx.assert.assertEqual(rMiss.json().active, 'default', 'degrades to safe default');
      },
    },

    // 9. Twitter / ATProto T2 (#16)
    {
      id: 'social.t2.twitter_char_cap_forged_token_and_bad_atproto',
      tier: 2,
      suite: 'social',
      features: [16],
      edgeCases: [],
      title: 'Twitter T2: >280 char rejection, forged FreshnessToken full-fallback & tampered ATProto CAR/sig/MST rejection',
      tags: ['social', 'twitter', 'atproto', 'negative'],
      async run(ctx) {
        const baseUrl = requireAppsHttp(ctx);

        // 1. Oversize post (>280 chars) rejected
        const rLong = await ctx.probes.http.httpRequest(`${baseUrl}/api/twitter/post`, {
          method: 'POST',
          body: { author: 'alice', body: 'x'.repeat(281) },
        });
        ctx.assert.assertEqual(rLong.status, 400, 'post >280 chars rejected');

        // 2. Forged FreshnessToken falls back cleanly to full view fetch (HTTP 200, mode='full-fallback')
        const rForgedTok = await ctx.probes.http.httpRequest(`${baseUrl}/api/twitter/poll`, {
          method: 'POST',
          body: { token: { view_id: 'twitter:timeline', frontier: 0, signature: '00'.repeat(32) } },
        });
        ctx.assert.assertEqual(rForgedTok.status, 200, 'forged FreshnessToken must NOT error (clean fallback)');
        ctx.assert.assertEqual(rForgedTok.json().mode, 'full-fallback', 'forged token triggers full-fallback');

        // 3. Tampered ATProto CAR block hash MUST be rejected with zero records!
        const repoKey = makeEd25519Identity();
        const eveKey = makeEd25519Identity();
        const origBytes = Buffer.from(JSON.stringify({ text: 'legit' }), 'utf8');
        const tamperedBytes = Buffer.from(JSON.stringify({ text: 'TAMPERED' }), 'utf8');
        const commit = { did: 'did:plc:victim', rev: 10, data: sha256Hex(origBytes) };

        const rTamperedCar = await ctx.probes.http.httpRequest(`${baseUrl}/api/twitter/atproto/verify`, {
          method: 'POST',
          body: {
            did: 'did:plc:victim',
            pubkey: repoKey.pubkey,
            audit_log: [{ op: 'create' }],
            commit,
            commit_sig: repoKey.sign(commit),
            car_blocks: [{ cid_sha256: sha256Hex(origBytes), bytes_b64: tamperedBytes.toString('base64') }],
            mst_valid: true,
            prev_rev: 9,
          },
        });
        ctx.assert.assert(rTamperedCar.status >= 400, 'tampered CAR block MUST be rejected');
        ctx.assert.assertEqual(rTamperedCar.json().verified, false, 'tampered CAR verified=false');

        // 4. Bad commit signature MUST be rejected
        const rBadSig = await ctx.probes.http.httpRequest(`${baseUrl}/api/twitter/atproto/verify`, {
          method: 'POST',
          body: {
            did: 'did:plc:victim',
            pubkey: repoKey.pubkey,
            audit_log: [{ op: 'create' }],
            commit,
            commit_sig: eveKey.sign(commit),
            car_blocks: [{ cid_sha256: sha256Hex(origBytes), bytes_b64: origBytes.toString('base64') }],
            mst_valid: true,
            prev_rev: 9,
          },
        });
        ctx.assert.assert(rBadSig.status >= 400, 'bad ATProto commit signature rejected');

        // 5. Invalid MST & non-monotonic rev MUST be rejected
        const rBadMst = await ctx.probes.http.httpRequest(`${baseUrl}/api/twitter/atproto/verify`, {
          method: 'POST',
          body: {
            did: 'did:plc:victim',
            pubkey: repoKey.pubkey,
            audit_log: [{ op: 'create' }],
            commit,
            commit_sig: repoKey.sign(commit),
            car_blocks: [{ cid_sha256: sha256Hex(origBytes), bytes_b64: origBytes.toString('base64') }],
            mst_valid: false,
            prev_rev: 9,
          },
        });
        ctx.assert.assert(rBadMst.status >= 400, 'invalid MST walk rejected');
      },
    },

    // 10. Instagram T2 (#17)
    {
      id: 'social.t2.instagram_spoofed_mime_oversize_and_private_cap',
      tier: 2,
      suite: 'social',
      features: [17],
      edgeCases: [],
      title: 'Instagram T2: reject spoofed HTML-as-PNG MIME (#5342), >256MiB oversize, >64KiB stream frame, bad hash & private cap',
      tags: ['social', 'instagram', 'media', 'negative'],
      async run(ctx) {
        const baseUrl = requireAppsHttp(ctx);

        // 1. Spoofed HTML/script masquerading as image/png MUST be rejected!
        const evilHtml = Buffer.from('<html><script>alert("xss")</script></html>', 'utf8');
        const rSpoof = await ctx.probes.http.httpRequest(`${baseUrl}/api/instagram/media`, {
          method: 'POST',
          body: { id: 'spoof-1', media_type: 'image/png', bytes_b64: evilHtml.toString('base64') },
        });
        ctx.assert.assertEqual(rSpoof.status, 400, 'spoofed HTML declared as image/png MUST be rejected');

        // 2. Oversize > 256 MiB rejected BEFORE buffering with bad_args + oversize
        const rBig = await ctx.probes.http.httpRequest(`${baseUrl}/api/instagram/media`, {
          method: 'POST',
          body: { id: 'too-big', media_type: 'image/png', declared_size: 268435457, bytes_b64: VALID_PNG.toString('base64') },
        });
        ctx.assert.assertEqual(rBig.status, 400, '>256MiB rejected');
        ctx.assert.assertEqual(rBig.json().error, 'bad_args', 'oversize reports bad_args');
        ctx.assert.assertEqual(rBig.json().reason, 'oversize', 'oversize reason');

        // 3. Stream frame > 64 KiB & aggregate ceiling check
        const rFrame = await ctx.probes.http.httpRequest(`${baseUrl}/api/instagram/stream-frame`, {
          method: 'POST',
          body: { stream_id: 'st-1', frame_size: 65537, ceiling: 131072 },
        });
        ctx.assert.assertEqual(rFrame.status, 400, 'stream frame > 64KiB rejected');
        ctx.assert.assertEqual(rFrame.json().error, 'oversize', 'frame oversize error');

        // 4. Content hash mismatch rejected
        const rHash = await ctx.probes.http.httpRequest(`${baseUrl}/api/instagram/media`, {
          method: 'POST',
          body: { id: 'bad-hash', media_type: 'image/png', bytes_b64: VALID_PNG.toString('base64'), expected_hash: 'ff'.repeat(32) },
        });
        ctx.assert.assertEqual(rHash.status, 400, 'mismatched content hash rejected');

        // 5. D3 §5 anti-exfiltration: private media cannot be attached without read cap & hides without metadata leak!
        await ctx.probes.http.httpRequest(`${baseUrl}/api/instagram/media`, {
          method: 'POST',
          body: { id: 'priv-photo', media_type: 'image/png', bytes_b64: VALID_PNG.toString('base64'), private_cap: true, filename: 'TOP-SECRET-PHOTO.png' },
        });
        const rAtt = await ctx.probes.http.httpRequest(`${baseUrl}/api/instagram/attach`, {
          method: 'POST',
          body: { media_id: 'priv-photo', actor_has_read_cap: false },
        });
        ctx.assert.assertEqual(rAtt.status, 403, 'cannot attach private media without read cap');

        const rHide = await ctx.probes.http.httpRequest(`${baseUrl}/api/instagram/media/priv-photo?read_cap=0`);
        ctx.assert.assertEqual(rHide.status, 200, 'unreadable attachment hides cleanly');
        ctx.assert.assertEqual(rHide.json().status, 'hidden', 'status=hidden');
        ctx.assert.assertNotIncludes(rHide.text, 'TOP-SECRET-PHOTO.png', 'zero filename/metadata leak');
      },
    },

    // 11. AppResult T2 (#18)
    {
      id: 'social.t2.app_result_unattested_badge_and_bad_witness',
      tier: 2,
      suite: 'social',
      features: [18],
      edgeCases: [],
      title: 'AppResult T2: reject unknown result_kind & forged witness, badge host-only outcomes unattested (#2054 inv. 8)',
      tags: ['social', 'app-result', 'crypto', 'negative'],
      async run(ctx) {
        const baseUrl = requireAppsHttp(ctx);

        // 1. Unknown result_kind rejected
        const rBadKind = await ctx.probes.http.httpRequest(`${baseUrl}/api/stream`, {
          method: 'POST',
          body: { kind: 'app_result', author: 'host', app_result: { app_id: 'chess', result_kind: 'cheat', players: ['a'], outcome: 'win', summary: 'x' } },
        });
        ctx.assert.assertEqual(rBadKind.status, 400, 'unknown result_kind rejected');

        // 2. Host-only / unattested outcome MUST carry attested=false & badge='unattested'!
        const rUnatt = await ctx.probes.http.httpRequest(`${baseUrl}/api/stream`, {
          method: 'POST',
          body: { kind: 'app_result', author: 'host', app_result: { app_id: 'chess', result_kind: 'match', players: ['a', 'b'], outcome: 'a_wins', summary: 'host report' } },
        });
        ctx.assert.assertEqual(rUnatt.status, 200, 'host-only outcome accepted with unattested badge');
        const ar = rUnatt.json().item.app_result;
        ctx.assert.assertEqual(ar.attested, false, 'host-only outcome MUST be attested=false');
        ctx.assert.assertEqual(ar.badge, 'unattested', 'host-only outcome MUST be badged unattested');

        // 3. Tampered Ed25519 witness signature rejected
        const realKey = makeEd25519Identity();
        const eveKey = makeEd25519Identity();
        const badPayload = { app_id: 'chess', result_kind: 'match', outcome: 'a_wins', score: null };
        const rBadWit = await ctx.probes.http.httpRequest(`${baseUrl}/api/stream`, {
          method: 'POST',
          body: {
            kind: 'app_result',
            author: 'eve',
            app_result: {
              app_id: 'chess',
              result_kind: 'match',
              players: ['a', 'b'],
              outcome: 'a_wins',
              summary: 'forged witness',
              witnesses: [{ pubkey: realKey.pubkey, signature: eveKey.sign(badPayload) }],
            },
          },
        });
        ctx.assert.assertEqual(rBadWit.status, 400, 'invalid witness signature rejected');
      },
    },

    // 12. Sticky Concurrent Heads & Lounge Refused Cap T2 (#19, #20)
    {
      id: 'social.t2.sticky_concurrent_heads_and_lounge_refused_cap',
      tier: 2,
      suite: 'social',
      features: [19, 20],
      edgeCases: [],
      title: 'Sticky Notes concurrent heads preservation (no LWW overwrite) & Lounge refused chat.say cap handling',
      tags: ['social', 'sticky-didit', 'lounge', 'negative'],
      async run(ctx) {
        // --- Sticky Notes concurrent heads (#19) ---
        const baseUrl = requireAppsHttp(ctx);
        await ctx.probes.http.httpRequest(`${baseUrl}/api/sticky-didit/note`, {
          method: 'POST',
          body: { note_id: 'n-fork', rev_id: 'rev-1', author: 'A', body: 'base' },
        });
        await ctx.probes.http.httpRequest(`${baseUrl}/api/sticky-didit/note`, {
          method: 'POST',
          body: { note_id: 'n-fork', rev_id: 'rev-2a', supersedes: 'rev-1', author: 'A', body: 'branch A' },
        });
        const rFork = await ctx.probes.http.httpRequest(`${baseUrl}/api/sticky-didit/note`, {
          method: 'POST',
          body: { note_id: 'n-fork', rev_id: 'rev-2b', supersedes: 'rev-1', author: 'B', body: 'branch B' },
        });
        const headIds = rFork.json().heads.map((h) => h.rev_id).sort();
        ctx.assert.assertDeepEqual(headIds, ['rev-2a', 'rev-2b'], 'both concurrent heads MUST be preserved (no silent LWW overwrite)');

        // --- Lounge refused capability (#20) on BOTH web and plaza ---
        for (const kind of ['web', 'plaza']) {
          const { session } = await openAndValidateWasm(ctx, 'lounge', kind, 1n);
          session.sendHostEvent({ cap: 'players', event: 'joined', participant: { id: 1, name: 'DeniedUser' } });
          const reqId = session.wants().requests[0].id;
          session.sendHostEvent({ cap: 'result', id: reqId, ok: false, error: 'cap_denied' });

          const rec = session.records();
          ctx.assert.assertEqual(rec.joins, 1, `lounge:${kind} joins=1`);
          ctx.assert.assertEqual(rec.denied, 1, `lounge:${kind} refused cap increments denied to 1`);
          ctx.assert.assertEqual(session.wants().requests.length, 0, `lounge:${kind} clears pending request after refusal`);
          ctx.assert.assertIncludes(session.view(), 'denied=1', `lounge:${kind} view shows denied=1`);
          ctx.assert.assert((await session.verifySnapshotRoundTrip()).ok, `lounge:${kind} snapshot preserves denied=1`);
        }
      },
    },

    // 13. External Chat Proxy T2 (#21)
    {
      id: 'social.t2.proxy_write_off_default_and_scope_ceiling',
      tier: 2,
      suite: 'social',
      features: [21],
      edgeCases: [],
      title: 'External Chat Proxy T2: write OFF by default, mapped-only identity, authority ceiling, downgrade & revocation',
      tags: ['social', 'proxy', 'negative'],
      async run(ctx) {
        const baseUrl = requireAppsHttp(ctx);

        // 1. Default proxy adapter MUST have write OFF by default!
        const rDef = await ctx.probes.http.httpRequest(`${baseUrl}/api/proxy/adapters`, {
          method: 'POST',
          body: {
            name: 'slack-default-ro',
            version: '1.0.0',
            shape: 'proxy',
            identity_binding: 'mapped',
            custody: 'operator',
            translation_boundary: 'slack-channel',
            platform_trust: 'slack-bot-token',
            authority_ceiling: { allowed_scopes: ['channel:dev'] },
          },
        });
        ctx.assert.assertEqual(rDef.status, 200, 'default proxy registered');
        ctx.assert.assertEqual(rDef.json().adapter.send_gate_enabled, false, 'write MUST be OFF by default');
        ctx.assert.assertEqual(rDef.json().adapter.levels.send, 'none', 'levels.send defaults to none');

        const rOutBlocked = await ctx.probes.http.httpRequest(`${baseUrl}/api/proxy/outbound`, {
          method: 'POST',
          body: { adapter_name: 'slack-default-ro', scope: 'channel:dev', body: 'should fail' },
        });
        ctx.assert.assertEqual(rOutBlocked.status, 403, 'outbound write MUST fail when send gate is OFF by default');

        // 2. Proxy claiming cryptographic identity binding rejected
        const rBadId = await ctx.probes.http.httpRequest(`${baseUrl}/api/proxy/adapters`, {
          method: 'POST',
          body: {
            name: 'bad-crypto-proxy',
            shape: 'proxy',
            identity_binding: 'cryptographic',
            custody: 'op',
            translation_boundary: 'x',
            platform_trust: 'x',
            authority_ceiling: { allowed_scopes: [] },
          },
        });
        ctx.assert.assertEqual(rBadId.status, 400, 'proxy cannot claim cryptographic identity_binding');

        // 3. shape='transport' MUST NOT claim proxy custody fields
        const rBadTrans = await ctx.probes.http.httpRequest(`${baseUrl}/api/proxy/adapters`, {
          method: 'POST',
          body: { name: 'bad-transport', shape: 'transport', identity_binding: 'cryptographic', custody: 'operator' },
        });
        ctx.assert.assertEqual(rBadTrans.status, 400, 'transport cannot claim proxy custody');

        // 4. Explicit write-enabled proxy STILL bounded by authority_ceiling
        await ctx.probes.http.httpRequest(`${baseUrl}/api/proxy/adapters`, {
          method: 'POST',
          body: {
            name: 'discord-scoped-rw',
            shape: 'proxy',
            identity_binding: 'mapped',
            explicit_send_gate_grant: true,
            levels: { send: 'write-capable', receive: 'read' },
            custody: 'operator',
            translation_boundary: 'discord',
            platform_trust: 'bot-token',
            authority_ceiling: { allowed_scopes: ['guild:1:public'] },
          },
        });
        const rOutCeil = await ctx.probes.http.httpRequest(`${baseUrl}/api/proxy/outbound`, {
          method: 'POST',
          body: { adapter_name: 'discord-scoped-rw', scope: 'guild:1:admin-secret', body: 'escalate' },
        });
        ctx.assert.assertEqual(rOutCeil.status, 403, 'authority ceiling blocks out-of-scope room');

        // 5. Downgrade attack & receipt-time revocation rejected
        const rDown = await ctx.probes.http.httpRequest(`${baseUrl}/api/proxy/inbound`, {
          method: 'POST',
          body: { adapter_name: 'slack-default-ro', envelope: { channel: 'dev', downgrade_attempt: true } },
        });
        ctx.assert.assertEqual(rDown.status, 403, 'downgrade attack rejected');

        const rRevSetup = await ctx.probes.http.httpRequest(`${baseUrl}/api/proxy/revoke`, {
          method: 'POST',
          body: { token: 'revoked-token-1' },
        });
        ctx.assert.assertEqual(rRevSetup.status, 200, 'proxy token revocation succeeds');

        const rRev = await ctx.probes.http.httpRequest(`${baseUrl}/api/proxy/inbound`, {
          method: 'POST',
          body: { adapter_name: 'slack-default-ro', envelope: { channel: 'dev', revocation_token: 'revoked-token-1' } },
        });
        ctx.assert.assertEqual(rRev.status, 403, 'revoked store-and-forward message rejected at receipt');
      },
    },
  ];
}
