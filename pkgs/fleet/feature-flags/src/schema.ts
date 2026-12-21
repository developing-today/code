/**
 * Git-backed feature-flag schema definitions, strict validation, and
 * deterministic Web-standard SHA-256 bucketing (zero dependencies).
 *
 * Ref #25909.
 */

export type FlagType = 'boolean' | 'string' | 'number' | 'object';
export type FlagState = 'ENABLED' | 'DISABLED';
export type TargetingOperator = 'eq' | 'neq' | 'in' | 'startsWith' | 'endsWith';

export type JsonPrimitive = string | number | boolean | null;
export type JsonValue = JsonPrimitive | JsonObject | JsonArray;
export interface JsonObject {
  [key: string]: JsonValue;
}
export type JsonArray = JsonValue[];

export type FlagValue = boolean | string | number | JsonObject;
export type FlagMetadata = Record<string, string | number | boolean>;

export interface TargetingCondition {
  attribute: string;
  op: TargetingOperator;
  value: JsonPrimitive | JsonPrimitive[];
}

export interface RolloutAllocation {
  variant: string;
  percentage: number;
}

export interface TargetingRule {
  id?: string;
  conditions?: TargetingCondition[];
  variant?: string;
  rollout?: RolloutAllocation[];
  salt?: string;
  bucketBy?: string;
}

export interface FlagDefinition {
  key?: string;
  description?: string;
  type: FlagType;
  state: FlagState;
  variants: Record<string, FlagValue>;
  defaultVariant: string;
  disabledVariant?: string;
  targeting?: TargetingRule[];
  metadata?: FlagMetadata;
}

export interface ValidatedFlagDefinition extends FlagDefinition {
  key: string;
  targeting: TargetingRule[];
  metadata?: FlagMetadata;
}

export interface FlagSet {
  schemaVersion: '1.0' | 1;
  flags: Record<string, FlagDefinition>;
  metadata?: FlagMetadata;
}

export interface ValidatedFlagSet {
  schemaVersion: '1.0';
  flags: Map<string, ValidatedFlagDefinition>;
  metadata?: FlagMetadata;
}

export interface ValidationIssue {
  path: string;
  message: string;
}

export type ValidationResult<T> =
  | { ok: true; value: T; errors: [] }
  | { ok: false; errors: ValidationIssue[] };

export const FORBIDDEN_KEYS: ReadonlySet<string> = new Set([
  '__proto__',
  'constructor',
  'prototype',
]);

export const CONTROL_CHAR_PATTERN = /[\u0000-\u001F\u007F-\u009F]/;
export const FLAG_KEY_PATTERN = /^[a-zA-Z0-9][a-zA-Z0-9._-]{0,127}$/;

const VALID_FLAG_TYPES: ReadonlySet<string> = new Set([
  'boolean',
  'string',
  'number',
  'object',
]);

const VALID_FLAG_STATES: ReadonlySet<string> = new Set(['ENABLED', 'DISABLED']);

const VALID_OPERATORS: ReadonlySet<string> = new Set([
  'eq',
  'neq',
  'in',
  'startsWith',
  'endsWith',
]);

const MAX_KEY_LENGTH = 128;
const MAX_ATTR_LENGTH = 256;
const MAX_SALT_LENGTH = 128;
export const MAX_JSON_DEPTH = 32;
export const MAX_IN_VALUES = 1024;
const PERCENT_EPSILON = 1e-9;

const UTF8_ENCODER = new TextEncoder();

// FIPS 180-4 SHA-256 initial hash values (first 32 bits of fractional parts of square roots of first 8 primes).
const SHA256_H0 = new Uint32Array([
  0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
  0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
]);

// FIPS 180-4 SHA-256 round constants (first 32 bits of fractional parts of cube roots of first 64 primes).
const SHA256_K = new Uint32Array([
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
  0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
  0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
  0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
  0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
  0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
]);

function rotr(value: number, shift: number): number {
  return (value >>> shift) | (value << (32 - shift));
}

/**
 * Pure synchronous FIPS 180-4 SHA-256 over UTF-8 input.
 * Runs identically in Cloudflare Workers, Node.js, Deno, Bun, and browsers
 * with zero runtime-specific imports.
 */
export function sha256Bytes(input: string): Uint8Array {
  const bytes = UTF8_ENCODER.encode(input);
  const bitLenHi = Math.floor(bytes.length / 0x20000000);
  const bitLenLo = (bytes.length << 3) >>> 0;

  const paddedLen = Math.ceil((bytes.length + 9) / 64) * 64;
  const padded = new Uint8Array(paddedLen);
  padded.set(bytes);
  padded[bytes.length] = 0x80;

  const view = new DataView(padded.buffer);
  view.setUint32(paddedLen - 8, bitLenHi, false);
  view.setUint32(paddedLen - 4, bitLenLo, false);

  const hash = new Uint32Array(SHA256_H0);
  const w = new Uint32Array(64);

  for (let offset = 0; offset < paddedLen; offset += 64) {
    for (let i = 0; i < 16; i += 1) {
      w[i] = view.getUint32(offset + i * 4, false);
    }
    for (let i = 16; i < 64; i += 1) {
      const s0 = rotr(w[i - 15], 7) ^ rotr(w[i - 15], 18) ^ (w[i - 15] >>> 3);
      const s1 = rotr(w[i - 2], 17) ^ rotr(w[i - 2], 19) ^ (w[i - 2] >>> 10);
      w[i] = (w[i - 16] + s0 + w[i - 7] + s1) >>> 0;
    }

    let a = hash[0];
    let b = hash[1];
    let c = hash[2];
    let d = hash[3];
    let e = hash[4];
    let f = hash[5];
    let g = hash[6];
    let h = hash[7];

    for (let i = 0; i < 64; i += 1) {
      const S1 = rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25);
      const ch = (e & f) ^ (~e & g);
      const temp1 = (h + S1 + ch + SHA256_K[i] + w[i]) >>> 0;
      const S0 = rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22);
      const maj = (a & b) ^ (a & c) ^ (b & c);
      const temp2 = (S0 + maj) >>> 0;

      h = g;
      g = f;
      f = e;
      e = (d + temp1) >>> 0;
      d = c;
      c = b;
      b = a;
      a = (temp1 + temp2) >>> 0;
    }

    hash[0] = (hash[0] + a) >>> 0;
    hash[1] = (hash[1] + b) >>> 0;
    hash[2] = (hash[2] + c) >>> 0;
    hash[3] = (hash[3] + d) >>> 0;
    hash[4] = (hash[4] + e) >>> 0;
    hash[5] = (hash[5] + f) >>> 0;
    hash[6] = (hash[6] + g) >>> 0;
    hash[7] = (hash[7] + h) >>> 0;
  }

  const out = new Uint8Array(32);
  const outView = new DataView(out.buffer);
  for (let i = 0; i < 8; i += 1) {
    outView.setUint32(i * 4, hash[i], false);
  }
  return out;
}

export function sha256Hex(input: string): string {
  const bytes = sha256Bytes(input);
  let hex = '';
  for (let i = 0; i < bytes.length; i += 1) {
    hex += bytes[i].toString(16).padStart(2, '0');
  }
  return hex;
}

function lengthPrefixPart(part: string): string {
  return `${UTF8_ENCODER.encode(part).byteLength}:${part}`;
}

/**
 * Deterministic rollout bucket in [0, 100) derived from the top 32 bits of
 * SHA-256 over length-prefixed UTF-8 segments
 * (`"${byteLen(flagKey)}:${flagKey}${byteLen(salt)}:${salt}${byteLen(subject)}:${subject}"`).
 * Prevents delimiter collisions (e.g. `("demo","a","b:c")` vs `("demo","a:b","c")`),
 * stays stable across all JS runtimes, distributes sequential IDs uniformly,
 * and never uses Math.random().
 */
export function computeBucketPercent(
  flagKey: string,
  salt: string,
  subject: string,
): number {
  const input =
    lengthPrefixPart(flagKey) +
    lengthPrefixPart(salt) +
    lengthPrefixPart(subject);
  const digest = sha256Bytes(input);
  const u32 = new DataView(digest.buffer).getUint32(0, false);
  return (u32 / 0x100000000) * 100;
}

export function isPlainObject(value: unknown): value is Record<string, unknown> {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) {
    return false;
  }
  const proto = Object.getPrototypeOf(value);
  return proto === Object.prototype || proto === null;
}

export function isForbiddenKey(key: string): boolean {
  return FORBIDDEN_KEYS.has(key);
}

export function hasControlChars(value: string): boolean {
  return CONTROL_CHAR_PATTERN.test(value);
}

export function isValidFlagKey(key: string): boolean {
  if (typeof key !== 'string' || key.length === 0 || key.length > MAX_KEY_LENGTH) {
    return false;
  }
  if (isForbiddenKey(key) || hasControlChars(key)) {
    return false;
  }
  if (key.includes('..')) {
    return false;
  }
  return FLAG_KEY_PATTERN.test(key);
}

function isValidAttributePath(attr: string): boolean {
  if (typeof attr !== 'string' || attr.length === 0 || attr.length > MAX_ATTR_LENGTH) {
    return false;
  }
  if (hasControlChars(attr)) {
    return false;
  }
  const segments = attr.split('.');
  for (const segment of segments) {
    if (segment.length === 0 || isForbiddenKey(segment)) {
      return false;
    }
  }
  return true;
}

function isFinitePrimitive(value: unknown): value is JsonPrimitive {
  if (value === null || typeof value === 'boolean' || typeof value === 'string') {
    return true;
  }
  return typeof value === 'number' && Number.isFinite(value);
}

function validateJsonValue(
  value: unknown,
  path: string,
  errors: ValidationIssue[],
  seen: WeakSet<object>,
  depth: number,
): boolean {
  if (depth > MAX_JSON_DEPTH) {
    errors.push({ path, message: `maximum nesting depth (${MAX_JSON_DEPTH}) exceeded` });
    return false;
  }
  if (value === null || typeof value === 'boolean' || typeof value === 'string') {
    return true;
  }
  if (typeof value === 'number') {
    if (!Number.isFinite(value)) {
      errors.push({ path, message: 'number must be finite (no NaN or Infinity)' });
      return false;
    }
    return true;
  }
  if (typeof value !== 'object') {
    errors.push({ path, message: `unsupported JSON value type: ${typeof value}` });
    return false;
  }
  if (seen.has(value)) {
    errors.push({ path, message: 'circular reference is not allowed' });
    return false;
  }
  seen.add(value);
  let valid = true;
  if (Array.isArray(value)) {
    for (let i = 0; i < value.length; i += 1) {
      if (!validateJsonValue(value[i], `${path}[${i}]`, errors, seen, depth + 1)) {
        valid = false;
      }
    }
  } else if (isPlainObject(value)) {
    for (const key of Object.keys(value)) {
      if (isForbiddenKey(key)) {
        errors.push({ path: `${path}.${key}`, message: `forbidden key "${key}"` });
        valid = false;
        continue;
      }
      if (hasControlChars(key)) {
        errors.push({ path: `${path}.${JSON.stringify(key)}`, message: 'control characters are not allowed in object keys' });
        valid = false;
        continue;
      }
      if (!validateJsonValue(value[key], `${path}.${key}`, errors, seen, depth + 1)) {
        valid = false;
      }
    }
  } else {
    errors.push({ path, message: 'only plain JSON objects and arrays are allowed' });
    valid = false;
  }
  seen.delete(value);
  return valid;
}

export function cloneJsonValue<T>(value: T): T {
  if (value === null || typeof value !== 'object') {
    return value;
  }
  if (Array.isArray(value)) {
    return value.map((item) => cloneJsonValue(item)) as unknown as T;
  }
  const out: Record<string, unknown> = Object.create(null);
  for (const key of Object.keys(value as Record<string, unknown>)) {
    out[key] = cloneJsonValue((value as Record<string, unknown>)[key]);
  }
  return out as T;
}

/**
 * Safely clone a plain JSON object using standard prototype-less keys for
 * JSON serialization compatibility (plain `{}` when emitted via Response.json).
 */
export function clonePlainObject<T>(value: T): T {
  if (value === null || typeof value !== 'object') {
    return value;
  }
  if (Array.isArray(value)) {
    return value.map((item) => clonePlainObject(item)) as unknown as T;
  }
  const out: Record<string, unknown> = {};
  for (const key of Object.keys(value as Record<string, unknown>)) {
    if (isForbiddenKey(key)) {
      continue;
    }
    out[key] = clonePlainObject((value as Record<string, unknown>)[key]);
  }
  return out as T;
}

export function canonicalJson(value: unknown): string {
  if (value === null || typeof value !== 'object') {
    return JSON.stringify(value);
  }
  if (Array.isArray(value)) {
    return `[${value.map((item) => canonicalJson(item)).join(',')}]`;
  }
  const record = value as Record<string, unknown>;
  const keys = Object.keys(record).sort();
  const entries = keys
    .filter((key) => record[key] !== undefined)
    .map((key) => `${JSON.stringify(key)}:${canonicalJson(record[key])}`);
  return `{${entries.join(',')}}`;
}

function validateMetadata(
  raw: unknown,
  path: string,
  errors: ValidationIssue[],
): FlagMetadata | undefined {
  if (raw === undefined) {
    return undefined;
  }
  if (!isPlainObject(raw)) {
    errors.push({ path, message: 'metadata must be a plain object' });
    return undefined;
  }
  const out: FlagMetadata = {};
  for (const key of Object.keys(raw)) {
    const entryPath = `${path}.${key}`;
    if (isForbiddenKey(key)) {
      errors.push({ path: entryPath, message: `forbidden key "${key}"` });
      continue;
    }
    if (key.length === 0 || key.length > MAX_KEY_LENGTH || hasControlChars(key)) {
      errors.push({ path: entryPath, message: 'invalid metadata key' });
      continue;
    }
    const val = raw[key];
    if (typeof val === 'string') {
      if (hasControlChars(val)) {
        errors.push({ path: entryPath, message: 'control characters are not allowed in metadata string values' });
        continue;
      }
      out[key] = val;
    } else if (typeof val === 'boolean') {
      out[key] = val;
    } else if (typeof val === 'number' && Number.isFinite(val)) {
      out[key] = val;
    } else {
      errors.push({ path: entryPath, message: 'metadata values must be string, boolean, or finite number' });
    }
  }
  return out;
}

function validateVariantValue(
  type: FlagType,
  value: unknown,
  path: string,
  errors: ValidationIssue[],
): boolean {
  switch (type) {
    case 'boolean':
      if (typeof value !== 'boolean') {
        errors.push({ path, message: `expected boolean variant value, got ${typeof value}` });
        return false;
      }
      return true;
    case 'string':
      if (typeof value !== 'string') {
        errors.push({ path, message: `expected string variant value, got ${typeof value}` });
        return false;
      }
      if (hasControlChars(value)) {
        errors.push({ path, message: 'control characters are not allowed in string variant values' });
        return false;
      }
      return true;
    case 'number':
      if (typeof value !== 'number' || !Number.isFinite(value)) {
        errors.push({ path, message: 'expected finite number variant value' });
        return false;
      }
      return true;
    case 'object':
      if (!isPlainObject(value)) {
        errors.push({ path, message: 'expected plain JSON object variant value' });
        return false;
      }
      return validateJsonValue(value, path, errors, new WeakSet<object>(), 0);
  }
}

function validateCondition(
  raw: unknown,
  path: string,
  errors: ValidationIssue[],
): TargetingCondition | null {
  if (!isPlainObject(raw)) {
    errors.push({ path, message: 'condition must be a plain object' });
    return null;
  }
  for (const key of Object.keys(raw)) {
    if (isForbiddenKey(key)) {
      errors.push({ path: `${path}.${key}`, message: `forbidden key "${key}"` });
      return null;
    }
  }
  const attribute = raw.attribute;
  const op = raw.op;
  const value = raw.value;

  if (typeof attribute !== 'string' || !isValidAttributePath(attribute)) {
    errors.push({ path: `${path}.attribute`, message: 'invalid targeting attribute name' });
    return null;
  }
  if (typeof op !== 'string' || !VALID_OPERATORS.has(op)) {
    errors.push({
      path: `${path}.op`,
      message: `unsupported operator "${String(op)}" (expected eq, neq, in, startsWith, or endsWith)`,
    });
    return null;
  }

  const typedOp = op as TargetingOperator;
  if (typedOp === 'in') {
    if (!Array.isArray(value) || value.length === 0) {
      errors.push({ path: `${path}.value`, message: '"in" operator requires a non-empty array' });
      return null;
    }
    if (value.length > MAX_IN_VALUES) {
      errors.push({
        path: `${path}.value`,
        message: `"in" operator array length (${value.length}) exceeds maximum (${MAX_IN_VALUES})`,
      });
      return null;
    }
    const items: JsonPrimitive[] = [];
    for (let i = 0; i < value.length; i += 1) {
      const item = value[i];
      if (!isFinitePrimitive(item)) {
        errors.push({
          path: `${path}.value[${i}]`,
          message: '"in" operator items must be string, boolean, null, or finite number',
        });
        return null;
      }
      if (typeof item === 'string' && hasControlChars(item)) {
        errors.push({
          path: `${path}.value[${i}]`,
          message: 'control characters are not allowed in targeting values',
        });
        return null;
      }
      items.push(item);
    }
    return { attribute, op: typedOp, value: items };
  }

  if (typedOp === 'startsWith' || typedOp === 'endsWith') {
    if (typeof value !== 'string' || value.length === 0 || hasControlChars(value)) {
      errors.push({
        path: `${path}.value`,
        message: `"${typedOp}" operator requires a non-empty string without control characters`,
      });
      return null;
    }
    return { attribute, op: typedOp, value };
  }

  if (!isFinitePrimitive(value)) {
    errors.push({
      path: `${path}.value`,
      message: `"${typedOp}" operator requires string, boolean, null, or finite number`,
    });
    return null;
  }
  if (typeof value === 'string' && hasControlChars(value)) {
    errors.push({
      path: `${path}.value`,
      message: 'control characters are not allowed in targeting values',
    });
    return null;
  }
  return { attribute, op: typedOp, value };
}

function validateRollout(
  raw: unknown,
  variants: Record<string, FlagValue>,
  path: string,
  errors: ValidationIssue[],
): RolloutAllocation[] | null {
  if (!Array.isArray(raw) || raw.length === 0) {
    errors.push({ path, message: 'rollout must be a non-empty array' });
    return null;
  }
  const seenVariants = new Set<string>();
  const allocations: RolloutAllocation[] = [];
  let total = 0;

  for (let i = 0; i < raw.length; i += 1) {
    const itemPath = `${path}[${i}]`;
    const item = raw[i];
    if (!isPlainObject(item)) {
      errors.push({ path: itemPath, message: 'rollout allocation must be a plain object' });
      continue;
    }
    for (const key of Object.keys(item)) {
      if (isForbiddenKey(key)) {
        errors.push({ path: `${itemPath}.${key}`, message: `forbidden key "${key}"` });
      }
    }
    const variant = item.variant;
    const percentage = item.percentage;

    if (typeof variant !== 'string' || isForbiddenKey(variant) || hasControlChars(variant)) {
      errors.push({ path: `${itemPath}.variant`, message: 'invalid rollout variant name' });
      continue;
    }
    if (!Object.hasOwn(variants, variant)) {
      errors.push({
        path: `${itemPath}.variant`,
        message: `rollout variant "${variant}" does not exist in variants`,
      });
      continue;
    }
    if (seenVariants.has(variant)) {
      errors.push({
        path: `${itemPath}.variant`,
        message: `duplicate rollout variant "${variant}"`,
      });
      continue;
    }
    seenVariants.add(variant);

    if (
      typeof percentage !== 'number' ||
      !Number.isFinite(percentage) ||
      percentage < 0 ||
      percentage > 100
    ) {
      errors.push({
        path: `${itemPath}.percentage`,
        message: 'rollout percentage must be a finite number between 0 and 100',
      });
      continue;
    }
    total += percentage;
    allocations.push({ variant, percentage });
  }

  if (total <= 0) {
    errors.push({ path, message: 'rollout percentage total must be greater than 0' });
    return null;
  }
  if (total > 100 + PERCENT_EPSILON) {
    errors.push({
      path,
      message: `rollout percentage total (${total}) exceeds 100`,
    });
    return null;
  }

  return allocations;
}

function canonicalRuleSignature(rule: TargetingRule): string {
  return canonicalJson({
    conditions: rule.conditions ?? [],
    variant: rule.variant,
    rollout: rule.rollout,
    salt: rule.salt ?? '',
    bucketBy: rule.bucketBy ?? 'targetingKey',
  });
}

/**
 * Validate a single flag definition. Returns a strictly cloned, safe
 * ValidatedFlagDefinition on success.
 */
export function validateFlagDefinition(
  flagKey: string,
  raw: unknown,
  pathPrefix = `flags.${flagKey}`,
): ValidationResult<ValidatedFlagDefinition> {
  const errors: ValidationIssue[] = [];

  if (!isValidFlagKey(flagKey)) {
    errors.push({
      path: pathPrefix,
      message: `malformed or forbidden flag key "${String(flagKey)}"`,
    });
    return { ok: false, errors };
  }

  if (!isPlainObject(raw)) {
    errors.push({ path: pathPrefix, message: 'flag definition must be a plain object' });
    return { ok: false, errors };
  }

  for (const key of Object.keys(raw)) {
    if (isForbiddenKey(key)) {
      errors.push({ path: `${pathPrefix}.${key}`, message: `forbidden key "${key}"` });
    }
  }

  if (raw.key !== undefined) {
    if (typeof raw.key !== 'string' || !isValidFlagKey(raw.key)) {
      errors.push({ path: `${pathPrefix}.key`, message: 'invalid flag key field' });
    } else if (raw.key !== flagKey) {
      errors.push({
        path: `${pathPrefix}.key`,
        message: `flag key "${raw.key}" does not match map key "${flagKey}"`,
      });
    }
  }

  let description: string | undefined;
  if (raw.description !== undefined) {
    if (typeof raw.description !== 'string' || hasControlChars(raw.description)) {
      errors.push({
        path: `${pathPrefix}.description`,
        message: 'description must be a string without control characters',
      });
    } else {
      description = raw.description;
    }
  }

  const type = raw.type;
  if (typeof type !== 'string' || !VALID_FLAG_TYPES.has(type)) {
    errors.push({
      path: `${pathPrefix}.type`,
      message: `invalid flag type "${String(type)}" (expected boolean, string, number, or object)`,
    });
  }

  const state = raw.state;
  if (typeof state !== 'string' || !VALID_FLAG_STATES.has(state)) {
    errors.push({
      path: `${pathPrefix}.state`,
      message: `invalid flag state "${String(state)}" (expected ENABLED or DISABLED)`,
    });
  }

  const validatedVariants: Record<string, FlagValue> = Object.create(null);
  if (!isPlainObject(raw.variants)) {
    errors.push({ path: `${pathPrefix}.variants`, message: 'variants must be a plain object' });
  } else {
    const variantKeys = Object.keys(raw.variants);
    if (variantKeys.length === 0) {
      errors.push({ path: `${pathPrefix}.variants`, message: 'variants must not be empty' });
    }
    for (const vKey of variantKeys) {
      const vPath = `${pathPrefix}.variants.${vKey}`;
      if (isForbiddenKey(vKey)) {
        errors.push({ path: vPath, message: `forbidden variant key "${vKey}"` });
        continue;
      }
      if (vKey.length === 0 || vKey.length > MAX_KEY_LENGTH || hasControlChars(vKey)) {
        errors.push({ path: vPath, message: 'invalid variant key' });
        continue;
      }
      const vVal = raw.variants[vKey];
      if (typeof type === 'string' && VALID_FLAG_TYPES.has(type)) {
        if (validateVariantValue(type as FlagType, vVal, vPath, errors)) {
          validatedVariants[vKey] = clonePlainObject(vVal) as FlagValue;
        }
      }
    }
  }

  const defaultVariant = raw.defaultVariant;
  if (typeof defaultVariant !== 'string' || defaultVariant.length === 0) {
    errors.push({
      path: `${pathPrefix}.defaultVariant`,
      message: 'defaultVariant is required and must be a non-empty string',
    });
  } else if (isForbiddenKey(defaultVariant) || hasControlChars(defaultVariant)) {
    errors.push({
      path: `${pathPrefix}.defaultVariant`,
      message: 'invalid defaultVariant key',
    });
  } else if (!Object.hasOwn(validatedVariants, defaultVariant)) {
    errors.push({
      path: `${pathPrefix}.defaultVariant`,
      message: `defaultVariant "${defaultVariant}" is missing from variants`,
    });
  }

  let disabledVariant: string | undefined;
  if (raw.disabledVariant !== undefined) {
    if (
      typeof raw.disabledVariant !== 'string' ||
      raw.disabledVariant.length === 0 ||
      isForbiddenKey(raw.disabledVariant) ||
      hasControlChars(raw.disabledVariant)
    ) {
      errors.push({
        path: `${pathPrefix}.disabledVariant`,
        message: 'invalid disabledVariant key',
      });
    } else if (!Object.hasOwn(validatedVariants, raw.disabledVariant)) {
      errors.push({
        path: `${pathPrefix}.disabledVariant`,
        message: `disabledVariant "${raw.disabledVariant}" is missing from variants`,
      });
    } else {
      disabledVariant = raw.disabledVariant;
    }
  }

  const validatedTargeting: TargetingRule[] = [];
  if (raw.targeting !== undefined) {
    if (!Array.isArray(raw.targeting)) {
      errors.push({ path: `${pathPrefix}.targeting`, message: 'targeting must be an array' });
    } else {
      const seenIds = new Set<string>();
      const seenSignatures = new Set<string>();

      for (let i = 0; i < raw.targeting.length; i += 1) {
        const rulePath = `${pathPrefix}.targeting[${i}]`;
        const rawRule = raw.targeting[i];
        if (!isPlainObject(rawRule)) {
          errors.push({ path: rulePath, message: 'targeting rule must be a plain object' });
          continue;
        }
        for (const key of Object.keys(rawRule)) {
          if (isForbiddenKey(key)) {
            errors.push({ path: `${rulePath}.${key}`, message: `forbidden key "${key}"` });
          }
        }

        let ruleId: string | undefined;
        if (rawRule.id !== undefined) {
          if (
            typeof rawRule.id !== 'string' ||
            rawRule.id.length === 0 ||
            rawRule.id.length > MAX_KEY_LENGTH ||
            hasControlChars(rawRule.id)
          ) {
            errors.push({ path: `${rulePath}.id`, message: 'invalid targeting rule id' });
          } else if (seenIds.has(rawRule.id)) {
            errors.push({ path: `${rulePath}.id`, message: `duplicate rule id "${rawRule.id}"` });
          } else {
            seenIds.add(rawRule.id);
            ruleId = rawRule.id;
          }
        }

        const conditions: TargetingCondition[] = [];
        if (rawRule.conditions !== undefined) {
          if (!Array.isArray(rawRule.conditions)) {
            errors.push({
              path: `${rulePath}.conditions`,
              message: 'conditions must be an array',
            });
          } else {
            for (let c = 0; c < rawRule.conditions.length; c += 1) {
              const cond = validateCondition(rawRule.conditions[c], `${rulePath}.conditions[${c}]`, errors);
              if (cond !== null) {
                conditions.push(cond);
              }
            }
          }
        }

        let salt: string | undefined;
        if (rawRule.salt !== undefined) {
          if (
            typeof rawRule.salt !== 'string' ||
            rawRule.salt.length > MAX_SALT_LENGTH ||
            hasControlChars(rawRule.salt)
          ) {
            errors.push({ path: `${rulePath}.salt`, message: 'invalid salt value' });
          } else {
            salt = rawRule.salt;
          }
        }

        let bucketBy: string | undefined;
        if (rawRule.bucketBy !== undefined) {
          if (typeof rawRule.bucketBy !== 'string' || !isValidAttributePath(rawRule.bucketBy)) {
            errors.push({ path: `${rulePath}.bucketBy`, message: 'invalid bucketBy attribute path' });
          } else {
            bucketBy = rawRule.bucketBy;
          }
        }

        const hasVariant = rawRule.variant !== undefined;
        const hasRollout = rawRule.rollout !== undefined;
        if (hasVariant === hasRollout) {
          errors.push({
            path: rulePath,
            message: 'targeting rule must specify exactly one of "variant" or "rollout"',
          });
          continue;
        }

        const rule: TargetingRule = { conditions };
        if (ruleId !== undefined) rule.id = ruleId;
        if (salt !== undefined) rule.salt = salt;
        if (bucketBy !== undefined) rule.bucketBy = bucketBy;

        if (hasVariant) {
          const variant = rawRule.variant;
          if (
            typeof variant !== 'string' ||
            variant.length === 0 ||
            isForbiddenKey(variant) ||
            hasControlChars(variant)
          ) {
            errors.push({ path: `${rulePath}.variant`, message: 'invalid rule variant key' });
            continue;
          }
          if (!Object.hasOwn(validatedVariants, variant)) {
            errors.push({
              path: `${rulePath}.variant`,
              message: `rule variant "${variant}" is missing from variants`,
            });
            continue;
          }
          rule.variant = variant;
        } else {
          const rollout = validateRollout(
            rawRule.rollout,
            validatedVariants,
            `${rulePath}.rollout`,
            errors,
          );
          if (rollout === null) {
            continue;
          }
          rule.rollout = rollout;
        }

        const sig = canonicalRuleSignature(rule);
        if (seenSignatures.has(sig)) {
          errors.push({ path: rulePath, message: 'duplicate targeting rule detected' });
          continue;
        }
        seenSignatures.add(sig);
        validatedTargeting.push(rule);
      }
    }
  }

  const metadata = validateMetadata(raw.metadata, `${pathPrefix}.metadata`, errors);

  if (errors.length > 0) {
    return { ok: false, errors };
  }

  const plainVariants: Record<string, FlagValue> = Object.create(null);
  for (const k of Object.keys(validatedVariants)) {
    plainVariants[k] = validatedVariants[k];
  }

  const validated: ValidatedFlagDefinition = {
    key: flagKey,
    type: type as FlagType,
    state: state as FlagState,
    variants: plainVariants,
    defaultVariant: defaultVariant as string,
    targeting: validatedTargeting,
  };
  if (description !== undefined) validated.description = description;
  if (disabledVariant !== undefined) validated.disabledVariant = disabledVariant;
  if (metadata !== undefined) validated.metadata = metadata;

  return { ok: true, value: validated, errors: [] };
}

/**
 * Validate a complete Git-backed FlagSet document.
 */
export function validateFlagSet(raw: unknown): ValidationResult<ValidatedFlagSet> {
  const errors: ValidationIssue[] = [];

  if (!isPlainObject(raw)) {
    return { ok: false, errors: [{ path: '$', message: 'flag set must be a plain object' }] };
  }

  for (const key of Object.keys(raw)) {
    if (isForbiddenKey(key)) {
      errors.push({ path: `$.${key}`, message: `forbidden key "${key}"` });
    }
  }

  if (raw.schemaVersion !== '1.0' && raw.schemaVersion !== 1) {
    errors.push({
      path: '$.schemaVersion',
      message: 'schemaVersion must be "1.0" or 1',
    });
  }

  const flags = new Map<string, ValidatedFlagDefinition>();
  if (!isPlainObject(raw.flags)) {
    errors.push({ path: '$.flags', message: 'flags must be a plain object' });
  } else {
    for (const key of Object.keys(raw.flags)) {
      const result = validateFlagDefinition(key, raw.flags[key], `flags.${key}`);
      if (!result.ok) {
        errors.push(...result.errors);
      } else {
        flags.set(key, result.value);
      }
    }
  }

  const metadata = validateMetadata(raw.metadata, '$.metadata', errors);

  if (errors.length > 0) {
    return { ok: false, errors };
  }

  const validated: ValidatedFlagSet = {
    schemaVersion: '1.0',
    flags,
  };
  if (metadata !== undefined) validated.metadata = metadata;

  return { ok: true, value: validated, errors: [] };
}

/**
 * Compute a stable strong HTTP ETag for a validated flag set.
 */
export function computeFlagSetEtag(flagSet: ValidatedFlagSet): string {
  const orderedFlags: Record<string, unknown> = {};
  for (const key of Array.from(flagSet.flags.keys()).sort()) {
    const def = flagSet.flags.get(key)!;
    const variantsObj: Record<string, FlagValue> = {};
    for (const vKey of Object.keys(def.variants).sort()) {
      variantsObj[vKey] = def.variants[vKey];
    }
    orderedFlags[key] = {
      key: def.key,
      type: def.type,
      state: def.state,
      variants: variantsObj,
      defaultVariant: def.defaultVariant,
      disabledVariant: def.disabledVariant,
      targeting: def.targeting,
      metadata: def.metadata,
    };
  }
  const canonical = canonicalJson({
    schemaVersion: flagSet.schemaVersion,
    flags: orderedFlags,
    metadata: flagSet.metadata,
  });
  return `"${sha256Hex(canonical)}"`;
}
