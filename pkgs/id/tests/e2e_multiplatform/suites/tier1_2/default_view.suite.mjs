import {
  requireAppTarget,
  requireEndpoint,
} from '../../lib/targets.mjs';

export const suiteMeta = {
  name: 'default-view',
  description: 'Tier 1-2 Default ID Layout View (#52; Edge Cases #5, #12, #13)',
};

const EDGE5_BREAKPOINTS = [
  { name: 'XL', width: 1440, height: 900 },
  { name: 'LG', width: 1080, height: 800 },
  { name: 'MD', width: 720, height: 800 },
  { name: 'SM', width: 360, height: 740 },
  { name: 'XL-return', width: 1440, height: 900 },
];

const MOBILE_PAGES = [
  { page: 'explore_graph', selector: '#region-center' },
  { page: 'stream', selector: '#region-stream' },
  { page: 'discover', selector: '#region-discover' },
  { page: 'apps', selector: '#region-apps' },
  { page: 'qotd', selector: '#region-qotd' },
];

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

export function getTests() {
  return [
    // =========================================================================
    // TIER 1 (5 tests)
    // =========================================================================
    {
      id: 'default_view.t1.five_regions_real_chrome_cdp',
      tier: 1,
      suite: 'default-view',
      features: [52],
      edgeCases: ['#5'],
      title: 'Default View XL (1440x900) in real Chrome CDP: all 5 regions visible, center largest, zero errors/overflow',
      tags: ['tier1', 'default-view', 'chrome', 'edge-case-5'],
      async run(ctx) {
        requireAppTarget(ctx, 'default-view');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const browser = await ctx.probes.dom.launchBrowser({ timeoutMs: 15000 });
        try {
          const page = await browser.openPage(`${baseUrl}/`, { width: 1440, height: 900 });

          const qotd = await page.queryInfo('#region-qotd');
          const left = await page.queryInfo('#region-stream');
          const center = await page.queryInfo('#region-center');
          const right = await page.queryInfo('#region-discover');
          const bottom = await page.queryInfo('#region-apps');
          const launchBtn = await page.queryInfo('#btn-launch-app');
          const bgCount = await page.queryInfo('#bg-count');

          ctx.assert.assertEqual(qotd.exists && qotd.visible, true, 'Top QOTD region visible at XL');
          ctx.assert.assertEqual(left.exists && left.visible, true, 'Left Global Stream region visible at XL');
          ctx.assert.assertEqual(center.exists && center.visible, true, 'Center Explorer+Graph region visible at XL');
          ctx.assert.assertEqual(right.exists && right.visible, true, 'Right Merged Discover region visible at XL');
          ctx.assert.assertEqual(bottom.exists && bottom.visible, true, 'Bottom Open Apps Tabs bar visible at XL');
          ctx.assert.assertEqual(launchBtn.exists && launchBtn.visible, true, '[+ Launch App] visible');
          ctx.assert.assertEqual(bgCount.exists && bgCount.visible, true, '[Background (N)] visible');

          // Center MUST be strictly wider than both sidebars
          ctx.assert.assert(
            center.rect.width > left.rect.width && center.rect.width > right.rect.width,
            `Center pane (${center.rect.width}px) MUST be wider than left (${left.rect.width}px) and right (${right.rect.width}px)`,
          );

          const overflow = await page.checkNoHorizontalOverflow();
          ctx.assert.assertEqual(overflow.ok, true, `Zero horizontal overflow at XL (overflowPx=${overflow.overflowPx})`);
          ctx.assert.assertEqual(page.getPageErrors().length, 0, 'Zero page errors in Chrome');
          ctx.assert.assertEqual(page.getConsoleErrors().length, 0, 'Zero console errors in Chrome');
        } finally {
          await browser.close();
        }
      },
    },

    {
      id: 'default_view.t1.global_stream_compose_reply_and_entries',
      tier: 1,
      suite: 'default-view',
      features: [52],
      edgeCases: [],
      title: 'Default View Global Stream: renders chat/phpbb/tweet/app_result and persists interactive compose & reply',
      tags: ['tier1', 'default-view', 'chrome', 'stream'],
      async run(ctx) {
        requireAppTarget(ctx, 'default-view');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const browser = await ctx.probes.dom.launchBrowser({ timeoutMs: 15000 });
        try {
          const page = await browser.openPage(`${baseUrl}/`, { width: 1440, height: 900 });
          await page.waitForFunction('typeof window.__idWasmHost?.whenIdle === "function"', {
            timeoutMs: 5000,
            label: 'default_view __idWasmHost ready',
          });
          await page.evaluate('window.__idWasmHost.whenIdle()');

          // Verify all 4 stream kinds rendered
          const kinds = await page.evaluate(`Array.from(document.querySelectorAll('#stream-entries .stream-entry')).map(e => e.getAttribute('data-kind'))`);
          for (const k of ['chat', 'phpbb', 'tweet', 'app_result']) {
            ctx.assert.assertIncludes(kinds, k, `Global stream includes entry kind "${k}"`);
          }

          // Interactive compose & reply via real form submission in Chrome CDP
          const uniqueMsg = `CDP reply persisted ${Date.now()}`;
          await page.fill('#stream-author', 'tester');
          await page.fill('#stream-reply-to', 'st-1');
          await page.fill('#stream-body', uniqueMsg);

          await page.waitForNavigationAfter(() => page.click('#stream-submit'), { timeoutMs: 8000 });

          // Reload and verify persistence
          await page.goto(`${baseUrl}/`);
          const streamText = (await page.queryInfo('#stream-entries')).text;
          ctx.assert.assertIncludes(streamText, uniqueMsg, 'Composed stream reply persists across reload');
          ctx.assert.assertIncludes(streamText, 'in reply to st-1', 'Reply target persists across reload');
          ctx.assert.assertEqual(page.getPageErrors().length, 0, 'Zero page errors');
        } finally {
          await browser.close();
        }
      },
    },

    {
      id: 'default_view.t1.apps_tabs_launch_and_background_sessions',
      tier: 1,
      suite: 'default-view',
      features: [52],
      edgeCases: ['#5'],
      title: 'Default View Bottom Bar: [+ Launch App] increments open tabs & [Background (N)] with contained embed pane',
      tags: ['tier1', 'default-view', 'chrome', 'edge-case-5'],
      async run(ctx) {
        requireAppTarget(ctx, 'default-view');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        // Verify <roc-wasm-app> embed containment in HTML
        const htmlRes = await safeHttp(ctx, `${baseUrl}/`);
        ctx.assert.assertEqual(htmlRes.status, 200, 'Default view HTTP 200');
        const embedCheck = ctx.probes.http.assertWasmInHtmlEmbed(htmlRes.text, 'default-view');
        ctx.assert.assertEqual(embedCheck.ok, true, 'Impure child pane has valid <roc-wasm-app> + <noscript>');

        const browser = await ctx.probes.dom.launchBrowser({ timeoutMs: 15000 });
        try {
          const page = await browser.openPage(`${baseUrl}/`, { width: 1440, height: 900 });
          await page.waitForFunction('typeof window.__idWasmHost?.whenIdle === "function"', {
            timeoutMs: 5000,
            label: 'default_view __idWasmHost ready',
          });
          await page.evaluate('window.__idWasmHost.whenIdle()');

          const embedUpgrade = await page.evaluate(`(() => {
            const el = document.getElementById('child-embed-pane');
            const stage = el?.shadowRoot?.querySelector('.roc-stage');
            return {
              defined: Boolean(customElements.get('roc-wasm-app')),
              isRealPool: Boolean(window.__idWasmHost?.isRealSessionPool()),
              sessionState: el?.sessionState ?? null,
              stageVisible: Boolean(stage && !stage.hidden),
              stageTextLen: stage ? String(stage.textContent || '').trim().length : 0,
            };
          })()`);
          ctx.assert.assertEqual(embedUpgrade.defined, true, '<roc-wasm-app> custom element registered on default view');
          ctx.assert.assertEqual(embedUpgrade.isRealPool, true, 'Default view backed by real WasmSessionPool');
          ctx.assert.assertEqual(embedUpgrade.sessionState, 'ready', '#child-embed-pane reached ready state');
          ctx.assert.assertEqual(embedUpgrade.stageVisible, true, '#child-embed-pane Shadow DOM .roc-stage visible');
          ctx.assert.assert(embedUpgrade.stageTextLen > 0, '#child-embed-pane rendered non-empty Shadow DOM view');

          const beforeTabs = await page.queryInfo('#open-tabs-list .app-tab');
          const beforeBg = await page.queryInfo('#bg-count');
          const beforeCount = beforeTabs.count;
          ctx.assert.assert(beforeCount >= 1, 'Initial open tabs count >= 1');
          ctx.assert.assertEqual(beforeBg.attrs['data-bg-count'], String(beforeCount), 'Initial background count matches tabs');

          await page.click('#btn-launch-app');
          await page.evaluate('window.__idWasmHost.whenIdle()');

          const afterTabs = await page.queryInfo('#open-tabs-list .app-tab');
          const afterBg = await page.queryInfo('#bg-count');
          const embedPane = await page.queryInfo('#child-embed-pane');
          const tracked = await page.evaluate('window.__idWasmHost.listTrackedSessions()');
          const newest = tracked[tracked.length - 1];
          ctx.assert.assertEqual(afterTabs.count, beforeCount + 1, 'Clicking [+ Launch App] adds open tab');
          ctx.assert.assertEqual(afterBg.attrs['data-bg-count'], String(beforeCount + 1), '[Background (N)] incremented');
          ctx.assert.assertIncludes(afterBg.text, `Background (${beforeCount + 1})`, 'Background label updated');
          ctx.assert.assertEqual(newest?.inPool, true, 'Newly launched session is mounted in real WasmSessionPool');
          ctx.assert.assertEqual(embedPane.attrs.mode, 'embed', 'Impure child pane contained with mode="embed"');

          const serverSessions = (await safeHttp(ctx, `${baseUrl}/api/sessions`)).json();
          ctx.assert.assertEqual(serverSessions.ok, true, 'GET /api/sessions succeeded');
          ctx.assert.assertEqual(
            serverSessions.sessions.some((s) => s.session_id === newest.session_id),
            true,
            `Server /api/sessions persisted newly launched session ${newest.session_id}`,
          );
          ctx.assert.assertEqual(page.getPageErrors().length, 0, 'Zero page errors');
          ctx.assert.assertEqual(page.getConsoleErrors().length, 0, 'Zero console errors');
        } finally {
          await browser.close();
        }
      },
    },

    {
      id: 'default_view.t1.zero_js_cdp_and_form_post_fallback',
      tier: 1,
      suite: 'default-view',
      features: [52],
      edgeCases: [],
      title: 'Default View Zero-JS: Emulation.setScriptExecutionDisabled + semantic HTML audit + native <form method="POST">',
      tags: ['tier1', 'default-view', 'chrome', 'zero-js'],
      async run(ctx) {
        requireAppTarget(ctx, 'default-view');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        // 1. Strict zero-WASM semantic HTML inspection on zero-JS view
        const nojsHtml = await safeHttp(ctx, `${baseUrl}/?mode=zero-js`);
        ctx.assert.assertEqual(nojsHtml.status, 200, 'Zero-JS view HTTP 200');
        ctx.assert.assertNoViolations(
          ctx.probes.http.inspectNativeSemanticHtmlNoWasm(nojsHtml.text),
          'Zero-JS default-view semantic HTML',
        );

        // 2. Real Chrome CDP with script execution disabled BEFORE goto
        const browser = await ctx.probes.dom.launchBrowser({ timeoutMs: 15000 });
        try {
          const page = await browser.openPage(null, { width: 1440, height: 900 });
          await page.cdp.send('Emulation.setScriptExecutionDisabled', { value: true });
          await page.goto(`${baseUrl}/`);

          // Confirm page scripts truly did not execute
          const jsRan = await page.evaluate(
            'typeof window.__idWasmHost !== "undefined" || customElements.get("roc-wasm-app") !== undefined',
          );
          ctx.assert.assertEqual(jsRan, false, 'Page JS MUST NOT run when script execution disabled');

          // Confirm all 5 regions AND <noscript> zero-JS nav render visibly
          for (const sel of ['#region-qotd', '#region-stream', '#region-center', '#region-discover', '#region-apps', '#zero-js-nav']) {
            const info = await page.queryInfo(sel);
            ctx.assert.assertEqual(info.exists && info.visible, true, `Zero-JS element ${sel} visible`);
          }

          // Native HTML <form method="POST"> submission without JS
          const msg = `ZeroJS POST ${Date.now()}`;
          await page.fill('#stream-body', msg);
          await page.waitForNavigationAfter(() => page.click('#stream-submit'), { timeoutMs: 8000 });

          await page.goto(`${baseUrl}/`);
          const streamText = (await page.queryInfo('#stream-entries')).text;
          ctx.assert.assertIncludes(streamText, msg, 'Native zero-JS form POST persisted message');
        } finally {
          await browser.close();
        }
      },
    },

    {
      id: 'default_view.t1.tui_stdio_default_view_five_regions',
      tier: 1,
      suite: 'default-view',
      features: [52],
      edgeCases: ['#5'],
      title: 'Default View TUI Stdio: ID_DISPLAY=text 0-ESC renders all 5 regions and switches pages via keys 1..5',
      tags: ['tier1', 'default-view', 'stdio', 'edge-case-5'],
      async run(ctx) {
        requireAppTarget(ctx, 'default-view');
        const tuiCmd = requireStdioCmd(ctx, 'viewers_default_view_tui');

        const res = await ctx.probes.stdio.runStdioSession({
          ...tuiCmd,
          env: { ID_DISPLAY: 'text' },
          lines: ['1', '2', '3', '4', '5', 'quit'],
        });
        ctx.probes.stdio.assertCleanLineProtocol(res, { label: 'viewers_default_view_tui (ID_DISPLAY=text)' });

        for (const region of ['[1:Explore+Graph]', '[2:Stream]', '[3:Discover]', '[4:Apps/BG]', '[5:QOTD]']) {
          ctx.assert.assertIncludes(res.stdoutText, region, `TUI renders region ${region}`);
        }
        for (const p of ['PAGE: explore_graph', 'PAGE: stream', 'PAGE: discover', 'PAGE: apps', 'PAGE: qotd']) {
          ctx.assert.assertIncludes(res.stdoutText, p, `TUI switches to ${p}`);
        }
        ctx.assert.assertIncludes(res.stdoutText, 'restarts=0', 'TUI preserves session across page switches');
      },
    },

    // =========================================================================
    // TIER 2 (5 tests)
    // =========================================================================
    {
      id: 'default_view.t2.responsive_breakpoints_xl_lg_md_sm_no_overflow',
      tier: 2,
      suite: 'default-view',
      features: [52],
      edgeCases: ['#5'],
      title: 'Edge Case #5: XL/LG/MD/SM/XL-return sweep in Chrome CDP, 5 SM pages verified, zero horizontal overflow',
      tags: ['tier2', 'default-view', 'chrome', 'edge-case-5'],
      async run(ctx) {
        requireAppTarget(ctx, 'default-view');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const browser = await ctx.probes.dom.launchBrowser({ timeoutMs: 15000 });
        try {
          const page = await browser.openPage(`${baseUrl}/`, { width: 1440, height: 900 });
          await page.waitForFunction('typeof window.__idWasmHost?.whenIdle === "function"', {
            timeoutMs: 5000,
            label: 'default_view responsive module handlers ready',
          });

          // 1. Full breakpoint sweep with EXPLICIT Edge Case #5 dimensions
          const bpRes = await page.verifyResponsiveBreakpoints(EDGE5_BREAKPOINTS, { tolerancePx: 1 });
          ctx.assert.assertEqual(
            bpRes.ok,
            true,
            `Responsive breakpoint sweep failed: ${JSON.stringify(bpRes.snapshots.map((s) => ({ name: s.name, overflow: s.overflow, w: s.actualWidth })))}`,
          );
          ctx.assert.assertEqual(bpRes.snapshots.length, 5, 'All 5 breakpoint transitions captured');

          // 2. Verify XL 3-col geometry (center > left && center > right)
          await page.setViewport(1440, 900, { mobile: false });
          await page.evaluate('document.documentElement.offsetWidth');
          const xlLeft = await page.queryInfo('#region-stream');
          const xlCenter = await page.queryInfo('#region-center');
          const xlRight = await page.queryInfo('#region-discover');
          ctx.assert.assert(
            xlCenter.rect.width > xlLeft.rect.width && xlCenter.rect.width > xlRight.rect.width,
            'XL 3-column layout keeps center wider than both sidebars',
          );

          // 3. Verify LG (1080x800) 2-col + collapsible drawer
          await page.setViewport(1080, 800, { mobile: false });
          await page.evaluate('document.documentElement.offsetWidth');
          const lgDrawerBar = await page.queryInfo('#lg-drawer-bar');
          const lgDiscHidden = await page.queryInfo('#region-discover');
          ctx.assert.assertEqual(lgDrawerBar.visible, true, 'LG shows collapsible drawer toggle');
          ctx.assert.assertEqual(lgDiscHidden.visible, false, 'LG hides discover inside closed drawer initially');
          await page.click('#btn-toggle-drawer');
          const lgDiscOpen = await page.queryInfo('#region-discover');
          ctx.assert.assertEqual(lgDiscOpen.visible, true, 'LG drawer opens discover region');
          ctx.assert.assertEqual(
            (await page.checkNoHorizontalOverflow()).ok,
            true,
            'Zero overflow at LG with discover drawer open',
          );
          await page.click('#btn-toggle-drawer');
          ctx.assert.assertEqual((await page.checkNoHorizontalOverflow()).ok, true, 'Zero overflow at LG');

          // 4. Verify MD (720x800) adaptive layout
          await page.setViewport(720, 800, { mobile: false });
          await page.evaluate('document.documentElement.offsetWidth');
          ctx.assert.assertEqual((await page.queryInfo('#mobile-page-nav')).visible, true, 'MD shows page switcher');
          ctx.assert.assertEqual((await page.checkNoHorizontalOverflow()).ok, true, 'Zero overflow at MD');

          // 5. Verify SM (360x740): click & verify EVERY ONE of the 5 switchable mobile pages with strict exclusivity & zero overflow!
          await page.setViewport(360, 740, { mobile: false });
          await page.evaluate('document.documentElement.offsetWidth');
          for (const mp of MOBILE_PAGES) {
            await page.click(`#mobile-page-nav button[data-target-page="${mp.page}"]`);
            await page.evaluate('document.documentElement.offsetWidth');
            const activeAttr = await page.evaluate('document.body.getAttribute("data-active-page")');
            ctx.assert.assertEqual(activeAttr, mp.page, `SM switcher sets data-active-page="${mp.page}"`);
            const target = await page.queryInfo(mp.selector);
            ctx.assert.assertEqual(target.visible, true, `SM page "${mp.page}" shows ${mp.selector}`);
            for (const other of MOBILE_PAGES) {
              if (other.page === mp.page) continue;
              const otherInfo = await page.queryInfo(other.selector);
              ctx.assert.assertEqual(
                otherInfo.visible,
                false,
                `SM page "${mp.page}" MUST hide inactive region ${other.selector} (${other.page})`,
              );
            }
            const ov = await page.checkNoHorizontalOverflow();
            ctx.assert.assertEqual(
              ov.ok,
              true,
              `Zero horizontal overflow on SM page "${mp.page}" (scrollWidth=${ov.scrollWidth}, clientWidth=${ov.clientWidth})`,
            );
          }

          ctx.assert.assertEqual(page.getPageErrors().length, 0, 'Zero page errors across breakpoint sweep');
        } finally {
          await browser.close();
        }
      },
    },

    {
      id: 'default_view.t2.session_preservation_across_resize_and_page_switches',
      tier: 2,
      suite: 'default-view',
      features: [52],
      edgeCases: ['#5'],
      title: 'Edge Case #5: live background session_id, slot_id, counter & restartCount===0 survive XL->LG->MD->SM->XL & 5-page cycle',
      tags: ['tier2', 'default-view', 'chrome', 'edge-case-5'],
      async run(ctx) {
        requireAppTarget(ctx, 'default-view');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const browser = await ctx.probes.dom.launchBrowser({ timeoutMs: 15000 });
        try {
          const page = await browser.openPage(`${baseUrl}/`, { width: 1440, height: 900 });
          await page.waitForFunction('typeof window.__idWasmHost?.whenIdle === "function"', {
            timeoutMs: 5000,
            label: 'default_view __idWasmHost ready',
          });
          await page.evaluate('window.__idWasmHost.whenIdle()');
          ctx.assert.assertEqual(
            await page.evaluate('window.__idWasmHost.isRealSessionPool()'),
            true,
            'Default view must run genuine WasmSessionPool',
          );

          // Launch a second live WASM session & tick real WASM sessions twice
          await page.click('#btn-launch-app');
          await page.evaluate('window.__idWasmHost.whenIdle()');
          await page.evaluate('window.__idWasmHost.tickSessions()');
          await page.evaluate('window.__idWasmHost.tickSessions()');

          const fullBefore = await page.evaluate('window.__idWasmHost.listTrackedSessions()');
          const before = fullBefore.map((s) => ({
            session_id: s.session_id,
            slot_id: s.slot_id,
            counter: s.counter,
            restartCount: s.restartCount,
            inPool: s.inPool,
          }));
          ctx.assert.assert(before.length >= 2, 'At least two live WASM sessions active before resize');
          for (const s of fullBefore) {
            ctx.assert.assertEqual(s.inPool, true, `Session ${s.session_id} mounted in real WasmSessionPool`);
            ctx.assert.assertEqual(s.restartCount, 0, `Session ${s.session_id} initial restartCount === 0`);
            ctx.assert.assert(s.counter >= 2, `Session ${s.session_id} state advanced`);
          }
          const launchedAsteroids = fullBefore.find((s) => s.app_id === 'asteroids');
          ctx.assert.assert(
            launchedAsteroids && launchedAsteroids.tickCount >= 2,
            'Launched asteroids WASM session must accumulate real WasmSessionPool ticks >= 2',
          );

          // Sweep XL -> LG -> MD -> SM, cycle ALL 5 mobile pages, return to XL
          for (const bp of EDGE5_BREAKPOINTS) {
            await page.setViewport(bp.width, bp.height, { mobile: false });
            await page.evaluate('new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))');
            if (bp.name === 'SM') {
              for (const mp of MOBILE_PAGES) {
                await page.click(`#mobile-page-nav button[data-target-page="${mp.page}"]`);
              }
            }
          }

          const after = await page.evaluate(`window.__idWasmHost.listTrackedSessions().map(s => ({
            session_id: s.session_id, slot_id: s.slot_id, counter: s.counter, restartCount: s.restartCount, inPool: s.inPool
          }))`);

          ctx.assert.assertDeepEqual(
            after,
            before,
            'session_id, slot_id, counter, inPool, and restartCount===0 MUST be identically preserved across XL->LG->MD->SM->XL',
          );
          for (const s of after) {
            ctx.assert.assertEqual(s.restartCount, 0, `Session ${s.session_id} had zero restarts`);
          }
          ctx.assert.assertEqual(page.getPageErrors().length, 0, 'Zero page errors');
          ctx.assert.assertEqual(page.getConsoleErrors().length, 0, 'Zero console errors');
        } finally {
          await browser.close();
        }
      },
    },

    {
      id: 'default_view.t2.zero_js_query_view_switching_and_no_overflow',
      tier: 2,
      suite: 'default-view',
      features: [52],
      edgeCases: ['#5'],
      title: 'Default View Zero-JS SM (360x740): /?view=... 5-page switching & /?view=bogus fallback with zero overflow',
      tags: ['tier2', 'default-view', 'chrome', 'zero-js', 'edge-case-5'],
      async run(ctx) {
        requireAppTarget(ctx, 'default-view');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const browser = await ctx.probes.dom.launchBrowser({ timeoutMs: 15000 });
        try {
          const page = await browser.openPage(null, { width: 360, height: 740 });
          await page.cdp.send('Emulation.setScriptExecutionDisabled', { value: true });

          // NEVER call verifyResponsiveBreakpoints() in zero-JS mode (rAF never fires)!
          for (const mp of MOBILE_PAGES) {
            await page.setViewport(360, 740, { mobile: false });
            await page.goto(`${baseUrl}/?view=${mp.page}`);
            await page.evaluate('document.documentElement.offsetWidth');
            const activeAttr = await page.evaluate('document.body.getAttribute("data-active-page")');
            const region = await page.queryInfo(mp.selector);
            const ov = await page.checkNoHorizontalOverflow();
            ctx.assert.assertEqual(activeAttr, mp.page, `Query /?view=${mp.page} sets data-active-page`);
            ctx.assert.assertEqual(region.visible, true, `Zero-JS SM /?view=${mp.page} displays ${mp.selector}`);
            for (const other of MOBILE_PAGES) {
              if (other.page === mp.page) continue;
              const otherInfo = await page.queryInfo(other.selector);
              ctx.assert.assertEqual(
                otherInfo.visible,
                false,
                `Zero-JS SM /?view=${mp.page} MUST hide inactive region ${other.selector} (${other.page})`,
              );
            }
            ctx.assert.assertEqual(ov.ok, true, `Zero overflow on zero-JS SM /?view=${mp.page}`);
          }

          // Invalid /?view=bogus falls back cleanly to explore_graph with 5-page exclusivity
          await page.setViewport(360, 740, { mobile: false });
          await page.goto(`${baseUrl}/?view=bogus`);
          await page.evaluate('document.documentElement.offsetWidth');
          const fallbackActive = await page.evaluate('document.body.getAttribute("data-active-page")');
          const centerInfo = await page.queryInfo('#region-center');
          const fallbackOv = await page.checkNoHorizontalOverflow();
          ctx.assert.assertEqual(fallbackActive, 'explore_graph', 'Invalid /?view=bogus falls back to explore_graph');
          ctx.assert.assertEqual(centerInfo.visible, true, 'Fallback renders #region-center');
          for (const other of MOBILE_PAGES) {
            if (other.page === 'explore_graph') continue;
            const otherInfo = await page.queryInfo(other.selector);
            ctx.assert.assertEqual(
              otherInfo.visible,
              false,
              `Zero-JS SM /?view=bogus fallback MUST hide inactive region ${other.selector} (${other.page})`,
            );
          }
          ctx.assert.assertEqual(fallbackOv.ok, true, 'Zero overflow on /?view=bogus fallback');
        } finally {
          await browser.close();
        }
      },
    },

    {
      id: 'default_view.t2.per_test_isolated_server_hash_alias_no_collision',
      tier: 2,
      suite: 'default-view',
      features: [52],
      edgeCases: ['#12'],
      title: 'Edge Case #12 (#176): isolated per-test scopes prevent /hash/{hash} alias collision (sequential & concurrent) + offline sandbox config',
      tags: ['tier2', 'default-view', 'isolation', 'edge-case-12'],
      async run(ctx) {
        requireAppTarget(ctx, 'default-view');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        // 1. Offline sandbox configuration check
        const cfg = (await safeHttp(ctx, `${baseUrl}/api/sandbox-config`)).json();
        ctx.assert.assertEqual(cfg.noMdns, true, 'Offline sandbox sets noMdns');
        ctx.assert.assertEqual(cfg.noRelay, true, 'Offline sandbox sets noRelay');
        ctx.assert.assertEqual(cfg.noGossip, true, 'Offline sandbox sets noGossip');
        ctx.assert.assertEqual(cfg.perTestIsolatedStore, true, 'Per-test isolated store enabled');

        // 2. Sequential identical-content isolation: alt-text-test vs redirect-test
        const identicalContent = 'Identical BLAKE3 test payload for issue #176 isolation';
        const altStore = (await safeHttp(ctx, `${baseUrl}/scope/alt-text-test/store`, {
          method: 'POST',
          body: { alias: 'alt-text-test-doc.md', content: identicalContent },
        })).json();
        const redirStore = (await safeHttp(ctx, `${baseUrl}/scope/redirect-test/store`, {
          method: 'POST',
          body: { alias: 'redirect-test-doc.md', content: identicalContent },
        })).json();
        ctx.assert.assertEqual(altStore.hash, redirStore.hash, 'Identical content produces identical BLAKE3 hash');

        const redirLookup = await safeHttp(ctx, `${baseUrl}${redirStore.redirectUrl}`, { redirect: 'manual' });
        ctx.assert.assertEqual(redirLookup.status, 302, '/hash/{hash} returns 302 redirect');
        const loc = String(redirLookup.headers.location ?? '');
        ctx.assert.assertIncludes(loc, 'redirect-test-doc.md', 'redirect-test resolves to its OWN alias');
        ctx.assert.assertNotIncludes(loc, 'alt-text-test', 'redirect-test NEVER collides with alt-text-test alias');

        // 3. Concurrent identical-content isolation
        const concurrentPayload = 'Concurrent identical BLAKE3 payload for #176';
        const [ca, cb] = await Promise.all([
          safeHttp(ctx, `${baseUrl}/scope/conc-a/store`, {
            method: 'POST',
            body: { alias: 'conc-a-file.md', content: concurrentPayload },
          }).then((r) => r.json()),
          safeHttp(ctx, `${baseUrl}/scope/conc-b/store`, {
            method: 'POST',
            body: { alias: 'conc-b-file.md', content: concurrentPayload },
          }).then((r) => r.json()),
        ]);
        ctx.assert.assertEqual(ca.hash, cb.hash, 'Concurrent identical content has identical BLAKE3 hash');

        const [ra, rb] = await Promise.all([
          safeHttp(ctx, `${baseUrl}${ca.redirectUrl}`, { redirect: 'manual' }),
          safeHttp(ctx, `${baseUrl}${cb.redirectUrl}`, { redirect: 'manual' }),
        ]);
        ctx.assert.assertIncludes(String(ra.headers.location ?? ''), 'conc-a-file.md', 'Concurrent scope A isolated');
        ctx.assert.assertIncludes(String(rb.headers.location ?? ''), 'conc-b-file.md', 'Concurrent scope B isolated');
      },
    },

    {
      id: 'default_view.t2.stream_xss_escape_and_invalid_pane_containment',
      tier: 2,
      suite: 'default-view',
      features: [52],
      edgeCases: ['#5', '#13'],
      title: 'Default View Security: Global Stream XSS payload escaped in Chrome CDP & impure embedded child pane contained',
      tags: ['tier2', 'default-view', 'chrome', 'security', 'edge-case-13'],
      async run(ctx) {
        requireAppTarget(ctx, 'default-view');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const xssPayload = '<script>window.__xss=1</script><img src=x onerror="window.__xss=2">xss-marker';
        const postRes = await safeHttp(ctx, `${baseUrl}/api/stream/post`, {
          method: 'POST',
          headers: { accept: 'application/json' },
          body: { kind: 'chat', author: 'mallory', body: xssPayload },
        });
        ctx.assert.assertEqual(postRes.status, 201, 'Stream POST accepted');

        const browser = await ctx.probes.dom.launchBrowser({ timeoutMs: 15000 });
        try {
          const page = await browser.openPage(`${baseUrl}/`, { width: 1440, height: 900 });
          const check = await page.evaluate(`(() => {
            const entries = document.getElementById('stream-entries');
            const embed = document.getElementById('child-embed-pane');
            const appsRegion = document.getElementById('region-apps');
            return {
              xssFlag: window.__xss ?? null,
              streamScripts: entries ? entries.querySelectorAll('script').length : -1,
              streamText: entries ? entries.textContent : '',
              embedContained: !!(embed && appsRegion && appsRegion.contains(embed)),
              embedMode: embed ? embed.getAttribute('mode') : null,
              embedContainment: embed ? embed.getAttribute('data-containment') : null,
            };
          })()`);

          ctx.assert.assertEqual(check.xssFlag, null, 'Stream XSS payload NEVER executes (window.__xss undefined)');
          ctx.assert.assertEqual(check.streamScripts, 0, 'Zero <script> elements injected into #stream-entries');
          ctx.assert.assertIncludes(check.streamText, 'xss-marker', 'Escaped payload text rendered safely');
          ctx.assert.assertEqual(check.embedContained, true, 'Impure child pane remains inside #region-apps');
          ctx.assert.assertEqual(check.embedMode, 'embed', 'Impure child pane keeps mode="embed"');
          ctx.assert.assertEqual(check.embedContainment, 'embed', 'Containment attribute preserved');
          ctx.assert.assertEqual(page.getPageErrors().length, 0, 'Zero Chrome page errors');
        } finally {
          await browser.close();
        }
      },
    },
  ];
}
