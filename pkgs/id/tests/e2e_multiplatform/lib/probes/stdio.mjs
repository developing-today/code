import { spawn } from 'node:child_process';
import { StringDecoder } from 'node:string_decoder';
import {
  E2EAssertionError,
  MissingArtifactError,
  assertZeroEscBytes as assertZeroEscBytesCore,
  scanEscBytes,
} from '../assertions.mjs';
import { buildToolchainEnv } from '../targets.mjs';

/**
 * Scan raw bytes (Buffer/Uint8Array/string) for ANSI ESC (0x1B), 8-bit CSI (U+009B / lone 0x9B),
 * and unexpected C0 control bytes (anything < 0x20 except \t 0x09, \n 0x0A, \r 0x0D).
 */
export function scanAnsiEscapes(bufOrStr) {
  const buf = Buffer.isBuffer(bufOrStr)
    ? bufOrStr
    : bufOrStr instanceof Uint8Array
      ? Buffer.from(bufOrStr.buffer, bufOrStr.byteOffset, bufOrStr.byteLength)
      : Buffer.from(String(bufOrStr ?? ''), 'utf8');

  const esc = scanEscBytes(buf);
  const controlBytes = [];
  const classified = [];

  for (let i = 0; i < buf.length; i++) {
    const b = buf[i];
    if (b < 0x20 && b !== 0x09 && b !== 0x0a && b !== 0x0d && b !== 0x1b) {
      controlBytes.push({ offset: i, byte: b });
    }
  }

  for (const sample of esc.samples) {
    if (classified.length >= 16) break;
    if (sample.kind === 'ESC') {
      const next = buf[sample.offset + 1];
      let seqKind = 'BARE_ESC';
      if (next === 0x5b) seqKind = 'CSI';
      else if (next === 0x5d) seqKind = 'OSC';
      else if (next === 0x4f) seqKind = 'SS3';
      classified.push({ offset: sample.offset, kind: seqKind });
    } else {
      classified.push({ offset: sample.offset, kind: 'C1_CSI' });
    }
  }

  return {
    clean: esc.clean,
    escapeCount: esc.escapeCount,
    offsets: esc.offsets,
    escByteOffsets: esc.offsets,
    samples: esc.samples,
    classified,
    controlBytes,
    byteLength: buf.length,
  };
}

export function assertZeroEscBytes(bufOrStr, label = 'stdio output') {
  return assertZeroEscBytesCore(bufOrStr, label);
}

/**
 * Run a line-oriented stdio session, capturing raw stdout/stderr bytes and
 * scanning every stdout byte for forbidden ANSI ESC (0x1B) / C1 CSI (0x9B) sequences.
 *
 * Supports both batch input (`lines` / `inputLines`) and interactive request/response
 * `steps: [{ send?: string, expectLine?: RegExp | string, timeoutMs?: number }]`.
 */
export async function runStdioSession({
  command,
  args = [],
  cwd,
  env = {},
  lines = null,
  inputLines = null,
  steps = null,
  timeoutMs = 10000,
} = {}) {
  if (!command) {
    throw new MissingArtifactError('stdio command', String(command));
  }

  const startedAt = Date.now();
  const batchLines = lines ?? inputLines ?? [];

  return new Promise((resolve, reject) => {
    let child;
    try {
      child = spawn(command, args, {
        cwd,
        env: buildToolchainEnv(env),
        stdio: ['pipe', 'pipe', 'pipe'],
        detached: true,
      });
    } catch (err) {
      if (err.code === 'ENOENT') {
        reject(new MissingArtifactError(`stdio executable "${command}"`, command));
        return;
      }
      reject(err);
      return;
    }

    // Prevent uncaught EPIPE crashes when child exits before stdin writes complete
    child.stdin.on('error', () => {});

    const killGroup = (sig) => {
      try {
        if (child.pid) process.kill(-child.pid, sig);
      } catch {
        try { child.kill(sig); } catch { /* ignore */ }
      }
    };

    const stdoutChunks = [];
    const stderrChunks = [];
    let timedOut = false;
    let settled = false;
    const stdoutDecoder = new StringDecoder('utf8');
    let lineRemainder = '';
    const pendingLines = [];
    const lineWaiters = [];

    const deliverLine = (line) => {
      for (let i = 0; i < lineWaiters.length; i++) {
        const w = lineWaiters[i];
        if (w.matcher(line)) {
          lineWaiters.splice(i, 1);
          clearTimeout(w.timer);
          w.resolve(line);
          return;
        }
      }
      if (pendingLines.length < 2000) {
        pendingLines.push(line);
      }
    };

    const waitForLine = (pattern, stepTimeoutMs) => {
      const matcher = pattern instanceof RegExp
        ? (l) => pattern.test(l)
        : (l) => l.includes(String(pattern));

      const bufferedIdx = pendingLines.findIndex(matcher);
      if (bufferedIdx >= 0) {
        const matched = pendingLines[bufferedIdx];
        pendingLines.splice(0, bufferedIdx + 1);
        return Promise.resolve(matched);
      }

      return new Promise((res, rej) => {
        const timer = setTimeout(() => {
          const idx = lineWaiters.findIndex((w) => w.resolve === res);
          if (idx >= 0) lineWaiters.splice(idx, 1);
          rej(new E2EAssertionError(`Timed out waiting for stdio line matching ${pattern}`, { code: 'TIMEOUT' }));
        }, stepTimeoutMs ?? timeoutMs);
        lineWaiters.push({ matcher, resolve: res, reject: rej, timer });
      });
    };

    child.stdout.on('data', (chunk) => {
      const buf = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk);
      stdoutChunks.push(buf);
      lineRemainder += stdoutDecoder.write(buf);
      const parts = lineRemainder.split('\n');
      lineRemainder = parts.pop() ?? '';
      for (const l of parts) {
        deliverLine(l.replace(/\r$/, ''));
      }
    });

    child.stdout.on('end', () => {
      lineRemainder += stdoutDecoder.end();
      if (lineRemainder.length > 0) {
        deliverLine(lineRemainder.replace(/\r$/, ''));
        lineRemainder = '';
      }
    });

    child.stderr.on('data', (chunk) => {
      stderrChunks.push(Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk));
    });

    let killTimer = null;
    const mainTimer = setTimeout(() => {
      timedOut = true;
      killGroup('SIGTERM');
      killTimer = setTimeout(() => {
        killGroup('SIGKILL');
      }, 500);
    }, timeoutMs);

    const cleanup = () => {
      clearTimeout(mainTimer);
      if (killTimer) clearTimeout(killTimer);
      while (lineWaiters.length > 0) {
        const w = lineWaiters.shift();
        clearTimeout(w.timer);
        w.reject(new E2EAssertionError('Process exited before expected line was received', { code: 'PROCESS_EXITED' }));
      }
    };

    child.on('error', (err) => {
      if (settled) return;
      settled = true;
      cleanup();
      if (err.code === 'ENOENT') {
        reject(new MissingArtifactError(`stdio executable "${command}"`, command));
      } else {
        reject(err);
      }
    });

    const safeWriteLine = (line) => {
      if (child.stdin.destroyed || child.stdin.writableEnded) return false;
      try {
        child.stdin.write(`${line}\n`);
        return true;
      } catch {
        return false;
      }
    };

    const stepResults = [];
    const driveInput = async () => {
      try {
        if (Array.isArray(steps) && steps.length > 0) {
          for (const step of steps) {
            if (step.send !== undefined && step.send !== null) {
              safeWriteLine(step.send);
            }
            if (step.expectLine !== undefined && step.expectLine !== null) {
              const matched = await waitForLine(step.expectLine, step.timeoutMs ?? timeoutMs);
              stepResults.push({ send: step.send ?? null, matchedLine: matched });
            }
          }
        } else {
          for (const line of batchLines) {
            if (!safeWriteLine(line)) break;
          }
        }
      } finally {
        if (!child.stdin.destroyed && !child.stdin.writableEnded) {
          try { child.stdin.end(); } catch { /* ignore */ }
        }
      }
    };

    const drivePromise = driveInput().catch((err) => ({ driveError: err }));

    child.on('close', async (exitCode, signal) => {
      if (settled) return;
      settled = true;
      cleanup();
      const driveOutcome = await drivePromise;
      const stdoutBytes = Buffer.concat(stdoutChunks);
      const stderrBytes = Buffer.concat(stderrChunks);
      const stdout = stdoutBytes.toString('utf8');
      const stderr = stderrBytes.toString('utf8');
      const rawLines = stdout.length === 0 ? [] : stdout.split('\n');
      if (rawLines.length > 0 && rawLines[rawLines.length - 1] === '') {
        rawLines.pop();
      }
      const ansiScan = scanAnsiEscapes(stdoutBytes);

      resolve({
        exitCode,
        signal,
        timedOut,
        durationMs: Date.now() - startedAt,
        stdoutBytes,
        stderrBytes,
        stdoutRaw: stdoutBytes,
        stderrRaw: stderrBytes,
        stdout,
        stderr,
        stdoutText: stdout,
        stderrText: stderr,
        lines: rawLines,
        escByteOffsets: ansiScan.escByteOffsets,
        ansiScan,
        hasZeroEscapes: ansiScan.clean,
        endsWithNewline: stdoutBytes.length === 0 || stdoutBytes[stdoutBytes.length - 1] === 0x0a,
        stepResults,
        driveError: driveOutcome?.driveError ?? null,
      });
    });
  });
}

export async function runLineStdioSession(cmd, args = [], opts = {}) {
  return runStdioSession({ command: cmd, args, ...opts });
}

/**
 * Assert strict line-oriented protocol hygiene (zero ESC bytes, clean exit,
 * bounded line lengths, minimum expected output lines).
 */
export function assertCleanLineProtocol(result, {
  expectExitCode = 0,
  minLines = 1,
  maxLineBytes = 65536,
  label = 'stdio session',
} = {}) {
  if (result.timedOut) {
    throw new E2EAssertionError(`${label} timed out after ${result.durationMs}ms`, { code: 'TIMEOUT' });
  }
  if (result.driveError) {
    throw result.driveError;
  }
  if (expectExitCode !== null && result.exitCode !== expectExitCode) {
    throw new E2EAssertionError(
      `${label} exited with code ${result.exitCode} (expected ${expectExitCode}); stderr=${JSON.stringify(result.stderr.slice(0, 400))}`,
      { code: 'NONZERO_EXIT', expected: expectExitCode, actual: result.exitCode },
    );
  }
  assertZeroEscBytes(result.stdoutBytes, `${label} stdout`);
  if (result.lines.length < minLines) {
    throw new E2EAssertionError(
      `${label} produced ${result.lines.length} line(s), expected at least ${minLines}`,
      { code: 'INSUFFICIENT_OUTPUT', expected: minLines, actual: result.lines.length },
    );
  }
  for (let i = 0; i < result.lines.length; i++) {
    const byteLen = Buffer.byteLength(result.lines[i], 'utf8');
    if (byteLen > maxLineBytes) {
      throw new E2EAssertionError(
        `${label} line ${i + 1} is ${byteLen} bytes (max ${maxLineBytes})`,
        { code: 'LINE_TOO_LONG', expected: maxLineBytes, actual: byteLen },
      );
    }
  }
  return result;
}
