import { execFile } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import tls from 'node:tls';
import { promisify } from 'node:util';
import { scanEscBytes } from '../assertions.mjs';
import { buildToolchainEnv } from '../targets.mjs';

const execFileAsync = promisify(execFile);

/**
 * Compute lowercase 64-hex SHA-256 TOFU fingerprint of a TLS peer certificate.
 */
export function computeCertSha256(peerCert) {
  if (!peerCert || !peerCert.raw) return null;
  return crypto.createHash('sha256').update(peerCert.raw).digest('hex');
}

function normalizeSha256(fp) {
  if (!fp) return null;
  return String(fp).trim().replace(/^SHA256:/i, '').replace(/:/g, '').toLowerCase();
}

function stripIpv6Brackets(host) {
  if (typeof host !== 'string') return host;
  const trimmed = host.trim();
  if (!trimmed) return '';
  const hasOpen = trimmed.startsWith('[');
  const hasClose = trimmed.endsWith(']');
  if (hasOpen !== hasClose) return trimmed;
  const bare = hasOpen ? trimmed.slice(1, -1) : trimmed;
  if (!bare) return '';
  if (bare.includes(':')) {
    try {
      const canonical = new URL(`http://[${bare}]/`).hostname;
      return canonical.replace(/^\[(.*)\]$/, '$1');
    } catch {
      return bare.toLowerCase();
    }
  }
  return bare.toLowerCase();
}

function formatHostForTofuKey(host) {
  const bare = stripIpv6Brackets(String(host ?? ''));
  return bare.includes(':') ? `[${bare}]` : bare;
}

function parseValidPort(rawPort) {
  if (rawPort === null || rawPort === undefined) return { ok: true, port: null };
  if (typeof rawPort === 'string') {
    const trimmed = rawPort.trim();
    if (!/^\d+$/.test(trimmed)) return { ok: false, port: null };
    const n = Number(trimmed);
    return Number.isInteger(n) && n >= 1 && n <= 65535
      ? { ok: true, port: n }
      : { ok: false, port: null };
  }
  if (typeof rawPort === 'number') {
    return Number.isInteger(rawPort) && rawPort >= 1 && rawPort <= 65535
      ? { ok: true, port: rawPort }
      : { ok: false, port: null };
  }
  return { ok: false, port: null };
}

/**
 * Parse text/gemini (Gemtext) into structured blocks, headings, links, list items,
 * quotes, and preformatted blocks.
 */
export function parseGemtext(bodyText) {
  const lines = String(bodyText ?? '').replace(/\r\n/g, '\n').split('\n');
  if (lines.length > 0 && lines[lines.length - 1] === '') {
    lines.pop();
  }

  const blocks = [];
  const links = [];
  const headings = [];
  const listItems = [];
  const quotes = [];
  const preformattedBlocks = [];

  let inPre = false;
  let preAlt = '';
  let preLines = [];

  for (const line of lines) {
    if (line.startsWith('```')) {
      if (!inPre) {
        inPre = true;
        preAlt = line.slice(3).trim();
        preLines = [];
      } else {
        const block = { type: 'pre', alt: preAlt, text: preLines.join('\n'), lines: [...preLines] };
        blocks.push(block);
        preformattedBlocks.push(block);
        inPre = false;
        preAlt = '';
        preLines = [];
      }
      continue;
    }

    if (inPre) {
      preLines.push(line);
      continue;
    }

    if (line.startsWith('=>')) {
      const rest = line.slice(2).trim();
      const wsIdx = rest.search(/\s/);
      const url = wsIdx === -1 ? rest : rest.slice(0, wsIdx);
      const label = wsIdx === -1 ? '' : rest.slice(wsIdx).trim();
      const item = { type: 'link', url, label };
      blocks.push(item);
      links.push(item);
    } else if (line.startsWith('###')) {
      const item = { type: 'heading', level: 3, text: line.slice(3).trim() };
      blocks.push(item);
      headings.push(item);
    } else if (line.startsWith('##')) {
      const item = { type: 'heading', level: 2, text: line.slice(2).trim() };
      blocks.push(item);
      headings.push(item);
    } else if (line.startsWith('#')) {
      const item = { type: 'heading', level: 1, text: line.slice(1).trim() };
      blocks.push(item);
      headings.push(item);
    } else if (line.startsWith('* ')) {
      const item = { type: 'list_item', text: line.slice(2).trim() };
      blocks.push(item);
      listItems.push(item);
    } else if (line.startsWith('>')) {
      const item = { type: 'quote', text: line.slice(1).trim() };
      blocks.push(item);
      quotes.push(item);
    } else {
      blocks.push({ type: 'text', text: line });
    }
  }

  if (inPre) {
    const block = { type: 'pre', alt: preAlt, text: preLines.join('\n'), lines: [...preLines], unclosed: true };
    blocks.push(block);
    preformattedBlocks.push(block);
  }

  return { blocks, links, headings, listItems, quotes, preformattedBlocks };
}

/**
 * Parse a raw Gemini response buffer (`<STATUS> <META>\r\n[BODY]`).
 */
export function parseGeminiResponse(rawBuffer) {
  const buf = Buffer.isBuffer(rawBuffer) ? rawBuffer : Buffer.from(rawBuffer ?? '');
  const fullHasAnsiEscape = !scanEscBytes(buf).clean;
  const crlfIdx = buf.indexOf('\r\n');
  if (crlfIdx === -1 || crlfIdx < 3 || crlfIdx > 1027) {
    return {
      ok: false,
      error: 'malformed_header',
      status: null,
      statusClass: null,
      category: 'malformed',
      meta: '',
      bodyBytes: buf,
      bodyText: buf.toString('utf8'),
      gemtext: null,
      hasAnsiEscape: fullHasAnsiEscape,
    };
  }

  const headerBytes = buf.subarray(0, crlfIdx);
  const headerLine = headerBytes.toString('utf8');
  const m = /^([1-6][0-9]) (.*)$/.exec(headerLine);
  if (!m) {
    return {
      ok: false,
      error: 'malformed_header',
      headerLine,
      status: null,
      statusClass: null,
      category: 'malformed',
      meta: '',
      bodyBytes: buf.subarray(crlfIdx + 2),
      bodyText: buf.subarray(crlfIdx + 2).toString('utf8'),
      gemtext: null,
      hasAnsiEscape: fullHasAnsiEscape,
    };
  }

  const status = Number(m[1]);
  const statusClass = Math.floor(status / 10);
  const meta = m[2];
  if (Buffer.byteLength(meta, 'utf8') > 1024) {
    return {
      ok: false,
      error: 'meta_too_long',
      status,
      statusClass,
      category: 'malformed',
      meta,
      bodyBytes: buf.subarray(crlfIdx + 2),
      bodyText: buf.subarray(crlfIdx + 2).toString('utf8'),
      gemtext: null,
      hasAnsiEscape: fullHasAnsiEscape,
    };
  }

  const bodyBytes = buf.subarray(crlfIdx + 2);
  const bodyText = bodyBytes.toString('utf8');
  const headerHasAnsiEscape = !scanEscBytes(headerBytes).clean;
  const bodyHasAnsiEscape = !scanEscBytes(bodyBytes).clean;
  const hasAnsiEscape = headerHasAnsiEscape || bodyHasAnsiEscape;

  let category = 'unknown';
  if (status === 10) category = 'input';
  else if (status === 11) category = 'sensitive_input';
  else if (statusClass === 1) category = 'input';
  else if (statusClass === 2) category = 'success';
  else if (status === 30) category = 'redirect_temp';
  else if (status === 31) category = 'redirect_perm';
  else if (statusClass === 3) category = 'redirect';
  else if (statusClass === 4) category = 'temporary_failure';
  else if (statusClass === 5) category = 'permanent_failure';
  else if (statusClass === 6) category = 'client_cert_required';

  const mime = statusClass === 2 ? (meta.trim() || 'text/gemini; charset=utf-8') : null;
  const gemtext = statusClass === 2 && mime && mime.toLowerCase().startsWith('text/gemini')
    ? parseGemtext(bodyText)
    : null;

  return {
    ok: true,
    error: null,
    status,
    statusClass,
    category,
    meta,
    mime,
    bodyBytes,
    bodyText,
    gemtext,
    hasAnsiEscape,
    hasEmptyBody: bodyBytes.length === 0,
  };
}

/**
 * Perform a Gemini TLS request with TOFU SHA-256 fingerprint capture and optional
 * mismatch rejection (`expectedSha256` and/or stateful `tofuStore` Map).
 */
export async function fetchGemini(opts = {}) {
  if (!opts || typeof opts !== 'object' || Array.isArray(opts)) {
    return { ok: false, error: 'missing_url', errorCode: 'missing_url' };
  }
  const {
    host = null,
    port = null,
    url,
    servername = null,
    expectedSha256 = null,
    tofuStore = null,
    clientCert = null,
    clientKey = null,
    followRedirects = false,
    maxRedirects = 5,
    timeoutMs = 5000,
    maxBytes = 4 * 1024 * 1024,
    rawRequestOverride = null,
    _hops = 0,
    _deadline = null,
  } = opts;

  if (!url && !rawRequestOverride) {
    return { ok: false, error: 'missing_url', errorCode: 'missing_url' };
  }
  if (typeof timeoutMs !== 'number' || !Number.isFinite(timeoutMs) || timeoutMs <= 0) {
    return { ok: false, error: 'invalid_timeout', errorCode: 'invalid_timeout', url };
  }
  if (servername !== null && servername !== undefined && typeof servername !== 'string') {
    return { ok: false, error: 'invalid_servername', errorCode: 'invalid_servername', url };
  }
  const deadline = _deadline ?? (Date.now() + timeoutMs);
  const remainingMs = Math.max(1, deadline - Date.now());

  let parsedHost = null;
  if (host !== null && host !== undefined) {
    if (typeof host !== 'string' || !host.trim()) {
      return { ok: false, error: 'invalid_url', errorCode: 'invalid_url', url };
    }
    const trimmedHost = host.trim();
    const hasOpen = trimmedHost.startsWith('[');
    const hasClose = trimmedHost.endsWith(']');
    if (hasOpen !== hasClose) {
      return { ok: false, error: 'invalid_url', errorCode: 'invalid_url', url };
    }
    if (hasOpen) {
      try {
        new URL(`http://${trimmedHost}/`);
      } catch {
        return { ok: false, error: 'invalid_url', errorCode: 'invalid_url', url };
      }
    }
    parsedHost = stripIpv6Brackets(trimmedHost);
    if (!parsedHost) {
      return { ok: false, error: 'invalid_url', errorCode: 'invalid_url', url };
    }
  }

  const explicitPortCheck = parseValidPort(port);
  if (!explicitPortCheck.ok) {
    return { ok: false, error: 'invalid_port', errorCode: 'invalid_port', url };
  }
  let parsedPort = explicitPortCheck.port;
  let parsedServername = servername ? stripIpv6Brackets(servername) : null;

  if (url) {
    try {
      const u = new URL(url);
      if (u.protocol !== 'gemini:') {
        return { ok: false, error: 'invalid_scheme', errorCode: 'invalid_scheme', url };
      }
      const urlHost = stripIpv6Brackets(u.hostname);
      if (!urlHost) {
        return { ok: false, error: 'invalid_url', errorCode: 'invalid_url', url };
      }
      if (u.port !== '') {
        const urlPortCheck = parseValidPort(u.port);
        if (!urlPortCheck.ok) {
          return { ok: false, error: 'invalid_port', errorCode: 'invalid_port', url };
        }
        if (parsedPort === null) parsedPort = urlPortCheck.port;
      } else if (parsedPort === null) {
        parsedPort = 1965;
      }
      if (!parsedHost) parsedHost = urlHost;
      if (!parsedServername) parsedServername = urlHost;
    } catch {
      if (!rawRequestOverride || !parsedHost || parsedPort === null) {
        return { ok: false, error: 'invalid_url', errorCode: 'invalid_url', url };
      }
    }
  }

  if (!parsedHost) {
    if (rawRequestOverride) {
      parsedHost = '127.0.0.1';
    } else {
      return { ok: false, error: 'invalid_url', errorCode: 'invalid_url', url };
    }
  }
  if (parsedPort === null) {
    parsedPort = 1965;
  }
  if (!Number.isInteger(parsedPort) || parsedPort < 1 || parsedPort > 65535) {
    return { ok: false, error: 'invalid_port', errorCode: 'invalid_port', url };
  }

  const wireUrl = rawRequestOverride ?? url;
  if (!rawRequestOverride && Buffer.byteLength(wireUrl, 'utf8') > 1024) {
    return { ok: false, error: 'url_too_long', errorCode: 'url_too_long', url };
  }

  const singleResult = await new Promise((resolve) => {
    const chunks = [];
    let totalBytes = 0;
    let settled = false;
    let fingerprint = null;
    let tofuStatus = 'unchecked';

    const tlsOpts = {
      host: parsedHost,
      port: parsedPort,
      minVersion: 'TLSv1.2',
      rejectUnauthorized: false, // Gemini uses TOFU rather than WebPKI CA chains
    };
    if (parsedServername && !/^\d+\.\d+\.\d+\.\d+$/.test(parsedServername) && !parsedServername.includes(':')) {
      tlsOpts.servername = parsedServername;
    }
    if (clientCert && clientKey) {
      tlsOpts.cert = clientCert;
      tlsOpts.key = clientKey;
    }

    let socket;
    try {
      socket = tls.connect(tlsOpts);
      socket.setTimeout(remainingMs);
    } catch (err) {
      try { socket?.destroy(); } catch { /* ignore */ }
      const code = err?.code === 'ERR_SOCKET_BAD_PORT' ? 'invalid_port' : 'connection_error';
      resolve({
        ok: false,
        error: code,
        errorCode: code,
        message: err?.message ?? String(err),
        fingerprint,
        tofuStatus,
      });
      return;
    }

    let hardTimer = null;
    const finish = (res) => {
      if (settled) return;
      settled = true;
      if (hardTimer !== null) {
        clearTimeout(hardTimer);
        hardTimer = null;
      }
      socket.destroy();
      resolve(res);
    };

    hardTimer = setTimeout(() => {
      finish({ ok: false, error: 'timeout', errorCode: 'timeout', fingerprint, tofuStatus });
    }, remainingMs);

    socket.on('secureConnect', () => {
      const peerCert = socket.getPeerCertificate(true);
      fingerprint = computeCertSha256(peerCert);
      if (!fingerprint) {
        finish({ ok: false, error: 'missing_peer_cert', tofuStatus: 'missing' });
        return;
      }

      if (expectedSha256) {
        const expectedNorm = normalizeSha256(expectedSha256);
        if (fingerprint !== expectedNorm) {
          finish({
            ok: false,
            error: 'tofu_mismatch',
            tofuStatus: 'mismatch',
            expectedSha256: expectedNorm,
            actualSha256: fingerprint,
            fingerprint,
            tofuId: `SHA256:${fingerprint}`,
          });
          return;
        }
        tofuStatus = 'matched';
      }

      if (tofuStore instanceof Map) {
        const key = `${formatHostForTofuKey(parsedHost)}:${parsedPort}`;
        if (!tofuStore.has(key)) {
          tofuStore.set(key, fingerprint);
          tofuStatus = 'first_use';
        } else {
          const prev = tofuStore.get(key);
          if (prev !== fingerprint) {
            finish({
              ok: false,
              error: 'tofu_mismatch',
              tofuStatus: 'mismatch',
              expectedSha256: prev,
              actualSha256: fingerprint,
              fingerprint,
              tofuId: `SHA256:${fingerprint}`,
            });
            return;
          }
          tofuStatus = 'matched';
        }
      }

      socket.write(`${wireUrl}\r\n`, 'utf8');
    });

    socket.on('data', (chunk) => {
      totalBytes += chunk.length;
      if (totalBytes > maxBytes) {
        finish({ ok: false, error: 'max_bytes_exceeded', fingerprint, tofuStatus });
        return;
      }
      chunks.push(chunk);
    });

    socket.on('end', () => {
      const rawBuffer = Buffer.concat(chunks);
      const parsed = parseGeminiResponse(rawBuffer);
      finish({
        ...parsed,
        url,
        host: parsedHost,
        port: parsedPort,
        fingerprint,
        sha256: fingerprint,
        tofuId: fingerprint ? `SHA256:${fingerprint}` : null,
        tofuStatus,
        hops: _hops,
      });
    });

    socket.on('timeout', () => {
      finish({ ok: false, error: 'timeout', fingerprint, tofuStatus });
    });

    socket.on('error', (err) => {
      finish({
        ok: false,
        error: err.code === 'ECONNREFUSED' ? 'connection_refused' : (err.code || err.message),
        fingerprint,
        tofuStatus,
      });
    });
  });

  if (
    singleResult.ok
    && followRedirects
    && (singleResult.status === 30 || singleResult.status === 31)
  ) {
    if (_hops >= maxRedirects) {
      return {
        ...singleResult,
        ok: false,
        error: 'too_many_redirects',
        hops: _hops + 1,
      };
    }
    let nextParsedUrl;
    try {
      nextParsedUrl = new URL(singleResult.meta.trim(), url);
    } catch {
      return {
        ...singleResult,
        ok: false,
        error: 'invalid_redirect_url',
        errorCode: 'invalid_redirect_url',
        redirectTarget: singleResult.meta.trim(),
        hops: _hops + 1,
      };
    }

    if (nextParsedUrl.protocol !== 'gemini:') {
      return {
        ...singleResult,
        ok: false,
        error: 'invalid_redirect_scheme',
        errorCode: 'invalid_redirect_scheme',
        redirectTarget: nextParsedUrl.toString(),
        hops: _hops + 1,
      };
    }

    const nextHost = stripIpv6Brackets(nextParsedUrl.hostname);
    if (!nextHost) {
      return {
        ...singleResult,
        ok: false,
        error: 'invalid_redirect_url',
        errorCode: 'invalid_redirect_url',
        redirectTarget: singleResult.meta.trim(),
        hops: _hops + 1,
      };
    }
    let nextPort = 1965;
    if (nextParsedUrl.port !== '') {
      const nextPortCheck = parseValidPort(nextParsedUrl.port);
      if (!nextPortCheck.ok) {
        return {
          ...singleResult,
          ok: false,
          error: 'invalid_redirect_url',
          errorCode: 'invalid_redirect_url',
          redirectTarget: singleResult.meta.trim(),
          hops: _hops + 1,
        };
      }
      nextPort = nextPortCheck.port;
    }
    const sameOrigin = formatHostForTofuKey(nextHost) === formatHostForTofuKey(parsedHost)
      && nextPort === parsedPort;

    return fetchGemini({
      host: nextHost,
      port: nextPort,
      url: nextParsedUrl.toString(),
      servername: sameOrigin ? parsedServername : nextHost,
      expectedSha256: sameOrigin ? expectedSha256 : null,
      tofuStore,
      clientCert: sameOrigin ? clientCert : null,
      clientKey: sameOrigin ? clientKey : null,
      followRedirects,
      maxRedirects,
      timeoutMs: Math.max(1, deadline - Date.now()),
      maxBytes,
      _hops: _hops + 1,
      _deadline: deadline,
    });
  }

  return singleResult;
}

export const geminiFetch = fetchGemini;

/**
 * Generate an ephemeral self-signed ECDSA P-256 TLS certificate in `tmpDir` via local `openssl`.
 */
export async function generateSelfSignedCert(tmpDir, cn = 'localhost') {
  const keyPath = path.join(tmpDir, `gemini-${cn}-${Date.now()}-${Math.random().toString(36).slice(2)}.key`);
  const certPath = keyPath.replace(/\.key$/, '.crt');

  await execFileAsync(
    'openssl',
    [
      'req', '-x509', '-newkey', 'ec',
      '-pkeyopt', 'ec_paramgen_curve:prime256v1',
      '-nodes', '-days', '1',
      '-subj', `/CN=${cn}`,
      '-keyout', keyPath,
      '-out', certPath,
    ],
    { env: buildToolchainEnv(), timeout: 10000 },
  );

  const key = fs.readFileSync(keyPath, 'utf8');
  const cert = fs.readFileSync(certPath, 'utf8');
  const x509 = new crypto.X509Certificate(cert);
  const fingerprint = crypto.createHash('sha256').update(x509.raw).digest('hex');

  return { key, cert, keyPath, certPath, fingerprint, tofuId: `SHA256:${fingerprint}` };
}

/**
 * Create an ephemeral loopback mock Gemini TLS server for self-tests and fixtures.
 */
export async function createMockGeminiServer({
  cert,
  key,
  requestCert = false,
  handler,
  host = '127.0.0.1',
}) {
  const x509 = new crypto.X509Certificate(cert);
  const fingerprint = crypto.createHash('sha256').update(x509.raw).digest('hex');

  const server = tls.createServer({
    cert,
    key,
    requestCert,
    rejectUnauthorized: false,
    minVersion: 'TLSv1.2',
  }, (socket) => {
    let reqBuf = '';
    socket.on('data', async (chunk) => {
      reqBuf += chunk.toString('utf8');
      const idx = reqBuf.indexOf('\r\n');
      if (idx === -1) return;
      const reqUrl = reqBuf.slice(0, idx);
      const clientPeer = requestCert ? socket.getPeerCertificate(true) : null;
      try {
        const resp = await handler(reqUrl, { socket, clientPeer });
        if (resp !== undefined && resp !== null) {
          socket.end(resp);
        } else if (!socket.writableEnded) {
          socket.end();
        }
      } catch (err) {
        socket.end(`40 Internal error: ${err.message}\r\n`);
      }
    });
  });

  const bindHost = stripIpv6Brackets(host) || '127.0.0.1';
  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, bindHost, resolve);
  });

  const addr = server.address();
  const port = typeof addr === 'object' && addr ? addr.port : 0;

  return {
    host: bindHost,
    port,
    fingerprint,
    tofuId: `SHA256:${fingerprint}`,
    server,
    async close() {
      return new Promise((resolve) => server.close(() => resolve()));
    },
  };
}
