/**
 * Pure Web-standard OFREP v1 HTTP handler runnable directly inside
 * Cloudflare Workers (`fetch(request, env)`) and Node 22+.
 *
 * Implements:
 * - POST /ofrep/v1/evaluate/flags/{key} (single flag evaluation)
 * - POST /ofrep/v1/evaluate/flags       (bulk flag evaluation with ETag / 304)
 *
 * Ref #25909.
 */

import {
  evaluateBulk,
  evaluateFlag,
  validateEvaluationContext,
  type EvaluationContext,
  type EvaluationErrorCode,
  type FlagStore,
} from './evaluator.ts';
import {
  formatBulkEvaluationEvents,
  formatEvaluationEvent,
  type OtelFeatureFlagEvaluationEvent,
} from './otel.ts';
import {
  MAX_JSON_DEPTH,
  hasControlChars,
  isForbiddenKey,
  isPlainObject,
  isValidFlagKey,
} from './schema.ts';

export const OFREP_SINGLE_PREFIX = '/ofrep/v1/evaluate/flags/';
export const OFREP_BULK_PATH = '/ofrep/v1/evaluate/flags';
export const DEFAULT_MAX_BODY_BYTES = 64 * 1024;

export interface OfrepHandlerOptions {
  maxBodyBytes?: number;
  providerName?: string;
  hashContextId?: boolean;
  onEvaluate?: (event: OtelFeatureFlagEvaluationEvent) => void;
}

const JSON_HEADERS = {
  'content-type': 'application/json; charset=utf-8',
  'cache-control': 'no-store',
} as const;

function jsonResponse(
  body: unknown,
  status: number,
  extraHeaders?: Record<string, string>,
): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      ...JSON_HEADERS,
      ...extraHeaders,
    },
  });
}

function errorStatusForCode(code: EvaluationErrorCode): number {
  switch (code) {
    case 'FLAG_NOT_FOUND':
      return 404;
    case 'INVALID_CONTEXT':
    case 'PARSE_ERROR':
    case 'TYPE_MISMATCH':
      return 400;
    case 'GENERAL':
      return 500;
  }
}

/**
 * Safely decode and validate the URL path segment for a flag key.
 * Rejects malformed percent-encoding, encoded slashes/backslashes/NUL,
 * path traversal (`..`), control characters, and prototype-pollution keys.
 */
function decodeAndValidateFlagKey(
  rawSegment: string,
): { ok: true; key: string } | { ok: false; error: string } {
  if (rawSegment.length === 0) {
    return { ok: false, error: 'flag key must not be empty' };
  }
  if (/%(?:2f|5c|00)/i.test(rawSegment)) {
    return { ok: false, error: 'encoded path separator or NUL byte is not allowed in flag key' };
  }

  let decoded: string;
  try {
    decoded = decodeURIComponent(rawSegment);
  } catch {
    return { ok: false, error: 'malformed percent-encoding in flag key' };
  }

  if (
    decoded.length === 0 ||
    decoded.includes('/') ||
    decoded.includes('\\') ||
    decoded.includes('..') ||
    hasControlChars(decoded) ||
    isForbiddenKey(decoded) ||
    !isValidFlagKey(decoded)
  ) {
    return { ok: false, error: 'invalid flag key' };
  }

  return { ok: true, key: decoded };
}

type BodyScanError = { errorCode: 'PARSE_ERROR' | 'INVALID_CONTEXT'; errorDetails: string };

/**
 * Iteratively inspect a parsed JSON request body for prototype-pollution keys,
 * circular references, and excessive nesting depth (`> MAX_JSON_DEPTH`).
 * Iterative traversal guarantees deeply nested payloads cannot overflow the JS
 * call stack before the depth limit triggers HTTP 400.
 */
function scanRequestBody(root: unknown): BodyScanError | null {
  if (root === null || typeof root !== 'object') {
    return null;
  }

  const seen = new WeakSet<object>();
  const stack: Array<{ node: object; depth: number; exiting: boolean }> = [
    { node: root, depth: 0, exiting: false },
  ];

  while (stack.length > 0) {
    const frame = stack.pop()!;
    if (frame.exiting) {
      seen.delete(frame.node);
      continue;
    }
    if (frame.depth > MAX_JSON_DEPTH) {
      return {
        errorCode: 'PARSE_ERROR',
        errorDetails: `maximum JSON nesting depth (${MAX_JSON_DEPTH}) exceeded`,
      };
    }
    if (seen.has(frame.node)) {
      return { errorCode: 'INVALID_CONTEXT', errorDetails: 'circular reference is not allowed' };
    }

    seen.add(frame.node);
    stack.push({ node: frame.node, depth: frame.depth, exiting: true });

    if (Array.isArray(frame.node)) {
      const nextDepth = frame.depth + 1;
      for (let i = frame.node.length - 1; i >= 0; i -= 1) {
        const item = frame.node[i];
        if (item !== null && typeof item === 'object') {
          if (nextDepth > MAX_JSON_DEPTH) {
            return {
              errorCode: 'PARSE_ERROR',
              errorDetails: `maximum JSON nesting depth (${MAX_JSON_DEPTH}) exceeded`,
            };
          }
          stack.push({ node: item, depth: nextDepth, exiting: false });
        }
      }
    } else {
      const record = frame.node as Record<string, unknown>;
      const keys = Object.keys(record);
      const nextDepth = frame.depth + 1;
      for (let i = keys.length - 1; i >= 0; i -= 1) {
        const key = keys[i];
        if (isForbiddenKey(key)) {
          return { errorCode: 'INVALID_CONTEXT', errorDetails: `forbidden key "${key}"` };
        }
        const child = record[key];
        if (child !== null && typeof child === 'object') {
          if (nextDepth > MAX_JSON_DEPTH) {
            return {
              errorCode: 'PARSE_ERROR',
              errorDetails: `maximum JSON nesting depth (${MAX_JSON_DEPTH}) exceeded`,
            };
          }
          stack.push({ node: child, depth: nextDepth, exiting: false });
        }
      }
    }
  }

  return null;
}

type BodyReadResult =
  | { ok: true; text: string }
  | { ok: false; status: 400 | 413; error: string };

async function readBodyWithLimit(
  request: Request,
  maxBytes: number,
): Promise<BodyReadResult> {
  const contentLengthHeader = request.headers.get('content-length');
  if (contentLengthHeader !== null) {
    const trimmed = contentLengthHeader.trim();
    if (!/^\d+$/.test(trimmed)) {
      return { ok: false, status: 400, error: 'invalid Content-Length header' };
    }
    const declaredLength = Number(trimmed);
    if (!Number.isSafeInteger(declaredLength) || declaredLength > maxBytes) {
      return {
        ok: false,
        status: 413,
        error: `request body exceeds maximum size of ${maxBytes} bytes`,
      };
    }
  }

  if (request.body === null) {
    return { ok: true, text: '' };
  }

  const reader = request.body.getReader();
  const chunks: Uint8Array[] = [];
  let totalBytes = 0;

  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) {
        break;
      }
      if (value) {
        totalBytes += value.byteLength;
        if (totalBytes > maxBytes) {
          await reader.cancel();
          return {
            ok: false,
            status: 413,
            error: `request body exceeds maximum size of ${maxBytes} bytes`,
          };
        }
        chunks.push(value);
      }
    }
  } catch {
    return { ok: false, status: 400, error: 'failed to read request body' };
  } finally {
    reader.releaseLock();
  }

  if (totalBytes === 0) {
    return { ok: true, text: '' };
  }

  const merged = new Uint8Array(totalBytes);
  let offset = 0;
  for (const chunk of chunks) {
    merged.set(chunk, offset);
    offset += chunk.byteLength;
  }

  try {
    const text = new TextDecoder('utf-8', { fatal: true }).decode(merged);
    return { ok: true, text };
  } catch {
    return { ok: false, status: 400, error: 'request body is not valid UTF-8' };
  }
}

type ParseContextResult =
  | { ok: true; context: EvaluationContext | undefined }
  | { ok: false; errorCode: 'PARSE_ERROR' | 'INVALID_CONTEXT'; errorDetails: string };

/**
 * Normalize an OFREP v1 request body `{ context?: { targetingKey?, ... } }`.
 * Accepts both OFREP v1 flat context attributes (`{ targetingKey, tier }`) and
 * explicit nested `{ targetingKey, attributes: { tier } }`.
 */
function parseOfrepRequestBody(bodyText: string): ParseContextResult {
  if (bodyText.trim().length === 0) {
    return { ok: true, context: undefined };
  }

  let parsed: unknown;
  try {
    parsed = JSON.parse(bodyText);
  } catch {
    return { ok: false, errorCode: 'PARSE_ERROR', errorDetails: 'malformed JSON request body' };
  }

  if (!isPlainObject(parsed)) {
    return { ok: false, errorCode: 'PARSE_ERROR', errorDetails: 'request body must be a JSON object' };
  }

  const scanError = scanRequestBody(parsed);
  if (scanError !== null) {
    return { ok: false, errorCode: scanError.errorCode, errorDetails: scanError.errorDetails };
  }

  if (parsed.context === undefined) {
    return { ok: true, context: undefined };
  }

  if (!isPlainObject(parsed.context)) {
    return { ok: false, errorCode: 'INVALID_CONTEXT', errorDetails: 'context must be a plain object' };
  }

  const rawCtx = parsed.context;
  const normalizedAttributes: Record<string, unknown> = Object.create(null);

  if (rawCtx.attributes !== undefined) {
    if (!isPlainObject(rawCtx.attributes)) {
      return {
        ok: false,
        errorCode: 'INVALID_CONTEXT',
        errorDetails: 'context.attributes must be a plain object',
      };
    }
    for (const key of Object.keys(rawCtx.attributes)) {
      if (isForbiddenKey(key) || hasControlChars(key)) {
        return {
          ok: false,
          errorCode: 'INVALID_CONTEXT',
          errorDetails: 'invalid key in context.attributes',
        };
      }
      normalizedAttributes[key] = rawCtx.attributes[key];
    }
  }

  for (const key of Object.keys(rawCtx)) {
    if (key === 'targetingKey' || key === 'attributes') {
      continue;
    }
    if (isForbiddenKey(key) || hasControlChars(key)) {
      return {
        ok: false,
        errorCode: 'INVALID_CONTEXT',
        errorDetails: 'invalid key in context',
      };
    }
    if (!Object.hasOwn(normalizedAttributes, key)) {
      normalizedAttributes[key] = rawCtx[key];
    }
  }

  const candidate: EvaluationContext = {
    ...(rawCtx.targetingKey !== undefined ? { targetingKey: rawCtx.targetingKey as string } : {}),
    attributes: normalizedAttributes,
  };

  const validated = validateEvaluationContext(candidate);
  if (!validated.ok) {
    return { ok: false, errorCode: 'INVALID_CONTEXT', errorDetails: validated.error };
  }

  return { ok: true, context: candidate };
}

function parseEntityTag(raw: string): string | null {
  const trimmed = raw.trim();
  // RFC 9110 §8.8.3: weak prefix is case-sensitive "W/" with no intervening OWS.
  const value = trimmed.startsWith('W/') ? trimmed.slice(2) : trimmed;
  if (value.length < 2 || !value.startsWith('"') || !value.endsWith('"')) {
    return null;
  }
  const inner = value.slice(1, -1);
  if (inner.includes('"') || hasControlChars(inner)) {
    return null;
  }
  return value;
}

function matchesIfNoneMatch(ifNoneMatch: string | null, currentEtag: string): boolean {
  if (ifNoneMatch === null) {
    return false;
  }
  const header = ifNoneMatch.trim();
  if (header.length === 0) {
    return false;
  }
  // RFC 9110 §13.1.2: wildcard "*" is only valid as the sole field value.
  if (header === '*') {
    return true;
  }
  const normalizedTarget = parseEntityTag(currentEtag);
  if (normalizedTarget === null) {
    return false;
  }
  const parts = header.split(',');
  for (const part of parts) {
    const candidate = parseEntityTag(part);
    if (candidate !== null && candidate === normalizedTarget) {
      return true;
    }
  }
  return false;
}

function emitEvent(
  options: OfrepHandlerOptions | undefined,
  emit: () => OtelFeatureFlagEvaluationEvent,
): void {
  if (typeof options?.onEvaluate !== 'function') {
    return;
  }
  try {
    options.onEvaluate(emit());
  } catch {
    // Observability hooks must never break flag evaluation responses.
  }
}

/**
 * Pure Web-standard Request -> Response OFREP v1 handler.
 */
export async function handleOfrepRequest(
  request: Request,
  store: FlagStore,
  options: OfrepHandlerOptions = {},
): Promise<Response> {
  const maxBodyBytes =
    typeof options.maxBodyBytes === 'number' &&
    Number.isFinite(options.maxBodyBytes) &&
    options.maxBodyBytes > 0
      ? Math.floor(options.maxBodyBytes)
      : DEFAULT_MAX_BODY_BYTES;

  let url: URL;
  try {
    url = new URL(request.url);
  } catch {
    return jsonResponse(
      { reason: 'ERROR', errorCode: 'PARSE_ERROR', errorDetails: 'invalid request URL' },
      400,
    );
  }

  const pathname = url.pathname;
  const isBulk = pathname === OFREP_BULK_PATH;
  const isSingle = pathname.startsWith(OFREP_SINGLE_PREFIX);

  if (!isBulk && !isSingle) {
    return jsonResponse(
      { reason: 'ERROR', errorCode: 'GENERAL', errorDetails: 'route not found' },
      404,
    );
  }

  if (request.method.toUpperCase() !== 'POST') {
    return jsonResponse(
      {
        reason: 'ERROR',
        errorCode: 'GENERAL',
        errorDetails: `method ${request.method} not allowed; use POST`,
      },
      405,
      { allow: 'POST' },
    );
  }

  let singleFlagKey: string | undefined;
  if (isSingle) {
    const rawSegment = pathname.slice(OFREP_SINGLE_PREFIX.length);
    const decoded = decodeAndValidateFlagKey(rawSegment);
    if (!decoded.ok) {
      return jsonResponse(
        {
          reason: 'ERROR',
          errorCode: 'PARSE_ERROR',
          errorDetails: decoded.error,
        },
        400,
      );
    }
    singleFlagKey = decoded.key;
  }

  const bodyResult = await readBodyWithLimit(request, maxBodyBytes);
  if (!bodyResult.ok) {
    return jsonResponse(
      {
        ...(singleFlagKey !== undefined ? { key: singleFlagKey } : {}),
        reason: 'ERROR',
        errorCode: 'PARSE_ERROR',
        errorDetails: bodyResult.error,
      },
      bodyResult.status,
    );
  }

  const parsedContext = parseOfrepRequestBody(bodyResult.text);
  if (!parsedContext.ok) {
    return jsonResponse(
      {
        ...(singleFlagKey !== undefined ? { key: singleFlagKey } : {}),
        reason: 'ERROR',
        errorCode: parsedContext.errorCode,
        errorDetails: parsedContext.errorDetails,
      },
      400,
    );
  }

  const contextId = parsedContext.context?.targetingKey;

  if (isSingle && singleFlagKey !== undefined) {
    const result = evaluateFlag(store, singleFlagKey, parsedContext.context);
    emitEvent(options, () =>
      formatEvaluationEvent(result, {
        providerName: options.providerName,
        contextId,
        hashContextId: options.hashContextId,
      }),
    );

    if (result.reason === 'ERROR') {
      return jsonResponse(result, errorStatusForCode(result.errorCode));
    }
    return jsonResponse(result, 200);
  }

  // Bulk evaluation: check If-None-Match against the immutable store ETag.
  const ifNoneMatch = request.headers.get('if-none-match');
  if (matchesIfNoneMatch(ifNoneMatch, store.etag)) {
    return new Response(null, {
      status: 304,
      headers: {
        etag: store.etag,
        'cache-control': 'no-store',
      },
    });
  }

  const bulkResult = evaluateBulk(store, parsedContext.context);
  if (typeof options.onEvaluate === 'function') {
    try {
      const events = formatBulkEvaluationEvents(bulkResult.flags, {
        providerName: options.providerName,
        contextId,
        hashContextId: options.hashContextId,
      });
      for (const event of events) {
        emitEvent(options, () => event);
      }
    } catch {
      // Observability hooks must never break flag evaluation responses.
    }
  }

  return jsonResponse(bulkResult, 200, { etag: store.etag });
}
