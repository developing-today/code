// Live Runtime Compile Service Configuration & Remote Builder Transport (Finding #2 / D5).
//
// Pure ESM module (zero Node-only imports) that runs identically in Cloudflare
// Workers, browsers, and Node.js.
//
// Reads builder identity and optional remote compiler transport from Worker `env`:
// - `COMPILE_BUILDER_PUBLIC_KEY`: 64-hex Ed25519 public key (trimmed lowercase)
// - `COMPILE_BUILDER_ISOLATE`: optional 64-hex SHA-256 isolate digest
// - `COMPILE_SERVICE_SVC`: optional Cloudflare Service / Container Fetcher with `.fetch`
// - `COMPILE_SERVICE_URL`: optional `https://` remote compile endpoint URL
// - `COMPILE_SERVICE_TOKEN`: optional Bearer token for remote compile authentication
//
// Any proof returned by `remoteCompile` is ONLY a candidate; `source-compile.mjs`
// and `cartridge-compiler.mjs` ALWAYS verify the Ed25519 signature fail-closed
// against `service.builder` before admitting the compiled artifact.

export const MAX_REMOTE_ARTIFACT_BYTES = 8 * 1024 * 1024; // 8 MiB
export const MAX_REMOTE_RECORD_BYTES = 1 * 1024 * 1024; // 1 MiB
// Base64 expansion (~4/3 of 8 MiB = ~10.67 MiB) + record/JSON envelope headroom
const MAX_REMOTE_RESPONSE_BYTES = 12 * 1024 * 1024;

const HEX_64_RE = /^[0-9a-f]{64}$/;
const HEX_128_RE = /^[0-9a-f]{128}$/;

function compileServiceError(status, message, code) {
  return Object.assign(new Error(message), { status, code });
}

export function isHex64(value) {
  return typeof value === "string" && HEX_64_RE.test(value);
}

export function normalizeHex64(value) {
  if (typeof value !== "string") return null;
  const trimmed = value.trim().toLowerCase();
  return HEX_64_RE.test(trimmed) ? trimmed : null;
}

function encodeBase64Bytes(bytes) {
  const u8 = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  let raw = "";
  for (let i = 0; i < u8.length; i += 8192) {
    raw += String.fromCharCode(...u8.subarray(i, i + 8192));
  }
  return btoa(raw);
}

function decodeBase64Bytes(b64) {
  if (typeof b64 !== "string" || b64.length === 0) {
    throw compileServiceError(502, "Remote compile response missing artifact base64", "remote_compile_invalid_response");
  }
  // Quick upper-bound check before allocating decoded buffer
  if (Math.floor((b64.length * 3) / 4) > MAX_REMOTE_ARTIFACT_BYTES + 4) {
    throw compileServiceError(502, "Remote compile artifact exceeds 8 MiB limit", "remote_compile_oversized");
  }
  let bin;
  try {
    bin = atob(b64);
  } catch {
    throw compileServiceError(502, "Remote compile response contains invalid base64", "remote_compile_invalid_response");
  }
  if (bin.length === 0) {
    throw compileServiceError(502, "Remote compile response artifact is empty", "remote_compile_invalid_response");
  }
  if (bin.length > MAX_REMOTE_ARTIFACT_BYTES) {
    throw compileServiceError(502, "Remote compile artifact exceeds 8 MiB limit", "remote_compile_oversized");
  }
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i += 1) {
    out[i] = bin.charCodeAt(i);
  }
  return out;
}

function normalizeHttpsUrl(value) {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  if (!trimmed || /[\x00-\x1f\x7f]/.test(trimmed)) return null;
  let parsed;
  try {
    parsed = new URL(trimmed);
  } catch {
    return null;
  }
  if (parsed.protocol !== "https:") return null;
  if (!parsed.hostname || parsed.username || parsed.password) return null;
  return parsed.toString().replace(/\/+$/, "");
}

function normalizeBearerToken(value) {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  if (!trimmed || /[\r\n\x00-\x1f\x7f]/.test(trimmed)) return null;
  return trimmed;
}

function serializeFilesForRemote(files) {
  if (!Array.isArray(files)) return [];
  return files.map((file) => {
    const out = { path: String(file?.path ?? "") };
    if (file?.bytes instanceof Uint8Array) {
      out.base64 = encodeBase64Bytes(file.bytes);
      out.size = file.bytes.byteLength;
    } else if (typeof file?.base64 === "string") {
      out.base64 = file.base64;
    } else if (typeof file?.content === "string") {
      out.content = file.content;
    }
    if (typeof file?.sha256 === "string") {
      out.sha256 = file.sha256;
    }
    return out;
  });
}

function normalizeRemoteProofPayload(data) {
  if (!data || typeof data !== "object" || Array.isArray(data)) {
    throw compileServiceError(502, "Remote compile response must be a JSON object", "remote_compile_invalid_response");
  }

  let artifactBytes = null;
  let artifactBase64 = null;
  if (data.artifactBytes instanceof Uint8Array) {
    artifactBytes = new Uint8Array(data.artifactBytes);
  } else if (data.bytes instanceof Uint8Array) {
    artifactBytes = new Uint8Array(data.bytes);
  } else if (typeof data.base64 === "string") {
    artifactBase64 = data.base64;
    artifactBytes = decodeBase64Bytes(data.base64);
  } else if (typeof data.artifactBase64 === "string") {
    artifactBase64 = data.artifactBase64;
    artifactBytes = decodeBase64Bytes(data.artifactBase64);
  } else {
    throw compileServiceError(502, "Remote compile response missing artifact bytes/base64", "remote_compile_invalid_response");
  }

  if (artifactBytes.byteLength === 0) {
    throw compileServiceError(502, "Remote compile response artifact is empty", "remote_compile_invalid_response");
  }
  if (artifactBytes.byteLength > MAX_REMOTE_ARTIFACT_BYTES) {
    throw compileServiceError(502, "Remote compile artifact exceeds 8 MiB limit", "remote_compile_oversized");
  }
  if (!artifactBase64) {
    artifactBase64 = encodeBase64Bytes(artifactBytes);
  }

  const rawSig = typeof data.signature === "string" ? data.signature.trim().toLowerCase() : "";
  if (!HEX_128_RE.test(rawSig)) {
    throw compileServiceError(502, "Remote compile response missing valid 128-hex Ed25519 signature", "remote_compile_invalid_response");
  }

  let record;
  if (data.record !== undefined && data.record !== null) {
    if (typeof data.record !== "string" || data.record.length === 0 || data.record.length > MAX_REMOTE_RECORD_BYTES) {
      throw compileServiceError(502, "Remote compile response contains invalid proof record", "remote_compile_invalid_response");
    }
    record = data.record;
  }

  let at;
  if (data.at !== undefined && data.at !== null) {
    if (!Number.isSafeInteger(data.at) || data.at <= 0) {
      throw compileServiceError(502, "Remote compile response contains invalid timestamp", "remote_compile_invalid_response");
    }
    at = data.at;
  } else if (record) {
    try {
      const parsedRecord = JSON.parse(record);
      if (Number.isSafeInteger(parsedRecord?.at) && parsedRecord.at > 0) {
        at = parsedRecord.at;
      }
    } catch {
      // Leave `at` undefined; downstream verifier will reject malformed record fail-closed.
    }
  }

  const out = {
    bytes: artifactBytes,
    artifactBytes,
    base64: artifactBase64,
    signature: rawSig,
  };
  if (at !== undefined) out.at = at;
  if (data.builder !== undefined && data.builder !== null) {
    out.builder = typeof data.builder === "string" ? data.builder.trim().toLowerCase() : data.builder;
  }
  if (data.isolate !== undefined && data.isolate !== null) {
    out.isolate = typeof data.isolate === "string" ? data.isolate.trim().toLowerCase() : data.isolate;
  }
  if (record !== undefined) out.record = record;
  return out;
}

function hasConfiguredValue(value) {
  if (value === undefined || value === null || value === "") return false;
  return true;
}

/**
 * Resolve live compile service configuration from Worker environment bindings.
 * Returns `null` when neither a valid 64-hex `COMPILE_BUILDER_PUBLIC_KEY` nor a
 * valid remote compile transport (`COMPILE_SERVICE_SVC` or `https://` `COMPILE_SERVICE_URL`)
 * is configured, OR fail-closed (`null`) if any configured security-relevant env var
 * (`COMPILE_BUILDER_PUBLIC_KEY`, `COMPILE_BUILDER_ISOLATE`, `COMPILE_SERVICE_SVC`,
 * `COMPILE_SERVICE_URL`, `COMPILE_SERVICE_TOKEN`) is non-empty and malformed (including
 * whitespace-only or control-only strings).
 */
export function createLiveCompileService(env) {
  if (!env || typeof env !== "object") return null;

  const builder = normalizeHex64(env.COMPILE_BUILDER_PUBLIC_KEY);
  if (hasConfiguredValue(env.COMPILE_BUILDER_PUBLIC_KEY) && !builder) {
    return null;
  }
  const isolate = normalizeHex64(env.COMPILE_BUILDER_ISOLATE);
  if (hasConfiguredValue(env.COMPILE_BUILDER_ISOLATE) && !isolate) {
    return null;
  }
  const svc =
    env.COMPILE_SERVICE_SVC &&
    typeof env.COMPILE_SERVICE_SVC === "object" &&
    typeof env.COMPILE_SERVICE_SVC.fetch === "function"
      ? env.COMPILE_SERVICE_SVC
      : null;
  if (hasConfiguredValue(env.COMPILE_SERVICE_SVC) && !svc) {
    return null;
  }
  const remoteUrl = normalizeHttpsUrl(env.COMPILE_SERVICE_URL);
  if (hasConfiguredValue(env.COMPILE_SERVICE_URL) && !remoteUrl) {
    return null;
  }
  const token = normalizeBearerToken(env.COMPILE_SERVICE_TOKEN);
  if (hasConfiguredValue(env.COMPILE_SERVICE_TOKEN) && !token) {
    return null;
  }

  if (!builder && !svc && !remoteUrl) {
    return null;
  }

  const service = {
    builder,
    ...(isolate ? { isolate } : {}),
  };

  if (svc || remoteUrl) {
    service.remoteCompile = async function remoteCompile(requestPayload) {
      const reqIsolate = requestPayload?.isolate ?? isolate ?? null;
      const payload = {
        targetKind: requestPayload?.targetKind ?? null,
        systemId: requestPayload?.systemId ?? null,
        entry: requestPayload?.entry ?? null,
        files: serializeFilesForRemote(requestPayload?.files),
        plan: requestPayload?.plan ?? null,
        ...(reqIsolate ? { isolate: reqIsolate } : {}),
      };
      const headers = {
        "content-type": "application/json",
        accept: "application/json",
      };
      if (token) {
        headers.authorization = `Bearer ${token}`;
      }
      const init = {
        method: "POST",
        headers,
        body: JSON.stringify(payload),
      };

      let response;
      try {
        if (svc) {
          response = await svc.fetch("https://compile-service.internal/compile", init);
        } else {
          response = await fetch(`${remoteUrl}/compile`, init);
        }
      } catch (err) {
        throw compileServiceError(
          502,
          `Remote compile transport failed: ${err instanceof Error ? err.message : String(err)}`,
          "remote_compile_transport_error",
        );
      }

      if (!response || typeof response.status !== "number" || !response.ok) {
        const statusCode = response && typeof response.status === "number" ? response.status : 0;
        throw compileServiceError(
          502,
          `Remote compile service returned HTTP ${statusCode}`,
          "remote_compile_failed",
        );
      }

      const contentLengthHeader = response.headers?.get?.("content-length");
      if (contentLengthHeader) {
        const declaredLen = Number.parseInt(contentLengthHeader, 10);
        if (Number.isFinite(declaredLen) && declaredLen > MAX_REMOTE_RESPONSE_BYTES) {
          throw compileServiceError(502, "Remote compile response exceeds maximum size", "remote_compile_oversized");
        }
      }

      let rawText;
      try {
        rawText = await response.text();
      } catch (err) {
        throw compileServiceError(
          502,
          `Failed reading remote compile response: ${err instanceof Error ? err.message : String(err)}`,
          "remote_compile_invalid_response",
        );
      }
      if (rawText.length > MAX_REMOTE_RESPONSE_BYTES) {
        throw compileServiceError(502, "Remote compile response exceeds maximum size", "remote_compile_oversized");
      }

      let parsed;
      try {
        parsed = JSON.parse(rawText);
      } catch {
        throw compileServiceError(502, "Remote compile response is not valid JSON", "remote_compile_invalid_response");
      }

      return normalizeRemoteProofPayload(parsed);
    };
  }

  return service;
}
