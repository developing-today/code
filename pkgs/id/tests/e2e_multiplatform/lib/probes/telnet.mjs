import net from 'node:net';
import { scanEscBytes } from '../assertions.mjs';

export const TELNET = Object.freeze({
  IAC: 0xff,
  DONT: 0xfe,
  DO: 0xfd,
  WONT: 0xfc,
  WILL: 0xfb,
  SB: 0xfa,
  GA: 0xf9,
  EL: 0xf8,
  EC: 0xf7,
  AYT: 0xf6,
  AO: 0xf5,
  IP: 0xf4,
  BRK: 0xf3,
  DM: 0xf2,
  NOP: 0xf1,
  SE: 0xf0,
});

export const TELNET_OPT = Object.freeze({
  BINARY: 0x00,
  ECHO: 0x01,
  SGA: 0x03,
  TTYPE: 0x18,
  NAWS: 0x1f,
  LINEMODE: 0x22,
});

export const TTYPE = Object.freeze({
  IS: 0x00,
  SEND: 0x01,
});

/**
 * Enforce #13929 Q4 plaintext-non-loopback security gate:
 * Plaintext Telnet to non-loopback hosts is REFUSED unless explicitly opted in
 * (`allowPlaintextNonLoopback` / `allowPlaintextRemote`) or carried over an overlay tunnel.
 */
export function checkPlaintextGate(host, {
  allowPlaintextNonLoopback = false,
  allowPlaintextRemote = false,
  overlayTunnel = false,
} = {}) {
  const norm = String(host ?? '').trim().toLowerCase().replace(/^\[|\]$/g, '');
  const isLoopback = norm === 'localhost'
    || norm === '::1'
    || (net.isIPv4(norm) && norm.startsWith('127.'));

  if (isLoopback) {
    return { allowed: true, isLoopback: true, reason: 'loopback' };
  }
  if (overlayTunnel) {
    return { allowed: true, isLoopback: false, reason: 'overlay_tunnel' };
  }
  if (allowPlaintextNonLoopback || allowPlaintextRemote) {
    return { allowed: true, isLoopback: false, reason: 'explicit_plaintext_opt_in' };
  }
  return {
    allowed: false,
    isLoopback: false,
    reason: 'plaintext_non_loopback_refused',
  };
}

function escapeIacBytes(bytes) {
  const out = [];
  for (const b of bytes) {
    out.push(b);
    if (b === TELNET.IAC) out.push(TELNET.IAC);
  }
  return out;
}

/**
 * RFC 1073 NAWS subnegotiation frame:
 * `IAC SB NAWS <w_hi> <w_lo> <h_hi> <h_lo> IAC SE` (with 0xFF byte doubling).
 */
export function encodeNaws(cols, rows) {
  const c = Math.max(0, Math.min(0xffff, cols | 0));
  const r = Math.max(0, Math.min(0xffff, rows | 0));
  const payload = escapeIacBytes([
    (c >> 8) & 0xff,
    c & 0xff,
    (r >> 8) & 0xff,
    r & 0xff,
  ]);
  return Buffer.from([
    TELNET.IAC, TELNET.SB, TELNET_OPT.NAWS,
    ...payload,
    TELNET.IAC, TELNET.SE,
  ]);
}

/**
 * RFC 1091 TTYPE IS subnegotiation frame:
 * `IAC SB TTYPE IS <termType> IAC SE`.
 */
export function encodeTtypeIs(termType = 'xterm-256color') {
  const nameBytes = escapeIacBytes(Buffer.from(String(termType), 'ascii'));
  return Buffer.from([
    TELNET.IAC, TELNET.SB, TELNET_OPT.TTYPE, TTYPE.IS,
    ...nameBytes,
    TELNET.IAC, TELNET.SE,
  ]);
}

/**
 * Streaming RFC 854 Telnet IAC state machine (safe across arbitrary TCP chunk splits).
 */
export class TelnetStreamParser {
  constructor() {
    this.state = 'DATA';
    this.pendingCmd = 0;
    this.sbOpt = 0;
    this.sbPayload = [];
    this.dataChunks = [];
    this.commands = [];
    this.malformed = [];
  }

  feed(chunk) {
    const buf = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk);
    const outData = [];
    const newCommands = [];

    for (let i = 0; i < buf.length; i++) {
      const b = buf[i];
      switch (this.state) {
        case 'DATA':
          if (b === TELNET.IAC) {
            this.state = 'IAC';
          } else {
            outData.push(b);
          }
          break;

        case 'IAC':
          if (b === TELNET.IAC) {
            outData.push(0xff);
            this.state = 'DATA';
          } else if (
            b === TELNET.WILL
            || b === TELNET.WONT
            || b === TELNET.DO
            || b === TELNET.DONT
          ) {
            this.pendingCmd = b;
            this.state = 'OPT';
          } else if (b === TELNET.SB) {
            this.state = 'SB_OPT';
          } else {
            const cmdObj = { cmd: b, opt: null, payload: null };
            this.commands.push(cmdObj);
            newCommands.push(cmdObj);
            this.state = 'DATA';
          }
          break;

        case 'OPT': {
          const cmdObj = { cmd: this.pendingCmd, opt: b, payload: null };
          this.commands.push(cmdObj);
          newCommands.push(cmdObj);
          this.state = 'DATA';
          break;
        }

        case 'SB_OPT':
          this.sbOpt = b;
          this.sbPayload = [];
          this.state = 'SB_DATA';
          break;

        case 'SB_DATA':
          if (b === TELNET.IAC) {
            this.state = 'SB_IAC';
          } else {
            this.sbPayload.push(b);
          }
          break;

        case 'SB_IAC':
          if (b === TELNET.SE) {
            const cmdObj = {
              cmd: TELNET.SB,
              opt: this.sbOpt,
              payload: Buffer.from(this.sbPayload),
            };
            this.commands.push(cmdObj);
            newCommands.push(cmdObj);
            this.sbPayload = [];
            this.state = 'DATA';
          } else if (b === TELNET.IAC) {
            this.sbPayload.push(0xff);
            this.state = 'SB_DATA';
          } else {
            this.malformed.push({ reason: 'unexpected_byte_in_sb_iac', byte: b });
            this.state = 'DATA';
          }
          break;

        default:
          this.state = 'DATA';
          break;
      }
    }

    const dataBuf = Buffer.from(outData);
    if (dataBuf.length > 0) this.dataChunks.push(dataBuf);
    return { dataBuf, newCommands };
  }

  finalize() {
    if (this.state !== 'DATA') {
      this.malformed.push({
        reason: 'truncated_iac_sequence',
        state: this.state,
      });
      this.state = 'DATA';
    }
    return this.malformed;
  }

  getDataBytes() {
    return Buffer.concat(this.dataChunks);
  }

  getText() {
    return this.getDataBytes().toString('utf8');
  }
}

/**
 * Parse a complete buffer through the RFC 854 Telnet IAC state machine.
 */
export function parseTelnetStream(buffer) {
  const parser = new TelnetStreamParser();
  parser.feed(buffer);
  parser.finalize();
  const dataBytes = parser.getDataBytes();
  return {
    dataBytes,
    text: dataBytes.toString('utf8'),
    commands: parser.commands,
    malformed: parser.malformed,
  };
}

/**
 * Connect to a Telnet server (RFC 854/857/858/1073/1091), enforce the #13929 Q4
 * plaintext-non-loopback gate, perform IAC/NAWS/TTYPE negotiation, optionally
 * send batch `inputs`, and expose both snapshot fields and live session methods.
 */
export async function connectTelnet({
  host = '127.0.0.1',
  port,
  cols = 80,
  rows = 24,
  termType = 'xterm-256color',
  inputs = null,
  autoNegotiate = true,
  allowPlaintextNonLoopback = false,
  allowPlaintextRemote = false,
  overlayTunnel = false,
  timeoutMs = 5000,
  settleMs = 150,
} = {}) {
  const gate = checkPlaintextGate(host, {
    allowPlaintextNonLoopback,
    allowPlaintextRemote,
    overlayTunnel,
  });
  if (!gate.allowed) {
    return {
      ok: false,
      error: 'plaintext_gate_refused',
      gate,
      host,
      port,
      dataBytes: Buffer.alloc(0),
      text: '',
      commands: [],
      sentCommands: [],
      nawsSent: false,
      hasAnsiEscape: false,
    };
  }

  if (!port) {
    return { ok: false, error: 'missing_port', gate, host };
  }

  const parser = new TelnetStreamParser();
  const sentCommands = [];
  let nawsSent = false;
  let closed = false;
  const waiters = [];

  const notifyWaiters = () => {
    const currentText = parser.getText();
    for (let i = waiters.length - 1; i >= 0; i--) {
      const w = waiters[i];
      if (w.matcher(currentText)) {
        waiters.splice(i, 1);
        clearTimeout(w.timer);
        w.resolve(currentText);
      }
    }
  };

  let socket;
  try {
    socket = await new Promise((resolve, reject) => {
      const sock = net.createConnection({ host, port });
      const t = setTimeout(() => {
        sock.destroy();
        reject(new Error('timeout'));
      }, timeoutMs);
      sock.once('connect', () => {
        clearTimeout(t);
        resolve(sock);
      });
      sock.once('error', (err) => {
        clearTimeout(t);
        reject(err);
      });
    });
  } catch (err) {
    return {
      ok: false,
      error: err.code === 'ECONNREFUSED' ? 'connection_refused' : (err.message || err.code),
      gate,
      host,
      port,
      dataBytes: Buffer.alloc(0),
      text: '',
      commands: [],
      sentCommands: [],
      nawsSent: false,
      hasAnsiEscape: false,
    };
  }

  const sendRaw = (buf, record = null) => {
    if (!socket.destroyed && !socket.writableEnded) {
      socket.write(buf);
      if (record) sentCommands.push(record);
    }
  };

  const handleServerCommand = (cmdObj) => {
    if (!autoNegotiate) return;
    const { cmd, opt, payload } = cmdObj;

    if (cmd === TELNET.DO) {
      if (opt === TELNET_OPT.NAWS) {
        sendRaw(Buffer.from([TELNET.IAC, TELNET.WILL, TELNET_OPT.NAWS]), { cmd: TELNET.WILL, opt: TELNET_OPT.NAWS });
        sendRaw(encodeNaws(cols, rows), { cmd: TELNET.SB, opt: TELNET_OPT.NAWS, cols, rows });
        nawsSent = true;
      } else if (opt === TELNET_OPT.TTYPE) {
        sendRaw(Buffer.from([TELNET.IAC, TELNET.WILL, TELNET_OPT.TTYPE]), { cmd: TELNET.WILL, opt: TELNET_OPT.TTYPE });
      } else {
        sendRaw(Buffer.from([TELNET.IAC, TELNET.WONT, opt]), { cmd: TELNET.WONT, opt });
      }
    } else if (cmd === TELNET.WILL) {
      if (opt === TELNET_OPT.ECHO || opt === TELNET_OPT.SGA || opt === TELNET_OPT.BINARY) {
        sendRaw(Buffer.from([TELNET.IAC, TELNET.DO, opt]), { cmd: TELNET.DO, opt });
      } else {
        sendRaw(Buffer.from([TELNET.IAC, TELNET.DONT, opt]), { cmd: TELNET.DONT, opt });
      }
    } else if (cmd === TELNET.SB && opt === TELNET_OPT.TTYPE && payload && payload[0] === TTYPE.SEND) {
      sendRaw(encodeTtypeIs(termType), { cmd: TELNET.SB, opt: TELNET_OPT.TTYPE, termType });
    }
  };

  const endPromise = new Promise((resolve) => {
    socket.on('close', () => {
      closed = true;
      parser.finalize();
      while (waiters.length > 0) {
        const w = waiters.shift();
        clearTimeout(w.timer);
        w.reject(new Error('Telnet connection closed before expected pattern arrived'));
      }
      resolve();
    });
  });

  socket.on('data', (chunk) => {
    const { newCommands } = parser.feed(chunk);
    for (const c of newCommands) handleServerCommand(c);
    notifyWaiters();
  });

  const session = {
    ok: true,
    error: null,
    gate,
    host,
    port,
    getDataBytes() {
      return parser.getDataBytes();
    },
    getText() {
      return parser.getText();
    },
    getCommands() {
      return [...parser.commands];
    },
    getMalformed() {
      return [...parser.malformed];
    },
    getSentCommands() {
      return [...sentCommands];
    },
    isNawsSent() {
      return nawsSent;
    },
    hasAnsiEscape() {
      const b = parser.getDataBytes();
      return !scanEscBytes(b).clean;
    },
    sendLine(line) {
      const raw = escapeIacBytes(Buffer.from(`${line}\r\n`, 'utf8'));
      sendRaw(Buffer.from(raw));
    },
    sendResize(newCols, newRows) {
      cols = newCols;
      rows = newRows;
      sendRaw(encodeNaws(newCols, newRows), { cmd: TELNET.SB, opt: TELNET_OPT.NAWS, cols: newCols, rows: newRows });
      nawsSent = true;
    },
    waitFor(pattern, waitMs = timeoutMs) {
      const matcher = pattern instanceof RegExp
        ? (t) => pattern.test(t)
        : (t) => t.includes(String(pattern));
      const existing = parser.getText();
      if (matcher(existing)) return Promise.resolve(existing);
      if (closed) return Promise.reject(new Error('Telnet socket already closed'));
      return new Promise((resolve, reject) => {
        const timer = setTimeout(() => {
          const idx = waiters.findIndex((w) => w.resolve === resolve);
          if (idx >= 0) waiters.splice(idx, 1);
          reject(new Error(`Timed out waiting for Telnet output matching ${pattern}`));
        }, waitMs);
        waiters.push({ matcher, resolve, reject, timer });
      });
    },
    async close() {
      if (!closed) {
        socket.end();
        const t = setTimeout(() => socket.destroy(), 300);
        await endPromise;
        clearTimeout(t);
      }
    },
  };

  // Batch mode when `inputs` array is passed
  if (Array.isArray(inputs)) {
    await new Promise((r) => setTimeout(r, settleMs));
    for (const line of inputs) {
      session.sendLine(line);
      await new Promise((r) => setTimeout(r, 40));
    }
    await new Promise((r) => setTimeout(r, settleMs));
    await session.close();
    const dataBytes = session.getDataBytes();
    return {
      ok: true,
      error: null,
      gate,
      host,
      port,
      dataBytes,
      text: dataBytes.toString('utf8'),
      commands: session.getCommands(),
      malformed: session.getMalformed(),
      sentCommands: session.getSentCommands(),
      nawsSent,
      hasAnsiEscape: session.hasAnsiEscape(),
      session,
      close: () => session.close(),
    };
  }

  return session;
}

export const telnetConnect = connectTelnet;

/**
 * Create an ephemeral loopback mock Telnet server for self-tests and fixtures.
 */
export async function createMockTelnetServer(handler, { host = '127.0.0.1' } = {}) {
  const server = net.createServer((socket) => {
    Promise.resolve(handler(socket)).catch(() => {
      if (!socket.destroyed) socket.destroy();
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
    server,
    async close() {
      return new Promise((resolve) => server.close(() => resolve()));
    },
  };
}
