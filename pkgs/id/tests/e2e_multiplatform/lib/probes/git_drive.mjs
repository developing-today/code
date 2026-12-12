import { execFileSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {
  DEFAULT_DRIVE_ROOT_ID,
  buildToolchainEnv,
} from '../targets.mjs';

export { DEFAULT_DRIVE_ROOT_ID };

// Strict Conventional Commits 1.0.0 + siderolabs/conform header regex:
// - lowercase type [a-z][a-z0-9-]*
// - optional non-empty kebab scope ([a-z0-9-]+)
// - optional breaking marker !
// - colon followed by EXACTLY ONE space, then non-whitespace start of description
export const CONVENTIONAL_HEADER_RE =
  /^(?<type>[a-z][a-z0-9-]*)(?:\((?<scope>[a-z0-9-]+)\))?(?<breaking>!)?:\x20(?<description>\S.*)$/;

// Canonical DCO 1.1 `git commit -s` trailer line
export const DCO_SOB_LINE_RE =
  /^Signed-off-by:\x20(?<name>[^\s<>](?:[^<>]*[^\s<>])?)\x20<(?<email>[^<>\s@]+@[^<>\s@]+\.[^<>\s@]+)>$/;

const TRAILER_LINE_RE = /^[A-Za-z][A-Za-z0-9-]*(?::\x20|\x20#\d+(?:,\x20?#\d+)*\s*$)/;
const SOB_PREFIX_RE = /^Signed-off-by:/i;

function isPlainObject(v) {
  return v !== null && typeof v === 'object' && !Array.isArray(v);
}

function safeDescribe(v) {
  if (v === null) return 'null';
  if (v === undefined) return 'undefined';
  if (typeof v === 'string') return v;
  if (typeof v === 'symbol') return v.toString();
  if (typeof v === 'number' || typeof v === 'boolean' || typeof v === 'bigint') return String(v);
  try {
    return String(v);
  } catch {
    return Object.prototype.toString.call(v);
  }
}

function toFiniteNumber(v) {
  if (typeof v === 'number') return Number.isFinite(v) ? v : Number.NaN;
  if (typeof v === 'string') {
    const trimmed = v.trim();
    if (trimmed.length === 0) return Number.NaN;
    const n = Number(trimmed);
    return Number.isFinite(n) ? n : Number.NaN;
  }
  return Number.NaN;
}

function normalizePolicyCollection(val, label) {
  if (val === null || val === undefined) return { ok: true, set: null };
  if (val instanceof Set) return { ok: true, set: val };
  if (Array.isArray(val)) return { ok: true, set: new Set(val) };
  return { ok: false, set: null, error: `policy.${label} must be a Set or Array` };
}

function isExistingFile(p) {
  if (typeof p !== 'string' || p.trim().length === 0) return false;
  try {
    return fs.existsSync(p) && fs.statSync(p).isFile();
  } catch {
    return false;
  }
}

function isExistingDirectory(p) {
  if (typeof p !== 'string' || p.trim().length === 0) return false;
  try {
    return fs.existsSync(p) && fs.statSync(p).isDirectory();
  } catch {
    return false;
  }
}

function runGit(repoPath, args, { env = null, allowFailure = false } = {}) {
  try {
    const stdout = execFileSync('git', ['-C', repoPath, ...args], {
      env: buildToolchainEnv(env ?? {}),
      encoding: 'utf8',
      maxBuffer: 64 * 1024 * 1024,
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    return { ok: true, stdout, stderr: '', status: 0 };
  } catch (err) {
    if (allowFailure) {
      return {
        ok: false,
        stdout: safeDescribe(err.stdout ?? ''),
        stderr: safeDescribe(err.stderr ?? err.message ?? ''),
        status: err.status ?? 1,
      };
    }
    throw err;
  }
}

function sha256File(filePath) {
  const buf = fs.readFileSync(filePath);
  return crypto.createHash('sha256').update(buf).digest('hex');
}

// ---------------------------------------------------------------------------
// 1. `.conform.yaml` Parser & Commit / DCO Validation
// ---------------------------------------------------------------------------

/**
 * Parse `.conform.yaml` text (or load from a file path if an existing file path is passed).
 * Extracts allowed `types`, allowed `scopes`, and `header.length`.
 */
export function parseConformYaml(yamlTextOrPath) {
  let text;
  if (typeof yamlTextOrPath === 'string') {
    text = yamlTextOrPath;
  } else if (Buffer.isBuffer(yamlTextOrPath)) {
    text = yamlTextOrPath.toString('utf8');
  } else {
    return {
      ok: false,
      policy: null,
      violations: [{
        code: 'CONFORM_PARSE_ERROR',
        message: `parseConformYaml expects a YAML string or file path, got ${yamlTextOrPath === null ? 'null' : typeof yamlTextOrPath}`,
      }],
    };
  }
  let sourcePath = null;

  if (text && !text.includes('\n') && isExistingFile(text)) {
    sourcePath = text;
    try {
      text = fs.readFileSync(text, 'utf8');
    } catch (err) {
      return {
        ok: false,
        policy: null,
        violations: [{ code: 'CONFORM_PARSE_ERROR', message: `Cannot read .conform.yaml at ${sourcePath}: ${err.message}` }],
      };
    }
  }

  const scopes = new Set();
  const types = new Set();
  let maxHeaderLength = null;

  const lines = text.replace(/\r\n/g, '\n').split('\n');
  let mode = null; // 'scopes' | 'types' | 'header'
  let sectionIndent = -1;

  for (const rawLine of lines) {
    const noComment = rawLine.replace(/(^|\s)#.*$/, '');
    if (!noComment.trim()) continue;
    const indent = noComment.length - noComment.trimStart().length;
    const trimmed = noComment.trim();

    if (/^scopes:\s*$/.test(trimmed)) {
      mode = 'scopes';
      sectionIndent = indent;
      continue;
    }
    if (/^types:\s*$/.test(trimmed)) {
      mode = 'types';
      sectionIndent = indent;
      continue;
    }
    if (/^header:\s*$/.test(trimmed)) {
      mode = 'header';
      sectionIndent = indent;
      continue;
    }

    if (mode === 'scopes' || mode === 'types') {
      if (indent > sectionIndent && trimmed.startsWith('- ')) {
        const val = trimmed.slice(2).trim().replace(/^["']|["']$/g, '');
        if (val) {
          if (mode === 'scopes') scopes.add(val);
          else types.add(val);
        }
        continue;
      }
      if (indent <= sectionIndent) {
        mode = null;
      }
    } else if (mode === 'header') {
      if (indent > sectionIndent) {
        const lm = /^length:\s*(\d+)\s*$/.exec(trimmed);
        if (lm) {
          maxHeaderLength = Number(lm[1]);
        }
        continue;
      }
      if (indent <= sectionIndent) {
        mode = null;
      }
    }
  }

  const violations = [];
  if (types.size === 0) {
    violations.push({ code: 'CONFORM_PARSE_ERROR', message: '.conform.yaml defines zero conventional commit types' });
  }
  if (scopes.size === 0) {
    violations.push({ code: 'CONFORM_PARSE_ERROR', message: '.conform.yaml defines zero conventional commit scopes' });
  }
  if (!Number.isInteger(maxHeaderLength) || maxHeaderLength <= 0) {
    violations.push({ code: 'CONFORM_PARSE_ERROR', message: '.conform.yaml missing valid positive integer header.length' });
  }

  return {
    ok: violations.length === 0,
    policy: {
      types,
      scopes,
      maxHeaderLength: maxHeaderLength ?? 89,
      sourcePath,
    },
    violations,
  };
}

/**
 * Load `.conform.yaml` from `<repoPath>/.conform.yaml`.
 */
export function loadConformPolicy(repoPath, opts) {
  if (opts !== undefined && !isPlainObject(opts)) {
    return {
      ok: false,
      policy: null,
      violations: [{ code: 'INVALID_OPTIONS', message: 'loadConformPolicy options must be a plain object' }],
    };
  }
  const { required = true, defaultMaxHeaderLength = 89 } = opts ?? {};
  const conformPath = (typeof repoPath === 'string' && repoPath.trim())
    ? path.join(repoPath, '.conform.yaml')
    : null;
  if (!conformPath || !isExistingFile(conformPath)) {
    if (required) {
      return {
        ok: false,
        policy: null,
        violations: [{
          code: 'CONFORM_FILE_MISSING',
          message: `Missing required .conform.yaml at ${conformPath}`,
          context: { conformPath },
        }],
      };
    }
    return {
      ok: true,
      policy: {
        types: new Set([
          'build', 'chore', 'ci', 'docs', 'maint', 'feat', 'fix',
          'perf', 'refactor', 'style', 'test', 'bug', 'bugfix', 'todo', 'minor', 'merge',
        ]),
        scopes: null, // allow kebab-case scopes when repo has no .conform.yaml (e.g. fleet)
        maxHeaderLength: defaultMaxHeaderLength,
        sourcePath: null,
      },
      violations: [],
    };
  }
  const parsed = parseConformYaml(conformPath);
  if (parsed.policy) parsed.policy.sourcePath = conformPath;
  return parsed;
}

/**
 * Validate a single commit header against `.conform.yaml` policy.
 */
export function validateCommitHeader(header, policy, opts) {
  const { forbidAgentsScope = true, sha = null } = isPlainObject(opts) ? opts : {};
  const violations = [];
  if (typeof header !== 'string') {
    violations.push({
      code: 'CONFORM_INVALID_SYNTAX',
      message: `Commit header must be a string, got ${header === null ? 'null' : typeof header}`,
      context: { sha },
    });
    return violations;
  }
  if (policy !== null && policy !== undefined && !isPlainObject(policy)) {
    violations.push({
      code: 'CONFORM_POLICY_INVALID',
      message: 'Commit policy must be an object or null',
      context: { sha },
    });
    return violations;
  }
  const raw = header;
  const maxLen = (typeof policy?.maxHeaderLength === 'number' && Number.isFinite(policy.maxHeaderLength) && policy.maxHeaderLength > 0)
    ? policy.maxHeaderLength
    : 89;
  const codePointLen = [...raw].length;

  if (codePointLen > maxLen) {
    violations.push({
      code: 'CONFORM_HEADER_TOO_LONG',
      message: `Commit header length ${codePointLen} exceeds maximum ${maxLen}: ${raw}`,
      context: { sha, length: codePointLen, max: maxLen, header: raw },
    });
  }

  if (/[\r\n]/.test(raw)) {
    violations.push({
      code: 'CONFORM_INVALID_SYNTAX',
      message: 'Commit header contains newline characters',
      context: { sha, header: raw },
    });
  }

  if (/^[a-z][a-z0-9-]*\(\)/.test(raw)) {
    violations.push({
      code: 'CONFORM_EMPTY_SCOPE',
      message: `Commit header uses empty scope parentheses "()": ${raw}`,
      context: { sha, header: raw },
    });
    return violations;
  }

  const m = CONVENTIONAL_HEADER_RE.exec(raw);
  if (!m || !m.groups) {
    violations.push({
      code: 'CONFORM_INVALID_SYNTAX',
      message: `Commit header does not match Conventional Commits syntax: ${raw}`,
      context: { sha, header: raw },
    });
    return violations;
  }

  const { type, scope, description } = m.groups;
  const typesNorm = normalizePolicyCollection(policy?.types, 'types');
  if (!typesNorm.ok) {
    violations.push({
      code: 'CONFORM_POLICY_INVALID',
      message: typesNorm.error,
      context: { sha },
    });
  } else if (typesNorm.set && !typesNorm.set.has(type)) {
    violations.push({
      code: 'CONFORM_DISALLOWED_TYPE',
      message: `Disallowed commit type "${type}" in header: ${raw}`,
      context: { sha, type, header: raw },
    });
  }

  const scopesNorm = normalizePolicyCollection(policy?.scopes, 'scopes');
  if (!scopesNorm.ok) {
    violations.push({
      code: 'CONFORM_POLICY_INVALID',
      message: scopesNorm.error,
      context: { sha },
    });
  } else if (scope !== undefined) {
    if (forbidAgentsScope && scope === 'agents') {
      violations.push({
        code: 'CONFORM_DISALLOWED_SCOPE',
        message: `Forbidden commit scope "agents" in header: ${raw}`,
        context: { sha, scope, header: raw },
      });
    } else if (scopesNorm.set && !scopesNorm.set.has(scope)) {
      violations.push({
        code: 'CONFORM_DISALLOWED_SCOPE',
        message: `Disallowed commit scope "${scope}" (not in .conform.yaml) in header: ${raw}`,
        context: { sha, scope, header: raw },
      });
    }
  }

  if (!description || description.trim().length === 0) {
    violations.push({
      code: 'CONFORM_EMPTY_DESCRIPTION',
      message: `Commit header has empty description: ${raw}`,
      context: { sha, header: raw },
    });
  }

  return violations;
}

/**
 * Validate DCO 1.1 `Signed-off-by: Name <email>` in the trailer block of raw `%B`.
 * Deliberately rejects `Signed-off-by:` appearing only in the subject or prose body!
 */
export function validateCommitDco(rawBody, opts) {
  const { sha = null } = isPlainObject(opts) ? opts : {};
  if (typeof rawBody !== 'string') {
    return {
      ok: false,
      signoffs: [],
      violations: [{
        code: 'DCO_MISSING',
        message: `Commit message body must be a string, got ${rawBody === null ? 'null' : typeof rawBody}`,
        context: { sha },
      }],
    };
  }
  const normalized = rawBody.replace(/\r\n/g, '\n');
  const lines = normalized.split('\n');
  while (lines.length > 0 && lines[lines.length - 1].trim() === '') {
    lines.pop();
  }

  const violations = [];
  const signoffs = [];

  if (lines.length < 3) {
    violations.push({
      code: 'DCO_MISSING',
      message: 'Commit message lacks a separated trailer paragraph containing Signed-off-by',
      context: { sha },
    });
    return { ok: false, signoffs, violations };
  }

  let lastBlankIdx = -1;
  for (let i = lines.length - 1; i >= 0; i--) {
    if (lines[i].trim() === '') {
      lastBlankIdx = i;
      break;
    }
  }

  if (lastBlankIdx <= 0) {
    violations.push({
      code: 'DCO_MISSING',
      message: 'No blank line separating commit body/subject from DCO trailer block',
      context: { sha },
    });
    return { ok: false, signoffs, violations };
  }

  const trailerLines = lines.slice(lastBlankIdx + 1);
  // Ensure the final paragraph is strictly a trailer block:
  // - allows `Key: value` and Git `#` issue trailers (`Fixes #14862`, `Refs #13880`)
  // - rejects folded continuation lines appended after Signed-off-by (DCO_MALFORMED)
  // - rejects indented or non-trailer prose lines anywhere in the final trailer block
  let prevTrailerWasSob = false;
  for (let i = 0; i < trailerLines.length; i++) {
    const l = trailerLines[i];
    if (/^\s+/.test(l)) {
      if (i > 0 && prevTrailerWasSob) {
        violations.push({
          code: 'DCO_MALFORMED',
          message: `Folded continuation line appended after Signed-off-by trailer: ${JSON.stringify(l)}`,
          context: { sha, line: l },
        });
      } else {
        violations.push({
          code: 'DCO_MISSING',
          message: `Unexpected indented non-trailer line in final trailer block: ${JSON.stringify(l)}`,
          context: { sha, line: l },
        });
      }
      return { ok: false, signoffs, violations };
    }
    if (!TRAILER_LINE_RE.test(l) && !SOB_PREFIX_RE.test(l)) {
      violations.push({
        code: 'DCO_MISSING',
        message: `Final paragraph is prose rather than a DCO trailer block (saw: ${JSON.stringify(l)})`,
        context: { sha, nonTrailerLine: l },
      });
      return { ok: false, signoffs, violations };
    }
    prevTrailerWasSob = SOB_PREFIX_RE.test(l);
  }

  const sobLines = trailerLines.filter((l) => SOB_PREFIX_RE.test(l));
  if (sobLines.length === 0) {
    violations.push({
      code: 'DCO_MISSING',
      message: 'Missing Signed-off-by trailer in commit trailer block',
      context: { sha },
    });
    return { ok: false, signoffs, violations };
  }

  for (const line of sobLines) {
    const m = DCO_SOB_LINE_RE.exec(line);
    if (!m || !m.groups) {
      violations.push({
        code: 'DCO_MALFORMED',
        message: `Malformed DCO Signed-off-by trailer: ${JSON.stringify(line)}`,
        context: { sha, line },
      });
    } else {
      signoffs.push({ name: m.groups.name, email: m.groups.email });
    }
  }

  return {
    ok: violations.length === 0 && signoffs.length > 0,
    signoffs,
    violations,
  };
}

/**
 * Inspect `<baseRef>..<headRef>` strictly read-only on `repoPath`:
 * checks rebase ancestry, linear history, `.conform.yaml` header compliance, and DCO sign-off.
 */
export function verifyCommitsConformAndDco(repoPath, opts) {
  if (opts !== undefined && !isPlainObject(opts)) {
    return {
      ok: false,
      violations: [{ code: 'INVALID_OPTIONS', message: 'verifyCommitsConformAndDco options must be a plain object' }],
      data: {},
    };
  }
  const {
    baseRef = 'main',
    headRef = 'HEAD',
    conformPolicy = null,
    requireConform = true,
    requireLinear = true,
    maxHeaderLength = 89,
    minCommits = 1,
    forbidAgentsScope = true,
  } = opts ?? {};
  const violations = [];

  if (!isExistingDirectory(repoPath)) {
    return {
      ok: false,
      violations: [{ code: 'GIT_REPO_MISSING', message: `Git repository not found: ${safeDescribe(repoPath)}` }],
      data: {},
    };
  }
  if (typeof baseRef !== 'string' || !baseRef.trim()) {
    return {
      ok: false,
      violations: [{ code: 'GIT_REF_INVALID', message: `Invalid baseRef: ${safeDescribe(baseRef)}` }],
      data: {},
    };
  }
  if (typeof headRef !== 'string' || !headRef.trim()) {
    return {
      ok: false,
      violations: [{ code: 'GIT_REF_INVALID', message: `Invalid headRef: ${safeDescribe(headRef)}` }],
      data: {},
    };
  }

  let policy = conformPolicy;
  if (!policy) {
    const loaded = loadConformPolicy(repoPath, {
      required: requireConform,
      defaultMaxHeaderLength: maxHeaderLength,
    });
    violations.push(...loaded.violations);
    policy = loaded.policy;
  }

  const baseRev = runGit(repoPath, ['rev-parse', '--verify', `${baseRef}^{commit}`], { allowFailure: true });
  if (!baseRev.ok) {
    violations.push({ code: 'GIT_REF_INVALID', message: `Cannot resolve baseRef "${baseRef}": ${baseRev.stderr.trim()}` });
    return { ok: false, violations, data: {} };
  }
  const headRev = runGit(repoPath, ['rev-parse', '--verify', `${headRef}^{commit}`], { allowFailure: true });
  if (!headRev.ok) {
    violations.push({ code: 'GIT_REF_INVALID', message: `Cannot resolve headRef "${headRef}": ${headRev.stderr.trim()}` });
    return { ok: false, violations, data: {} };
  }

  const baseSha = baseRev.stdout.trim();
  const headSha = headRev.stdout.trim();
  const baseTreeSha = runGit(repoPath, ['rev-parse', `${baseSha}^{tree}`]).stdout.trim();
  const headTreeSha = runGit(repoPath, ['rev-parse', `${headSha}^{tree}`]).stdout.trim();

  const ancestorCheck = runGit(repoPath, ['merge-base', '--is-ancestor', baseSha, headSha], { allowFailure: true });
  if (!ancestorCheck.ok) {
    violations.push({
      code: 'GIT_NOT_REBASED_ON_BASE',
      message: `${headRef} (${headSha.slice(0, 8)}) is not cleanly rebased onto ${baseRef} (${baseSha.slice(0, 8)})`,
      context: { baseRef, headRef, baseSha, headSha },
    });
  }

  const logRes = runGit(repoPath, [
    'log',
    '--reverse',
    '-z',
    '--format=%H%x1f%P%x1f%an%x1f%ae%x1f%s%x1f%B',
    `${baseSha}..${headSha}`,
  ]);

  const rawRecords = logRes.stdout.split('\0').filter((r) => r.length > 0);
  const commits = [];

  for (const rec of rawRecords) {
    const parts = rec.split('\x1f');
    const sha = parts[0] ?? '';
    const parentsStr = parts[1] ?? '';
    const authorName = parts[2] ?? '';
    const authorEmail = parts[3] ?? '';
    const subject = parts[4] ?? '';
    const body = parts.slice(5).join('\x1f');
    const parents = parentsStr.split(' ').filter(Boolean);

    const commitViolations = [];
    if (requireLinear && parents.length !== 1) {
      commitViolations.push({
        code: 'GIT_MERGE_COMMIT_FORBIDDEN',
        message: `Merge/non-linear commit ${sha.slice(0, 8)} has ${parents.length} parents`,
        context: { sha, parents },
      });
    }

    if (policy) {
      commitViolations.push(...validateCommitHeader(subject, policy, { forbidAgentsScope, sha }));
    }

    const dco = validateCommitDco(body, { sha });
    commitViolations.push(...dco.violations);
    violations.push(...commitViolations);

    commits.push({
      sha,
      parents,
      authorName,
      authorEmail,
      subject,
      body,
      signoffs: dco.signoffs,
      violations: commitViolations,
    });
  }

  if (commits.length < minCommits) {
    violations.push({
      code: 'GIT_EMPTY_RANGE',
      message: `Expected at least ${minCommits} commit(s) in ${baseRef}..${headRef}, found ${commits.length}`,
      context: { baseRef, headRef, count: commits.length },
    });
  }

  return {
    ok: violations.length === 0,
    violations,
    data: {
      baseRef,
      headRef,
      baseSha,
      headSha,
      baseTreeSha,
      headTreeSha,
      policy,
      commits,
    },
  };
}

export const inspectCommitRange = verifyCommitsConformAndDco;

// ---------------------------------------------------------------------------
// 2. Format-Patch Oracle (Read-Only on Repo, Writes Only to Caller `outDir`)
// ---------------------------------------------------------------------------

/**
 * Generate numbered `--binary` patches for `<baseRef>..<headRef>` into `outDir`.
 */
export function generateFormatPatches(repoPath, opts) {
  if (opts !== undefined && !isPlainObject(opts)) {
    return {
      ok: false,
      violations: [{ code: 'INVALID_OPTIONS', message: 'generateFormatPatches options must be a plain object' }],
      data: { patches: [] },
      patches: [],
    };
  }
  const {
    baseRef = 'main',
    headRef = 'HEAD',
    outDir,
    expectedCommits = null,
  } = opts ?? {};
  if (typeof outDir !== 'string' || outDir.trim().length === 0) {
    return {
      ok: false,
      violations: [{ code: 'FORMAT_PATCH_OUT_DIR_MISSING', message: 'generateFormatPatches requires an explicit caller-owned outDir (in mktemp -d)' }],
      data: { patches: [] },
      patches: [],
    };
  }
  if (!isExistingDirectory(repoPath)) {
    return {
      ok: false,
      violations: [{ code: 'GIT_REPO_MISSING', message: `Git repository not found: ${safeDescribe(repoPath)}` }],
      data: { patches: [] },
      patches: [],
    };
  }
  if (typeof baseRef !== 'string' || !baseRef.trim()) {
    return {
      ok: false,
      violations: [{ code: 'GIT_REF_INVALID', message: `Invalid baseRef: ${safeDescribe(baseRef)}` }],
      data: { patches: [] },
      patches: [],
    };
  }
  if (typeof headRef !== 'string' || !headRef.trim()) {
    return {
      ok: false,
      violations: [{ code: 'GIT_REF_INVALID', message: `Invalid headRef: ${safeDescribe(headRef)}` }],
      data: { patches: [] },
      patches: [],
    };
  }
  if (expectedCommits !== null && expectedCommits !== undefined) {
    if (!Array.isArray(expectedCommits)) {
      return {
        ok: false,
        violations: [{ code: 'INVALID_OPTIONS', message: 'expectedCommits must be an array or null' }],
        data: { patches: [] },
        patches: [],
      };
    }
    const invalidCommitViolations = [];
    for (let i = 0; i < expectedCommits.length; i++) {
      const c = expectedCommits[i];
      if (!isPlainObject(c) || typeof c.sha !== 'string' || !c.sha.trim()) {
        invalidCommitViolations.push({
          code: 'INVALID_OPTIONS',
          message: `expectedCommits[${i}] must be an object with a non-empty string sha (got ${safeDescribe(c)})`,
          context: { index: i },
        });
      }
    }
    if (invalidCommitViolations.length > 0) {
      return {
        ok: false,
        violations: invalidCommitViolations,
        data: { patches: [] },
        patches: [],
      };
    }
  }
  try {
    fs.mkdirSync(outDir, { recursive: true });
  } catch (err) {
    return {
      ok: false,
      violations: [{ code: 'FORMAT_PATCH_OUT_DIR_INVALID', message: `Cannot create outDir "${outDir}": ${err.message}` }],
      data: { patches: [] },
      patches: [],
    };
  }

  const violations = [];
  const baseRev = runGit(repoPath, ['rev-parse', '--verify', `${baseRef}^{commit}`], { allowFailure: true });
  if (!baseRev.ok) {
    return {
      ok: false,
      violations: [{ code: 'GIT_REF_INVALID', message: `Cannot resolve baseRef "${baseRef}": ${baseRev.stderr.trim()}` }],
      data: { patches: [] },
      patches: [],
    };
  }
  const headRev = runGit(repoPath, ['rev-parse', '--verify', `${headRef}^{commit}`], { allowFailure: true });
  if (!headRev.ok) {
    return {
      ok: false,
      violations: [{ code: 'GIT_REF_INVALID', message: `Cannot resolve headRef "${headRef}": ${headRev.stderr.trim()}` }],
      data: { patches: [] },
      patches: [],
    };
  }
  const baseSha = baseRev.stdout.trim();
  const headSha = headRev.stdout.trim();

  const fpRes = runGit(repoPath, ['format-patch', '--binary', '-o', outDir, `${baseSha}..${headSha}`], {
    allowFailure: true,
  });
  if (!fpRes.ok) {
    return {
      ok: false,
      violations: [{ code: 'FORMAT_PATCH_FAILED', message: fpRes.stderr.trim() }],
      data: { patches: [] },
      patches: [],
    };
  }

  const files = fs.readdirSync(outDir)
    .filter((f) => f.endsWith('.patch'))
    .sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));

  const patches = [];
  for (let i = 0; i < files.length; i++) {
    const filename = files[i];
    const fullPath = path.join(outDir, filename);
    let stat;
    try {
      stat = fs.statSync(fullPath);
    } catch (err) {
      violations.push({
        code: 'PATCH_ENTRY_NOT_FILE',
        message: `Cannot stat patch entry "${filename}" in outDir: ${err.message}`,
        context: { filename, fullPath },
      });
      continue;
    }
    if (!stat.isFile()) {
      violations.push({
        code: 'PATCH_ENTRY_NOT_FILE',
        message: `Patch entry "${filename}" in outDir is not a regular file`,
        context: { filename, fullPath },
      });
      continue;
    }
    let sha256;
    let firstLine;
    try {
      sha256 = sha256File(fullPath);
      firstLine = fs.readFileSync(fullPath, 'utf8').split('\n', 1)[0] ?? '';
    } catch (err) {
      violations.push({
        code: 'PATCH_READ_ERROR',
        message: `Cannot read patch "${filename}": ${err.message}`,
        context: { filename, fullPath },
      });
      continue;
    }

    const numMatch = /^(\d{4})-.+\.patch$/.exec(filename);
    const expectedIdx = patches.length + 1;
    if (!numMatch || Number(numMatch[1]) !== expectedIdx) {
      violations.push({
        code: 'PATCH_NUMBERING_INVALID',
        message: `Expected patch #${expectedIdx} with 4-digit prefix, got "${filename}"`,
        context: { expectedIdx, filename },
      });
    }

    const fromMatch = /^From ([0-9a-f]{40}) Mon Sep 17 00:00:00 2001$/.exec(firstLine);
    const commitSha = fromMatch ? fromMatch[1] : null;
    if (!commitSha) {
      violations.push({
        code: 'PATCH_HEADER_INVALID',
        message: `Patch "${filename}" missing canonical mbox From <40-hex> header`,
        context: { filename, firstLine },
      });
    }

    if (expectedCommits && expectedIdx - 1 < expectedCommits.length) {
      const expCommit = expectedCommits[expectedIdx - 1];
      if (!isPlainObject(expCommit) || typeof expCommit.sha !== 'string' || !expCommit.sha.trim()) {
        violations.push({
          code: 'INVALID_OPTIONS',
          message: `expectedCommits[${expectedIdx - 1}] must be an object with a non-empty string sha (got ${safeDescribe(expCommit)})`,
          context: { index: expectedIdx - 1, filename },
        });
      } else if (commitSha !== expCommit.sha) {
        violations.push({
          code: 'PATCH_SHA_MISMATCH',
          message: `Patch "${filename}" SHA ${commitSha} != commit SHA ${safeDescribe(expCommit.sha)}`,
          context: { filename, commitSha, expectedSha: expCommit.sha },
        });
      }
    }

    patches.push({
      index: expectedIdx,
      filename,
      fullPath,
      size: stat.size,
      sha256,
      commitSha,
    });
  }

  if (expectedCommits && patches.length !== expectedCommits.length) {
    violations.push({
      code: 'PATCH_COUNT_MISMATCH',
      message: `Generated ${patches.length} patch(es), expected ${expectedCommits.length}`,
      context: { actual: patches.length, expected: expectedCommits.length },
    });
  }

  return {
    ok: violations.length === 0,
    violations,
    data: { baseSha, headSha, outDir, patches },
    patches,
  };
}

// ---------------------------------------------------------------------------
// 3. `PR_SERIES_MANIFEST.json` & `PR_SERIES_MANIFEST.md` Verifier
// ---------------------------------------------------------------------------

function isManifestOnlyFinalCommit(repoPath, sha) {
  if (!repoPath || !sha) return false;
  const res = runGit(repoPath, ['diff-tree', '--no-commit-id', '--name-only', '-r', sha], { allowFailure: true });
  if (!res.ok) return false;
  const touched = res.stdout.split('\n').map((s) => s.trim()).filter(Boolean);
  if (touched.length === 0) return false;
  return touched.every((f) => f === 'PR_SERIES_MANIFEST.json' || f === 'PR_SERIES_MANIFEST.md');
}

/**
 * Validate `PR_SERIES_MANIFEST.json` and `PR_SERIES_MANIFEST.md` against actual
 * commits and patches (contiguity, DAG order, SHAs, #30 triage, Markdown sync).
 */
export function verifyPrSeriesManifest(opts) {
  if (opts !== undefined && !isPlainObject(opts)) {
    return {
      ok: false,
      violations: [{ code: 'INVALID_OPTIONS', message: 'verifyPrSeriesManifest requires an options object' }],
      data: {},
    };
  }
  const {
    repoPath = null,
    baseRef = 'main',
    headRef = 'HEAD',
    manifestJsonPath,
    manifestMdPath,
    expectedBaseSha = null,
    expectedHeadSha = null,
    expectedCommits = null,
    expectedPatches = null,
    expectedDriveRootId = DEFAULT_DRIVE_ROOT_ID,
    requireFeature30Triage = true,
    allowFinalManifestSelfSha = true,
  } = opts ?? {};
  const violations = [];

  if (typeof manifestJsonPath !== 'string' || !manifestJsonPath.trim() || !fs.existsSync(manifestJsonPath)) {
    violations.push({ code: 'MANIFEST_JSON_MISSING', message: `Missing PR_SERIES_MANIFEST.json at ${safeDescribe(manifestJsonPath)}` });
    return { ok: false, violations, data: {} };
  }
  if (!isExistingFile(manifestJsonPath)) {
    violations.push({ code: 'MANIFEST_JSON_INVALID', message: `PR_SERIES_MANIFEST.json path is not a regular file: ${manifestJsonPath}` });
    return { ok: false, violations, data: {} };
  }
  if (typeof manifestMdPath !== 'string' || !manifestMdPath.trim() || !fs.existsSync(manifestMdPath)) {
    violations.push({ code: 'MANIFEST_MD_MISSING', message: `Missing PR_SERIES_MANIFEST.md at ${safeDescribe(manifestMdPath)}` });
    return { ok: false, violations, data: {} };
  }
  if (!isExistingFile(manifestMdPath)) {
    violations.push({ code: 'MANIFEST_MD_INVALID', message: `PR_SERIES_MANIFEST.md path is not a regular file: ${manifestMdPath}` });
    return { ok: false, violations, data: {} };
  }
  if (expectedBaseSha !== null && expectedBaseSha !== undefined && (typeof expectedBaseSha !== 'string' || !expectedBaseSha.trim())) {
    violations.push({ code: 'INVALID_OPTIONS', message: 'expectedBaseSha must be a non-empty string or null' });
    return { ok: false, violations, data: {} };
  }
  if (expectedHeadSha !== null && expectedHeadSha !== undefined && (typeof expectedHeadSha !== 'string' || !expectedHeadSha.trim())) {
    violations.push({ code: 'INVALID_OPTIONS', message: 'expectedHeadSha must be a non-empty string or null' });
    return { ok: false, violations, data: {} };
  }
  if (expectedCommits !== null) {
    if (!Array.isArray(expectedCommits)) {
      violations.push({ code: 'INVALID_OPTIONS', message: 'expectedCommits must be an array or null' });
      return { ok: false, violations, data: {} };
    }
    for (let i = 0; i < expectedCommits.length; i++) {
      const c = expectedCommits[i];
      if (!isPlainObject(c) || typeof c.sha !== 'string' || !c.sha.trim()) {
        violations.push({
          code: 'INVALID_OPTIONS',
          message: `expectedCommits[${i}] must be an object with a non-empty string sha`,
          context: { index: i },
        });
      }
    }
    if (violations.length > 0) {
      return { ok: false, violations, data: {} };
    }
  }
  if (expectedPatches !== null) {
    if (!Array.isArray(expectedPatches)) {
      violations.push({ code: 'INVALID_OPTIONS', message: 'expectedPatches must be an array or null' });
      return { ok: false, violations, data: {} };
    }
    for (let i = 0; i < expectedPatches.length; i++) {
      const p = expectedPatches[i];
      if (!isPlainObject(p) || typeof p.filename !== 'string' || !p.filename.trim()) {
        violations.push({
          code: 'INVALID_OPTIONS',
          message: `expectedPatches[${i}] must be an object with a non-empty string filename`,
          context: { index: i },
        });
      }
    }
    if (violations.length > 0) {
      return { ok: false, violations, data: {} };
    }
  }

  let manifest;
  try {
    manifest = JSON.parse(fs.readFileSync(manifestJsonPath, 'utf8'));
  } catch (err) {
    violations.push({ code: 'MANIFEST_JSON_INVALID', message: `Invalid JSON in ${manifestJsonPath}: ${err.message}` });
    return { ok: false, violations, data: {} };
  }
  if (!manifest || typeof manifest !== 'object' || Array.isArray(manifest)) {
    violations.push({
      code: 'MANIFEST_JSON_INVALID',
      message: `PR_SERIES_MANIFEST.json root must be a JSON object, got ${manifest === null ? 'null' : (Array.isArray(manifest) ? 'array' : typeof manifest)}`,
    });
    return { ok: false, violations, data: {} };
  }

  let mdText;
  try {
    mdText = fs.readFileSync(manifestMdPath, 'utf8');
  } catch (err) {
    violations.push({ code: 'MANIFEST_MD_INVALID', message: `Cannot read PR_SERIES_MANIFEST.md at ${manifestMdPath}: ${err.message}` });
    return { ok: false, violations, data: {} };
  }
  if (mdText.trim().length === 0) {
    violations.push({ code: 'MANIFEST_MD_MISSING', message: `PR_SERIES_MANIFEST.md is empty at ${manifestMdPath}` });
  }

  // Resolve commits & patches from repo if caller did not pass them explicitly
  let commits = expectedCommits;
  let patches = expectedPatches;
  let baseSha = expectedBaseSha;
  let headSha = expectedHeadSha;
  let tempPatchDir = null;

  try {
    if (repoPath && (!commits || !baseSha || !headSha)) {
      const inspected = verifyCommitsConformAndDco(repoPath, {
        baseRef,
        headRef,
        requireConform: false,
        requireLinear: false,
        minCommits: 0,
      });
      const resolvedBaseSha = typeof inspected.data?.baseSha === 'string' && inspected.data.baseSha.length > 0
        ? inspected.data.baseSha
        : null;
      const resolvedHeadSha = typeof inspected.data?.headSha === 'string' && inspected.data.headSha.length > 0
        ? inspected.data.headSha
        : null;
      const resolutionViolations = (inspected.violations ?? []).filter((v) => (
        v?.code === 'GIT_REPO_MISSING'
        || v?.code === 'GIT_REF_INVALID'
        || v?.code === 'INVALID_OPTIONS'
      ));
      if (!resolvedBaseSha || !resolvedHeadSha || resolutionViolations.length > 0) {
        if (resolutionViolations.length > 0) {
          violations.push(...resolutionViolations);
        } else if (Array.isArray(inspected.violations) && inspected.violations.length > 0) {
          violations.push(...inspected.violations);
        } else {
          violations.push({
            code: 'GIT_REF_INVALID',
            message: `Failed to resolve ${safeDescribe(baseRef)}..${safeDescribe(headRef)} in ${safeDescribe(repoPath)}`,
          });
        }
        return { ok: false, violations, data: {} };
      }
      if (!commits) commits = inspected.data.commits ?? [];
      if (!baseSha) baseSha = resolvedBaseSha;
      if (!headSha) headSha = resolvedHeadSha;
    }
    if (repoPath && !patches && commits && commits.length > 0) {
      tempPatchDir = fs.mkdtempSync(path.join(os.tmpdir(), 'e2e-manifest-fp-'));
      const gen = generateFormatPatches(repoPath, { baseRef, headRef, outDir: tempPatchDir, expectedCommits: commits });
      if (!gen.ok) {
        if (Array.isArray(gen.violations) && gen.violations.length > 0) {
          violations.push(...gen.violations);
        } else {
          violations.push({
            code: 'FORMAT_PATCH_FAILED',
            message: `Failed to generate format patches for ${safeDescribe(baseRef)}..${safeDescribe(headRef)}`,
          });
        }
      }
      patches = gen.patches ?? [];
    }

    commits = commits ?? [];
    patches = patches ?? [];

    const lastCommitSha = commits.length > 0 && isPlainObject(commits[commits.length - 1])
      ? commits[commits.length - 1].sha
      : null;
    const finalCommitAllowsSelf = Boolean(
      allowFinalManifestSelfSha
      && typeof lastCommitSha === 'string'
      && lastCommitSha.length > 0
      && isManifestOnlyFinalCommit(repoPath, lastCommitSha),
    );

    // 1. Header metadata checks
    if (manifest.schema_version !== 1) {
      violations.push({
        code: 'MANIFEST_SCHEMA_VERSION',
        message: `Expected schema_version=1, got ${JSON.stringify(manifest.schema_version)}`,
      });
    }
    if (baseSha && manifest.base_sha !== baseSha) {
      violations.push({
        code: 'MANIFEST_BASE_SHA_MISMATCH',
        message: `Manifest base_sha ${manifest.base_sha} != expected ${baseSha}`,
      });
    }
    if (headSha) {
      if (manifest.head_sha === 'SELF') {
        if (!finalCommitAllowsSelf) {
          violations.push({
            code: 'MANIFEST_INVALID_SELF_SHA',
            message: 'head_sha="SELF" is ONLY allowed when the final commit modifies solely PR_SERIES_MANIFEST.{json,md}',
          });
        }
      } else if (manifest.head_sha !== headSha) {
        violations.push({
          code: 'MANIFEST_HEAD_SHA_MISMATCH',
          message: `Manifest head_sha ${manifest.head_sha} != expected ${headSha}`,
        });
      }
    }
    if (manifest.total_commits !== commits.length) {
      violations.push({
        code: 'MANIFEST_COMMIT_COUNT_MISMATCH',
        message: `Manifest total_commits=${manifest.total_commits} != actual ${commits.length}`,
      });
    }
    if (expectedDriveRootId && manifest.drive_root_id !== expectedDriveRootId) {
      violations.push({
        code: 'MANIFEST_DRIVE_ROOT_MISMATCH',
        message: `Manifest drive_root_id=${manifest.drive_root_id} != expected ${expectedDriveRootId}`,
      });
    }
    if (typeof manifest.apply_instructions !== 'string' || !manifest.apply_instructions.includes('git am')) {
      violations.push({
        code: 'MANIFEST_APPLY_INSTRUCTIONS_MISSING',
        message: 'Manifest apply_instructions must be a non-empty string mentioning "git am"',
      });
    }

    // 2. PR sequence, DAG order, and contiguous partition 1..N
    if (!Array.isArray(manifest.prs) || manifest.prs.length === 0) {
      violations.push({ code: 'MANIFEST_NO_PRS', message: 'Manifest prs must be a non-empty array' });
    } else {
      const seenPrIds = new Set();
      const seenSlugs = new Set();

      for (let k = 0; k < manifest.prs.length; k++) {
        const pr = manifest.prs[k];
        const expectedOrder = k + 1;
        const expectedId = `PR-${String(expectedOrder).padStart(2, '0')}`;

        if (!pr || typeof pr !== 'object' || Array.isArray(pr)) {
          violations.push({
            code: 'MANIFEST_PR_INVALID',
            message: `PR entry at index ${k} must be an object, got ${pr === null ? 'null' : typeof pr}`,
          });
          continue;
        }

        if (pr.order !== expectedOrder || pr.id !== expectedId) {
          violations.push({
            code: 'MANIFEST_PR_ORDER_INVALID',
            message: `PR at index ${k} must have order=${expectedOrder} and id="${expectedId}", got order=${pr.order} id=${JSON.stringify(pr.id)}`,
          });
        }

        if (typeof pr.branch_slug !== 'string' || !/^[a-z0-9][a-z0-9/_-]*$/.test(pr.branch_slug)) {
          violations.push({
            code: 'MANIFEST_BRANCH_SLUG_INVALID',
            message: `Invalid branch_slug in ${pr.id}: ${JSON.stringify(pr.branch_slug)}`,
          });
        } else if (seenSlugs.has(pr.branch_slug)) {
          violations.push({
            code: 'MANIFEST_DUPLICATE_BRANCH_SLUG',
            message: `Duplicate branch_slug "${pr.branch_slug}" in ${pr.id}`,
          });
        } else {
          seenSlugs.add(pr.branch_slug);
        }

        if (typeof pr.title !== 'string' || pr.title.trim().length === 0 || [...pr.title].length > 89) {
          violations.push({
            code: 'MANIFEST_PR_TITLE_INVALID',
            message: `Invalid PR title in ${pr.id} (must be 1..89 chars)`,
          });
        }
        if (typeof pr.description !== 'string' || pr.description.trim().length < 20) {
          violations.push({
            code: 'MANIFEST_PR_DESCRIPTION_EMPTY',
            message: `PR description in ${pr.id} must be at least 20 non-whitespace characters`,
          });
        }
        if (!Array.isArray(pr.labels) || pr.labels.length === 0 || pr.labels.some((l) => typeof l !== 'string' || !l.trim())) {
          violations.push({
            code: 'MANIFEST_PR_LABELS_EMPTY',
            message: `PR labels in ${pr.id} must be a non-empty array of strings`,
          });
        }
        if (!Array.isArray(pr.dependencies)) {
          violations.push({
            code: 'MANIFEST_INVALID_DEPENDENCY',
            message: `PR dependencies in ${pr.id} must be an array`,
          });
        } else {
          for (const dep of pr.dependencies) {
            if (!seenPrIds.has(dep)) {
              violations.push({
                code: 'MANIFEST_INVALID_DEPENDENCY',
                message: `PR ${pr.id} depends on "${dep}", which is not a strictly earlier PR (forward/cyclic/unknown dependency)`,
                context: { prId: pr.id, dependency: dep },
              });
            }
          }
        }

        if (!Array.isArray(pr.verification_commands) || pr.verification_commands.length === 0 || pr.verification_commands.some((c) => typeof c !== 'string' || !c.trim())) {
          violations.push({
            code: 'MANIFEST_VERIFICATION_CMDS_EMPTY',
            message: `PR ${pr.id} missing non-empty verification_commands`,
          });
        }
        if (!Array.isArray(pr.apply_commands) || pr.apply_commands.length === 0 || pr.apply_commands.some((c) => typeof c !== 'string' || !c.trim())) {
          violations.push({
            code: 'MANIFEST_APPLY_CMDS_EMPTY',
            message: `PR ${pr.id} missing non-empty apply_commands`,
          });
        }

        const issuesValid = pr.issues
          && typeof pr.issues === 'object'
          && Array.isArray(pr.issues.fixes)
          && Array.isArray(pr.issues.refs)
          && pr.issues.fixes.every((n) => Number.isInteger(n) && n > 0)
          && pr.issues.refs.every((n) => Number.isInteger(n) && n > 0);
        if (!issuesValid) {
          violations.push({
            code: 'MANIFEST_ISSUES_INVALID',
            message: `PR ${pr.id} issues must be { fixes: int[], refs: int[] }`,
          });
        }

        // Strict contiguity checks
        if (k === 0 && pr.patch_start !== 1) {
          violations.push({
            code: 'MANIFEST_RANGE_START_NOT_1',
            message: `First PR ${pr.id} must start at patch 1, got ${pr.patch_start}`,
          });
        }
        if (pr.patch_end < pr.patch_start) {
          violations.push({
            code: 'MANIFEST_RANGE_INVERTED',
            message: `PR ${pr.id} has inverted patch range ${pr.patch_start}..${pr.patch_end}`,
          });
        }
        if (k > 0) {
          const prevPr = manifest.prs[k - 1];
          if (prevPr && typeof prevPr === 'object' && Number.isInteger(prevPr.patch_end)) {
            const prevEnd = prevPr.patch_end;
            if (pr.patch_start > prevEnd + 1) {
              violations.push({
                code: 'MANIFEST_RANGE_GAP',
                message: `Gap between ${prevPr.id} (end ${prevEnd}) and ${pr.id} (start ${pr.patch_start})`,
              });
            } else if (pr.patch_start <= prevEnd) {
              violations.push({
                code: 'MANIFEST_RANGE_OVERLAP',
                message: `Overlap between ${prevPr.id} (end ${prevEnd}) and ${pr.id} (start ${pr.patch_start})`,
              });
            }
          }
        }

        const expectedLen = pr.patch_end - pr.patch_start + 1;
        if (!Array.isArray(pr.commits) || pr.commits.length !== expectedLen) {
          violations.push({
            code: 'MANIFEST_PR_COMMIT_COUNT_MISMATCH',
            message: `PR ${pr.id} commits.length (${pr.commits?.length}) != range size ${expectedLen}`,
          });
        } else {
          for (let j = 0; j < pr.commits.length; j++) {
            const c = pr.commits[j];
            if (!c || typeof c !== 'object' || Array.isArray(c)) {
              violations.push({
                code: 'MANIFEST_COMMIT_ENTRY_INVALID',
                message: `PR ${pr.id} commit entry ${j} must be an object, got ${c === null ? 'null' : typeof c}`,
              });
              continue;
            }
            const globalIdx = pr.patch_start + j;
            if (c.index !== globalIdx) {
              violations.push({
                code: 'MANIFEST_PR_COMMIT_COUNT_MISMATCH',
                message: `PR ${pr.id} commit entry ${j} has index=${c.index}, expected ${globalIdx}`,
              });
            }
            const expPatch = patches[globalIdx - 1];
            const expCommit = commits[globalIdx - 1];
            if (expPatch && c.patch !== expPatch.filename) {
              violations.push({
                code: 'MANIFEST_PATCH_NAME_MISMATCH',
                message: `Commit #${globalIdx} patch "${c.patch}" != expected "${expPatch.filename}"`,
              });
            }
            if (expCommit) {
              const isLastCommit = globalIdx === commits.length;
              if (c.sha === 'SELF') {
                if (!(isLastCommit && finalCommitAllowsSelf)) {
                  violations.push({
                    code: 'MANIFEST_INVALID_SELF_SHA',
                    message: `Commit #${globalIdx} illegally uses sha="SELF"`,
                  });
                }
              } else if (c.sha !== expCommit.sha) {
                violations.push({
                  code: 'MANIFEST_COMMIT_SHA_MISMATCH',
                  message: `Commit #${globalIdx} SHA "${c.sha}" != expected "${expCommit.sha}"`,
                });
              }
              if (c.subject !== expCommit.subject) {
                violations.push({
                  code: 'MANIFEST_COMMIT_SUBJECT_MISMATCH',
                  message: `Commit #${globalIdx} subject mismatch`,
                });
              }
            }
          }
        }

        // Cross-check PR in Markdown
        if (
          typeof pr.id !== 'string' || !mdText.includes(pr.id)
          || typeof pr.branch_slug !== 'string' || !mdText.includes(pr.branch_slug)
          || typeof pr.title !== 'string' || !mdText.includes(pr.title)
        ) {
          violations.push({
            code: 'MANIFEST_MD_DRIFT',
            message: `PR_SERIES_MANIFEST.md missing PR ${pr.id} / branch_slug / title`,
          });
        }
        if (Array.isArray(pr.commits)) {
          for (const c of pr.commits) {
            if (!c || typeof c !== 'object') continue;
            if (typeof c.patch === 'string' && c.patch && !mdText.includes(c.patch)) {
              violations.push({
                code: 'MANIFEST_MD_DRIFT',
                message: `PR_SERIES_MANIFEST.md missing patch reference "${c.patch}"`,
              });
            }
            if (typeof c.sha === 'string' && c.sha && c.sha !== 'SELF' && !mdText.includes(c.sha.slice(0, 8))) {
              violations.push({
                code: 'MANIFEST_MD_DRIFT',
                message: `PR_SERIES_MANIFEST.md missing short SHA "${c.sha.slice(0, 8)}"`,
              });
            }
          }
        }
        if (issuesValid) {
          for (const issueNum of [...pr.issues.fixes, ...pr.issues.refs]) {
            if (!mdText.includes(`#${issueNum}`)) {
              violations.push({
                code: 'MANIFEST_MD_DRIFT',
                message: `PR_SERIES_MANIFEST.md missing issue reference #${issueNum}`,
              });
            }
          }
        }

        if (typeof pr.id === 'string') seenPrIds.add(pr.id);
      }

      const lastPr = manifest.prs[manifest.prs.length - 1];
      if (commits.length > 0 && lastPr && typeof lastPr === 'object' && lastPr.patch_end !== commits.length) {
        violations.push({
          code: 'MANIFEST_ORPHAN_COMMITS',
          message: `Last PR ${lastPr.id} ends at patch ${lastPr.patch_end}, leaving commits up to ${commits.length} orphaned`,
        });
      }
    }

    // 3. Markdown general checks
    if (typeof baseSha === 'string' && baseSha.length > 0 && !mdText.includes(baseSha.slice(0, 8))) {
      violations.push({
        code: 'MANIFEST_MD_DRIFT',
        message: `PR_SERIES_MANIFEST.md missing base SHA prefix ${baseSha.slice(0, 8)}`,
      });
    }
    if (!mdText.includes('git am')) {
      violations.push({
        code: 'MANIFEST_MD_DRIFT',
        message: 'PR_SERIES_MANIFEST.md missing git am apply command',
      });
    }

    // 4. Feature #30 / Issue #11967 (`Bedside & Away`) out-of-scope triage check
    if (requireFeature30Triage) {
      const validDispositions = new Set(['out_of_scope', 'external_blocked', 'separate_repo']);
      const triage = Array.isArray(manifest.out_of_scope_triage) ? manifest.out_of_scope_triage : [];
      const found = triage.find((item) => (
        item
        && typeof item === 'object'
        && (item.feature_id === undefined || item.feature_id === 30)
        && Array.isArray(item.issues)
        && item.issues.includes(11967)
        && typeof item.title === 'string'
        && /bedside\s*(&|and)\s*away/i.test(item.title)
        && validDispositions.has(item.disposition)
        && typeof item.reason === 'string'
        && item.reason.trim().length >= 15
      ));
      if (!found) {
        violations.push({
          code: 'MANIFEST_FEATURE30_TRIAGE_MISSING',
          message: 'Manifest out_of_scope_triage missing Feature #30 / #11967 ("Bedside & Away") entry with valid disposition and reason',
        });
      }
      if (!mdText.includes('#11967') || !/bedside\s*(&|and)\s*away/i.test(mdText)) {
        violations.push({
          code: 'MANIFEST_MD_DRIFT',
          message: 'PR_SERIES_MANIFEST.md missing #11967 / Bedside & Away out-of-scope triage documentation',
        });
      }
    }

    return {
      ok: violations.length === 0,
      violations,
      data: {
        manifest,
        prCount: Array.isArray(manifest.prs) ? manifest.prs.length : 0,
        commitCount: commits.length,
      },
    };
  } finally {
    if (tempPatchDir) {
      fs.rmSync(tempPatchDir, { recursive: true, force: true });
    }
  }
}

// ---------------------------------------------------------------------------
// 4. Tri-Mode Google Drive Listing & Parity Verifier (STRICTLY READ-ONLY!)
// ---------------------------------------------------------------------------

function runGdriveReadonly(args) {
  // Hard guardrail: ONLY `gdrive readonly ...` is ever permitted!
  if (args[0] !== 'readonly') {
    throw new Error(`SECURITY GUARD: refusing non-readonly gdrive invocation: ${args.join(' ')}`);
  }
  const stdout = execFileSync('gdrive', args, {
    env: buildToolchainEnv(),
    encoding: 'utf8',
    maxBuffer: 32 * 1024 * 1024,
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  return stdout;
}

/**
 * Fetch patch-folder entries via `live` (strictly `gdrive readonly`), `local-dir`, or `mock-json`.
 */
export function fetchDriveEntries(opts) {
  if (!isPlainObject(opts)) {
    return {
      ok: false,
      violations: [{ code: 'INVALID_OPTIONS', message: 'fetchDriveEntries requires an options object' }],
      data: { folderId: null, entries: [] },
    };
  }
  const {
    mode = 'live',
    driveRootId = DEFAULT_DRIVE_ROOT_ID,
    driveRepoName = 'developing-today-code',
    branchName = null,
    branchFolderId = null,
    driveIdsPath = null,
    drivePath = null,
    localDir = null,
    mockListingPath = null,
  } = opts;

  if (mode === 'local-dir') {
    const dir = localDir ?? drivePath;
    if (!isExistingDirectory(dir)) {
      return {
        ok: false,
        violations: [{ code: 'DRIVE_FOLDER_MISSING', message: `Local Drive mirror dir missing: ${safeDescribe(dir)}` }],
        data: { folderId: null, entries: [] },
      };
    }
    const entries = fs.readdirSync(dir)
      .sort((a, b) => (a < b ? -1 : a > b ? 1 : 0))
      .map((name) => {
        const fullPath = path.join(dir, name);
        let st;
        try {
          st = fs.statSync(fullPath);
        } catch {
          return null;
        }
        if (!st.isFile()) return null;
        return {
          id: name,
          name,
          mimeType: name.endsWith('.patch') ? 'text/x-patch' : 'text/plain',
          size: String(st.size),
          fullPath,
        };
      })
      .filter(Boolean);
    return { ok: true, violations: [], data: { folderId: dir, entries } };
  }

  if (mode === 'mock-json') {
    const jsonFile = mockListingPath ?? drivePath;
    if (typeof jsonFile !== 'string' || !jsonFile.trim() || !fs.existsSync(jsonFile)) {
      return {
        ok: false,
        violations: [{ code: 'DRIVE_MOCK_JSON_MISSING', message: `Mock Drive JSON missing: ${safeDescribe(jsonFile)}` }],
        data: { folderId: null, entries: [] },
      };
    }
    if (!isExistingFile(jsonFile)) {
      return {
        ok: false,
        violations: [{ code: 'DRIVE_MOCK_JSON_INVALID', message: `Mock Drive JSON path is not a regular file: ${jsonFile}` }],
        data: { folderId: null, entries: [] },
      };
    }
    try {
      const parsed = JSON.parse(fs.readFileSync(jsonFile, 'utf8'));
      if (!parsed || typeof parsed !== 'object') {
        return {
          ok: false,
          violations: [{ code: 'DRIVE_MOCK_JSON_INVALID', message: 'Mock Drive JSON root must be an array or object' }],
          data: { folderId: null, entries: [] },
        };
      }
      const entries = Array.isArray(parsed) ? parsed : (Array.isArray(parsed.entries) ? parsed.entries : []);
      return { ok: true, violations: [], data: { folderId: jsonFile, entries } };
    } catch (err) {
      return {
        ok: false,
        violations: [{ code: 'DRIVE_MOCK_JSON_INVALID', message: `Invalid mock Drive JSON: ${err.message}` }],
        data: { folderId: null, entries: [] },
      };
    }
  }

  if (mode !== 'live') {
    return {
      ok: false,
      violations: [{ code: 'DRIVE_INVALID_MODE', message: `Unsupported drive mode: ${safeDescribe(mode)}` }],
      data: { folderId: null, entries: [] },
    };
  }

  // `live` mode — validate required identifiers BEFORE ever invoking `gdrive`!
  const repoNameTrimmed = typeof driveRepoName === 'string' ? driveRepoName.trim() : '';
  if (!repoNameTrimmed) {
    return {
      ok: false,
      violations: [{ code: 'DRIVE_REPO_MISSING', message: 'Live Drive mode requires a non-empty driveRepoName' }],
      data: { folderId: null, entries: [] },
    };
  }
  const hasFolderId = typeof branchFolderId === 'string' && branchFolderId.trim().length > 0;
  const hasBranchName = typeof branchName === 'string' && branchName.trim().length > 0;
  if ((branchFolderId !== null && branchFolderId !== undefined && !hasFolderId) || (!hasFolderId && !hasBranchName)) {
    return {
      ok: false,
      violations: [{ code: 'DRIVE_BRANCH_MISSING', message: 'Live Drive mode requires either a non-empty branchFolderId or a non-empty branchName' }],
      data: { folderId: null, entries: [] },
    };
  }

  // `live` mode — strictly `gdrive readonly`
  try {
    let targetFolderId = hasFolderId ? branchFolderId.trim() : null;
    const branchTrimmed = hasBranchName ? branchName.trim() : '';

    if (!targetFolderId && isExistingFile(driveIdsPath) && branchTrimmed) {
      const idsJson = JSON.parse(fs.readFileSync(driveIdsPath, 'utf8'));
      const repoKey = repoNameTrimmed.replace('developing-today-', 'developing-today/');
      const cachedId = idsJson?.[repoKey]?.branches?.[branchTrimmed] ?? null;
      if (typeof cachedId === 'string' && cachedId.trim()) {
        targetFolderId = cachedId.trim();
      }
    }

    if (!targetFolderId) {
      const rootIdTrimmed = typeof driveRootId === 'string' ? driveRootId.trim() : '';
      if (!rootIdTrimmed) {
        return {
          ok: false,
          violations: [{ code: 'DRIVE_FOLDER_MISSING', message: 'Live Drive mode requires a non-empty driveRootId' }],
          data: { folderId: null, entries: [] },
        };
      }
      const branchSafe = branchTrimmed.replace(/\//g, '-');
      if (!branchSafe) {
        return {
          ok: false,
          violations: [{ code: 'DRIVE_BRANCH_MISSING', message: 'Live Drive mode requires a non-empty branchName' }],
          data: { folderId: null, entries: [] },
        };
      }
      const repoSearchRaw = runGdriveReadonly([
        'readonly', 'search',
        '--parent-id', rootIdTrimmed,
        '--name-exact', repoNameTrimmed,
        '--type', 'folder',
        '--json',
      ]);
      const repoFolders = JSON.parse(repoSearchRaw);
      if (!Array.isArray(repoFolders) || repoFolders.length === 0) {
        return {
          ok: false,
          violations: [{ code: 'DRIVE_FOLDER_MISSING', message: `Drive repo folder "${repoNameTrimmed}" not found under ${rootIdTrimmed}` }],
          data: { folderId: null, entries: [] },
        };
      }
      const repoFolderId = repoFolders[0].id;
      const branchSearchRaw = runGdriveReadonly([
        'readonly', 'search',
        '--parent-id', repoFolderId,
        '--name-exact', branchSafe,
        '--type', 'folder',
        '--json',
      ]);
      const branchFolders = JSON.parse(branchSearchRaw);
      if (!Array.isArray(branchFolders) || branchFolders.length === 0) {
        return {
          ok: false,
          violations: [{ code: 'DRIVE_FOLDER_MISSING', message: `Drive branch folder "${branchSafe}" not found under ${repoNameTrimmed}` }],
          data: { folderId: null, entries: [] },
        };
      }
      targetFolderId = branchFolders[0].id;
    }

    const lsRaw = runGdriveReadonly(['readonly', 'ls', targetFolderId, '--max', '0', '--json']);
    const entries = JSON.parse(lsRaw);
    return {
      ok: true,
      violations: [],
      data: { folderId: targetFolderId, entries: Array.isArray(entries) ? entries : [] },
    };
  } catch (err) {
    return {
      ok: false,
      violations: [{ code: 'DRIVE_CLI_ERROR', message: `gdrive readonly failed: ${safeDescribe(err.stderr || err.message || err).trim()}` }],
      data: { folderId: null, entries: [] },
    };
  }
}

/**
 * Verify 1:1 parity between generated `expectedPatches` and Drive listing entries
 * (`live`, `local-dir`, or `mock-json`). Detects missing patches, stale unpruned
 * patches, duplicate Drive filenames, byte-size drift, missing metadata files,
 * and optional SHA-256 content mismatch.
 */
export function verifyDriveParity(opts) {
  if (!isPlainObject(opts)) {
    return {
      ok: false,
      violations: [{ code: 'INVALID_OPTIONS', message: 'verifyDriveParity requires an options object' }],
      data: {},
    };
  }
  const {
    expectedPatches = [],
    driveEntries = null,
    mode = null,
    driveRootId = DEFAULT_DRIVE_ROOT_ID,
    driveRepoName = 'developing-today-code',
    branchName = null,
    branchFolderId = null,
    driveIdsPath = null,
    drivePath = null,
    localDir = null,
    mockListingPath = null,
    requiredMetaFiles = ['README.md', 'PR_SERIES_MANIFEST.md', 'PR_SERIES_MANIFEST.json'],
    verifySha256 = false,
    downloadViaGdrive = false,
  } = opts;

  if (!Array.isArray(expectedPatches)) {
    return {
      ok: false,
      violations: [{ code: 'INVALID_OPTIONS', message: 'expectedPatches must be an array' }],
      data: {},
    };
  }
  if (driveEntries !== null && driveEntries !== undefined && !Array.isArray(driveEntries)) {
    return {
      ok: false,
      violations: [{ code: 'INVALID_OPTIONS', message: 'driveEntries must be an array or null' }],
      data: {},
    };
  }

  const violations = [];
  let entries = driveEntries;
  let folderId = branchFolderId;

  if (!entries) {
    const fetched = fetchDriveEntries({
      mode: mode || 'live',
      driveRootId,
      driveRepoName,
      branchName,
      branchFolderId,
      driveIdsPath,
      drivePath,
      localDir,
      mockListingPath,
    });
    if (!fetched.ok) {
      return fetched;
    }
    entries = fetched.data.entries;
    folderId = fetched.data.folderId;
  }

  // 1. Check duplicate filenames in Drive folder
  const byName = new Map();
  for (const entry of entries) {
    if (!entry || typeof entry.name !== 'string') continue;
    if (byName.has(entry.name)) {
      violations.push({
        code: 'DRIVE_DUPLICATE_FILENAME',
        message: `Duplicate filename "${entry.name}" in Drive folder`,
        context: { name: entry.name, ids: [byName.get(entry.name).id, entry.id] },
      });
    } else {
      byName.set(entry.name, entry);
    }
  }

  // 2. Partition into *.patch vs metadata
  const drivePatchEntries = new Map();
  for (const [name, entry] of byName.entries()) {
    if (name.endsWith('.patch')) {
      drivePatchEntries.set(name, entry);
    }
  }

  const expectedByName = new Map();
  for (let i = 0; i < expectedPatches.length; i++) {
    const p = expectedPatches[i];
    if (!p || typeof p !== 'object' || typeof p.filename !== 'string' || !p.filename.trim()) {
      violations.push({
        code: 'DRIVE_EXPECTED_PATCH_INVALID',
        message: `expectedPatches[${i}] must be an object with a non-empty string filename`,
        context: { index: i },
      });
      continue;
    }
    expectedByName.set(p.filename, p);
  }
  let tmpDlDir = null;

  try {
    // Missing patches & size/hash parity
    for (const [filename, exp] of expectedByName.entries()) {
      const found = drivePatchEntries.get(filename);
      if (!found) {
        violations.push({
          code: 'DRIVE_MISSING_PATCH',
          message: `Expected patch "${filename}" missing from Drive folder`,
          context: { filename },
        });
        continue;
      }
      const driveSize = toFiniteNumber(found.size);
      const expectedSize = toFiniteNumber(exp.size);
      if (!Number.isFinite(driveSize) || !Number.isFinite(expectedSize) || driveSize !== expectedSize) {
        violations.push({
          code: 'DRIVE_PATCH_SIZE_MISMATCH',
          message: `Patch "${filename}" size mismatch: Drive=${safeDescribe(found.size)} vs local=${safeDescribe(exp.size)}`,
          context: { filename, driveSize, expectedSize },
        });
      }

      if (verifySha256) {
        const expectedSha = typeof exp.sha256 === 'string' && exp.sha256.trim()
          ? exp.sha256.trim().toLowerCase()
          : null;
        if (!expectedSha) {
          violations.push({
            code: 'DRIVE_SHA256_MISSING_EXPECTED',
            message: `SHA-256 verification requested for "${filename}" but expected patch entry omits sha256`,
            context: { filename },
          });
        } else {
          let actualSha = null;
          let shaErr = null;
          if (typeof found.fullPath === 'string' && found.fullPath && isExistingFile(found.fullPath)) {
            try {
              actualSha = sha256File(found.fullPath);
            } catch (err) {
              shaErr = err;
            }
          } else if (typeof found.sha256 === 'string' && found.sha256.trim()) {
            actualSha = found.sha256.trim().toLowerCase();
          } else if (downloadViaGdrive && (typeof found.id === 'string' || typeof found.id === 'number') && String(found.id).trim()) {
            try {
              if (!tmpDlDir) tmpDlDir = fs.mkdtempSync(path.join(os.tmpdir(), 'e2e-drive-dl-'));
              const dlPath = path.join(tmpDlDir, path.basename(filename));
              runGdriveReadonly(['readonly', 'download', String(found.id), '--out', dlPath]);
              actualSha = sha256File(dlPath);
            } catch (err) {
              shaErr = err;
            }
          }

          if (shaErr) {
            violations.push({
              code: 'DRIVE_CLI_ERROR',
              message: `SHA-256 download/read failed for "${filename}": ${safeDescribe(shaErr.stderr || shaErr.message || shaErr).trim()}`,
              context: { filename },
            });
          } else if (actualSha === null) {
            violations.push({
              code: 'DRIVE_SHA256_UNAVAILABLE',
              message: `SHA-256 verification requested for "${filename}" but actual digest could not be obtained (provide local-dir files, entry sha256, or downloadViaGdrive: true)`,
              context: { filename },
            });
          } else if (actualSha !== expectedSha) {
            violations.push({
              code: 'DRIVE_PATCH_SHA256_MISMATCH',
              message: `Patch "${filename}" SHA-256 mismatch: Drive=${actualSha} vs local=${expectedSha}`,
              context: { filename, driveSha256: actualSha, expectedSha256: expectedSha },
            });
          }
        }
      }
    }

    // Stale unpruned patches
    for (const filename of drivePatchEntries.keys()) {
      if (!expectedByName.has(filename)) {
        violations.push({
          code: 'DRIVE_STALE_PATCH',
          message: `Stale/unpruned patch "${filename}" present in Drive folder`,
          context: { filename },
        });
      }
    }

    // Required metadata files
    const metaList = Array.isArray(requiredMetaFiles) ? requiredMetaFiles : [];
    for (const metaFile of metaList) {
      const found = byName.get(metaFile);
      const metaSize = found ? toFiniteNumber(found.size) : Number.NaN;
      if (!found || !(metaSize > 0)) {
        violations.push({
          code: 'DRIVE_MISSING_META_FILE',
          message: `Required metadata file "${safeDescribe(metaFile)}" missing or empty in Drive folder`,
          context: { metaFile },
        });
      }
    }
  } finally {
    if (tmpDlDir) {
      fs.rmSync(tmpDlDir, { recursive: true, force: true });
    }
  }

  return {
    ok: violations.length === 0,
    violations,
    data: {
      folderId,
      expectedPatchCount: expectedPatches.length,
      drivePatchCount: drivePatchEntries.size,
      totalDriveEntries: entries.length,
    },
  };
}

// ---------------------------------------------------------------------------
// 5. 100% Read-Only Alternates-Based `git am` Replay Verifier
// ---------------------------------------------------------------------------

/**
 * Replay `patchPaths` cleanly onto `<baseRef>^{tree}` in an isolated `mktemp -d`
 * repository borrowing `<repoPath>`'s object store READ-ONLY via
 * `.git/objects/info/alternates`. Works on shallow clones, binary patches,
 * symlinks, modes, and 160000 submodule gitlinks (e.g., `developing-today/fleet`)!
 */
export function verifyReadOnlyGitAmReplay(opts) {
  if (!isPlainObject(opts)) {
    return {
      ok: false,
      violations: [{ code: 'INVALID_OPTIONS', message: 'verifyReadOnlyGitAmReplay requires an options object' }],
      data: {},
    };
  }
  const {
    repoPath,
    baseRef = 'main',
    headRef = 'HEAD',
    patchPaths = null,
    expectedTreeSha = null,
  } = opts;
  const violations = [];
  if (!isExistingDirectory(repoPath)) {
    violations.push({ code: 'REPLAY_REPO_INVALID', message: `Git repository not found: ${safeDescribe(repoPath)}` });
    return { ok: false, violations, data: {} };
  }
  if (typeof baseRef !== 'string' || !baseRef.trim()) {
    violations.push({ code: 'GIT_REF_INVALID', message: `Invalid baseRef: ${safeDescribe(baseRef)}` });
    return { ok: false, violations, data: {} };
  }
  if (typeof headRef !== 'string' || !headRef.trim()) {
    violations.push({ code: 'GIT_REF_INVALID', message: `Invalid headRef: ${safeDescribe(headRef)}` });
    return { ok: false, violations, data: {} };
  }

  const tmpReplayDir = fs.mkdtempSync(path.join(os.tmpdir(), 'e2e-git-am-replay-'));
  let tmpPatchDir = null;

  try {
    const gitCommonRes = runGit(repoPath, ['rev-parse', '--path-format=absolute', '--git-common-dir'], {
      allowFailure: true,
    });
    if (!gitCommonRes.ok) {
      violations.push({ code: 'REPLAY_REPO_INVALID', message: `Cannot inspect git-common-dir of ${repoPath}: ${gitCommonRes.stderr.trim()}` });
      return { ok: false, violations, data: {} };
    }
    const gitCommonDir = gitCommonRes.stdout.trim();
    const baseTreeRes = runGit(repoPath, ['rev-parse', `${baseRef}^{tree}`], { allowFailure: true });
    if (!baseTreeRes.ok) {
      violations.push({ code: 'GIT_REF_INVALID', message: `Cannot resolve baseRef tree "${baseRef}": ${baseTreeRes.stderr.trim()}` });
      return { ok: false, violations, data: {} };
    }
    const baseTreeSha = baseTreeRes.stdout.trim();

    let targetTreeSha = expectedTreeSha;
    if (!targetTreeSha) {
      const headTreeRes = runGit(repoPath, ['rev-parse', `${headRef}^{tree}`], { allowFailure: true });
      if (!headTreeRes.ok) {
        violations.push({ code: 'GIT_REF_INVALID', message: `Cannot resolve headRef tree "${headRef}": ${headTreeRes.stderr.trim()}` });
        return { ok: false, violations, data: {} };
      }
      targetTreeSha = headTreeRes.stdout.trim();
    }

    let resolvedPatchPaths = patchPaths;
    if (resolvedPatchPaths === null || resolvedPatchPaths === undefined) {
      tmpPatchDir = fs.mkdtempSync(path.join(os.tmpdir(), 'e2e-replay-patches-'));
      const gen = generateFormatPatches(repoPath, { baseRef, headRef, outDir: tmpPatchDir });
      if (!gen.ok) {
        return { ok: false, violations: gen.violations, data: {} };
      }
      resolvedPatchPaths = gen.patches.map((p) => p.fullPath);
    } else if (!Array.isArray(resolvedPatchPaths)) {
      violations.push({ code: 'REPLAY_PATCH_PATH_INVALID', message: 'patchPaths must be an array of patch file paths or null' });
      return { ok: false, violations, data: {} };
    } else {
      for (let i = 0; i < resolvedPatchPaths.length; i++) {
        const p = resolvedPatchPaths[i];
        if (typeof p !== 'string' || p.trim().length === 0) {
          violations.push({
            code: 'REPLAY_PATCH_PATH_INVALID',
            message: `patchPaths[${i}] must be a non-empty string path, got ${p === null ? 'null' : typeof p}`,
            context: { index: i },
          });
        } else if (!isExistingFile(p)) {
          violations.push({
            code: 'REPLAY_PATCH_PATH_INVALID',
            message: `patchPaths[${i}] is not an existing regular file: ${p}`,
            context: { index: i, path: p },
          });
        }
      }
      if (violations.length > 0) {
        return { ok: false, violations, data: {} };
      }
    }

    if (resolvedPatchPaths.length === 0) {
      violations.push({ code: 'REPLAY_NO_PATCHES', message: 'No patch files supplied for git am replay' });
      return { ok: false, violations, data: {} };
    }

    // 1. Initialize isolated temp repo borrowing source objects READ-ONLY via alternates
    runGit(tmpReplayDir, ['init', '-q']);
    const alternatesPath = path.join(tmpReplayDir, '.git', 'objects', 'info', 'alternates');
    fs.mkdirSync(path.dirname(alternatesPath), { recursive: true });
    fs.writeFileSync(alternatesPath, `${path.join(gitCommonDir, 'objects')}\n`, 'utf8');

    const replayEnv = {
      GIT_AUTHOR_NAME: 'E2E Replay Oracle',
      GIT_AUTHOR_EMAIL: 'e2e-replay@local.invalid',
      GIT_COMMITTER_NAME: 'E2E Replay Oracle',
      GIT_COMMITTER_EMAIL: 'e2e-replay@local.invalid',
    };

    // 2. Create synthetic root commit at exact baseRef^{tree} (works cleanly on shallow clones!)
    const rootSha = runGit(
      tmpReplayDir,
      ['-c', 'commit.gpgsign=false', 'commit-tree', baseTreeSha, '-m', 'replay-base'],
      { env: replayEnv },
    ).stdout.trim();
    runGit(tmpReplayDir, ['update-ref', 'refs/heads/replay-base', rootSha]);
    runGit(tmpReplayDir, ['checkout', '-q', '-f', 'replay-base']);

    // 3. Apply every numbered patch strictly cleanly (NO --3way!)
    const amRes = runGit(
      tmpReplayDir,
      [
        '-c', 'user.name=E2E Replay Oracle',
        '-c', 'user.email=e2e-replay@local.invalid',
        '-c', 'commit.gpgsign=false',
        'am', '--whitespace=nowarn',
        ...resolvedPatchPaths.map((p) => path.resolve(p)),
      ],
      { env: replayEnv, allowFailure: true },
    );

    if (!amRes.ok) {
      violations.push({
        code: 'REPLAY_AM_FAILED',
        message: `git am failed cleanly replaying patches: ${(amRes.stderr || amRes.stdout).trim()}`,
        context: { patchCount: resolvedPatchPaths.length },
      });
      return {
        ok: false,
        violations,
        data: {
          appliedCount: 0,
          replayedTreeSha: null,
          targetTreeSha,
          treeMatches: false,
        },
      };
    }

    // 4. Verify exact commit count & cryptographic tree equality
    const appliedCount = Number(
      runGit(tmpReplayDir, ['rev-list', '--count', `${rootSha}..HEAD`]).stdout.trim(),
    );
    const replayedTreeSha = runGit(tmpReplayDir, ['rev-parse', 'HEAD^{tree}']).stdout.trim();
    const treeMatches = replayedTreeSha === targetTreeSha;

    if (appliedCount !== resolvedPatchPaths.length) {
      violations.push({
        code: 'REPLAY_COUNT_MISMATCH',
        message: `Replayed ${appliedCount} commits, expected ${resolvedPatchPaths.length}`,
        context: { appliedCount, expected: resolvedPatchPaths.length },
      });
    }
    if (!treeMatches) {
      violations.push({
        code: 'REPLAY_TREE_MISMATCH',
        message: `Replayed HEAD^{tree} (${replayedTreeSha}) !== target ${headRef}^{tree} (${targetTreeSha})`,
        context: { replayedTreeSha, targetTreeSha },
      });
    }

    return {
      ok: violations.length === 0,
      violations,
      data: {
        appliedCount,
        baseTreeSha,
        replayedTreeSha,
        targetTreeSha,
        treeMatches,
      },
    };
  } finally {
    fs.rmSync(tmpReplayDir, { recursive: true, force: true });
    if (tmpPatchDir) {
      fs.rmSync(tmpPatchDir, { recursive: true, force: true });
    }
  }
}

export const verifyGitAmReplay = verifyReadOnlyGitAmReplay;
