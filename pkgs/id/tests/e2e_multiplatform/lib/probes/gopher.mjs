import net from 'node:net';
import { scanEscBytes } from '../assertions.mjs';

/**
 * Parse an RFC 1436 Gopher menu response (raw Buffer or string).
 * Validates CRLF line endings, exact `.\r\n` terminator, zero trailing bytes,
 * 4 tab-delimited columns per item (display, selector, host, numeric port),
 * and zero ANSI ESC (0x1B) / C1 CSI bytes.
 */
export function parseGopherMenu(rawBufferOrString) {
  const rawBytes = Buffer.isBuffer(rawBufferOrString)
    ? rawBufferOrString
    : rawBufferOrString instanceof Uint8Array
      ? Buffer.from(rawBufferOrString.buffer, rawBufferOrString.byteOffset, rawBufferOrString.byteLength)
      : Buffer.from(String(rawBufferOrString ?? ''), 'utf8');

  const rawText = rawBytes.toString('utf8');
  const hasAnsiEscape = !scanEscBytes(rawBytes).clean;

  // Detect bare LF (LF not preceded by CR) AND bare CR (CR not followed by LF)
  let crlfViolations = 0;
  for (let i = 0; i < rawBytes.length; i++) {
    if (rawBytes[i] === 0x0a && (i === 0 || rawBytes[i - 1] !== 0x0d)) {
      crlfViolations += 1;
    } else if (rawBytes[i] === 0x0d && (i + 1 >= rawBytes.length || rawBytes[i + 1] !== 0x0a)) {
      crlfViolations += 1;
    }
  }

  // Locate exact RFC 1436 terminator `.\r\n` at the start of a line
  let terminatedByDotCrlf = false;
  let terminatorIdx = -1;
  if (rawText.startsWith('.\r\n')) {
    terminatedByDotCrlf = true;
    terminatorIdx = 0;
  } else {
    const idx = rawText.indexOf('\r\n.\r\n');
    if (idx !== -1) {
      terminatedByDotCrlf = true;
      terminatorIdx = idx + 2; // index of '.'
    }
  }

  let bodyText = rawText;
  let trailingAfterTerminator = '';
  if (terminatedByDotCrlf) {
    bodyText = rawText.slice(0, terminatorIdx);
    trailingAfterTerminator = rawText.slice(terminatorIdx + 3);
  }

  const lines = bodyText.length === 0
    ? []
    : bodyText.replace(/\r\n$/, '').split(/\r?\n/);

  const items = [];
  const malformedLines = [];
  const typesPresent = new Set();

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (line === '.') continue;
    if (line.length === 0) {
      malformedLines.push({ lineNumber: i + 1, reason: 'empty_line', raw: line });
      continue;
    }
    const type = line[0];
    const fields = line.slice(1).split('\t');
    if (fields.length < 4) {
      malformedLines.push({
        lineNumber: i + 1,
        reason: 'fewer_than_4_tab_fields',
        fieldCount: fields.length,
        raw: line,
      });
      continue;
    }
    const [display, selector, host, portStr, ...extra] = fields;
    if (!/^\d+$/.test(portStr)) {
      malformedLines.push({
        lineNumber: i + 1,
        reason: 'non_numeric_port',
        portStr,
        raw: line,
      });
      continue;
    }
    const port = Number(portStr);
    if (!Number.isInteger(port) || port < 0 || port > 65535) {
      malformedLines.push({
        lineNumber: i + 1,
        reason: 'invalid_port_range',
        portStr,
        raw: line,
      });
      continue;
    }
    typesPresent.add(type);
    items.push({
      type,
      display,
      selector,
      host,
      port,
      extra,
      raw: line,
    });
  }

  const ok = terminatedByDotCrlf
    && trailingAfterTerminator.length === 0
    && crlfViolations === 0
    && malformedLines.length === 0
    && !hasAnsiEscape;

  return {
    ok,
    items,
    infoItems: items.filter((x) => x.type === 'i'),
    textItems: items.filter((x) => x.type === '0'),
    menuItems: items.filter((x) => x.type === '1'),
    errorItems: items.filter((x) => x.type === '3'),
    searchItems: items.filter((x) => x.type === '7'),
    htmlItems: items.filter((x) => x.type === 'h'),
    typesPresent: [...typesPresent],
    typesSet: typesPresent,
    terminatedByDotCrlf,
    trailingAfterTerminator,
    crlfViolations,
    malformedLines,
    hasAnsiEscape,
  };
}

/**
 * RFC 1436 §3.6 dot-unstuffing for Gopher type-0 plain text documents.
 */
export function unstuffGopherText(rawText) {
  let text = String(rawText ?? '');
  if (text.endsWith('\r\n.\r\n')) {
    text = text.slice(0, -5);
  } else if (text.endsWith('.\r\n')) {
    text = text.slice(0, -3);
  }
  return text
    .split('\r\n')
    .map((line) => (line.startsWith('..') ? line.slice(1) : line))
    .join('\n');
}

/**
 * Fetch a Gopher selector (and optional type-7 search query) over raw TCP (RFC 1436).
 */
export async function fetchGopher({
  host = '127.0.0.1',
  port,
  selector = '',
  query = null,
  timeoutMs = 5000,
  maxBytes = 4 * 1024 * 1024,
} = {}) {
  if (!port) {
    return { ok: false, error: 'missing_port', rawBytes: Buffer.alloc(0), rawText: '', menu: null };
  }

  return new Promise((resolve) => {
    const chunks = [];
    let totalBytes = 0;
    let settled = false;

    const socket = net.createConnection({ host, port });
    socket.setTimeout(timeoutMs);

    let hardTimer = null;
    const finish = (result) => {
      if (settled) return;
      settled = true;
      if (hardTimer !== null) {
        clearTimeout(hardTimer);
        hardTimer = null;
      }
      socket.destroy();
      resolve(result);
    };

    hardTimer = setTimeout(() => {
      finish({
        ok: false,
        error: 'timeout',
        rawBytes: Buffer.concat(chunks),
        rawText: Buffer.concat(chunks).toString('utf8'),
        menu: null,
      });
    }, timeoutMs);

    socket.on('connect', () => {
      const requestLine = query !== null && query !== undefined
        ? `${selector}\t${query}\r\n`
        : `${selector}\r\n`;
      socket.write(requestLine, 'utf8');
    });

    socket.on('data', (chunk) => {
      totalBytes += chunk.length;
      if (totalBytes > maxBytes) {
        finish({
          ok: false,
          error: 'max_bytes_exceeded',
          rawBytes: Buffer.concat(chunks),
          rawText: Buffer.concat(chunks).toString('utf8'),
          menu: null,
        });
        return;
      }
      chunks.push(chunk);
    });

    socket.on('end', () => {
      const rawBytes = Buffer.concat(chunks);
      const rawText = rawBytes.toString('utf8');
      const menu = parseGopherMenu(rawBytes);
      finish({
        ok: true,
        error: null,
        host,
        port,
        selector,
        query,
        rawBytes,
        rawText,
        menu,
        unstuffedText: unstuffGopherText(rawText),
        hasAnsiEscape: !scanEscBytes(rawBytes).clean,
      });
    });

    socket.on('timeout', () => {
      finish({
        ok: false,
        error: 'timeout',
        rawBytes: Buffer.concat(chunks),
        rawText: Buffer.concat(chunks).toString('utf8'),
        menu: null,
      });
    });

    socket.on('error', (err) => {
      finish({
        ok: false,
        error: err.code === 'ECONNREFUSED' ? 'connection_refused' : (err.code || err.message),
        rawBytes: Buffer.concat(chunks),
        rawText: Buffer.concat(chunks).toString('utf8'),
        menu: null,
      });
    });
  });
}

export const gopherFetch = fetchGopher;

/**
 * Create an ephemeral loopback mock Gopher server for self-tests and fixtures.
 * Handler receives `(selector, query, socket)` and returns string/Buffer payload.
 */
export async function createMockGopherServer(handler, { host = '127.0.0.1' } = {}) {
  const server = net.createServer((socket) => {
    let reqBuf = '';
    socket.on('data', async (chunk) => {
      reqBuf += chunk.toString('utf8');
      const idx = reqBuf.indexOf('\n');
      if (idx === -1) return;
      const rawLine = reqBuf.slice(0, idx).replace(/\r$/, '');
      const tabIdx = rawLine.indexOf('\t');
      const selector = tabIdx >= 0 ? rawLine.slice(0, tabIdx) : rawLine;
      const query = tabIdx >= 0 ? rawLine.slice(tabIdx + 1) : null;
      try {
        const resp = await handler(selector, query, socket);
        if (resp !== undefined && resp !== null) {
          socket.end(resp);
        } else if (!socket.writableEnded) {
          socket.end();
        }
      } catch (err) {
        socket.end(`3Error: ${err.message}\tfake\terror.host\t1\r\n.\r\n`);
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
    server,
    async close() {
      return new Promise((resolve) => server.close(() => resolve()));
    },
  };
}
