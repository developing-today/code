import { execFile, spawn } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';
import {
  assertZeroEscBytes as assertZeroEscBytesCore,
  scanEscBytes,
} from '../assertions.mjs';
import { buildToolchainEnv } from '../targets.mjs';

const execFileAsync = promisify(execFile);

export function assertZeroEscBytes(bufOrStr, label = 'SSH output') {
  return assertZeroEscBytesCore(bufOrStr, label);
}

/**
 * Raw TCP probe verifying RFC 4253 §4.2 `SSH-2.0-<software>` banner exchange
 * and optional binary `SSH_MSG_KEXINIT` (message code 20) packet arrival.
 */
export async function probeSshBanner({
  host = '127.0.0.1',
  port,
  sendClientBanner = true,
  timeoutMs = 3000,
} = {}) {
  if (!port) {
    return { ok: false, error: 'missing_port', banner: null, kexInitSeen: false };
  }

  return new Promise((resolve) => {
    let settled = false;
    let rawBuf = Buffer.alloc(0);
    let bannerLine = null;
    let softwareVersion = null;
    let bannerSent = false;
    let kexInitSeen = false;

    const socket = net.createConnection({ host, port });
    socket.setTimeout(timeoutMs);

    let hardTimer = null;
    let kexTimer = null;

    const finish = (res) => {
      if (settled) return;
      settled = true;
      if (hardTimer !== null) {
        clearTimeout(hardTimer);
        hardTimer = null;
      }
      if (kexTimer !== null) {
        clearTimeout(kexTimer);
        kexTimer = null;
      }
      socket.destroy();
      resolve(res);
    };

    hardTimer = setTimeout(() => {
      finish({
        ok: Boolean(bannerLine),
        error: bannerLine ? null : 'timeout',
        banner: bannerLine,
        protocolVersion: bannerLine ? '2.0' : null,
        softwareVersion,
        kexInitSeen,
      });
    }, timeoutMs);

    const evaluateAfterBanner = (afterBannerBuf) => {
      // RFC 4253 §6 binary packet: uint32 packet_length, byte padding_length, byte payload[0]
      if (afterBannerBuf.length >= 6) {
        const packetLen = afterBannerBuf.readUInt32BE(0);
        const paddingLen = afterBannerBuf[4];
        const msgCode = afterBannerBuf[5];
        const payloadLen = packetLen - paddingLen - 1;
        const validFrame = packetLen >= 12
          && packetLen <= 65536
          && paddingLen >= 4
          && payloadLen >= 1;
        if (!validFrame) {
          finish({
            ok: false,
            error: 'invalid_kexinit_packet',
            banner: bannerLine,
            protocolVersion: '2.0',
            softwareVersion,
            kexInitSeen: false,
          });
          return;
        }
        if (msgCode === 20) {
          kexInitSeen = true;
          finish({
            ok: true,
            banner: bannerLine,
            protocolVersion: '2.0',
            softwareVersion,
            kexInitSeen: true,
            error: null,
          });
        }
      }
    };

    socket.on('data', (chunk) => {
      rawBuf = Buffer.concat([rawBuf, chunk]);
      if (bannerLine === null) {
        const nlIdx = rawBuf.indexOf(0x0a);
        if (nlIdx === -1) {
          if (rawBuf.length > 512) {
            finish({ ok: false, error: 'banner_too_long', banner: rawBuf.toString('utf8'), kexInitSeen: false });
          }
          return;
        }
        const lineBuf = rawBuf.subarray(0, nlIdx + 1);
        const line = lineBuf.toString('utf8');
        const bannerEsc = scanEscBytes(lineBuf);
        if (!bannerEsc.clean) {
          finish({ ok: false, error: 'banner_contains_escape', banner: line.trim(), kexInitSeen: false });
          return;
        }
        const m = /^SSH-2\.0-([!-~]+)(?:\s[^\r\n]*)?\r?\n$/.exec(line);
        if (!m) {
          finish({ ok: false, error: 'invalid_ssh_banner', banner: line.trim(), kexInitSeen: false });
          return;
        }
        bannerLine = line.trim();
        softwareVersion = m[1];
        const remainder = rawBuf.subarray(nlIdx + 1);
        if (!sendClientBanner) {
          finish({
            ok: true,
            banner: bannerLine,
            protocolVersion: '2.0',
            softwareVersion,
            kexInitSeen: false,
            error: null,
          });
          return;
        }
        if (!bannerSent) {
          bannerSent = true;
          socket.write('SSH-2.0-id_e2e_probe_1.0\r\n');
        }
        evaluateAfterBanner(remainder);
        // Short window to allow server KEXINIT packet if it hasn't arrived yet
        if (!settled) {
          kexTimer = setTimeout(() => {
            if (!settled) {
              finish({
                ok: true,
                banner: bannerLine,
                protocolVersion: '2.0',
                softwareVersion,
                kexInitSeen,
                error: null,
              });
            }
          }, Math.min(1500, timeoutMs));
        }
      } else {
        const nlIdx = rawBuf.indexOf(0x0a);
        if (nlIdx !== -1) {
          evaluateAfterBanner(rawBuf.subarray(nlIdx + 1));
        }
      }
    });

    socket.on('end', () => {
      if (bannerLine) {
        finish({
          ok: true,
          banner: bannerLine,
          protocolVersion: '2.0',
          softwareVersion,
          kexInitSeen,
          error: null,
        });
      } else {
        finish({ ok: false, error: 'unexpected_eof_before_banner', banner: null, kexInitSeen: false });
      }
    });

    socket.on('timeout', () => {
      finish({
        ok: Boolean(bannerLine),
        error: bannerLine ? null : 'timeout',
        banner: bannerLine,
        protocolVersion: bannerLine ? '2.0' : null,
        softwareVersion,
        kexInitSeen,
      });
    });

    socket.on('error', (err) => {
      finish({
        ok: false,
        error: err.code === 'ECONNREFUSED' ? 'connection_refused' : (err.code || err.message),
        banner: bannerLine,
        kexInitSeen,
      });
    });
  });
}

/**
 * Run any interactive command inside a real Linux PTY using Python 3.12 stdlib `pty`
 * + `fcntl.ioctl(TIOCSWINSZ)`, returning raw captured bytes and exit code.
 */
export async function runPtyCommand({
  command,
  args = [],
  cols = 80,
  rows = 24,
  env = {},
  stdinLines = [],
  stdinDelayMs = 120,
  timeoutMs = 8000,
} = {}) {
  const pyDriver = `
import fcntl, json, os, pty, select, signal, struct, sys, termios, time

cfg = json.loads(sys.argv[1])
argv = [cfg["command"]] + cfg["args"]
cols = int(cfg["cols"])
rows = int(cfg["rows"])
timeout_s = float(cfg["timeoutMs"]) / 1000.0
stdin_lines = cfg.get("stdinLines", [])
delay_s = float(cfg.get("stdinDelayMs", 120)) / 1000.0

master, slave = pty.openpty()
winsize = struct.pack("HHHH", rows, cols, 0, 0)
fcntl.ioctl(slave, termios.TIOCSWINSZ, winsize)

pid = os.fork()
if pid == 0:
    os.setsid()
    fcntl.ioctl(slave, termios.TIOCSCTTY, 0)
    os.dup2(slave, 0)
    os.dup2(slave, 1)
    os.dup2(slave, 2)
    if master > 2:
        os.close(master)
    if slave > 2:
        os.close(slave)
    os.execvp(argv[0], argv)

os.close(slave)
out = bytearray()
deadline = time.monotonic() + timeout_s
next_send_at = time.monotonic() + delay_s
line_idx = 0
timed_out = False

exit_code = None

while True:
    now = time.monotonic()
    if line_idx < len(stdin_lines) and now >= next_send_at:
        try:
            os.write(master, (stdin_lines[line_idx] + "\\n").encode("utf-8"))
        except OSError:
            pass
        line_idx += 1
        next_send_at = now + delay_s

    rem = deadline - now
    if rem <= 0:
        timed_out = True
        try:
            os.kill(pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
        break

    r, _, _ = select.select([master], [], [], min(0.05, rem))
    eof = False
    if r:
        try:
            chunk = os.read(master, 4096)
            if not chunk:
                eof = True
            else:
                out.extend(chunk)
        except OSError:
            eof = True

    wpid, status = os.waitpid(pid, os.WNOHANG)
    if wpid == pid:
        while True:
            r2, _, _ = select.select([master], [], [], 0.02)
            if not r2:
                break
            try:
                chunk = os.read(master, 4096)
                if not chunk:
                    break
                out.extend(chunk)
            except OSError:
                break
        exit_code = os.waitstatus_to_exitcode(status)
        break

    if eof:
        # Slave closed (Linux raises EIO on master read); wait briefly for child exit status
        reap_deadline = min(deadline, time.monotonic() + 2.0)
        while time.monotonic() < reap_deadline:
            wpid, status = os.waitpid(pid, os.WNOHANG)
            if wpid == pid:
                exit_code = os.waitstatus_to_exitcode(status)
                break
            time.sleep(0.01)
        break

try:
    os.close(master)
except OSError:
    pass

if exit_code is None:
    try:
        os.kill(pid, signal.SIGKILL)
        _, status = os.waitpid(pid, 0)
        exit_code = os.waitstatus_to_exitcode(status)
    except OSError:
        exit_code = 1

sys.stdout.buffer.write(out)
sys.stdout.buffer.flush()
if timed_out:
    sys.exit(124)
sys.exit(exit_code if exit_code >= 0 else 128 + abs(exit_code))
`;

  const cfgJson = JSON.stringify({
    command,
    args,
    cols,
    rows,
    stdinLines,
    stdinDelayMs,
    timeoutMs,
  });

  return new Promise((resolve, reject) => {
    const child = spawn('python3', ['-c', pyDriver, cfgJson], {
      env: buildToolchainEnv(env),
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    const outChunks = [];
    const errChunks = [];
    child.stdout.on('data', (c) => outChunks.push(c));
    child.stderr.on('data', (c) => errChunks.push(c));
    child.on('error', reject);
    child.on('close', (exitCode) => {
      const stdoutBytes = Buffer.concat(outChunks);
      const stderrBytes = Buffer.concat(errChunks);
      const scan = scanEscBytes(stdoutBytes);
      const stdoutText = stdoutBytes.toString('utf8');
      resolve({
        ok: exitCode === 0,
        exitCode,
        timedOut: exitCode === 124,
        stdoutBytes,
        stderrBytes,
        stdoutText,
        stderrText: stderrBytes.toString('utf8'),
        hasEscByte: !scan.clean,
        escOffsets: scan.offsets,
        hasAltScreenEnter: stdoutText.includes('\x1b[?1049h'),
        hasAltScreenLeave: stdoutText.includes('\x1b[?1049l'),
        hasPrimaryEnter: stdoutText.includes('\x1b[H\x1b[2J'),
      });
    });
  });
}

/**
 * Run an OpenSSH client session against a local/remote SSH server using
 * `SSH_ASKPASS` + `SSH_ASKPASS_REQUIRE=force` (zero `sshpass` dependency!),
 * supporting `-o SetEnv=ID_DISPLAY=<mode>`, `app@host` / `line:app@host` routing,
 * and optional PTY via Python 3.12 stdlib `pty`.
 */
export async function runSshCommand({
  host = '127.0.0.1',
  port,
  user = '',
  password = null,
  identityFile = null,
  displayMode = null,
  execCommand = null,
  requestPty = false,
  cols = 80,
  rows = 24,
  stdinLines = [],
  knownHostsFile = null,
  strictHostKey = false,
  timeoutMs = 8000,
} = {}) {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'e2e-ssh-'));
  try {
    const sshArgs = [
      '-p', String(port),
      '-o', `StrictHostKeyChecking=${strictHostKey ? 'yes' : 'no'}`,
      '-o', `UserKnownHostsFile=${knownHostsFile || '/dev/null'}`,
      '-o', 'LogLevel=ERROR',
      '-o', 'ConnectTimeout=5',
      '-o', 'NumberOfPasswordPrompts=1',
      '-o', 'PreferredAuthentications=' + (identityFile ? 'publickey,password' : 'password,keyboard-interactive,none'),
    ];

    if (identityFile) {
      sshArgs.push('-i', identityFile, '-o', 'IdentitiesOnly=yes');
    } else {
      sshArgs.push('-o', 'PubkeyAuthentication=no');
    }

    if (displayMode !== null && displayMode !== undefined) {
      sshArgs.push('-o', `SetEnv=ID_DISPLAY=${displayMode}`);
    }

    sshArgs.push(requestPty ? '-tt' : '-T');
    sshArgs.push(user ? `${user}@${host}` : host);
    if (execCommand) {
      sshArgs.push(execCommand);
    }

    const extraEnv = {};
    if (password !== null && password !== undefined) {
      const askpassPath = path.join(tmpDir, 'askpass.sh');
      fs.writeFileSync(
        askpassPath,
        '#!/bin/sh\nprintf \'%s\\n\' "$ID_E2E_SSH_PASSWORD"\n',
        { mode: 0o700 },
      );
      extraEnv.SSH_ASKPASS = askpassPath;
      extraEnv.SSH_ASKPASS_REQUIRE = 'force';
      extraEnv.DISPLAY = 'none';
      extraEnv.ID_E2E_SSH_PASSWORD = String(password);
    }

    if (requestPty) {
      return await runPtyCommand({
        command: '/usr/bin/ssh',
        args: sshArgs,
        cols,
        rows,
        env: extraEnv,
        stdinLines,
        timeoutMs,
      });
    }

    return await new Promise((resolve, reject) => {
      const child = spawn('/usr/bin/ssh', sshArgs, {
        env: buildToolchainEnv(extraEnv),
        stdio: ['pipe', 'pipe', 'pipe'],
      });
      // Prevent uncaught EPIPE crashes when ssh exits immediately (e.g. connection refused)
      child.stdin.on('error', () => {});

      const outChunks = [];
      const errChunks = [];
      let timedOut = false;
      let killTimer = null;

      child.stdout.on('data', (c) => outChunks.push(c));
      child.stderr.on('data', (c) => errChunks.push(c));

      const timer = setTimeout(() => {
        timedOut = true;
        try { child.kill('SIGTERM'); } catch { /* ignore */ }
        killTimer = setTimeout(() => {
          try { child.kill('SIGKILL'); } catch { /* ignore */ }
        }, 1000);
      }, timeoutMs);

      const clearTimers = () => {
        clearTimeout(timer);
        if (killTimer !== null) {
          clearTimeout(killTimer);
          killTimer = null;
        }
      };

      for (const line of stdinLines) {
        if (child.stdin.destroyed || child.stdin.writableEnded) break;
        try { child.stdin.write(`${line}\n`); } catch { break; }
      }
      if (!child.stdin.destroyed && !child.stdin.writableEnded) {
        try { child.stdin.end(); } catch { /* ignore */ }
      }

      child.on('error', (err) => {
        clearTimers();
        reject(err);
      });

      child.on('close', (exitCode) => {
        clearTimers();
        const stdoutBytes = Buffer.concat(outChunks);
        const stderrBytes = Buffer.concat(errChunks);
        const scan = scanEscBytes(stdoutBytes);
        const stdoutText = stdoutBytes.toString('utf8');
        resolve({
          ok: !timedOut && exitCode === 0,
          exitCode,
          timedOut,
          stdoutBytes,
          stderrBytes,
          stdoutText,
          stderrText: stderrBytes.toString('utf8'),
          hasEscByte: !scan.clean,
          escOffsets: scan.offsets,
          hasAltScreenEnter: stdoutText.includes('\x1b[?1049h'),
          hasAltScreenLeave: stdoutText.includes('\x1b[?1049l'),
          hasPrimaryEnter: stdoutText.includes('\x1b[H\x1b[2J'),
        });
      });
    });
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

export const sshSession = runSshCommand;

/**
 * Generate an ephemeral Ed25519 SSH keypair inside `tmpDir`.
 */
export async function generateEphemeralEd25519Key(tmpDir) {
  const privateKeyPath = path.join(tmpDir, 'id_ed25519');
  const publicKeyPath = `${privateKeyPath}.pub`;
  await execFileAsync(
    'ssh-keygen',
    ['-t', 'ed25519', '-N', '', '-q', '-C', 'e2e@local.invalid', '-f', privateKeyPath],
    { env: buildToolchainEnv(), timeout: 10000 },
  );
  const publicKeyLine = fs.readFileSync(publicKeyPath, 'utf8').trim();
  return { privateKeyPath, publicKeyPath, publicKeyLine };
}

/**
 * Build a minimal RFC 4253 binary SSH_MSG_KEXINIT packet (msg code 20) for mock banner tests.
 */
function buildMockKexInitPacket() {
  // Payload: 1 byte msg code (20) + 16 random cookie bytes + 10 empty name-lists (u32=0) + 1 bool + u32 reserved = 62 bytes
  const payload = Buffer.alloc(62, 0);
  payload[0] = 20; // SSH_MSG_KEXINIT
  const paddingLen = 8 - ((payload.length + 5) % 8);
  const pad = paddingLen < 4 ? paddingLen + 8 : paddingLen;
  const packetLen = 1 + payload.length + pad;
  const pkt = Buffer.alloc(4 + packetLen, 0);
  pkt.writeUInt32BE(packetLen, 0);
  pkt[4] = pad;
  payload.copy(pkt, 5);
  return pkt;
}

/**
 * Create an ephemeral loopback mock SSH banner (+ optional KEXINIT) TCP server.
 */
export async function createMockSshBannerServer({
  banner = 'SSH-2.0-id_mock_1.0',
  sendKexInit = true,
  host = '127.0.0.1',
} = {}) {
  const server = net.createServer((socket) => {
    socket.write(`${banner}\r\n`);
    let clientBuf = '';
    socket.on('data', (chunk) => {
      clientBuf += chunk.toString('utf8');
      if (clientBuf.includes('\n')) {
        if (sendKexInit) {
          socket.write(buildMockKexInitPacket());
        }
      }
    });
  });

  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, host, resolve);
  });

  const addr = server.address();
  const port = typeof addr === 'object' && addr ? addr.port : 0;

  return {
    host,
    port,
    banner,
    server,
    async close() {
      return new Promise((resolve) => server.close(() => resolve()));
    },
  };
}
