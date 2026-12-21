import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import {
  DEFAULT_DRIVE_ROOT_ID,
  buildToolchainEnv,
} from '../../lib/targets.mjs';
import {
  createMockGeminiServer,
  generateSelfSignedCert,
} from '../../lib/probes/gemini.mjs';
import {
  generateFormatPatches,
  verifyCommitsConformAndDco,
} from '../../lib/probes/git_drive.mjs';
import { createMockGopherServer } from '../../lib/probes/gopher.mjs';
import { startMockHttpServer } from '../../lib/probes/http.mjs';
import { createMockSshBannerServer } from '../../lib/probes/ssh.mjs';
import {
  TELNET,
  TELNET_OPT,
  TTYPE,
  TelnetStreamParser,
  createMockTelnetServer,
} from '../../lib/probes/telnet.mjs';
import { buildSyntheticWasm } from '../../lib/probes/wasm.mjs';

export const CANONICAL_CONFORM_YAML = `policies:
  - spec:
      conventional:
        scopes:
          - build
          - unmanaged
          - nixos
          - repo
          - dns
          - laptop-framework
          - nix
          - rust
          - id
          - id-mail
          - mcpx
          - nvim
          - vim
          - vi
          - flake
          - web
          - e2e
          - opencode
          - openchamber
          - collab
          - inventory
          - amd
          - config
          - directory
          - home
          - graph
          - tailscale
          - wireless
          - antigravity
          - claude-code
        types:
          - build
          - chore
          - ci
          - docs
          - maint
          - feat
          - fix
          - perf
          - refactor
          - style
          - test
          - bug
          - bugfix
          - todo
          - minor
          - merge
      header:
        length: 89
    type: commit
`;

export const FIXED_RENDERER_MJS = `const XTERM_PALETTE = (() => {
  const palette = new Array(256).fill(null);
  palette[196] = "#ff0000";
  palette[21] = "#0000ff";
  palette[46] = "#00ff00";
  palette[226] = "#ffff00";
  return palette;
})();

export function renderScreen(container, doc) {
  const pre = document.createElement("div");
  pre.className = "screen-grid";
  pre.style.setProperty("--screen-cols", String(doc.width));
  for (let y = 0; y < doc.height; y++) {
    const rowEl = document.createElement("div");
    rowEl.className = "screen-row";
    const chars = Array.from(typeof doc.rows[y] === "string" ? doc.rows[y] : "");
    while (chars.length < doc.width) chars.push(" ");
    const rawSpans = Array.isArray(doc.styles[y]) ? doc.styles[y] : [];
    const spans = rawSpans
      .map((s) => ({ ...s, _len: typeof s?.length === "number" ? s.length : s?.len }))
      .filter((s) => s && typeof s.x === "number" && typeof s._len === "number" && s._len > 0)
      .sort((a, b) => a.x - b.x);
    let cursor = 0;
    for (const span of spans) {
      const start = Math.max(cursor, Math.min(span.x, chars.length));
      const end = Math.min(span.x + span._len, chars.length);
      if (start > cursor) rowEl.append(document.createTextNode(chars.slice(cursor, start).join("")));
      if (end > start) {
        const el = document.createElement("span");
        el.textContent = chars.slice(start, end).join("");
        if (XTERM_PALETTE[span.fg]) el.style.color = XTERM_PALETTE[span.fg];
        if (XTERM_PALETTE[span.bg]) el.style.backgroundColor = XTERM_PALETTE[span.bg];
        if (span.bold) el.style.fontWeight = "700";
        rowEl.append(el);
        cursor = end;
      }
    }
    if (cursor < chars.length) rowEl.append(document.createTextNode(chars.slice(cursor).join("")));
    pre.append(rowEl);
  }
  container.replaceChildren(pre);
}
`;

export const BUGGY_RENDERER_MJS = FIXED_RENDERER_MJS.replace(
  'const spans = rawSpans\n      .map((s) => ({ ...s, _len: typeof s?.length === "number" ? s.length : s?.len }))\n      .filter((s) => s && typeof s.x === "number" && typeof s._len === "number" && s._len > 0)',
  'const spans = rawSpans\n      .map((s) => ({ ...s, _len: s?.len }))\n      .filter((s) => s && typeof s.x === "number" && typeof s._len === "number" && s._len > 0)',
);

function gitExec(repoDir, args, extraEnv = {}) {
  return execFileSync('git', ['-C', repoDir, ...args], {
    env: buildToolchainEnv({
      GIT_AUTHOR_NAME: 'Fixture Author',
      GIT_AUTHOR_EMAIL: 'fixture@example.com',
      GIT_COMMITTER_NAME: 'Fixture Author',
      GIT_COMMITTER_EMAIL: 'fixture@example.com',
      ...extraEnv,
    }),
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
  });
}

function makeSignedCommit(repoDir, message, files) {
  for (const [relPath, content] of Object.entries(files)) {
    const abs = path.join(repoDir, relPath);
    fs.mkdirSync(path.dirname(abs), { recursive: true });
    if (Buffer.isBuffer(content) || content instanceof Uint8Array) {
      fs.writeFileSync(abs, content);
    } else {
      fs.writeFileSync(abs, String(content), 'utf8');
    }
  }
  gitExec(repoDir, ['add', '-A']);
  gitExec(repoDir, ['-c', 'commit.gpgsign=false', 'commit', '-q', '-s', '-m', message]);
}

/**
 * Build a compliant synthetic Git repository + format-patches + Drive mirror +
 * PR_SERIES_MANIFEST.{json,md} inside `baseDir`.
 */
export function buildCompliantGitAndDriveFixture(baseDir) {
  const repoDir = path.join(baseDir, 'repo');
  const fleetDir = path.join(baseDir, 'fleet');
  const driveMirrorDir = path.join(baseDir, 'drive-mirror');
  const driveListingJsonPath = path.join(baseDir, 'drive-listing.json');
  fs.mkdirSync(repoDir, { recursive: true });
  fs.mkdirSync(fleetDir, { recursive: true });
  fs.mkdirSync(driveMirrorDir, { recursive: true });

  // 1. Initialize compliant `code` fixture repository
  gitExec(repoDir, ['init', '-q', '-b', 'main']);
  makeSignedCommit(repoDir, 'chore(repo): initial main baseline', {
    '.conform.yaml': CANONICAL_CONFORM_YAML,
    'README.md': '# Compliant Fixture Repo\n',
  });

  gitExec(repoDir, ['checkout', '-q', '-b', 'feat/id-multiplatform-suite']);

  // Commit 1: text commit with valid scope
  makeSignedCommit(repoDir, 'feat(id): add core layout engine and purity types', {
    'pkgs/id/README.md': '# id fixture\n',
  });

  // Commit 2: binary WASM file commit (verifies --binary format-patch & git am replay!)
  const sampleWasm = buildSyntheticWasm({ prefix: 'web' });
  makeSignedCommit(repoDir, 'fix(web): render Screen JSON v1 style length spans', {
    'pkgs/id/examples/roc-web-wasm/web/renderer.mjs': FIXED_RENDERER_MJS,
    'pkgs/id/apps/demo/web/demo-web.wasm': sampleWasm,
  });

  // Commit 3: EXACT 89-character boundary header with omitted scope
  const header89 = 'docs: verify exact eighty-nine character conventional commit header upper boundary ok1234';
  if ([...header89].length !== 89) {
    throw new Error(`Internal fixture bug: header89 length is ${[...header89].length}, expected 89`);
  }
  makeSignedCommit(repoDir, header89, {
    'docs/boundary.md': 'Exact 89-char header test.\n',
  });

  // Commit 4: breaking marker `!` with scope `e2e`
  makeSignedCommit(repoDir, 'test(e2e)!: verify breaking contract marker and compliance', {
    'docs/e2e.md': 'Breaking contract marker verified.\n',
  });

  // 2. Initialize compliant `fleet` fixture repository
  gitExec(fleetDir, ['init', '-q', '-b', 'main']);
  makeSignedCommit(fleetDir, 'chore: initial fleet baseline', {
    'README.md': '# Fleet Fixture\n',
  });
  gitExec(fleetDir, ['checkout', '-q', '-b', 'feat/lane-operating-rules']);
  makeSignedCommit(fleetDir, 'docs: add fresh-lane operating rules for multi-agent work', {
    'docs/lane-operating-rules.md': '# Lane Operating Rules\n',
  });

  // 3. Generate format-patches into `driveMirrorDir`
  const inspected = verifyCommitsConformAndDco(repoDir, {
    baseRef: 'main',
    headRef: 'feat/id-multiplatform-suite',
  });
  const commits = inspected.data.commits;
  const fp = generateFormatPatches(repoDir, {
    baseRef: 'main',
    headRef: 'feat/id-multiplatform-suite',
    outDir: driveMirrorDir,
    expectedCommits: commits,
  });
  const patches = fp.patches;

  // 4. Write matching PR_SERIES_MANIFEST.json & PR_SERIES_MANIFEST.md
  const manifest = {
    schema_version: 1,
    repo: 'developing-today/code',
    branch: 'feat/id-multiplatform-suite',
    base_ref: 'main',
    base_sha: inspected.data.baseSha,
    head_sha: inspected.data.headSha,
    total_commits: commits.length,
    drive_root_id: DEFAULT_DRIVE_ROOT_ID,
    drive_folder_id: 'fixture-branch-folder-id',
    drive_folder_url: 'https://drive.google.com/drive/folders/fixture-branch-folder-id',
    apply_instructions: `git checkout -b feat/id-multiplatform-suite ${inspected.data.baseSha} && git am 0001-*.patch ... 0004-*.patch`,
    prs: [
      {
        id: 'PR-01',
        order: 1,
        branch_slug: 'feat/pr-01-foundation-wasm',
        title: 'feat(id): foundation layout, purity, and WASM renderer',
        description: 'Introduces core layout engine, purity foundation, and fixes Screen JSON v1 length span rendering.',
        labels: ['area/id', 'kind/feature'],
        dependencies: [],
        patch_start: 1,
        patch_end: 2,
        commits: [
          { index: 1, patch: patches[0].filename, sha: commits[0].sha, subject: commits[0].subject },
          { index: 2, patch: patches[1].filename, sha: commits[1].sha, subject: commits[1].subject },
        ],
        verification_commands: ['node bin/run-e2e.mjs --self-test'],
        issues: { fixes: [14862], refs: [13240] },
        apply_commands: [
          `git checkout -b feat/pr-01-foundation-wasm ${inspected.data.baseSha}`,
          `git am ${patches[0].filename} ${patches[1].filename}`,
        ],
      },
      {
        id: 'PR-02',
        order: 2,
        branch_slug: 'docs/pr-02-boundary-e2e-verification',
        title: 'docs: boundary header and E2E contract verification',
        description: 'Documents 89-char boundary policy and verifies breaking conventional commit contract markers.',
        labels: ['area/e2e', 'kind/docs'],
        dependencies: ['PR-01'],
        patch_start: 3,
        patch_end: 4,
        commits: [
          { index: 3, patch: patches[2].filename, sha: commits[2].sha, subject: commits[2].subject },
          { index: 4, patch: patches[3].filename, sha: commits[3].sha, subject: commits[3].subject },
        ],
        verification_commands: ['node bin/run-e2e.mjs --suite pipeline'],
        issues: { fixes: [17070], refs: [13886] },
        apply_commands: [
          `git am ${patches[2].filename} ${patches[3].filename}`,
        ],
      },
    ],
    out_of_scope_triage: [
      {
        feature_id: 30,
        title: 'Bedside & Away',
        issues: [11967],
        disposition: 'separate_repo',
        reason: 'Separate repository product epic (#9359-#11967), explicitly out-of-scope for local VM multi-platform id suite.',
      },
    ],
  };

  const manifestMd = [
    '# PR Series Manifest (`feat/id-multiplatform-suite`)',
    '',
    `- Base SHA: \`${inspected.data.baseSha}\` (\`${inspected.data.baseSha.slice(0, 8)}\`)`,
    `- Head SHA: \`${inspected.data.headSha}\` (\`${inspected.data.headSha.slice(0, 8)}\`)`,
    `- Apply: \`${manifest.apply_instructions}\``,
    '',
    '## PR-01: `feat/pr-01-foundation-wasm`',
    `Title: ${manifest.prs[0].title}`,
    `- Fixes #14862, Refs #13240`,
    `- \`${patches[0].filename}\` (\`${commits[0].sha.slice(0, 8)}\`)`,
    `- \`${patches[1].filename}\` (\`${commits[1].sha.slice(0, 8)}\`)`,
    `- \`git am ${patches[0].filename} ${patches[1].filename}\``,
    '',
    '## PR-02: `docs/pr-02-boundary-e2e-verification`',
    `Title: ${manifest.prs[1].title}`,
    `- Fixes #17070, Refs #13886`,
    `- \`${patches[2].filename}\` (\`${commits[2].sha.slice(0, 8)}\`)`,
    `- \`${patches[3].filename}\` (\`${commits[3].sha.slice(0, 8)}\`)`,
    `- \`git am ${patches[2].filename} ${patches[3].filename}\``,
    '',
    '## Out-of-Scope Triage',
    '- Feature #30: **Bedside & Away** (#11967) — `separate_repo`: Separate repository product epic, explicitly out-of-scope.',
    '',
  ].join('\n');

  const manifestJsonStr = JSON.stringify(manifest, null, 2);
  const manifestJsonRepoPath = path.join(repoDir, 'PR_SERIES_MANIFEST.json');
  const manifestMdRepoPath = path.join(repoDir, 'PR_SERIES_MANIFEST.md');
  fs.writeFileSync(manifestJsonRepoPath, manifestJsonStr, 'utf8');
  fs.writeFileSync(manifestMdRepoPath, manifestMd, 'utf8');
  fs.writeFileSync(path.join(driveMirrorDir, 'PR_SERIES_MANIFEST.json'), manifestJsonStr, 'utf8');
  fs.writeFileSync(path.join(driveMirrorDir, 'PR_SERIES_MANIFEST.md'), manifestMd, 'utf8');
  fs.writeFileSync(
    path.join(driveMirrorDir, 'README.md'),
    `# Patches for feat/id-multiplatform-suite\nBase: ${inspected.data.baseSha}\n`,
    'utf8',
  );

  // 5. Write mock-json listing matching exact `gdrive readonly ls --json` shape
  const listing = fs.readdirSync(driveMirrorDir)
    .sort((a, b) => (a < b ? -1 : a > b ? 1 : 0))
    .map((name, idx) => {
      const st = fs.statSync(path.join(driveMirrorDir, name));
      return {
        id: `mock-drive-id-${idx + 1}`,
        name,
        mimeType: name.endsWith('.patch') ? 'text/x-patch' : 'text/markdown',
        modifiedTime: '2026-11-30T07:00:00.000Z',
        size: String(st.size),
      };
    });
  fs.writeFileSync(driveListingJsonPath, JSON.stringify(listing, null, 2), 'utf8');

  return {
    repoDir,
    fleetDir,
    driveMirrorDir,
    driveListingJsonPath,
    manifestJsonPath: manifestJsonRepoPath,
    manifestMdPath: manifestMdRepoPath,
    baseSha: inspected.data.baseSha,
    headSha: inspected.data.headSha,
    commits,
    patches,
    manifest,
  };
}

/**
 * Create a fast, zero-dependency synthetic Rust `id-caps` crate inside `repoDir`
 * so `rust.mjs` compiles offline in <1s during `--self-test`.
 */
export function buildSyntheticRustCrateFixture(repoDir, {
  omitPurityClass = false,
  embedTaintsParent = false,
  unknownFailsOpen = false,
} = {}) {
  const crateDir = path.join(repoDir, 'pkgs', 'id', 'crates', 'id-caps');
  const srcDir = path.join(crateDir, 'src');
  fs.mkdirSync(srcDir, { recursive: true });

  fs.writeFileSync(
    path.join(crateDir, 'Cargo.toml'),
    `[package]\nname = "id-caps"\nversion = "0.1.0"\nedition = "2021"\n`,
    'utf8',
  );

  const purityDecl = omitPurityClass
    ? ''
    : `
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImpurityKind {
    Nondeterministic,
    AmbientRead,
    StateWrite,
    ExternalIo,
    CrossAppBridge,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PurityClass {
    Pure,
    Impure(ImpurityKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompositionMode {
    Embed,
    Integrate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompositionResult {
    pub parent_pure: bool,
    pub allow_direct_ipc: bool,
}

pub fn evaluate_composition(mode: CompositionMode, parent_pure: bool, child_pure: bool) -> CompositionResult {
    match mode {
        CompositionMode::Embed => CompositionResult {
            parent_pure: ${embedTaintsParent ? 'parent_pure && child_pure' : 'parent_pure'},
            allow_direct_ipc: false,
        },
        CompositionMode::Integrate => CompositionResult {
            parent_pure: parent_pure && child_pure,
            allow_direct_ipc: true,
        },
    }
}

pub fn classify_capability(name: &str) -> PurityClass {
    match name {
        "layout.self" | "Screen" | "Key" => PurityClass::Pure,
        "layout.inspect.page" | "layout.inspect.pages" | "layout.inspect.background" => {
            PurityClass::Impure(ImpurityKind::AmbientRead)
        }
        "http.fetch" => PurityClass::Impure(ImpurityKind::ExternalIo),
        _ => ${unknownFailsOpen ? 'PurityClass::Pure' : 'PurityClass::Impure(ImpurityKind::Unknown)'},
    }
}
`;

  fs.writeFileSync(
    path.join(srcDir, 'lib.rs'),
    `pub const CAP_CLASS_TABLE_VERSION: u32 = 3;\n${purityDecl}\n`,
    'utf8',
  );

  return crateDir;
}

/**
 * Base compliant fixture setup invoked first by `self-test/harness.mjs`.
 * Populates `sharedCtx` with compliant repo, fleet repo, ephemeral local
 * HTTP / Gopher / Gemini / Telnet / SSH servers, synthetic WASM/stdio/Rust targets,
 * and registers cleanup hooks in `sharedCtx.cleanups`.
 */
export async function setupFixtures(fixtureRoot, sharedCtx) {
  fs.mkdirSync(fixtureRoot, { recursive: true });
  if (!Array.isArray(sharedCtx.cleanups)) sharedCtx.cleanups = [];
  if (!sharedCtx.endpoints) sharedCtx.endpoints = {};
  if (!sharedCtx.targets) sharedCtx.targets = {};

  // 1. Git, Drive & Manifest fixture
  const gitFixture = buildCompliantGitAndDriveFixture(fixtureRoot);
  sharedCtx.repoRoot = gitFixture.repoDir;
  sharedCtx.fleetRoot = gitFixture.fleetDir;
  sharedCtx.baseRef = 'main';
  sharedCtx.headRef = 'feat/id-multiplatform-suite';
  sharedCtx.driveMode = 'local-dir';
  sharedCtx.drivePath = gitFixture.driveMirrorDir;
  sharedCtx.targets.gitFixture = gitFixture;

  // 2. Synthetic Rust workspace crate inside compliant fixture repo
  // (Discovered automatically from `repoRoot` by `discoverTargets()` — NO hardcoded
  // absolute path overrides in `sharedCtx.targets.crates` so Phase 4 repo-clone mutations
  // are never shadowed!)
  buildSyntheticRustCrateFixture(gitFixture.repoDir);

  // 3. Synthetic compliant Plaza WASM inside compliant fixture repo
  // (`demo-web.wasm` and `renderer.mjs` are already inside `gitFixture.repoDir`;
  // placing `demo.wasm` under `pkgs/id/apps/demo/program/demo.wasm` lets
  // `discoverTargets(repoRoot)` discover `demo:web`, `demo:plaza`, and `rendererPath`
  // automatically from any cloned `repoRoot` without override shadowing!)
  const demoPlazaDir = path.join(gitFixture.repoDir, 'pkgs', 'id', 'apps', 'demo', 'program');
  fs.mkdirSync(demoPlazaDir, { recursive: true });
  fs.writeFileSync(path.join(demoPlazaDir, 'demo.wasm'), buildSyntheticWasm({ prefix: 'plaza' }));

  // 5. Compliant line-oriented stdio script (zero ANSI ESC bytes)
  const stdioScriptPath = path.join(fixtureRoot, 'stdio-echo.mjs');
  fs.writeFileSync(
    stdioScriptPath,
    `import readline from 'node:readline';
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', (line) => {
  const cmd = line.trim();
  if (cmd === 'quit') {
    process.stdout.write('BYE\\n');
    rl.close();
    return;
  }
  process.stdout.write('OK: ' + cmd + '\\n');
});
`,
    'utf8',
  );
  sharedCtx.targets.stdioCommands = {
    ...(sharedCtx.targets.stdioCommands ?? {}),
    demo: { command: process.execPath, args: [stdioScriptPath] },
  };

  // 6. Compliant local HTTP server (native zero-WASM semantic HTML, WASM-in-HTML embed, responsive view)
  const httpSrv = await startMockHttpServer((req, res) => {
    const urlPath = (req.url || '/').split('?')[0];
    if (urlPath === '/native/demo') {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>Demo Native Semantic</title></head>
<body>
  <header><nav><a href="/native/demo">Home</a></nav></header>
  <main>
    <h1>Demo App</h1>
    <section>
      <table><tr><th>Key</th><th>Value</th></tr><tr><td>Mode</td><td>Zero-WASM</td></tr></table>
      <form method="post" action="/native/demo"><input name="move" /><button type="submit">Submit</button></form>
    </section>
  </main>
</body>
</html>`);
      return;
    }
    if (urlPath === '/embed/demo') {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>WASM-in-HTML Embed</title></head>
<body>
  <main>
    <roc-wasm-app app="demo" src="/apps/demo-web.wasm">
      <noscript><p>Semantic fallback: Demo app board ready without JavaScript.</p></noscript>
    </roc-wasm-app>
  </main>
</body>
</html>`);
      return;
    }
    if (urlPath === '/responsive') {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <title>Responsive Fixture</title>
  <style>
    * { box-sizing: border-box; }
    html, body { margin: 0; padding: 0; max-width: 100%; overflow-x: hidden; }
    .layout { display: grid; grid-template-columns: 1fr 2fr 1fr; gap: 8px; width: 100%; }
    .pane { min-width: 0; padding: 8px; border: 1px solid #ccc; }
    .mobile-nav { display: none; }
    @media (max-width: 639px) {
      .layout { display: block; }
      .mobile-nav { display: flex; gap: 4px; color: rgb(1, 2, 3); }
    }
  </style>
</head>
<body>
  <nav class="mobile-nav"><span>Explore</span><span>Stream</span><span>Discover</span><span>Apps</span><span>QOTD</span></nav>
  <main class="layout">
    <section class="pane">Stream</section>
    <section class="pane">Explorer + Graph</section>
    <section class="pane">Recent + Recs</section>
  </main>
</body>
</html>`);
      return;
    }
    res.writeHead(404, { 'content-type': 'text/plain; charset=utf-8' });
    res.end('Not found');
  });
  sharedCtx.cleanups.push(() => httpSrv.close());
  sharedCtx.endpoints.http = httpSrv.url;

  // 7. Compliant local Gopher server (RFC 1436)
  const gopherSrv = await createMockGopherServer((selector, query) => {
    if (selector === '/search' && query !== null) {
      return `iSearch results for: ${query}\tfake\t127.0.0.1\t0\r\n0Result 1\t/doc/1\t127.0.0.1\t${gopherSrv.port}\r\n.\r\n`;
    }
    if (selector === '/doc/1') {
      return 'Hello Gopher world.\r\n..dot-stuffed line\r\n.\r\n';
    }
    return [
      `iWelcome to ID Gopher\tfake\t127.0.0.1\t0`,
      `0Read README\t/doc/1\t127.0.0.1\t${gopherSrv.port}`,
      `1Submenu\t/sub\t127.0.0.1\t${gopherSrv.port}`,
      `7Search Index\t/search\t127.0.0.1\t${gopherSrv.port}`,
      `hWeb Link\tURL:http://127.0.0.1/\t127.0.0.1\t${gopherSrv.port}`,
      `.`,
      ``,
    ].join('\r\n');
  });
  sharedCtx.cleanups.push(() => gopherSrv.close());
  sharedCtx.endpoints.gopher = { host: gopherSrv.host, port: gopherSrv.port };

  // 8. Compliant local Gemini TLS server
  const certDir = path.join(fixtureRoot, 'certs');
  fs.mkdirSync(certDir, { recursive: true });
  const cert1 = await generateSelfSignedCert(certDir, 'localhost');
  const geminiSrv = await createMockGeminiServer({
    cert: cert1.cert,
    key: cert1.key,
    handler(reqUrl) {
      const u = new URL(reqUrl);
      if (u.pathname === '/input') return '10 Enter your query\r\n';
      if (u.pathname === '/secret') return '11 Enter secret token\r\n';
      if (u.pathname === '/redirect') return `30 gemini://127.0.0.1:${geminiSrv.port}/\r\n`;
      if (u.pathname === '/loop') return `30 gemini://127.0.0.1:${geminiSrv.port}/loop\r\n`;
      if (u.pathname === '/temp-fail') return '40 Temporarily unavailable\r\n';
      if (u.pathname === '/missing') return '51 Not found\r\n';
      if (u.pathname === '/cert-required') return '60 Client certificate required\r\n';
      return [
        '20 text/gemini; charset=utf-8\r\n',
        '# Welcome to ID Gemini\n',
        '## Apps\n',
        '=> /input Prompt input\n',
        '* Pure Gemtext item\n',
        '> Quoted line\n',
        '```txt\n',
        'preformatted line\n',
        '```\n',
      ].join('');
    },
  });
  sharedCtx.cleanups.push(() => geminiSrv.close());
  sharedCtx.endpoints.gemini = {
    host: geminiSrv.host,
    port: geminiSrv.port,
    fingerprint: geminiSrv.fingerprint,
    certDir,
  };

  // 9. Compliant local Telnet server (IAC/NAWS/TTYPE + NVT line echo)
  const telnetSrv = await createMockTelnetServer((socket) => {
    const parser = new TelnetStreamParser();
    socket.write(Buffer.from([
      TELNET.IAC, TELNET.DO, TELNET_OPT.NAWS,
      TELNET.IAC, TELNET.DO, TELNET_OPT.TTYPE,
      TELNET.IAC, TELNET.WILL, TELNET_OPT.ECHO,
      TELNET.IAC, TELNET.WILL, TELNET_OPT.SGA,
    ]));
    socket.write('WELCOME ID-TELNET\r\n');

    socket.on('data', (chunk) => {
      const { dataBuf, newCommands } = parser.feed(chunk);
      for (const c of newCommands) {
        if (c.cmd === TELNET.WILL && c.opt === TELNET_OPT.TTYPE) {
          socket.write(Buffer.from([TELNET.IAC, TELNET.SB, TELNET_OPT.TTYPE, TTYPE.SEND, TELNET.IAC, TELNET.SE]));
        } else if (c.cmd === TELNET.SB && c.opt === TELNET_OPT.NAWS && c.payload && c.payload.length >= 4) {
          const cols = (c.payload[0] << 8) | c.payload[1];
          const rows = (c.payload[2] << 8) | c.payload[3];
          socket.write(`NAWS=${cols}x${rows}\r\n`);
        } else if (c.cmd === TELNET.SB && c.opt === TELNET_OPT.TTYPE && c.payload && c.payload[0] === TTYPE.IS) {
          const term = c.payload.subarray(1).toString('ascii');
          socket.write(`TTYPE=${term}\r\n`);
        }
      }
      if (dataBuf.length > 0) {
        const text = dataBuf.toString('utf8');
        for (const line of text.split(/\r?\n/).filter(Boolean)) {
          socket.write(`ECHO:${line}\r\n`);
        }
      }
    });
  });
  sharedCtx.cleanups.push(() => telnetSrv.close());
  sharedCtx.endpoints.telnet = { host: telnetSrv.host, port: telnetSrv.port };

  // 10. Compliant local SSH banner + KEXINIT server
  const sshSrv = await createMockSshBannerServer({ banner: 'SSH-2.0-id_e2e_mock_1.0', sendKexInit: true });
  sharedCtx.cleanups.push(() => sshSrv.close());
  sharedCtx.endpoints.ssh = { host: sshSrv.host, port: sshSrv.port, banner: sshSrv.banner };

  return sharedCtx;
}
