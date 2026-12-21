import {
  requireAppTarget,
  requireEndpoint,
} from '../../lib/targets.mjs';

export const suiteMeta = {
  name: 'protocols',
  description: 'Tier 1-2 Protocol Viewers & Multi-Transport Carrier Contract (#42-#47; Edge Cases #13, #14)',
};

async function safeHttp(ctx, url, opts = {}) {
  try {
    return await ctx.probes.http.httpRequest(url, opts);
  } catch (err) {
    throw new ctx.assert.E2EAssertionError(`HTTP request failed for ${url}: ${err.message}`, {
      code: 'HTTP_REQUEST_FAILED',
      details: { url, method: opts.method ?? 'GET', cause: err.message },
    });
  }
}

function requireStdioCmd(ctx, key) {
  const cmd = ctx?.targets?.stdioCommands?.[key];
  if (!cmd || !cmd.command) {
    throw new ctx.assert.MissingArtifactError(`stdio command "${key}"`, `ctx.targets.stdioCommands.${key}`);
  }
  return cmd;
}

function requireViewersSuite(ctx) {
  const vs = ctx?.targets?.viewersSuite;
  if (!vs || typeof vs !== 'object') {
    throw new ctx.assert.MissingArtifactError('viewersSuite target metadata', 'ctx.targets.viewersSuite');
  }
  return vs;
}

export function getTests() {
  return [
    // =========================================================================
    // TIER 1 (6 tests)
    // =========================================================================
    {
      id: 'protocols.t1.html_viewer_tui_sanitized_dom_and_wasm',
      tier: 1,
      suite: 'protocols',
      features: [42],
      edgeCases: ['#13'],
      title: 'HTML Viewer: real stdio Lynx/w3m TUI (0-ESC numbered links), sanitized DOM via Chrome CDP & WASM embed',
      tags: ['tier1', 'protocols', 'html', 'chrome', 'stdio'],
      async run(ctx) {
        requireAppTarget(ctx, 'html-viewer');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');
        const tuiCmd = requireStdioCmd(ctx, 'viewers_html_tui');

        // 1. Real stdio TUI with numbered [1]/[2] links and 0 ESC bytes
        const tui = await ctx.probes.stdio.runStdioSession({
          ...tuiCmd,
          lines: ['open /sample', 'follow 1', 'quit'],
        });
        ctx.probes.stdio.assertCleanLineProtocol(tui, { label: 'viewers_html_tui' });
        ctx.assert.assertIncludes(tui.stdoutText, '[1] Docs Viewer', 'Numbered link [1] rendered');
        ctx.assert.assertIncludes(tui.stdoutText, '[2] Graph Explorer', 'Numbered link [2] rendered');
        ctx.assert.assertIncludes(tui.stdoutText, 'NAVIGATED: /apps/docs-viewer', 'Follow link works');

        // 2. Sanitized semantic HTML (zero WASM)
        const htmlRes = await safeHttp(ctx, `${baseUrl}/apps/html-viewer?doc=clean`);
        ctx.assert.assertEqual(htmlRes.status, 200, 'Clean HTML viewer HTTP 200');
        ctx.assert.assertNoViolations(
          ctx.probes.http.inspectNativeSemanticHtmlNoWasm(htmlRes.text),
          'html-viewer clean semantic HTML',
        );

        // 3. Real headless Chrome CDP DOM inspection + 4. Embedded <roc-wasm-app> upgrade
        const embedRes = await safeHttp(ctx, `${baseUrl}/apps/html-viewer/embed`);
        ctx.assert.assertEqual(embedRes.status, 200, 'HTML viewer embed page HTTP 200');
        ctx.assert.assertIncludes(embedRes.text, '/static/roc-web-wasm/embed.mjs', 'Embed page loads embed.mjs');
        const embedAudit = ctx.probes.http.assertWasmInHtmlEmbed(embedRes.text, 'html-viewer');
        ctx.assert.assertEqual(embedAudit.ok, true, 'Embedded <roc-wasm-app> validated');

        const browser = await ctx.probes.dom.launchBrowser({ timeoutMs: 15000 });
        try {
          const page = await browser.openPage(`${baseUrl}/apps/html-viewer?doc=clean`, { width: 1280, height: 800 });
          const info = await page.queryInfo('#viewer-root');
          ctx.assert.assertEqual(info.exists && info.visible, true, '#viewer-root visible in real Chrome');
          ctx.assert.assertIncludes(info.text, 'Clean Article', 'Sanitized article text rendered in Chrome DOM');
          ctx.assert.assertEqual(page.getPageErrors().length, 0, 'Zero page errors in Chrome');
          ctx.assert.assertEqual(page.getConsoleErrors().length, 0, 'Zero console errors in Chrome');

          const embedPage = await browser.openPage(`${baseUrl}/apps/html-viewer/embed`, { width: 1280, height: 800 });
          const embedState = await embedPage.evaluate(`new Promise((resolve, reject) => {
            const t0 = performance.now();
            const poll = () => {
              const el = document.querySelector('roc-wasm-app');
              if (el && el.sessionState === 'ready') {
                const stage = el.shadowRoot ? el.shadowRoot.querySelector('.roc-stage') : null;
                return resolve({
                  defined: Boolean(customElements.get('roc-wasm-app')),
                  sessionState: el.sessionState,
                  hasShadowRoot: Boolean(el.shadowRoot),
                  stageVisible: Boolean(stage && !stage.hidden),
                  stageText: stage ? String(stage.textContent || '').trim() : '',
                });
              }
              if (el && el.sessionState === 'error') {
                return reject(new Error('roc-wasm-app entered error state'));
              }
              if (performance.now() - t0 > 8000) {
                return reject(new Error('Timed out waiting for <roc-wasm-app> ready'));
              }
              setTimeout(poll, 25);
            };
            poll();
          })`);
          ctx.assert.assertEqual(embedState.defined, true, 'roc-wasm-app custom element registered');
          ctx.assert.assertEqual(embedState.sessionState, 'ready', 'html-viewer embed session reached ready');
          ctx.assert.assertEqual(embedState.hasShadowRoot, true, 'roc-wasm-app attached Shadow DOM');
          ctx.assert.assertEqual(embedState.stageVisible, true, 'roc-wasm-app .roc-stage visible');
          ctx.assert.assert(embedState.stageText.length > 0, 'roc-wasm-app rendered non-empty Shadow DOM view');
          ctx.assert.assertEqual(embedPage.getPageErrors().length, 0, 'Zero page errors on html-viewer embed');
          ctx.assert.assertEqual(embedPage.getConsoleErrors().length, 0, 'Zero console errors on html-viewer embed');
        } finally {
          await browser.close();
        }
      },
    },

    {
      id: 'protocols.t1.gopher_rfc1436_menu_and_doc',
      tier: 1,
      suite: 'protocols',
      features: [43],
      edgeCases: [],
      title: 'Gopher Viewer: real TCP RFC 1436 menu (i/0/1/7/h, CRLF, .\\r\\n, 0-ESC), search & dot-unstuffing',
      tags: ['tier1', 'protocols', 'gopher'],
      async run(ctx) {
        requireAppTarget(ctx, 'gopher-viewer');
        const ep = requireEndpoint(ctx, 'viewersGopher');

        // 1. Root menu
        const root = await ctx.probes.gopher.fetchGopher({ host: ep.host, port: ep.port, selector: '' });
        ctx.assert.assertEqual(root.ok, true, `Gopher root fetch ok (err=${root.error})`);
        ctx.assert.assertEqual(root.hasAnsiEscape, false, 'Zero ANSI ESC in Gopher menu');
        ctx.assert.assertEqual(root.menu.terminatedByDotCrlf, true, 'Menu terminated by exact .\\r\\n');
        ctx.assert.assertEqual(root.menu.trailingAfterTerminator.length, 0, 'Zero trailing bytes after .\\r\\n');
        ctx.assert.assertEqual(root.menu.crlfViolations, 0, 'Zero CRLF violations');
        ctx.assert.assertEqual(root.menu.ok, true, 'RFC 1436 menu strictly valid');
        for (const t of ['i', '0', '1', '7', 'h']) {
          ctx.assert.assert(root.menu.typesSet.has(t), `Gopher menu includes item type '${t}'`);
        }

        // 2. Search query (type 7)
        const search = await ctx.probes.gopher.fetchGopher({
          host: ep.host,
          port: ep.port,
          selector: '/search',
          query: 'roc-pure',
        });
        ctx.assert.assertEqual(search.ok, true, 'Gopher search fetch ok');
        ctx.assert.assertEqual(search.menu.ok, true, 'Gopher search menu valid');
        ctx.assert.assertIncludes(search.rawText, 'roc-pure', 'Search query echoed in results');

        // 3. Type-0 document dot-unstuffing (do NOT check res.menu.ok on type-0 docs)
        const doc = await ctx.probes.gopher.fetchGopher({ host: ep.host, port: ep.port, selector: '/doc/1' });
        ctx.assert.assertEqual(doc.ok, true, 'Gopher doc fetch ok');
        ctx.assert.assertEqual(doc.hasAnsiEscape, false, 'Zero ANSI ESC in Gopher doc');
        ctx.assert.assertIncludes(doc.rawText, '..escaped leading dot', 'Wire payload dot-stuffed');
        ctx.assert.assertIncludes(doc.unstuffedText, '\n.escaped leading dot', 'RFC 1436 dot-unstuffing applied');
      },
    },

    {
      id: 'protocols.t1.gemini_tls_tofu_gemtext_and_statuses',
      tier: 1,
      suite: 'protocols',
      features: [44],
      edgeCases: [],
      title: 'Gemini Viewer: real TLS SHA-256 TOFU pinning, Gemtext blocks & status 10/20/30/40/51/60 verification',
      tags: ['tier1', 'protocols', 'gemini', 'tls'],
      async run(ctx) {
        requireAppTarget(ctx, 'gemini-viewer');
        const ep = requireEndpoint(ctx, 'viewersGemini');
        const tofuStore = new Map();

        // 1. First visit pins SHA-256 TOFU and parses full Gemtext syntax
        const first = await ctx.probes.gemini.fetchGemini({
          host: ep.host,
          port: ep.port,
          url: `gemini://${ep.host}:${ep.port}/`,
          tofuStore,
        });
        ctx.assert.assertEqual(first.ok, true, `Gemini root fetch ok (err=${first.error})`);
        ctx.assert.assertEqual(first.status, 20, 'Gemini root status 20');
        ctx.assert.assertEqual(first.tofuStatus, 'first_use', 'First TLS connection records TOFU first_use');
        ctx.assert.assertEqual(first.fingerprint, ep.fingerprint, 'TLS peer SHA-256 fingerprint matches');
        ctx.assert.assertEqual(first.hasAnsiEscape, false, 'Zero ANSI ESC in Gemtext response');
        ctx.assert.assert(first.gemtext.headings.length >= 2, 'Gemtext # and ## headings parsed');
        ctx.assert.assert(first.gemtext.links.length >= 1, 'Gemtext => link parsed');
        ctx.assert.assert(first.gemtext.listItems.length >= 1, 'Gemtext * list item parsed');
        ctx.assert.assert(first.gemtext.quotes.length >= 1, 'Gemtext > quote parsed');
        ctx.assert.assert(first.gemtext.preformattedBlocks.length >= 1, 'Gemtext ``` pre block parsed');

        // 2. Second visit matches TOFU pin
        const second = await ctx.probes.gemini.fetchGemini({
          host: ep.host,
          port: ep.port,
          url: `gemini://${ep.host}:${ep.port}/`,
          tofuStore,
        });
        ctx.assert.assertEqual(second.ok, true, 'Second Gemini fetch ok');
        ctx.assert.assertEqual(second.tofuStatus, 'matched', 'TOFU pin matched on revisit');

        // 3. Redirect follow (30 -> 20)
        const redir = await ctx.probes.gemini.fetchGemini({
          host: ep.host,
          port: ep.port,
          url: `gemini://${ep.host}:${ep.port}/redirect`,
          tofuStore,
          followRedirects: true,
        });
        ctx.assert.assertEqual(redir.ok, true, 'Gemini 30 redirect followed');
        ctx.assert.assertEqual(redir.status, 20, 'Redirect resolved to 20');
        ctx.assert.assertEqual(redir.hops, 1, 'Exactly 1 redirect hop');

        // 4. Non-2x statuses (10, 40, 51, 60) with mandatory empty body & zero ESC
        const statusChecks = [
          { path: '/input', expected: 10 },
          { path: '/temp-fail', expected: 40 },
          { path: '/missing', expected: 51 },
          { path: '/cert-required', expected: 60 },
        ];
        for (const sc of statusChecks) {
          const r = await ctx.probes.gemini.fetchGemini({
            host: ep.host,
            port: ep.port,
            url: `gemini://${ep.host}:${ep.port}${sc.path}`,
            tofuStore,
          });
          ctx.assert.assertEqual(r.ok, true, `Gemini ${sc.path} fetch ok`);
          ctx.assert.assertEqual(r.status, sc.expected, `Gemini ${sc.path} status == ${sc.expected}`);
          ctx.assert.assertEqual(r.hasEmptyBody, true, `Gemini status ${sc.expected} MUST have empty body`);
          ctx.assert.assertEqual(r.hasAnsiEscape, false, `Gemini status ${sc.expected} zero ESC`);
        }
      },
    },

    {
      id: 'protocols.t1.telnet_iac_naws_ttype_negotiation',
      tier: 1,
      suite: 'protocols',
      features: [45],
      edgeCases: [],
      title: 'Telnet Viewer: real TCP RFC 854/1073/1091 IAC WILL/DO/NAWS/TTYPE negotiation, resize & clean NVT echo',
      tags: ['tier1', 'protocols', 'telnet'],
      async run(ctx) {
        requireAppTarget(ctx, 'telnet-viewer');
        const ep = requireEndpoint(ctx, 'viewersTelnet');

        const session = await ctx.probes.telnet.connectTelnet({
          host: ep.host,
          port: ep.port,
          cols: 80,
          rows: 24,
          termType: 'xterm-256color',
          autoNegotiate: true,
        });
        ctx.assert.assertEqual(session.ok, true, `Telnet connect ok (err=${session.error})`);
        try {
          await session.waitFor('WELCOME ID-TELNET', 3000);
          await session.waitFor('NAWS=80x24', 3000);
          await session.waitFor('TTYPE=xterm-256color', 3000);
          ctx.assert.assertEqual(session.isNawsSent(), true, 'NAWS initial negotiation sent');
          ctx.assert.assertEqual(session.getMalformed().length, 0, 'Zero malformed IAC sequences');

          session.sendResize(120, 40);
          await session.waitFor('NAWS=120x40', 3000);

          session.sendLine('hello-telnet-nvt');
          await session.waitFor('ECHO:hello-telnet-nvt', 3000);
          ctx.assert.assertEqual(session.hasAnsiEscape(), false, 'Clean NVT text contains zero ANSI ESC');
        } finally {
          await session.close();
        }
      },
    },

    {
      id: 'protocols.t1.ssh_rfc4253_banner_kexinit_and_text_mode',
      tier: 1,
      suite: 'protocols',
      features: [46],
      edgeCases: [],
      title: 'SSH Viewer: real TCP RFC 4253 banner + explicit KEXINIT, host-key verify, ID_DISPLAY=text 0-ESC & OSC 133',
      tags: ['tier1', 'protocols', 'ssh', 'stdio'],
      async run(ctx) {
        requireAppTarget(ctx, 'ssh-viewer');
        const ep = requireEndpoint(ctx, 'viewersSsh');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');
        const tuiCmd = requireStdioCmd(ctx, 'viewers_ssh_tui');

        // 1. Real TCP RFC 4253 banner + EXPLICIT kexInitSeen === true
        const probe = await ctx.probes.ssh.probeSshBanner({
          host: ep.host,
          port: ep.port,
          sendClientBanner: true,
        });
        ctx.assert.assertEqual(probe.ok, true, `SSH banner probe ok (err=${probe.error})`);
        ctx.assert.assert(probe.banner.startsWith('SSH-2.0-'), 'RFC 4253 SSH-2.0 banner');
        ctx.assert.assertEqual(probe.kexInitSeen, true, 'EXPLICIT SSH_MSG_KEXINIT (code 20) MUST be seen');
        ctx.assert.assert(
          typeof ep.hostKeyFingerprint === 'string' && ep.hostKeyFingerprint.startsWith('SHA256:'),
          'Host key SHA-256 fingerprint present',
        );

        // 2. Host key verification succeeds with expected fingerprint
        const conn = (await safeHttp(ctx, `${baseUrl}/api/ssh-viewer/connect`, {
          method: 'POST',
          body: { presentedFingerprint: ep.hostKeyFingerprint, requestRawPty: false },
        })).json();
        ctx.assert.assertEqual(conn.ok, true, 'SSH connect succeeds on matching host key');
        ctx.assert.assertEqual(conn.hostKeyVerified, true, 'Host key verified');
        ctx.assert.assertEqual(conn.surface, 'osc133_command_blocks', 'Default surface is structured OSC 133');

        // 3. Real stdio SSH TUI in ID_DISPLAY=text (strict 0-ESC) + OSC 133 command block
        const tui = await ctx.probes.stdio.runStdioSession({
          ...tuiCmd,
          env: { ID_DISPLAY: 'text' },
          lines: ['exec ls -la', 'quit'],
        });
        ctx.probes.ssh.assertZeroEscBytes(tui.stdoutBytes, 'viewers_ssh_tui ID_DISPLAY=text');
        ctx.probes.stdio.assertCleanLineProtocol(tui, { label: 'viewers_ssh_tui' });
        const jsonLine = tui.lines.find((l) => l.trim().startsWith('{'));
        ctx.assert.assert(jsonLine, 'Structured OSC 133 command block JSON emitted');
        const block = JSON.parse(jsonLine);
        ctx.assert.assertEqual(block.surface, 'osc133', 'Command block surface is osc133');
        ctx.assert.assertEqual(block.command, 'ls -la', 'Command recorded');
        ctx.assert.assertEqual(block.exit_status, 0, 'Exit status data recorded');
        ctx.assert.assertEqual(block.raw_pty_granted, false, 'Raw PTY not bundled with OSC 133');
      },
    },

    {
      id: 'protocols.t1.multi_transport_asymmetric_carrier_contract',
      tier: 1,
      suite: 'protocols',
      features: [47],
      edgeCases: ['#14'],
      title: 'Multi-Transport Carrier Contract: adapter declaration schema & asymmetric (send, reply_route) Ed25519 dispatch',
      tags: ['tier1', 'protocols', 'multi-transport', 'edge-case-14'],
      async run(ctx) {
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const adRes = (await safeHttp(ctx, `${baseUrl}/api/transport/adapters`)).json();
        ctx.assert.assertEqual(adRes.ok, true, 'Adapter declarations fetched');
        ctx.assert.assert(Array.isArray(adRes.adapters) && adRes.adapters.length >= 4, 'Adapters declared');
        for (const ad of adRes.adapters) {
          ctx.assert.assert(typeof ad.name === 'string' && typeof ad.version === 'string', 'Adapter name/version');
          ctx.assert.assert(ad.shape === 'transport' || ad.shape === 'proxy', 'Adapter shape valid');
          ctx.assert.assert(ad.levels && ad.levels.send && ad.levels.receive, 'Per-direction levels present');
          ctx.assert.assert(
            ad.identity_binding === 'cryptographic' || ad.identity_binding === 'mapped' || ad.identity_binding === 'none',
            `Adapter ${ad.name} declares valid identity_binding (got ${ad.identity_binding})`,
          );
          ctx.assert.assert(ad.addressing && ad.delivery && ad.capability_gating && ad.metering, 'Required schema fields present');
          if (ad.shape === 'proxy') {
            ctx.assert.assert(ad.custody && typeof ad.custody.credential_holder === 'string', 'Proxy declares custody');
            ctx.assert.assertEqual(ad.custody.writes_enabled_by_default, false, 'Proxy writes OFF by default');
          }
        }

        // Sign payload & dispatch asymmetrically (send over id-mail-smtp, reply over id-fax-receive)
        const payload = { op: 'post_note', body: 'Pigeon out, fax back' };
        const signed = (await safeHttp(ctx, `${baseUrl}/api/transport/sign`, {
          method: 'POST',
          body: { payload },
        })).json();

        const disp = await safeHttp(ctx, `${baseUrl}/api/transport/dispatch`, {
          method: 'POST',
          body: {
            send_adapter: 'id-mail-smtp',
            reply_route: { adapter: 'id-fax-receive', address: 'fax://bob-receiver' },
            required_level: 'write-capable',
            capability_ref: 'cap-valid-mail-write',
            payload,
            signatureHex: signed.sigHex,
          },
        });
        ctx.assert.assertEqual(disp.status, 200, 'Asymmetric signed dispatch HTTP 200');
        const body = disp.json();
        ctx.assert.assertEqual(body.asymmetric, true, 'Send and reply adapters are distinct carriers');
        ctx.assert.assertEqual(body.receipt.via, 'id-fax-receive', 'Delivery receipt routed via reply_route');
        ctx.assert.assertEqual(body.authenticated_signer, adRes.carrierPubHex, 'Cryptographic signer authenticated');
      },
    },

    // =========================================================================
    // TIER 2 (6 tests)
    // =========================================================================
    {
      id: 'protocols.t2.html_viewer_xss_sanitization_and_markup_clamps',
      tier: 2,
      suite: 'protocols',
      features: [42],
      edgeCases: ['#13'],
      title: 'Edge Case #13: XSS/scheme neutralization in HTTP & Chrome CDP, !important/unnamed/banned attrs & contrast clamp report',
      tags: ['tier2', 'protocols', 'html', 'chrome', 'edge-case-13', 'security'],
      async run(ctx) {
        requireAppTarget(ctx, 'html-viewer');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        // 1. Raw HTTP check on real untrusted hostile HTML passed via ?html=...
        const hostileHtml = [
          '<a id="bad-js" href="javascript:window.__xss=1">JS Link</a>',
          '<a id="bad-vbs" href="vbscript:msgbox(1)">VBS Link</a>',
          '<a id="bad-data" href="data:text/html,<script>window.__xss=2</script>">Data Link</a>',
          '<a id="bad-proto" href="//evil.invalid/phish">ProtoRel Link</a>',
          '<a id="bad-slash" href="/\\evil.invalid/phish">Backslash Link</a>',
          '<a id="bad-ent" href="&#106;avascript:window.__xss=9">Entity JS Link</a>',
          '<a id="safe-docs" href="/apps/docs-viewer">Safe Docs</a>',
          '<button id="bad-btn" onclick="window.__xss=3" onmouseover=window.__xss=10>Click</button>',
          '<img src=x onerror="window.__xss=5" alt=">">',
          '<svg onload="window.__xss=6"><script>window.__xss=7</script></svg>',
          '<iframe src="javascript:window.__xss=8"></iframe>',
          '<script>window.__xss=4;</script>',
          '<p>Safe <strong>content</strong></p>',
        ].join('\n');
        const htmlViewerUrl = `${baseUrl}/apps/html-viewer?html=${encodeURIComponent(hostileHtml)}`;
        const xssRes = await safeHttp(ctx, htmlViewerUrl);
        ctx.assert.assertEqual(xssRes.status, 200, 'Hostile HTML sanitized HTTP 200');
        const cspHeader = String(xssRes.headers['content-security-policy'] ?? '');
        ctx.assert.assertIncludes(cspHeader, "script-src 'none'", 'HTML viewer MUST enforce strict script-src none CSP');
        const lowerHtml = xssRes.text.toLowerCase();
        ctx.assert.assertNotIncludes(lowerHtml, 'javascript:', 'javascript: neutralized in HTTP');
        ctx.assert.assertNotIncludes(lowerHtml, 'vbscript:', 'vbscript: neutralized in HTTP');
        ctx.assert.assertNotIncludes(lowerHtml, 'data:text/html', 'data:text/html neutralized in HTTP');
        ctx.assert.assertNotIncludes(lowerHtml, '<script', '<script> stripped in HTTP');
        ctx.assert.assertNotIncludes(lowerHtml, '<svg', '<svg> stripped in HTTP');
        ctx.assert.assertNotIncludes(lowerHtml, '<iframe', '<iframe> stripped in HTTP');
        ctx.assert.assertNotIncludes(lowerHtml, 'onclick=', 'Inline onclick stripped in HTTP');
        ctx.assert.assertNotIncludes(lowerHtml, 'onerror=', 'Inline onerror stripped in HTTP');
        ctx.assert.assertNotIncludes(lowerHtml, 'onload=', 'Inline onload stripped in HTTP');
        ctx.assert.assertNotIncludes(lowerHtml, 'href="//', 'Protocol-relative // neutralized');
        ctx.assert.assertNotIncludes(lowerHtml, 'href="/\\', 'Backslash /\\ URL neutralized');
        ctx.assert.assertIncludes(xssRes.text, '<p>Safe <strong>content</strong></p>', 'Safe semantic markup preserved');
        ctx.assert.assertIncludes(xssRes.text, 'href="/apps/docs-viewer"', 'Safe relative href preserved');

        // 2. Real headless Chrome CDP verification of sanitized DOM
        const browser = await ctx.probes.dom.launchBrowser({ timeoutMs: 15000 });
        try {
          const page = await browser.openPage(htmlViewerUrl, { width: 1280, height: 800 });
          const domCheck = await page.evaluate(`(() => {
            const links = Array.from(document.querySelectorAll('#viewer-root a')).map(a => a.getAttribute('href') || '');
            const scripts = document.querySelectorAll('#viewer-root script').length;
            const badBtn = document.getElementById('bad-btn');
            const safeDocs = document.getElementById('safe-docs');
            return {
              xssFlag: window.__xss ?? null,
              links,
              scripts,
              hasOnclick: badBtn ? badBtn.hasAttribute('onclick') : false,
              safeDocsHref: safeDocs ? safeDocs.getAttribute('href') : null,
            };
          })()`);
          ctx.assert.assertEqual(domCheck.xssFlag, null, 'No XSS payload executed in Chrome CDP');
          ctx.assert.assertEqual(domCheck.scripts, 0, 'Zero <script> nodes in sanitized Chrome DOM');
          ctx.assert.assertEqual(domCheck.hasOnclick, false, 'Zero onclick handlers in Chrome DOM');
          ctx.assert.assertEqual(domCheck.safeDocsHref, '/apps/docs-viewer', 'Safe Docs anchor preserved in Chrome DOM');
          ctx.assert.assert(
            Array.isArray(domCheck.links) && domCheck.links.length >= 6,
            `Sanitized DOM MUST retain >= 6 sanitized anchor elements (got ${domCheck.links?.length ?? 0})`,
          );
          for (const href of domCheck.links) {
            ctx.assert.assert(!/^javascript:|^vbscript:|^data:text\/html|^\/\/|^\/\\/i.test(href), `DOM href safe: ${href}`);
          }
          ctx.assert.assertEqual(page.getPageErrors().length, 0, 'Zero Chrome page errors');
        } finally {
          await browser.close();
        }

        // 3. Semantic markup validator (#5679): !important, unnamed controls, banned attrs & contrast clamp
        const val = await safeHttp(ctx, `${baseUrl}/api/html-viewer/validate-markup`, {
          method: 'POST',
          body: {
            rawCss: 'a { color: red !important; }',
            nodes: [
              { tag: 'button', name: '', attrs: { class: 'raw-btn', style: 'color:red' } },
              { tag: 'link', name: 'Bad', attrs: { href: 'javascript:alert(1)' } },
            ],
            contrastAssertion: { requestedRatio: 2.1 },
          },
        });
        ctx.assert.assertEqual(val.status, 422, 'Semantic violations rejected with HTTP 422');
        const vBody = val.json();
        const codes = new Set(vBody.violations.map((v) => v.code));
        ctx.assert.assert(codes.has('CSS_IMPORTANT_FORBIDDEN'), '!important rejected as build error');
        ctx.assert.assert(codes.has('UNNAMED_INTERACTIVE_CONTROL'), 'Unnamed interactive control rejected');
        ctx.assert.assert(codes.has('BANNED_PRESENTATION_ATTR'), 'Banned presentation attrs (class/style) rejected');
        ctx.assert.assert(codes.has('DANGEROUS_URL_SCHEME'), 'Dangerous URL scheme rejected');
        ctx.assert.assert(Array.isArray(vBody.clamps) && vBody.clamps.length === 1, 'Contrast clamp reported');
        ctx.assert.assertEqual(vBody.clamps[0].requested, 2.1, 'Clamp reports requested contrast');
        ctx.assert.assertEqual(vBody.clamps[0].clamped, 4.5, 'Clamp reports clamped WCAG contrast');
      },
    },

    {
      id: 'protocols.t2.gopher_malformed_lines_and_protocol_strictness',
      tier: 2,
      suite: 'protocols',
      features: [43],
      edgeCases: [],
      title: 'Gopher Viewer: raw probe flags protocol violations strictly; viewer degrades malformed lines safely to info (i)',
      tags: ['tier2', 'protocols', 'gopher', 'negative'],
      async run(ctx) {
        requireAppTarget(ctx, 'gopher-viewer');
        const ep = requireEndpoint(ctx, 'viewersGopher');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        // 1. Live TCP Gopher server never emits malformed wire frames; unknown selector returns compliant RFC 1436 type-3 error
        const raw = await ctx.probes.gopher.fetchGopher({ host: ep.host, port: ep.port, selector: '/malformed' });
        ctx.assert.assertEqual(raw.ok, true, 'TCP fetch completed');
        ctx.assert.assertEqual(raw.hasAnsiEscape, false, 'Gopher error menu contains zero ANSI ESC');
        ctx.assert.assertEqual(raw.menu.ok, true, 'Production Gopher returns RFC 1436 compliant error menu');
        ctx.assert.assertEqual(raw.menu.terminatedByDotCrlf, true, 'Gopher error menu terminated by .\\r\\n');
        ctx.assert.assert(raw.menu.typesSet.has('3'), 'Unknown selector returns RFC 1436 type 3 error item');

        // 1b. Raw client Gopher menu parser strictly rejects malformed non-tabbed frames
        const malformedParsed = ctx.probes.gopher.parseGopherMenu(
          'BrokenLineNoTabs\r\n0Good Line\t/doc/1\t127.0.0.1\t70\r\n.\r\n',
        );
        ctx.assert.assertEqual(malformedParsed.ok, false, 'Raw probe strictly marks malformed menu ok=false');
        ctx.assert.assert(malformedParsed.malformedLines.length >= 1, 'Raw probe records malformed line');

        // 2. Viewer degrades malformed lines + strips injected ANSI ESC cleanly into type 'i'
        const degraded = (await safeHttp(ctx, `${baseUrl}/api/gopher-viewer/parse`, {
          method: 'POST',
          body: { rawMenu: '\x1b[31mBrokenLineNoTabs\r\n0Good Line\t/doc/1\t127.0.0.1\t70\r\n.\r\n' },
        })).json();
        ctx.assert.assertEqual(degraded.ok, true, 'Viewer degrades malformed menu without crashing');
        ctx.assert.assertEqual(degraded.items.length, 2, 'Both lines represented');
        ctx.assert.assertEqual(degraded.items[0].type, 'i', 'Malformed line degraded to informational type i');
        ctx.assert.assertEqual(degraded.items[0].degraded, true, 'Degraded flag set');
        ctx.assert.assertZeroEscBytes(degraded.items[0].display, 'Gopher viewer stripped ANSI ESC');
        ctx.assert.assertEqual(degraded.items[1].type, '0', 'Valid sibling line preserved');
      },
    },

    {
      id: 'protocols.t2.gemini_tofu_mismatch_redirect_loop_and_sensitive_input',
      tier: 2,
      suite: 'protocols',
      features: [44],
      edgeCases: [],
      title: 'Gemini Viewer: cert rotation triggers loud TOFU mismatch halt, >5 redirect loop aborted & status 11 masked',
      tags: ['tier2', 'protocols', 'gemini', 'tls', 'security'],
      async run(ctx) {
        requireAppTarget(ctx, 'gemini-viewer');
        const ep = requireEndpoint(ctx, 'viewersGemini');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');
        ctx.assert.assert(ep.rotatedPort && ep.rotatedFingerprint, 'Rotated Gemini cert fixture available');
        ctx.assert.assertNotEqual(ep.rotatedFingerprint, ep.fingerprint, 'Rotated cert has distinct SHA-256 fingerprint');

        // 1. Real TLS probe detects TOFU mismatch against rotated server
        const mismatch = await ctx.probes.gemini.fetchGemini({
          host: ep.rotatedHost,
          port: ep.rotatedPort,
          url: `gemini://${ep.rotatedHost}:${ep.rotatedPort}/`,
          expectedSha256: ep.fingerprint,
        });
        ctx.assert.assertEqual(mismatch.ok, false, 'TLS TOFU mismatch MUST fail');
        ctx.assert.assertEqual(mismatch.error, 'tofu_mismatch', 'Exact tofu_mismatch error from TLS probe');
        ctx.assert.assertEqual(mismatch.tofuStatus, 'mismatch', 'tofuStatus === mismatch');

        // 2. Gemini viewer TOFU check halts loudly on cert rotation
        const viewerTofu = await safeHttp(ctx, `${baseUrl}/api/gemini-viewer/check`, {
          method: 'POST',
          body: { action: 'verify_tofu', host: ep.host, port: ep.port, actualFingerprint: ep.rotatedFingerprint },
        });
        ctx.assert.assertEqual(viewerTofu.status, 403, 'Viewer TOFU mismatch returns HTTP 403');
        ctx.assert.assertEqual(viewerTofu.json().error, 'tofu_mismatch', 'Viewer halts with tofu_mismatch');
        ctx.assert.assertEqual(viewerTofu.json().halted, true, 'Viewer halted connection loudly');

        // 3. Real TLS redirect loop (>5 redirects) aborted cleanly
        const loop = await ctx.probes.gemini.fetchGemini({
          host: ep.host,
          port: ep.port,
          url: `gemini://${ep.host}:${ep.port}/loop`,
          expectedSha256: ep.fingerprint,
          followRedirects: true,
          maxRedirects: 5,
        });
        ctx.assert.assertEqual(loop.ok, false, 'Redirect loop MUST abort');
        ctx.assert.assertEqual(loop.error, 'too_many_redirects', 'Exact too_many_redirects error');

        // 4. Status 11 sensitive input: empty body + masked input (never echoed!)
        const secretProbe = await ctx.probes.gemini.fetchGemini({
          host: ep.host,
          port: ep.port,
          url: `gemini://${ep.host}:${ep.port}/secret`,
          expectedSha256: ep.fingerprint,
        });
        ctx.assert.assertEqual(secretProbe.ok, true, 'Status 11 fetch ok');
        ctx.assert.assertEqual(secretProbe.status, 11, 'Status == 11');
        ctx.assert.assertEqual(secretProbe.category, 'sensitive_input', 'Category === sensitive_input');
        ctx.assert.assertEqual(secretProbe.hasEmptyBody, true, 'Status 11 MUST have empty body');
        ctx.assert.assertEqual(secretProbe.hasAnsiEscape, false, 'Status 11 zero ESC');

        const maskedPrompt = (await safeHttp(ctx, `${baseUrl}/api/gemini-viewer/check`, {
          method: 'POST',
          body: { action: 'prompt_input', status: 11, input: 'ultra-secret-passphrase' },
        })).json();
        ctx.assert.assertEqual(maskedPrompt.masked, true, 'Status 11 input MUST be masked');
        ctx.assert.assert(typeof maskedPrompt.displayEcho === 'string', 'displayEcho is string');
        ctx.assert.assertNotIncludes(maskedPrompt.displayEcho, 'ultra-secret-passphrase', 'Sensitive input NEVER echoed in cleartext');
      },
    },

    {
      id: 'protocols.t2.telnet_plaintext_nonloopback_security_gate',
      tier: 2,
      suite: 'protocols',
      features: [45],
      edgeCases: [],
      title: 'Telnet Viewer (#13929 Q4): refuses plaintext non-loopback host (203.0.113.10), permits loopback & overlay tunnel',
      tags: ['tier2', 'protocols', 'telnet', 'security'],
      async run(ctx) {
        requireAppTarget(ctx, 'telnet-viewer');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        // 1. Direct probe gate + connectTelnet refusal
        const gateRefused = ctx.probes.telnet.checkPlaintextGate('203.0.113.10');
        ctx.assert.assertEqual(gateRefused.allowed, false, 'Plaintext non-loopback refused by gate');
        ctx.assert.assertEqual(gateRefused.reason, 'plaintext_non_loopback_refused', 'Exact gate refusal reason');

        const connRefused = await ctx.probes.telnet.connectTelnet({ host: '203.0.113.10', port: 23 });
        ctx.assert.assertEqual(connRefused.ok, false, 'connectTelnet refuses plaintext non-loopback');
        ctx.assert.assertEqual(connRefused.error, 'plaintext_gate_refused', 'Exact plaintext_gate_refused error');

        // 2. Loopback & overlay tunnel permitted
        ctx.assert.assertEqual(ctx.probes.telnet.checkPlaintextGate('127.0.0.1').allowed, true, 'Loopback allowed');
        ctx.assert.assertEqual(
          ctx.probes.telnet.checkPlaintextGate('203.0.113.10', { overlayTunnel: true }).allowed,
          true,
          'Overlay tunnel allowed for remote host',
        );

        // 3. Telnet viewer app enforces plaintext non-loopback gate
        const viewerRefused = await safeHttp(ctx, `${baseUrl}/api/telnet-viewer/connect`, {
          method: 'POST',
          body: { host: '203.0.113.10', port: 23, overlayTunnel: false },
        });
        ctx.assert.assertEqual(viewerRefused.status, 403, 'Telnet viewer refuses non-loopback plaintext with HTTP 403');
        ctx.assert.assertEqual(viewerRefused.json().ok, false, 'Telnet viewer refused');
        ctx.assert.assertEqual(viewerRefused.json().error, 'plaintext_gate_refused', 'Exact plaintext_gate_refused');

        const viewerOverlay = await safeHttp(ctx, `${baseUrl}/api/telnet-viewer/connect`, {
          method: 'POST',
          body: { host: '203.0.113.10', port: 23, overlayTunnel: true },
        });
        ctx.assert.assertEqual(viewerOverlay.status, 200, 'Telnet viewer permits overlay tunnel');
      },
    },

    {
      id: 'protocols.t2.ssh_hostkey_mismatch_and_pty_capability_separation',
      tier: 2,
      suite: 'protocols',
      features: [46],
      edgeCases: [],
      title: 'SSH Viewer (#5902): host-key mismatch loudly rejected, OSC 133 cannot escalate to raw PTY & invalid ID_DISPLAY rejected',
      tags: ['tier2', 'protocols', 'ssh', 'security'],
      async run(ctx) {
        requireAppTarget(ctx, 'ssh-viewer');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');
        const ep = requireEndpoint(ctx, 'viewersSsh');
        const vs = requireViewersSuite(ctx);
        const tuiCmd = requireStdioCmd(ctx, 'viewers_ssh_tui');

        // 1. Host-key mismatch loudly rejected
        const badHostKey = await safeHttp(ctx, `${baseUrl}/api/ssh-viewer/connect`, {
          method: 'POST',
          body: { presentedFingerprint: vs.sampleSshWrongFingerprint, requestRawPty: false },
        });
        ctx.assert.assertEqual(badHostKey.status, 403, 'Host-key mismatch rejected with HTTP 403');
        ctx.assert.assertEqual(badHostKey.json().error, 'host_key_mismatch', 'Exact host_key_mismatch error');

        // 2. #5902 capability separation: OSC 133 grant CANNOT escalate to raw PTY
        const rawPtyDenied = await safeHttp(ctx, `${baseUrl}/api/ssh-viewer/connect`, {
          method: 'POST',
          body: { presentedFingerprint: ep.hostKeyFingerprint, requestRawPty: true, rawPtyCapabilityGranted: false },
        });
        ctx.assert.assertEqual(rawPtyDenied.status, 403, 'Raw PTY escalation refused with HTTP 403');
        const body = rawPtyDenied.json();
        ctx.assert.assertEqual(body.error, 'raw_pty_capability_required', 'Exact raw_pty_capability_required error');
        ctx.assert.assertEqual(body.grantedSurface, 'osc133_command_blocks', 'Remains scoped to OSC 133');
        ctx.assert.assertEqual(body.instanceBound, true, 'Grant is strictly instance-bound');

        // 3. Stdio TUI refuses raw PTY & refuses unknown ID_DISPLAY
        const tuiPty = await ctx.probes.stdio.runStdioSession({
          ...tuiCmd,
          env: { ID_DISPLAY: 'text' },
          lines: ['pty raw', 'quit'],
        });
        ctx.assert.assertIncludes(tuiPty.stdoutText, 'ERROR: raw_pty_capability_required', 'Stdio SSH TUI refuses raw PTY');

        const badMode = await ctx.probes.stdio.runStdioSession({
          ...tuiCmd,
          env: { ID_DISPLAY: 'invalid-display-mode' },
          lines: ['quit'],
        });
        ctx.assert.assertNotEqual(badMode.exitCode, 0, 'Unknown ID_DISPLAY refuses session join');
        const badModeMsg = badMode.stderrText || badMode.stdoutText || '';
        ctx.assert.assertIncludes(
          badModeMsg,
          'world: ID_DISPLAY must be one of: auto, alternate, primary, text',
          'Canonical #14861 ID_DISPLAY refusal message required',
        );
        ctx.assert.assertNotIncludes(badModeMsg, 'invalid-display-mode', 'Must not echo untrusted ID_DISPLAY input');
      },
    },

    {
      id: 'protocols.t2.asymmetric_carrier_downgrade_identity_and_revocation',
      tier: 2,
      suite: 'protocols',
      features: [47],
      edgeCases: ['#14'],
      title: 'Edge Case #14: rejects downgrade, spoofed carrier headers, receipt-time revocation & proxy write escalation',
      tags: ['tier2', 'protocols', 'multi-transport', 'edge-case-14', 'security'],
      async run(ctx) {
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const payload = { op: 'write_state', key: 'k1', value: 'v1' };
        const signed = (await safeHttp(ctx, `${baseUrl}/api/transport/sign`, {
          method: 'POST',
          body: { payload },
        })).json();

        // 1. Downgrade attack: asserting sync-equivalent over a read-only carrier MUST be rejected
        const downgrade = await safeHttp(ctx, `${baseUrl}/api/transport/dispatch`, {
          method: 'POST',
          body: {
            send_adapter: 'id-fax-receive',
            reply_route: { adapter: 'id-fax-receive', address: 'fax://bob' },
            required_level: 'sync-equivalent',
            capability_ref: 'cap-valid-sync',
            payload,
            signatureHex: signed.sigHex,
          },
        });
        ctx.assert.assertEqual(downgrade.status, 403, 'Downgrade attack returns HTTP 403');
        ctx.assert.assertEqual(downgrade.json().error, 'downgrade_rejected', 'Exact downgrade_rejected error');

        // 2. Spoofed carrier headers (both envelope & HTTP header) NEVER confer identity
        const spoofed = await safeHttp(ctx, `${baseUrl}/api/transport/dispatch`, {
          method: 'POST',
          headers: { 'X-Carrier-Identity': 'alice@trusted.id' },
          body: {
            send_adapter: 'id-mail-smtp',
            reply_route: { adapter: 'id-fax-receive', address: 'fax://bob' },
            required_level: 'write-capable',
            capability_ref: 'cap-valid-mail-write',
            carrierHeaders: { From: 'alice@trusted.id' },
            payload,
            signatureHex: '00'.repeat(64),
          },
        });
        ctx.assert.assertEqual(spoofed.status, 403, 'Spoofed carrier header rejected with HTTP 403');
        ctx.assert.assertEqual(spoofed.json().error, 'spoofed_carrier_identity_rejected', 'Spoofed carrier identity rejected');

        // 3. Receipt-time revocation: store-and-forward capability revoked before receipt MUST fail
        const revSetup = await safeHttp(ctx, `${baseUrl}/api/transport/revoke`, {
          method: 'POST',
          body: { cap_token: 'cap-revoked-after-send' },
        });
        ctx.assert.assertEqual(revSetup.status, 200, 'Revoking capability via /api/transport/revoke returns HTTP 200');

        const revoked = await safeHttp(ctx, `${baseUrl}/api/transport/dispatch`, {
          method: 'POST',
          body: {
            send_adapter: 'id-mail-smtp',
            reply_route: { adapter: 'id-fax-receive', address: 'fax://bob' },
            required_level: 'write-capable',
            capability_ref: 'cap-revoked-after-send',
            payload,
            signatureHex: signed.sigHex,
          },
        });
        ctx.assert.assertEqual(revoked.status, 403, 'Receipt-time revoked capability returns HTTP 403');
        ctx.assert.assertEqual(revoked.json().error, 'capability_revoked_at_receipt', 'Exact capability_revoked_at_receipt error');

        // 4. Proxy writes OFF by default & scope-bounded
        const proxyWrite = await safeHttp(ctx, `${baseUrl}/api/transport/dispatch`, {
          method: 'POST',
          body: {
            send_adapter: 'id-http-proxy',
            reply_route: { adapter: 'id-http-proxy', address: 'https://proxy/cb' },
            required_level: 'write-capable',
            capability_ref: 'cap-valid-write',
            payload,
            signatureHex: signed.sigHex,
          },
        });
        ctx.assert.assertEqual(proxyWrite.status, 403, 'Proxy write rejected by default with HTTP 403');
        ctx.assert.assertEqual(proxyWrite.json().error, 'proxy_writes_disabled_by_default', 'Proxy writes OFF by default');
      },
    },
  ];
}
