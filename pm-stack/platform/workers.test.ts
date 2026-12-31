// The list of Workers against the repository it describes.
//
// Oracles: the repository itself. Every wrangler file that is tracked
// has to be in the list under the name it gives and the directory it
// is in, and the list may name nothing that is not there; a workflow
// the list says deploys a Worker has to exist, be startable by hand,
// and work in that Worker's directory. So a Worker added or moved
// without the list being told fails here (in the nightly run of the
// pm-stack tests), and the Platform screen cannot quietly go stale.
import { expect, test } from "bun:test";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { workersList } from "../console/src/platform.ts";

const ROOT = join(import.meta.dir, "..", "..");
const listed = workersList(JSON.parse(readFileSync(join(import.meta.dir, "workers.json"), "utf8")));
const tracked = Bun.spawnSync(
  ["git", "ls-files", "--", "*wrangler.toml", "*wrangler.jsonc", "*wrangler.json", "*wrangler.*.jsonc"],
  {
    cwd: ROOT,
  },
)
  .stdout.toString()
  .split("\n")
  .filter(Boolean);
/** The `name` a wrangler file gives its Worker. */
const nameIn = (file: string) =>
  /^\s*"?name"?\s*[:=]\s*"([^"]+)"/m.exec(readFileSync(join(ROOT, file), "utf8"))?.[1] ?? "";
/** The `main` entrypoint a wrangler file declares. */
const mainIn = (file: string) =>
  /^\s*"?main"?\s*[:=]\s*"([^"]+)"/m.exec(readFileSync(join(ROOT, file), "utf8"))?.[1] ?? "";
/** Non-wrangler Workers built with a prebuilt manifest generator in-repo. */
const NON_WRANGLER_GENERATORS: readonly { file: string; dir: string; namePattern: RegExp }[] = [
  {
    file: "pkgs/bedside-and-away/external/cf-build.mjs",
    dir: "pkgs/bedside-and-away",
    namePattern: /BEDAWAY_WORKER_NAME\|\|'([^']+)'/,
  },
  {
    file: "nixos/services/id-mail/worker/worker-config.json",
    dir: "nixos/services/id-mail/worker",
    namePattern: /"retire"\s*:\s*\[\s*"([^"]+)"\s*\]/,
  },
];
/** Whether a Worker's tracked wrangler config + main module declare an internal-only RPC Worker (workers_dev = false, WorkerEntrypoint, no default fetch export). */
const isInternalRpcOnly = (name: string, dir: string): boolean => {
  const cfg = tracked.find((f) => dirname(f) === dir && nameIn(f) === name);
  if (!cfg) return false;
  const raw = readFileSync(join(ROOT, cfg), "utf8");
  if (!/^\s*"?workers_dev"?\s*[:=]\s*false\b/m.test(raw)) return false;
  const main = mainIn(cfg);
  if (!main) return false;
  const entry = join(ROOT, dir, main);
  if (!existsSync(entry)) return false;
  const src = readFileSync(entry, "utf8");
  return /\bextends\s+WorkerEntrypoint\b/.test(src) && !/^\s*export\s+default\b/m.test(src);
};

const OTHER_DEPLOY_DRIVER_RE =
  /wrangler|cf workers versions create|upload-version|nix run [^\n]*#[\w-]+-deploy|(?:npm|bun) run (?:upload|deploy)\b/;
const BASH_EXECUTABLE_RE = /^(?:(?:\/usr)?\/bin\/)?bash$/;
const BASH_SHARED_RELEASE_SCRIPT_RE =
  /^(?:\$\{?GITHUB_WORKSPACE\}?\/|\.\/)?\.github\/scripts\/cf-worker-version-release\.sh$/;
const DIRECT_SHARED_RELEASE_SCRIPT_RE =
  /^(?:\$\{?GITHUB_WORKSPACE\}?\/|\.\/)\.github\/scripts\/cf-worker-version-release\.sh$/;
const SHELL_COMMAND_PREFIX_KEYWORDS = new Set(["if", "then", "else", "elif", "do", "exec", "!", "{"]);
const SHELL_ENV_ASSIGNMENT_RE = /^[A-Za-z_][A-Za-z0-9_]*=/;
// Value-taking options accepted by `.github/scripts/cf-worker-version-release.sh` (lines 81-84).
const SHARED_RELEASE_VALUE_OPTIONS = new Set([
  "--worker",
  "--commit",
  "--health-url",
  "--wrangler-bin",
  "--cf-bin",
  "--curl-bin",
  "--github-output",
  "--secrets-file",
  "--version-checker",
  "--version-id",
  "--attempts",
  "--delay-seconds",
]);

const hasUnescapedTrailingBackslash = (line: string): boolean => {
  let count = 0;
  for (let i = line.length - 1; i >= 0 && line[i] === "\\"; i--) count++;
  return count % 2 === 1;
};

/** Split one single-line logical shell statement into simple commands, stripping inline `#` comments. */
const splitShellCommands = (logicalLine: string): string[] => {
  const commands: string[] = [];
  let start = 0;
  let quote: "'" | '"' | null = null;
  let substDepth = 0;
  let subshellDepth = 0;
  let atWordStart = true;

  const pushSlice = (end: number) => {
    const trimmed = logicalLine.slice(start, end).replace(/^[ \t]+|[ \t]+$/g, "");
    if (trimmed) commands.push(trimmed);
  };

  for (let i = 0; i < logicalLine.length; i++) {
    const ch = logicalLine[i]!;
    if (quote === "'") {
      if (ch === "'") quote = null;
      atWordStart = false;
      continue;
    }
    if (quote === '"') {
      if (ch === "\\" && i + 1 < logicalLine.length) {
        i++;
      } else if (ch === '"') {
        quote = null;
      }
      atWordStart = false;
      continue;
    }
    if (ch === "\\") {
      if (i + 1 < logicalLine.length) i++;
      atWordStart = false;
      continue;
    }
    if (ch === "'" || ch === '"') {
      quote = ch;
      atWordStart = false;
      continue;
    }
    if (substDepth > 0) {
      if (ch === "(") substDepth++;
      else if (ch === ")") substDepth--;
      atWordStart = false;
      continue;
    }
    if (ch === "$" && logicalLine[i + 1] === "(") {
      substDepth = 1;
      i++;
      atWordStart = false;
      continue;
    }
    if (ch === " " || ch === "\t") {
      atWordStart = true;
      continue;
    }
    if (ch === "#" && atWordStart) {
      pushSlice(i);
      return commands;
    }
    if (ch === "(" && atWordStart) {
      subshellDepth++;
      pushSlice(i);
      start = i + 1;
      atWordStart = true;
      continue;
    }
    if (ch === ")" && subshellDepth > 0) {
      subshellDepth--;
      pushSlice(i);
      start = i + 1;
      atWordStart = true;
      continue;
    }
    if (ch === ";") {
      pushSlice(i);
      start = i + 1;
      atWordStart = true;
      continue;
    }
    if (ch === "|") {
      const prev = i > 0 ? logicalLine[i - 1] : "";
      if (prev === ">") {
        atWordStart = false;
        continue;
      }
      pushSlice(i);
      if (logicalLine[i + 1] === "|" || logicalLine[i + 1] === "&") i++;
      start = i + 1;
      atWordStart = true;
      continue;
    }
    if (ch === "&") {
      const prev = i > 0 ? logicalLine[i - 1] : "";
      const next = logicalLine[i + 1] ?? "";
      if (prev === ">" || prev === "<" || next === ">") {
        atWordStart = false;
        continue;
      }
      pushSlice(i);
      if (next === "&") i++;
      start = i + 1;
      atWordStart = true;
      continue;
    }
    atWordStart = false;
  }
  pushSlice(logicalLine.length);
  return commands;
};

type ShellToken = { ok: true; value: string; nextPos: number } | { ok: false; nextPos: number };

/** Read the next horizontal-whitespace-delimited shell word starting at `from`. */
const readNextShellToken = (command: string, from: number): ShellToken | null => {
  let i = from;
  while (i < command.length && (command[i] === " " || command[i] === "\t")) i++;
  if (i >= command.length) return null;

  let value = "";
  let quote: "'" | '"' | null = null;
  let substDepth = 0;

  for (; i < command.length; i++) {
    const ch = command[i]!;
    if (quote === "'") {
      if (ch === "'") {
        quote = null;
      } else {
        value += ch;
      }
      continue;
    }
    if (quote === '"') {
      if (ch === '"') {
        quote = null;
      } else if (ch === "\\" && i + 1 < command.length) {
        const next = command[i + 1]!;
        if (next === '"' || next === "\\") {
          value += next;
          i++;
        } else {
          value += ch;
        }
      } else {
        value += ch;
      }
      continue;
    }
    if (substDepth > 0) {
      if (ch === "'" || ch === '"') {
        quote = ch;
        value += ch;
      } else if (ch === "\\" && i + 1 < command.length) {
        value += ch + command[++i]!;
      } else {
        if (ch === "(") substDepth++;
        else if (ch === ")") substDepth--;
        value += ch;
      }
      continue;
    }
    if (ch === " " || ch === "\t") break;
    if (ch === "'" || ch === '"') {
      quote = ch;
      continue;
    }
    if (ch === "$" && command[i + 1] === "(") {
      substDepth = 1;
      value += "$(";
      i++;
      continue;
    }
    if (ch === "\\") {
      if (i + 1 < command.length) {
        value += command[++i]!;
      }
      continue;
    }
    value += ch;
  }

  if (quote !== null || substDepth !== 0) return { ok: false, nextPos: command.length };
  return { ok: true, value, nextPos: i };
};

/**
 * If `command` invokes `.github/scripts/cf-worker-version-release.sh` in shell command position,
 * returns the character offset immediately after the script path token; otherwise returns `null`.
 */
const matchSharedReleaseInvocationHead = (command: string): number | null => {
  let pos = 0;
  let tok = readNextShellToken(command, pos);
  while (tok && tok.ok && (SHELL_COMMAND_PREFIX_KEYWORDS.has(tok.value) || SHELL_ENV_ASSIGNMENT_RE.test(tok.value))) {
    pos = tok.nextPos;
    tok = readNextShellToken(command, pos);
  }
  if (!tok || !tok.ok) return null;

  if (BASH_EXECUTABLE_RE.test(tok.value)) {
    pos = tok.nextPos;
    tok = readNextShellToken(command, pos);
    while (tok && tok.ok) {
      if (tok.value === "--") {
        tok = readNextShellToken(command, tok.nextPos);
        break;
      }
      if (/^[-+][a-zA-Z]+$/.test(tok.value)) {
        if (/[cs]/.test(tok.value)) return null;
        pos = tok.nextPos;
        if (tok.value.endsWith("o")) {
          const optArg = readNextShellToken(command, pos);
          if (!optArg || !optArg.ok) return null;
          pos = optArg.nextPos;
        }
        tok = readNextShellToken(command, pos);
        continue;
      }
      break;
    }
    if (!tok || !tok.ok || !BASH_SHARED_RELEASE_SCRIPT_RE.test(tok.value)) return null;
    return tok.nextPos;
  }

  if (DIRECT_SHARED_RELEASE_SCRIPT_RE.test(tok.value)) {
    return tok.nextPos;
  }
  return null;
};

/**
 * Extract active command-position invocations of `.github/scripts/cf-worker-version-release.sh`
 * from a GitHub Actions workflow, ignoring comments, YAML `paths:` entries, and prose.
 */
const extractSharedReleaseScriptInvocations = (workflow: string): string[] => {
  const rawLines = workflow.replace(/\r\n/g, "\n").split("\n");
  const invocations: string[] = [];

  for (let i = 0; i < rawLines.length; i++) {
    let line = rawLines[i]!;
    if (/^[ \t]*(?:#|$)/.test(line)) continue;
    const inlineRun = /^[ \t]*(?:-[ \t]+)?run:[ \t]+(?![|>][+-0-9]*(?:[ \t]+#.*|[ \t]*)$)(.*)$/.exec(line);
    if (inlineRun) {
      line = inlineRun[1]!;
    }
    while (hasUnescapedTrailingBackslash(line) && i + 1 < rawLines.length) {
      line = line.slice(0, -1) + rawLines[++i]!;
    }
    for (const command of splitShellCommands(line)) {
      if (matchSharedReleaseInvocationHead(command) !== null) {
        invocations.push(command);
      }
    }
  }
  return invocations;
};

/**
 * Check whether a single extracted `cf-worker-version-release.sh` invocation passes
 * `--worker <workerName>` (space-separated per `#3352`, balanced quotes, no duplicates).
 */
const sharedReleaseInvocationTargetsWorker = (invocation: string, workerName: string): boolean => {
  if (/[\r\n]/.test(invocation)) return false;
  const primary = splitShellCommands(invocation)[0];
  if (!primary) return false;
  const argsStart = matchSharedReleaseInvocationHead(primary);
  if (argsStart === null) return false;

  const args: string[] = [];
  let pos = argsStart;
  while (true) {
    const tok = readNextShellToken(primary, pos);
    if (tok === null) break;
    if (!tok.ok) return false;
    args.push(tok.value);
    pos = tok.nextPos;
  }

  const workerValues: string[] = [];
  for (let j = 0; j < args.length; j++) {
    const arg = args[j]!;
    if (arg === "--") break;
    if (arg === "--worker") {
      if (j + 1 >= args.length) return false;
      workerValues.push(args[++j]!);
      continue;
    }
    if (SHARED_RELEASE_VALUE_OPTIONS.has(arg)) {
      j++;
    }
  }
  return workerValues.length === 1 && workerValues[0] === workerName;
};

test("the list reads whole: every entry is well formed, and no name is there twice", () => {
  expect(listed.malformed).toBe(0);
  expect(listed.workers.length).toBeGreaterThan(10);
  expect(listed.checked).toMatch(/^\d{4}-\d{2}-\d{2}$/);
});

// Oracle: tracked repo wrangler files and non-wrangler generator configs match workers.json 1:1.
test("every Worker in the repository is in the list, under its own name and directory", () => {
  expect(tracked.length).toBeGreaterThan(10);
  const inRepo = new Map<string, string[]>();
  for (const file of tracked) {
    const name = nameIn(file);
    expect([file, name]).not.toEqual([file, ""]);
    // A generated room template has no concrete account deployment.
    if (file === "pkgs/id/examples/roc-kit-live/room/wrangler.jsonc" && name === "id-live-__KIT_APP_ID__") continue;
    inRepo.set(name, [...(inRepo.get(name) ?? []), dirname(file)]);
  }
  for (const gen of NON_WRANGLER_GENERATORS) {
    expect([gen.file, existsSync(join(ROOT, gen.file))]).toEqual([gen.file, true]);
    const name = gen.namePattern.exec(readFileSync(join(ROOT, gen.file), "utf8"))?.[1] ?? "";
    expect([gen.file, name]).not.toEqual([gen.file, ""]);
    inRepo.set(name, [...(inRepo.get(name) ?? []), gen.dir]);
  }
  const names = listed.workers.map((w) => w.name).sort();
  // Nothing in the repository is missing from the list, and nothing in
  // the list is missing from the repository.
  expect(names).toEqual([...inRepo.keys()].sort());
  for (const w of listed.workers) {
    // Its directory holds its wrangler file (a Worker stood up from a
    // second, empty one keeps that beside it, under the same name).
    expect([w.name, inRepo.get(w.name)]).toEqual([w.name, expect.arrayContaining([w.path])]);
  }
});

// Oracle: each Actions-deployed workflow exists, allows workflow_dispatch, references the Worker's path, and invokes a real deploy driver.
test("a Worker said to be deployed from Actions has a workflow that deploys it and can be started by hand", () => {
  const fromActions = listed.workers.filter((w) => w.deploy === "actions");
  expect(fromActions.length).toBeGreaterThan(0);
  for (const w of fromActions) {
    const file = join(ROOT, ".github", "workflows", w.workflow as string);
    expect([w.name, existsSync(file)]).toEqual([w.name, true]);
    const workflow = readFileSync(file, "utf8");
    expect([w.name, workflow.includes("workflow_dispatch")]).toEqual([w.name, true]);
    expect([w.name, workflow.includes(w.path)]).toEqual([w.name, true]);
    // Resolve the repository's named versions wrapper only for a matching target.
    if (workflow.includes("uses: ./.github/workflows/cf-worker-versions-release.yml")) {
      expect(workflow.match(/^ +worker: (\S+)$/m)?.[1]).toBe(w.name);
      expect(workflow).toMatch(/^ +operation: deploy$/m);
      const shared = readFileSync(join(ROOT, ".github/workflows/cf-worker-versions-release.yml"), "utf8");
      expect(shared).toContain("workflow_call:");
      expect(shared).toContain("inputs.worker");
      expect(shared).toContain("cf-worker-version-release.sh");
      continue;
    }
    // A deploy runs wrangler, native `cf workers versions create`, the shared
    // `.github/scripts/cf-worker-version-release.sh` driver, uploads a
    // version, or runs the Worker's own deploy entry point: its flake deploy
    // app (`nix run .#<name>-deploy`, as message-bridge does) or its
    // package's upload/deploy script (`npm run upload`, as voice-line does).
    const sharedReleaseInvocations = extractSharedReleaseScriptInvocations(workflow);
    const invokesSharedReleaseScript = sharedReleaseInvocations.length > 0;
    if (invokesSharedReleaseScript) {
      const releaseScriptPath = join(ROOT, ".github/scripts/cf-worker-version-release.sh");
      expect([w.name, existsSync(releaseScriptPath)]).toEqual([w.name, true]);
      const releaseScript = readFileSync(releaseScriptPath, "utf8");
      expect(releaseScript).toContain("workers versions create");
      expect(releaseScript).toContain("workers deployments create");
      expect([
        w.name,
        sharedReleaseInvocations.some((invocation) => sharedReleaseInvocationTargetsWorker(invocation, w.name)),
      ]).toEqual([w.name, true]);
    }
    expect([w.name, invokesSharedReleaseScript || OTHER_DEPLOY_DRIVER_RE.test(workflow)]).toEqual([w.name, true]);
  }
});

// Oracle: `.github/scripts/cf-worker-version-release.sh` POSIX shell invocation grammar & strict `#3352` `--worker` argv contract.
test("oracle: shared release script extractor and --worker matcher enforce shell boundaries and catch mutations", () => {
  // Non-invocations (YAML paths, comments, newline-crossing traps, prose, non-script bash forms).
  const nonInvocations: readonly [string, string][] = [
    ["A1: paths-only YAML", 'paths:\n  - ".github/scripts/cf-worker-version-release.sh"'],
    ["A2: paths-only YAML with ./", 'paths:\n  - "./.github/scripts/cf-worker-version-release.sh"'],
    ["A3: commented-out bash invocation", "# bash .github/scripts/cf-worker-version-release.sh --worker mcpx"],
    [
      "A4: commented-out bash $GITHUB_WORKSPACE invocation",
      '          # bash "$GITHUB_WORKSPACE/.github/scripts/cf-worker-version-release.sh" --worker mcpx',
    ],
    ["A5: commented-out ./ invocation", "  # ./.github/scripts/cf-worker-version-release.sh --worker mcpx"],
    [
      "A6: comment ending in bash before paths entry",
      '      # run in bash\n      - ".github/scripts/cf-worker-version-release.sh"',
    ],
    [
      "A7: shell: bash before paths entry",
      '      shell: bash\n      - ".github/scripts/cf-worker-version-release.sh"',
    ],
    [
      "A8a: echo prose containing bash and script path",
      'echo "run bash .github/scripts/cf-worker-version-release.sh --worker mcpx"',
    ],
    [
      "A8b: YAML step name prose containing bash and script path",
      "      - name: run bash .github/scripts/cf-worker-version-release.sh --worker mcpx",
    ],
    [
      "bash -c string is not a direct script invocation",
      'bash -c "echo .github/scripts/cf-worker-version-release.sh --worker mcpx"',
    ],
    [
      "different script passed first to bash",
      "bash scripts/other.sh .github/scripts/cf-worker-version-release.sh --worker mcpx",
    ],
  ];
  for (const [label, snippet] of nonInvocations) {
    expect([label, extractSharedReleaseScriptInvocations(snippet)]).toEqual([label, []]);
  }

  // Real paths-only wrapper workflow does not count as a direct script invocation.
  const pathsOnlyWorkflow = readFileSync(join(ROOT, ".github/workflows/developing-today-backup-deploy.yml"), "utf8");
  expect(extractSharedReleaseScriptInvocations(pathsOnlyWorkflow)).toEqual([]);

  // Active invocations with valid and invalid `--worker` bindings (A9..A20 + extra edge cases).
  const invocationCases: readonly [string, string, boolean][] = [
    ["A9: wrong worker prefix", "bash .github/scripts/cf-worker-version-release.sh --worker mcpx-other", false],
    [
      "A10: --worker=mcpx rejected by script #3352 parser",
      "bash .github/scripts/cf-worker-version-release.sh --worker=mcpx",
      false,
    ],
    ["A11: double-quoted worker", 'bash .github/scripts/cf-worker-version-release.sh --worker "mcpx"', true],
    ["A12: single-quoted worker", "bash .github/scripts/cf-worker-version-release.sh --worker 'mcpx'", true],
    [
      "A13a: mismatched double/single quotes",
      "bash .github/scripts/cf-worker-version-release.sh --worker \"mcpx'",
      false,
    ],
    [
      "A13b: mismatched single/double quotes",
      "bash .github/scripts/cf-worker-version-release.sh --worker 'mcpx\"",
      false,
    ],
    ["A14: unquoted worker at EOF", "bash .github/scripts/cf-worker-version-release.sh --worker mcpx", true],
    [
      "A15a: trailing backslash continuation at EOF",
      "bash .github/scripts/cf-worker-version-release.sh --worker mcpx\\",
      true,
    ],
    [
      "A15b: multiline backslash continuation without space before backslash",
      'bash .github/scripts/cf-worker-version-release.sh \\\n  --worker mcpx\\\n  --commit "$GITHUB_SHA"',
      true,
    ],
    [
      "A15c: backslash continuation concatenating suffix is rejected",
      "bash .github/scripts/cf-worker-version-release.sh \\\n  --worker mcpx\\\n-other",
      false,
    ],
    [
      "A16a: worker in separate comment while invocation targets wrong worker",
      "# --worker mcpx\nbash .github/scripts/cf-worker-version-release.sh --worker wrong",
      false,
    ],
    [
      "A16b: inline trailing comment cannot spoof --worker",
      "bash .github/scripts/cf-worker-version-release.sh --worker wrong # --worker mcpx",
      false,
    ],
    [
      "A16c: chained command cannot spoof --worker",
      "bash .github/scripts/cf-worker-version-release.sh --worker wrong && cf workers deployments list --worker mcpx",
      false,
    ],
    ["A17a: bash with short flags", "bash -eu .github/scripts/cf-worker-version-release.sh --worker mcpx", true],
    [
      "A17b: bash with -euo pipefail",
      'bash -euo pipefail "$GITHUB_WORKSPACE/.github/scripts/cf-worker-version-release.sh" --worker mcpx',
      true,
    ],
    [
      "A18a: direct quoted $GITHUB_WORKSPACE invocation",
      '"$GITHUB_WORKSPACE/.github/scripts/cf-worker-version-release.sh" --worker mcpx',
      true,
    ],
    ["A18b: direct relative ./ invocation", "./.github/scripts/cf-worker-version-release.sh --worker mcpx", true],
    [
      "A19: newline split without backslash",
      "bash .github/scripts/cf-worker-version-release.sh --worker\n  mcpx",
      false,
    ],
    [
      "A20a: quoted worker followed by semicolon",
      'bash .github/scripts/cf-worker-version-release.sh --worker "mcpx";',
      true,
    ],
    [
      "A20b: invocation after && and before ;",
      'echo ok && bash .github/scripts/cf-worker-version-release.sh --worker "mcpx"; echo done',
      true,
    ],
    [
      "subshell-wrapped invocation",
      '(cd pkgs/mcpx/worker && bash "$GITHUB_WORKSPACE/.github/scripts/cf-worker-version-release.sh" --worker mcpx)',
      true,
    ],
    [
      "inline single-line YAML run: step",
      '      - run: bash "$GITHUB_WORKSPACE/.github/scripts/cf-worker-version-release.sh" --worker mcpx',
      true,
    ],
    [
      "duplicate --worker rejected per script #3352 parser",
      "bash .github/scripts/cf-worker-version-release.sh --worker wrong --worker mcpx",
      false,
    ],
  ];
  for (const [label, snippet, wantWorkerMatch] of invocationCases) {
    const invocations = extractSharedReleaseScriptInvocations(snippet);
    expect([label, invocations.length > 0]).toEqual([label, true]);
    expect([
      label,
      invocations.some((invocation) => sharedReleaseInvocationTargetsWorker(invocation, "mcpx")),
    ]).toEqual([label, wantWorkerMatch]);
  }
  expect(
    sharedReleaseInvocationTargetsWorker("bash .github/scripts/cf-worker-version-release.sh --worker\n  mcpx", "mcpx"),
  ).toBe(false);

  // Real-workflow mutation probes against all rollback-overlapping shared-script workflows.
  for (const [workerName, workflowFile] of [
    ["mcpx", "mcpx-auto-release.yml"],
    ["desktop-commander", "desktop-commander-auto-release.yml"],
    ["id-nav", "id-nav-auto-release.yml"],
    ["pkarr", "pkarr-worker-auto-release.yml"],
  ] as const) {
    const realWorkflow = readFileSync(join(ROOT, ".github/workflows", workflowFile), "utf8");
    const realInvocations = extractSharedReleaseScriptInvocations(realWorkflow);
    expect([workerName, realInvocations.length]).toEqual([workerName, 1]);
    expect([
      workerName,
      realInvocations.some((inv) => sharedReleaseInvocationTargetsWorker(inv, workerName)),
    ]).toEqual([workerName, true]);

    // Mutation Probe 1: wrong `--worker` in the deploy invocation must be caught despite rollback/pre-steps still naming `workerName`.
    const mutated = realWorkflow.replace(`--worker ${workerName} \\`, "--worker wrong-worker \\");
    expect([workerName, mutated !== realWorkflow]).toEqual([workerName, true]);
    const mutatedInvocations = extractSharedReleaseScriptInvocations(mutated);
    expect([workerName, mutatedInvocations.length]).toEqual([workerName, 1]);
    expect([
      workerName,
      mutatedInvocations.some((inv) => sharedReleaseInvocationTargetsWorker(inv, workerName)),
    ]).toEqual([workerName, false]);
  }

  // Mutation Probe 2: commenting out the entire deploy block in real mcpx-auto-release.yml must fail both script extraction and driver matching.
  const mcpxWorkflow = readFileSync(join(ROOT, ".github/workflows/mcpx-auto-release.yml"), "utf8");
  const commentedOutDeploy = mcpxWorkflow.replace(
    /          bash "\$GITHUB_WORKSPACE\/\.github\/scripts\/cf-worker-version-release\.sh"[\s\S]*?--version-checker "\$GITHUB_WORKSPACE\/pkgs\/mcpx\/worker\/release-version\.mjs"/,
    (match) =>
      match
        .split("\n")
        .map((line) => line.replace(/^          /, "          # "))
        .join("\n"),
  );
  expect(commentedOutDeploy).not.toBe(mcpxWorkflow);
  expect(extractSharedReleaseScriptInvocations(commentedOutDeploy)).toEqual([]);
  expect(OTHER_DEPLOY_DRIVER_RE.test(commentedOutDeploy)).toBe(false);
});

test("every in-service PM Worker deploys from Actions, including pm-notify", () => {
  const pmWorkers = listed.workers.filter((worker) => worker.name.startsWith("pm-") && worker.state === "in service");
  expect(pmWorkers.map((worker) => [worker.name, worker.deploy]).filter(([, deploy]) => deploy !== "actions")).toEqual(
    [],
  );

  const notify = pmWorkers.find((worker) => worker.name === "pm-notify");
  expect(notify).toMatchObject({ deploy: "actions", workflow: "pm-notify-deploy.yml" });
  const wrapper = readFileSync(join(ROOT, ".github", "workflows", "pm-notify-deploy.yml"), "utf8");
  expect(wrapper).toContain("pm-stack/notify-relay/**");
  expect(wrapper).toContain("uses: ./.github/workflows/cf-worker-versions-release.yml");
  expect(wrapper).toContain("worker: pm-notify");
});

test("oracle: the separately released Launchpad Worker is discoverable by the live census", () => {
  const config = readFileSync(join(ROOT, "pkgs/id-explorer/wrangler.launchpad.jsonc"), "utf8");
  expect(config).toContain('"name": "id-launchpad"');
  expect(listed.workers.find((worker) => worker.name === "id-launchpad")).toMatchObject({
    path: "pkgs/id-explorer",
    state: "in service",
    deploy: "actions",
    workflow: "id-explorer-deploy.yml",
    address: "https://id-launchpad.developing-today.workers.dev",
  });
});

test("what is not deployed or internal RPC-only has no address, and public in-service Workers have one", () => {
  for (const w of listed.workers) {
    const expectAddress = w.state === "in service" && !isInternalRpcOnly(w.name, w.path);
    expect([w.name, w.state, expectAddress, w.address !== null]).toEqual([
      w.name,
      w.state,
      expectAddress,
      expectAddress,
    ]);
  }
});
