var __defProp = Object.defineProperty;
var __name = (target, value) => __defProp(target, "name", { value, configurable: true });

// src/index.ts
var CACHE_SKEW_MS = 5 * 60 * 1e3;
var isolateCache = /* @__PURE__ */ new Map();
var inflight = /* @__PURE__ */ new Map();
var index_default = {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (request.method !== "GET") {
      return json({ ok: false, error: "method not allowed" }, 405);
    }
    if (url.pathname === "/health") {
      return json({ ok: true });
    }
    if (url.pathname === "/token") {
      return handleToken(url, request, env);
    }
    return json({ ok: false, error: "not found" }, 404);
  }
};
async function handleToken(url, request, env) {
  if (!env.WORKER_BEARER || !env.GH_APP_PRIVATE_KEY || !env.GH_APP_ID) {
    const missing = [
      !env.GH_APP_ID && "GH_APP_ID",
      !env.GH_APP_PRIVATE_KEY && "GH_APP_PRIVATE_KEY",
      !env.WORKER_BEARER && "WORKER_BEARER"
    ].filter(Boolean);
    return json(
      { ok: false, error: `worker not configured (missing: ${missing.join(", ")})` },
      503
    );
  }
  const auth = request.headers.get("Authorization") ?? "";
  const presented = auth.startsWith("Bearer ") ? auth.slice(7) : "";
  if (!await constantTimeEqual(presented, env.WORKER_BEARER)) {
    return json({ ok: false, error: "unauthorized" }, 401);
  }
  const installationId = resolveInstallationId(url, env);
  if (!installationId) {
    return json(
      {
        ok: false,
        error: "no installation selected: pass ?installation=<id> or ?owner=<login>, or set DEFAULT_INSTALLATION_ID"
      },
      400
    );
  }
  try {
    const cached = await getToken(env, installationId);
    return json({ token: cached.token, expires_at: cached.expires_at });
  } catch (e) {
    return json(
      { ok: false, error: e instanceof Error ? e.message : "mint failed" },
      502
    );
  }
}
__name(handleToken, "handleToken");
function resolveInstallationId(url, env) {
  const direct = url.searchParams.get("installation");
  if (direct && /^[0-9]+$/.test(direct)) return direct;
  const owner = url.searchParams.get("owner");
  if (owner && env.INSTALLATIONS_JSON) {
    try {
      const map = JSON.parse(env.INSTALLATIONS_JSON);
      const hit = map[owner] ?? map[owner.toLowerCase()];
      if (typeof hit === "number" || typeof hit === "string") {
        const id = String(hit);
        if (/^[0-9]+$/.test(id)) return id;
      }
    } catch {
    }
  }
  if (env.DEFAULT_INSTALLATION_ID && /^[0-9]+$/.test(env.DEFAULT_INSTALLATION_ID)) {
    return env.DEFAULT_INSTALLATION_ID;
  }
  return null;
}
__name(resolveInstallationId, "resolveInstallationId");
function fresh(entry) {
  return entry !== null && entry.expiresMs - Date.now() > CACHE_SKEW_MS;
}
__name(fresh, "fresh");
async function getToken(env, installationId) {
  const hit = isolateCache.get(installationId) ?? null;
  if (fresh(hit)) return hit;
  if (env.GH_CACHE_KV) {
    try {
      const raw = await env.GH_CACHE_KV.get(`token:${installationId}`);
      if (raw) {
        const parsed = JSON.parse(raw);
        if (fresh(parsed)) {
          isolateCache.set(installationId, parsed);
          return parsed;
        }
      }
    } catch {
    }
  }
  let pending = inflight.get(installationId);
  if (!pending) {
    pending = mintToken(env, installationId).then(async (minted) => {
      isolateCache.set(installationId, minted);
      if (env.GH_CACHE_KV) {
        const ttl = Math.max(
          60,
          Math.floor((minted.expiresMs - CACHE_SKEW_MS - Date.now()) / 1e3)
        );
        try {
          await env.GH_CACHE_KV.put(
            `token:${installationId}`,
            JSON.stringify(minted),
            { expirationTtl: ttl }
          );
        } catch {
        }
      }
      return minted;
    }).finally(() => {
      inflight.delete(installationId);
    });
    inflight.set(installationId, pending);
  }
  return pending;
}
__name(getToken, "getToken");
async function mintToken(env, installationId) {
  const jwt = await signAppJwt(env.GH_APP_ID, env.GH_APP_PRIVATE_KEY);
  const resp = await fetch(
    `https://api.github.com/app/installations/${installationId}/access_tokens`,
    {
      method: "POST",
      headers: {
        Authorization: `Bearer ${jwt}`,
        Accept: "application/vnd.github+json",
        "X-GitHub-Api-Version": "2022-11-28",
        "User-Agent": "fleet-gh-cache"
      },
      body: "{}"
    }
  );
  if (resp.status !== 201) {
    await resp.text().catch(() => "");
    console.log(
      JSON.stringify({
        msg: "mint failed",
        installation: installationId,
        status: resp.status
      })
    );
    throw new Error(`installation token mint failed: HTTP ${resp.status}`);
  }
  const body = await resp.json();
  if (!body.token || !body.expires_at) {
    throw new Error("mint response carried no token/expires_at");
  }
  const expiresMs = Date.parse(body.expires_at);
  if (Number.isNaN(expiresMs)) {
    throw new Error("mint response expires_at unparseable");
  }
  console.log(
    JSON.stringify({ msg: "mint ok", installation: installationId, status: 201 })
  );
  return { token: body.token, expires_at: body.expires_at, expiresMs };
}
__name(mintToken, "mintToken");
async function signAppJwt(appId, pem) {
  const now = Math.floor(Date.now() / 1e3);
  const header = base64urlEncode(
    new TextEncoder().encode(JSON.stringify({ alg: "RS256", typ: "JWT" }))
  );
  const payload = base64urlEncode(
    new TextEncoder().encode(
      JSON.stringify({ iat: now - 60, exp: now + 540, iss: appId })
    )
  );
  const signingInput = `${header}.${payload}`;
  const key = await crypto.subtle.importKey(
    "pkcs8",
    pemToPkcs8Der(pem),
    { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" },
    false,
    ["sign"]
  );
  const signature = await crypto.subtle.sign(
    "RSASSA-PKCS1-v1_5",
    key,
    new TextEncoder().encode(signingInput)
  );
  return `${signingInput}.${base64urlEncode(new Uint8Array(signature))}`;
}
__name(signAppJwt, "signAppJwt");
function pemToPkcs8Der(pem) {
  const match = pem.match(
    /-----BEGIN (RSA PRIVATE KEY|PRIVATE KEY)-----([\s\S]*?)-----END \1-----/
  );
  if (!match) throw new Error("private key PEM shape unrecognized");
  const b64 = match[2].replace(/\s+/g, "");
  const bin = atob(b64);
  const der = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) der[i] = bin.charCodeAt(i);
  if (match[1] === "PRIVATE KEY") return der.buffer;
  const algId = new Uint8Array([
    48,
    13,
    6,
    9,
    42,
    134,
    72,
    134,
    247,
    13,
    1,
    1,
    1,
    5,
    0
  ]);
  const version = new Uint8Array([2, 1, 0]);
  const octet = concat([new Uint8Array([4]), derLength(der.length), der]);
  const body = concat([version, algId, octet]);
  const seq = concat([new Uint8Array([48]), derLength(body.length), body]);
  return seq.buffer;
}
__name(pemToPkcs8Der, "pemToPkcs8Der");
function derLength(len) {
  if (len < 128) return new Uint8Array([len]);
  if (len < 256) return new Uint8Array([129, len]);
  return new Uint8Array([130, len >> 8 & 255, len & 255]);
}
__name(derLength, "derLength");
function concat(parts) {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let off = 0;
  for (const p of parts) {
    out.set(p, off);
    off += p.length;
  }
  return out;
}
__name(concat, "concat");
async function constantTimeEqual(a, b) {
  const enc = new TextEncoder();
  const [da, db] = await Promise.all([
    crypto.subtle.digest("SHA-256", enc.encode(a)),
    crypto.subtle.digest("SHA-256", enc.encode(b))
  ]);
  const va = new Uint8Array(da);
  const vb = new Uint8Array(db);
  let diff = 0;
  for (let i = 0; i < va.length; i++) diff |= va[i] ^ vb[i];
  return diff === 0;
}
__name(constantTimeEqual, "constantTimeEqual");
function base64urlEncode(data) {
  let bin = "";
  for (const byte of data) bin += String.fromCharCode(byte);
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}
__name(base64urlEncode, "base64urlEncode");
function json(body, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" }
  });
}
__name(json, "json");
export {
  index_default as default
};
//# sourceMappingURL=index.js.map
