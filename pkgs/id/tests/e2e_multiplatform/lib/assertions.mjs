import assertStrict from 'node:assert/strict';
import fs from 'node:fs';

/**
 * Structured error for standard E2E assertion failures.
 */
export class E2EAssertionError extends Error {
  constructor(message, { code = 'ASSERTION_FAILED', expected, actual, details } = {}) {
    super(message);
    this.name = 'E2EAssertionError';
    this.code = code;
    this.expected = expected;
    this.actual = actual;
    this.details = details ?? null;
  }
}

/**
 * Structured error thrown whenever a required target artifact, crate, binary,
 * route, or server endpoint is missing. Missing artifacts MUST fail tests
 * cleanly with MISSING_ARTIFACT rather than silently skipping or fake-passing.
 */
export class MissingArtifactError extends E2EAssertionError {
  constructor(artifact, pathOrHint = null, details = null) {
    const suffix = pathOrHint ? ` (${pathOrHint})` : '';
    super(`Missing required target artifact: ${artifact}${suffix}`, {
      code: 'MISSING_ARTIFACT',
      details: { artifact, path: pathOrHint, ...(details ?? {}) },
    });
    this.name = 'MissingArtifactError';
    this.artifact = artifact;
    this.artifactPath = pathOrHint;
  }
}

/**
 * Structured error for per-test or per-probe timeout expiration.
 */
export class TimeoutError extends E2EAssertionError {
  constructor(operation, timeoutMs, details = null) {
    super(`Operation timed out after ${timeoutMs}ms: ${operation}`, {
      code: 'TIMEOUT',
      details: { operation, timeoutMs, ...(details ?? {}) },
    });
    this.name = 'TimeoutError';
    this.timeoutMs = timeoutMs;
    this.operation = operation;
  }
}

/**
 * Structured error for protocol/pipeline verification violations.
 */
export class ProtocolViolationError extends E2EAssertionError {
  constructor(message, violations = [], details = null) {
    const summary = violations.length > 0
      ? ` [${violations.map((v) => v.code).join(', ')}]`
      : '';
    super(`${message}${summary}`, {
      code: 'PROTOCOL_VIOLATION',
      details: { violations, ...(details ?? {}) },
    });
    this.name = 'ProtocolViolationError';
    this.violations = violations;
  }
}

export function fail(message, opts = {}) {
  throw new E2EAssertionError(message, opts);
}

export function missingArtifact(artifact, pathOrHint = null, details = null) {
  throw new MissingArtifactError(artifact, pathOrHint, details);
}

export function assert(condition, message = 'Assertion failed', details = null) {
  if (!condition) {
    throw new E2EAssertionError(message, { actual: condition, expected: true, details });
  }
}

function safeFormat(value) {
  if (typeof value === 'bigint') return `${value}n`;
  if (typeof value === 'symbol') return String(value);
  if (value === undefined) return 'undefined';
  try {
    const seen = new WeakSet();
    return JSON.stringify(value, (_k, v) => {
      if (typeof v === 'bigint') return `${v}n`;
      if (v && typeof v === 'object') {
        if (seen.has(v)) return '[Circular]';
        seen.add(v);
      }
      return v;
    });
  } catch {
    return String(value);
  }
}

export function assertEqual(actual, expected, message) {
  if (!Object.is(actual, expected)) {
    const msg = message
      ? `${message}: expected ${safeFormat(expected)}, got ${safeFormat(actual)}`
      : `Expected ${safeFormat(expected)}, got ${safeFormat(actual)}`;
    throw new E2EAssertionError(msg, { actual, expected });
  }
}

export function assertNotEqual(actual, unexpected, message) {
  if (Object.is(actual, unexpected)) {
    const msg = message
      ? `${message}: expected value different from ${safeFormat(unexpected)}`
      : `Expected value not equal to ${safeFormat(unexpected)}`;
    throw new E2EAssertionError(msg, { actual, expected: `not ${safeFormat(unexpected)}` });
  }
}

export function assertDeepEqual(actual, expected, message) {
  try {
    assertStrict.deepStrictEqual(actual, expected);
  } catch (err) {
    const msg = message ? `${message}: ${err.message}` : err.message;
    throw new E2EAssertionError(msg, { actual, expected });
  }
}

export function assertMatch(str, regex, message) {
  if (typeof str !== 'string' || !regex.test(str)) {
    const preview = typeof str === 'string' ? str.slice(0, 240) : String(str);
    const msg = message
      ? `${message}: expected ${safeFormat(preview)} to match ${regex}`
      : `Expected ${safeFormat(preview)} to match ${regex}`;
    throw new E2EAssertionError(msg, { actual: preview, expected: String(regex) });
  }
}

export function assertNotMatch(str, regex, message) {
  if (typeof str !== 'string') {
    const msg = message
      ? `${message}: expected string to test against ${regex}, got ${typeof str}`
      : `Expected string to test against ${regex}, got ${typeof str}`;
    throw new E2EAssertionError(msg, { actual: str, expected: `string not matching ${regex}` });
  }
  if (regex.test(str)) {
    const preview = str.slice(0, 240);
    const msg = message
      ? `${message}: expected ${safeFormat(preview)} NOT to match ${regex}`
      : `Expected ${safeFormat(preview)} NOT to match ${regex}`;
    throw new E2EAssertionError(msg, { actual: preview, expected: `not ${regex}` });
  }
}

export function assertIncludes(haystack, needle, message) {
  const ok = typeof haystack === 'string' || Array.isArray(haystack)
    ? haystack.includes(needle)
    : false;
  if (!ok) {
    const msg = message
      ? `${message}: missing ${JSON.stringify(needle)}`
      : `Expected collection/string to include ${JSON.stringify(needle)}`;
    throw new E2EAssertionError(msg, { actual: haystack, expected: needle });
  }
}

export function assertNotIncludes(haystack, needle, message) {
  const found = typeof haystack === 'string' || Array.isArray(haystack)
    ? haystack.includes(needle)
    : false;
  if (found) {
    const msg = message
      ? `${message}: unexpectedly included ${JSON.stringify(needle)}`
      : `Expected collection/string NOT to include ${JSON.stringify(needle)}`;
    throw new E2EAssertionError(msg, { actual: haystack, expected: `not containing ${JSON.stringify(needle)}` });
  }
}

export function assertThrows(fn, matcher = null, message = 'Expected function to throw') {
  let thrown = null;
  let didThrow = false;
  try {
    fn();
  } catch (err) {
    didThrow = true;
    thrown = err;
  }
  if (!didThrow) {
    throw new E2EAssertionError(message);
  }
  validateThrownError(thrown, matcher, message);
  return thrown;
}

export async function assertRejects(fn, matcher = null, message = 'Expected promise/function to reject') {
  let thrown = null;
  let didThrow = false;
  try {
    await (typeof fn === 'function' ? fn() : fn);
  } catch (err) {
    didThrow = true;
    thrown = err;
  }
  if (!didThrow) {
    throw new E2EAssertionError(message);
  }
  validateThrownError(thrown, matcher, message);
  return thrown;
}

function validateThrownError(err, matcher, message) {
  if (!matcher) return;
  if (typeof matcher === 'function' && (matcher === Error || matcher.prototype instanceof Error)) {
    const matchesError = err instanceof matcher
      || (matcher === Error && typeof Error.isError === 'function' && Error.isError(err));
    if (!matchesError) {
      throw new E2EAssertionError(
        `${message}: expected ${matcher.name}, got ${err?.name ?? typeof err}: ${err?.message ?? err}`,
      );
    }
    return;
  }
  if (matcher instanceof RegExp) {
    if (!matcher.test(String(err?.message ?? err))) {
      throw new E2EAssertionError(
        `${message}: error ${JSON.stringify(err?.message ?? String(err))} did not match ${matcher}`,
      );
    }
    return;
  }
  if (typeof matcher === 'string') {
    if (err?.code !== matcher && !String(err?.message ?? '').includes(matcher)) {
      throw new E2EAssertionError(
        `${message}: expected code/substring ${JSON.stringify(matcher)}, got code=${JSON.stringify(err?.code)} message=${JSON.stringify(err?.message)}`,
      );
    }
    return;
  }
  if (typeof matcher === 'function') {
    if (!matcher(err)) {
      throw new E2EAssertionError(
        `${message}: error predicate failed for ${err?.message ?? String(err)}`,
      );
    }
  }
}

export function assertFileExists(filePath, label = null) {
  if (!filePath || !fs.existsSync(filePath)) {
    throw new MissingArtifactError(label ?? 'file', filePath);
  }
  const st = fs.statSync(filePath);
  if (!st.isFile()) {
    throw new MissingArtifactError(label ?? 'regular file', filePath, { isDirectory: st.isDirectory() });
  }
  return filePath;
}

export function assertDirExists(dirPath, label = null) {
  if (!dirPath || !fs.existsSync(dirPath)) {
    throw new MissingArtifactError(label ?? 'directory', dirPath);
  }
  const st = fs.statSync(dirPath);
  if (!st.isDirectory()) {
    throw new MissingArtifactError(label ?? 'directory', dirPath, { isFile: st.isFile() });
  }
  return dirPath;
}

/**
 * Scan raw bytes (Buffer/Uint8Array/string) for ANSI ESC (0x1B) or 8-bit C1 CSI
 * (either UTF-8 encoded U+009B `0xC2 0x9B` or standalone non-UTF-8 byte `0x9B`).
 *
 * Strictly UTF-8 aware per RFC 3629: continuation bytes `0x80..0xBF` belonging to
 * valid multi-byte UTF-8 sequences (e.g. `♛` = E2 99 9B, `┛` = E2 94 9B, `ś` = C5 9B,
 * `Л` = D0 9B, `🐛` = F0 9F 90 9B) are NEVER falsely flagged.
 */
export function scanEscBytes(bufOrStr) {
  const buf = Buffer.isBuffer(bufOrStr)
    ? bufOrStr
    : bufOrStr instanceof Uint8Array
      ? Buffer.from(bufOrStr.buffer, bufOrStr.byteOffset, bufOrStr.byteLength)
      : Buffer.from(String(bufOrStr ?? ''), 'utf8');

  const offsets = [];
  const samples = [];
  const recordHit = (offset, byteLabel, kind) => {
    offsets.push(offset);
    if (samples.length < 8) {
      const start = Math.max(0, offset - 4);
      const end = Math.min(buf.length, offset + 16);
      const slice = buf.subarray(start, end);
      samples.push({
        offset,
        byte: byteLabel,
        kind,
        hex: slice.toString('hex'),
        preview: JSON.stringify(slice.toString('utf8')),
      });
    }
  };

  let i = 0;
  while (i < buf.length) {
    const b = buf[i];

    // 1-byte ASCII (0x00..0x7F)
    if (b < 0x80) {
      if (b === 0x1b) {
        recordHit(i, '0x1B', 'ESC');
      }
      i += 1;
      continue;
    }

    // Valid 2-byte UTF-8 sequence (U+0080..U+07FF): lead 0xC2..0xDF, cont 0x80..0xBF
    if (b >= 0xc2 && b <= 0xdf) {
      if (i + 1 < buf.length && (buf[i + 1] & 0xc0) === 0x80) {
        // U+009B (8-bit C1 CSI) is encoded in UTF-8 as 0xC2 0x9B
        if (b === 0xc2 && buf[i + 1] === 0x9b) {
          recordHit(i, 'U+009B (0xC2 0x9B)', 'C1_CSI_UTF8');
        }
        i += 2;
        continue;
      }
      i += 1;
      continue;
    }

    // Valid 3-byte UTF-8 sequence (U+0800..U+FFFF): lead 0xE0..0xEF
    if (b >= 0xe0 && b <= 0xef) {
      if (i + 2 < buf.length) {
        const b1 = buf[i + 1];
        const b2 = buf[i + 2];
        const b1Valid = b === 0xe0
          ? (b1 >= 0xa0 && b1 <= 0xbf)
          : b === 0xed
            ? (b1 >= 0x80 && b1 <= 0x9f)
            : (b1 >= 0x80 && b1 <= 0xbf);
        const b2Valid = b2 >= 0x80 && b2 <= 0xbf;
        if (b1Valid && b2Valid) {
          i += 3;
          continue;
        }
      }
      i += 1;
      continue;
    }

    // Valid 4-byte UTF-8 sequence (U+10000..U+10FFFF): lead 0xF0..0xF4
    if (b >= 0xf0 && b <= 0xf4) {
      if (i + 3 < buf.length) {
        const b1 = buf[i + 1];
        const b2 = buf[i + 2];
        const b3 = buf[i + 3];
        const b1Valid = b === 0xf0
          ? (b1 >= 0x90 && b1 <= 0xbf)
          : b === 0xf4
            ? (b1 >= 0x80 && b1 <= 0x8f)
            : (b1 >= 0x80 && b1 <= 0xbf);
        const b2Valid = b2 >= 0x80 && b2 <= 0xbf;
        const b3Valid = b3 >= 0x80 && b3 <= 0xbf;
        if (b1Valid && b2Valid && b3Valid) {
          i += 4;
          continue;
        }
      }
      i += 1;
      continue;
    }

    // Standalone/invalid byte (0x80..0xBF, 0xC0..0xC1, 0xF5..0xFF)
    if (b === 0x9b) {
      recordHit(i, '0x9B', 'C1_CSI_RAW');
    }
    i += 1;
  }

  return {
    clean: offsets.length === 0,
    escapeCount: offsets.length,
    offsets,
    samples,
    byteLength: buf.length,
  };
}

/**
 * Assert zero ANSI ESC (0x1B) or 8-bit CSI (0x9B) bytes exist in raw output.
 */
export function assertZeroEscBytes(bufOrStr, label = 'output') {
  const scan = scanEscBytes(bufOrStr);
  if (!scan.clean) {
    const first = scan.samples[0];
    throw new E2EAssertionError(
      `${label} contains ${scan.escapeCount} forbidden ESC/CSI byte(s); first at offset ${first.offset} (${first.byte}, hex=${first.hex}, preview=${first.preview})`,
      { code: 'ANSI_ESC_FORBIDDEN', details: scan },
    );
  }
  return scan;
}

export function assertNoViolations(probeResult, label = 'probe') {
  if (!probeResult || !probeResult.ok || (Array.isArray(probeResult.violations) && probeResult.violations.length > 0)) {
    const violations = probeResult?.violations ?? [];
    throw new ProtocolViolationError(
      `${label} failed with ${violations.length} violation(s)`,
      violations,
      { data: probeResult?.data ?? null },
    );
  }
  return probeResult;
}

export function assertHasViolation(probeResult, expectedCode, label = 'negative probe') {
  const violations = probeResult?.violations ?? [];
  const found = violations.some((v) => v.code === expectedCode);
  if (probeResult?.ok || !found) {
    throw new E2EAssertionError(
      `${label}: expected failure containing violation code ${JSON.stringify(expectedCode)}, got ok=${probeResult?.ok} codes=${JSON.stringify(violations.map((v) => v.code))}`,
      { code: 'EXPECTED_VIOLATION_MISSING', expected: expectedCode, actual: violations },
    );
  }
  return probeResult;
}

export const assertions = Object.freeze({
  E2EAssertionError,
  MissingArtifactError,
  TimeoutError,
  ProtocolViolationError,
  fail,
  missingArtifact,
  assert,
  assertEqual,
  assertNotEqual,
  assertDeepEqual,
  assertMatch,
  assertNotMatch,
  assertIncludes,
  assertNotIncludes,
  assertThrows,
  assertRejects,
  assertFileExists,
  assertDirExists,
  scanEscBytes,
  assertZeroEscBytes,
  assertNoViolations,
  assertHasViolation,
});
