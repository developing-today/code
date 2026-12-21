/**
 * Deterministic, fail-safe OFREP-compliant feature-flag evaluator.
 *
 * Pure Web-standard TypeScript (no Node-specific imports, zero dependencies).
 * Never throws on missing flags or invalid evaluation contexts.
 *
 * Ref #25909.
 */

import {
  clonePlainObject,
  computeBucketPercent,
  computeFlagSetEtag,
  hasControlChars,
  isForbiddenKey,
  isPlainObject,
  isValidFlagKey,
  validateFlagSet,
  type FlagMetadata,
  type FlagType,
  type FlagValue,
  type TargetingCondition,
  type TargetingRule,
  type ValidatedFlagDefinition,
  type ValidatedFlagSet,
  type ValidationIssue,
  type ValidationResult,
} from './schema.ts';

export type EvaluationReason =
  | 'STATIC'
  | 'DISABLED'
  | 'TARGETING_MATCH'
  | 'SPLIT'
  | 'DEFAULT'
  | 'ERROR';

export type EvaluationErrorCode =
  | 'FLAG_NOT_FOUND'
  | 'INVALID_CONTEXT'
  | 'PARSE_ERROR'
  | 'TYPE_MISMATCH'
  | 'GENERAL';

export interface EvaluationContext {
  targetingKey?: string;
  attributes?: Record<string, unknown>;
}

export interface NormalizedEvaluationContext {
  targetingKey?: string;
  attributes: Record<string, unknown>;
}

export interface EvaluationOptions {
  expectedType?: FlagType;
}

export interface EvaluationSuccess<T extends FlagValue = FlagValue> {
  key: string;
  value: T;
  reason: Exclude<EvaluationReason, 'ERROR'>;
  variant: string;
  metadata?: FlagMetadata;
}

export interface EvaluationError {
  key: string;
  reason: 'ERROR';
  errorCode: EvaluationErrorCode;
  errorDetails: string;
  metadata?: FlagMetadata;
}

export type EvaluationResult<T extends FlagValue = FlagValue> =
  | EvaluationSuccess<T>
  | EvaluationError;

export interface BulkEvaluationResult {
  flags: EvaluationResult[];
  metadata?: FlagMetadata;
}

export interface FlagStore {
  readonly schemaVersion: '1.0';
  readonly etag: string;
  readonly keys: readonly string[];
  readonly metadata?: FlagMetadata;
  getFlag(key: string): ValidatedFlagDefinition | undefined;
}

export class FlagSchemaError extends Error {
  readonly issues: readonly ValidationIssue[];

  constructor(issues: readonly ValidationIssue[]) {
    const summary = issues.map((issue) => `${issue.path}: ${issue.message}`).join('; ');
    super(`Invalid flag set schema: ${summary}`);
    this.name = 'FlagSchemaError';
    this.issues = issues;
  }
}

const MAX_CONTEXT_DEPTH = 16;

function cloneFlagDefinition(def: ValidatedFlagDefinition): ValidatedFlagDefinition {
  const variants: Record<string, FlagValue> = Object.create(null);
  for (const k of Object.keys(def.variants)) {
    variants[k] = clonePlainObject(def.variants[k]);
  }
  const cloned: ValidatedFlagDefinition = {
    key: def.key,
    type: def.type,
    state: def.state,
    variants,
    defaultVariant: def.defaultVariant,
    targeting: def.targeting.map((rule) => clonePlainObject(rule)),
  };
  if (def.description !== undefined) cloned.description = def.description;
  if (def.disabledVariant !== undefined) cloned.disabledVariant = def.disabledVariant;
  if (def.metadata !== undefined) cloned.metadata = { ...def.metadata };
  return cloned;
}

function buildStore(flagSet: ValidatedFlagSet): FlagStore {
  const flags = new Map<string, ValidatedFlagDefinition>();
  for (const [key, def] of flagSet.flags.entries()) {
    flags.set(key, def);
  }
  const keys = Object.freeze(Array.from(flags.keys()).sort());
  const etag = computeFlagSetEtag(flagSet);
  const metadata = flagSet.metadata ? Object.freeze({ ...flagSet.metadata }) : undefined;

  return Object.freeze({
    schemaVersion: flagSet.schemaVersion,
    etag,
    keys,
    ...(metadata !== undefined ? { metadata } : {}),
    getFlag(key: string): ValidatedFlagDefinition | undefined {
      if (typeof key !== 'string' || isForbiddenKey(key)) {
        return undefined;
      }
      const def = flags.get(key);
      return def !== undefined ? cloneFlagDefinition(def) : undefined;
    },
  });
}

/**
 * Validate a raw FlagSet without throwing.
 */
export function tryCreateFlagStore(raw: unknown): ValidationResult<FlagStore> {
  const validated = validateFlagSet(raw);
  if (!validated.ok) {
    return validated;
  }
  return { ok: true, value: buildStore(validated.value), errors: [] };
}

/**
 * Validate a raw FlagSet and return an immutable FlagStore, throwing
 * FlagSchemaError on schema violations.
 */
export function createFlagStore(raw: unknown): FlagStore {
  const result = tryCreateFlagStore(raw);
  if (!result.ok) {
    throw new FlagSchemaError(result.errors);
  }
  return result.value;
}

/**
 * Parse JSON text and build an immutable FlagStore without throwing.
 */
export function createFlagStoreFromJson(jsonText: string): ValidationResult<FlagStore> {
  if (typeof jsonText !== 'string') {
    return {
      ok: false,
      errors: [{ path: '$', message: 'flag set JSON must be a string' }],
    };
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(jsonText);
  } catch (err) {
    return {
      ok: false,
      errors: [
        {
          path: '$',
          message: `invalid JSON: ${err instanceof Error ? err.message : String(err)}`,
        },
      ],
    };
  }
  return tryCreateFlagStore(parsed);
}

function validateContextValue(
  value: unknown,
  path: string,
  seen: WeakSet<object>,
  depth: number,
): string | null {
  if (depth > MAX_CONTEXT_DEPTH) {
    return `context nesting depth exceeds ${MAX_CONTEXT_DEPTH} at ${path}`;
  }
  if (value === null || value === undefined || typeof value === 'boolean' || typeof value === 'string') {
    return null;
  }
  if (typeof value === 'number') {
    return Number.isFinite(value) ? null : `context number must be finite at ${path}`;
  }
  if (typeof value !== 'object') {
    return `unsupported context value type "${typeof value}" at ${path}`;
  }
  if (seen.has(value)) {
    return `circular reference in context at ${path}`;
  }
  seen.add(value);
  if (Array.isArray(value)) {
    for (let i = 0; i < value.length; i += 1) {
      const err = validateContextValue(value[i], `${path}[${i}]`, seen, depth + 1);
      if (err !== null) {
        seen.delete(value);
        return err;
      }
    }
  } else if (isPlainObject(value)) {
    for (const key of Object.keys(value)) {
      if (isForbiddenKey(key)) {
        seen.delete(value);
        return `forbidden context key "${key}" at ${path}`;
      }
      if (hasControlChars(key)) {
        seen.delete(value);
        return `control character in context key at ${path}`;
      }
      const err = validateContextValue(value[key], `${path}.${key}`, seen, depth + 1);
      if (err !== null) {
        seen.delete(value);
        return err;
      }
    }
  } else {
    seen.delete(value);
    return `context values must be plain objects or arrays at ${path}`;
  }
  seen.delete(value);
  return null;
}

export type ContextValidationResult =
  | { ok: true; value: NormalizedEvaluationContext }
  | { ok: false; error: string };

/**
 * Strictly validate an EvaluationContext `{ targetingKey?, attributes? }`.
 * Rejects prototype-pollution keys, control characters in keys or
 * `targetingKey`, non-finite numbers, circular references, and non-object inputs.
 */
export function validateEvaluationContext(raw: unknown): ContextValidationResult {
  if (raw === undefined) {
    return { ok: true, value: { attributes: Object.create(null) } };
  }
  if (!isPlainObject(raw)) {
    return { ok: false, error: 'evaluation context must be a plain object' };
  }
  for (const key of Object.keys(raw)) {
    if (isForbiddenKey(key)) {
      return { ok: false, error: `forbidden context key "${key}"` };
    }
    if (hasControlChars(key)) {
      return { ok: false, error: 'control character in context key' };
    }
  }

  let targetingKey: string | undefined;
  if (raw.targetingKey !== undefined) {
    if (typeof raw.targetingKey !== 'string') {
      return { ok: false, error: 'targetingKey must be a string' };
    }
    if (hasControlChars(raw.targetingKey)) {
      return { ok: false, error: 'control characters are not allowed in targetingKey' };
    }
    targetingKey = raw.targetingKey;
  }

  const attributes: Record<string, unknown> = Object.create(null);
  if (raw.attributes !== undefined) {
    if (!isPlainObject(raw.attributes)) {
      return { ok: false, error: 'context.attributes must be a plain object' };
    }
    const err = validateContextValue(raw.attributes, 'context.attributes', new WeakSet<object>(), 0);
    if (err !== null) {
      return { ok: false, error: err };
    }
    for (const key of Object.keys(raw.attributes)) {
      attributes[key] = raw.attributes[key];
    }
  }

  // Also reject stray unsafe values if a caller passed unexpected top-level keys directly.
  for (const key of Object.keys(raw)) {
    if (key === 'targetingKey' || key === 'attributes') {
      continue;
    }
    const err = validateContextValue(raw[key], `context.${key}`, new WeakSet<object>(), 0);
    if (err !== null) {
      return { ok: false, error: err };
    }
  }

  return {
    ok: true,
    value: targetingKey !== undefined ? { targetingKey, attributes } : { attributes },
  };
}

function resolveAttribute(
  context: NormalizedEvaluationContext,
  path: string,
): { found: true; value: unknown } | { found: false } {
  if (path === 'targetingKey') {
    if (context.targetingKey === undefined) {
      return { found: false };
    }
    return { found: true, value: context.targetingKey };
  }

  if (Object.hasOwn(context.attributes, path)) {
    const val = context.attributes[path];
    if (val === undefined) {
      return { found: false };
    }
    return { found: true, value: val };
  }

  const segments = path.split('.');
  let current: unknown = context.attributes;
  for (const segment of segments) {
    if (isForbiddenKey(segment) || !isPlainObject(current) || !Object.hasOwn(current, segment)) {
      return { found: false };
    }
    current = current[segment];
  }
  if (current === undefined) {
    return { found: false };
  }
  return { found: true, value: current };
}

function matchCondition(
  condition: TargetingCondition,
  context: NormalizedEvaluationContext,
): boolean {
  const resolved = resolveAttribute(context, condition.attribute);
  if (!resolved.found) {
    // Absent attributes never match, including for `neq`, avoiding fail-open bugs.
    return false;
  }
  const actual = resolved.value;

  switch (condition.op) {
    case 'eq':
      return actual === condition.value;
    case 'neq':
      return actual !== condition.value;
    case 'in':
      return Array.isArray(condition.value) && condition.value.includes(actual as string | number | boolean | null);
    case 'startsWith':
      return typeof actual === 'string' && typeof condition.value === 'string' && actual.startsWith(condition.value);
    case 'endsWith':
      return typeof actual === 'string' && typeof condition.value === 'string' && actual.endsWith(condition.value);
  }
}

function matchRule(
  rule: TargetingRule,
  flag: ValidatedFlagDefinition,
  context: NormalizedEvaluationContext,
): { matched: true; variant: string; reason: 'TARGETING_MATCH' | 'SPLIT' } | { matched: false } {
  const conditions = rule.conditions ?? [];
  for (const condition of conditions) {
    if (!matchCondition(condition, context)) {
      return { matched: false };
    }
  }

  if (rule.variant !== undefined) {
    return { matched: true, variant: rule.variant, reason: 'TARGETING_MATCH' };
  }

  if (rule.rollout !== undefined) {
    const bucketBy = rule.bucketBy ?? 'targetingKey';
    const resolved = resolveAttribute(context, bucketBy);
    if (!resolved.found) {
      return { matched: false };
    }
    let subject: string;
    if (typeof resolved.value === 'string' && resolved.value.length > 0) {
      subject = resolved.value;
    } else if (typeof resolved.value === 'number' && Number.isFinite(resolved.value)) {
      subject = String(resolved.value);
    } else {
      return { matched: false };
    }

    const bucket = computeBucketPercent(flag.key, rule.salt ?? '', subject);
    let cumulative = 0;
    for (const allocation of rule.rollout) {
      if (allocation.percentage <= 0) {
        continue;
      }
      cumulative += allocation.percentage;
      if (bucket < cumulative) {
        return { matched: true, variant: allocation.variant, reason: 'SPLIT' };
      }
    }
  }

  return { matched: false };
}

function makeErrorResult(
  key: string,
  errorCode: EvaluationErrorCode,
  errorDetails: string,
  metadata?: FlagMetadata,
): EvaluationError {
  const result: EvaluationError = {
    key,
    reason: 'ERROR',
    errorCode,
    errorDetails,
  };
  if (metadata !== undefined) {
    result.metadata = { ...metadata };
  }
  return result;
}

function makeSuccessResult<T extends FlagValue>(
  flag: ValidatedFlagDefinition,
  variant: string,
  reason: Exclude<EvaluationReason, 'ERROR'>,
): EvaluationSuccess<T> | EvaluationError {
  if (!Object.hasOwn(flag.variants, variant)) {
    return makeErrorResult(
      flag.key,
      'GENERAL',
      `resolved variant "${variant}" is missing from flag definition`,
      flag.metadata,
    );
  }
  const value = clonePlainObject(flag.variants[variant]) as T;
  const result: EvaluationSuccess<T> = {
    key: flag.key,
    value,
    reason,
    variant,
  };
  if (flag.metadata !== undefined) {
    result.metadata = { ...flag.metadata };
  }
  return result;
}

function evaluateValidatedFlag<T extends FlagValue>(
  flag: ValidatedFlagDefinition,
  context: NormalizedEvaluationContext,
  options?: EvaluationOptions,
): EvaluationResult<T> {
  if (options?.expectedType !== undefined && flag.type !== options.expectedType) {
    return makeErrorResult(
      flag.key,
      'TYPE_MISMATCH',
      `flag "${flag.key}" has type "${flag.type}", expected "${options.expectedType}"`,
      flag.metadata,
    );
  }

  if (flag.state === 'DISABLED') {
    const disabledVariant = flag.disabledVariant ?? flag.defaultVariant;
    return makeSuccessResult<T>(flag, disabledVariant, 'DISABLED');
  }

  if (flag.targeting.length === 0) {
    return makeSuccessResult<T>(flag, flag.defaultVariant, 'STATIC');
  }

  for (const rule of flag.targeting) {
    const match = matchRule(rule, flag, context);
    if (match.matched) {
      return makeSuccessResult<T>(flag, match.variant, match.reason);
    }
  }

  return makeSuccessResult<T>(flag, flag.defaultVariant, 'DEFAULT');
}

/**
 * Evaluate a single feature flag against an evaluation context.
 * Never throws on missing flags, bad keys, or invalid contexts.
 */
export function evaluateFlag<T extends FlagValue = FlagValue>(
  store: FlagStore,
  flagKey: string,
  rawContext?: EvaluationContext,
  options?: EvaluationOptions,
): EvaluationResult<T> {
  try {
    if (typeof flagKey !== 'string' || !isValidFlagKey(flagKey)) {
      return makeErrorResult(
        typeof flagKey === 'string' ? flagKey : '',
        'PARSE_ERROR',
        'malformed or forbidden flag key',
      );
    }

    const flag = store.getFlag(flagKey);
    if (flag === undefined) {
      return makeErrorResult(
        flagKey,
        'FLAG_NOT_FOUND',
        `flag "${flagKey}" was not found`,
      );
    }

    const ctxResult = validateEvaluationContext(rawContext);
    if (!ctxResult.ok) {
      return makeErrorResult(flagKey, 'INVALID_CONTEXT', ctxResult.error, flag.metadata);
    }

    return evaluateValidatedFlag<T>(flag, ctxResult.value, options);
  } catch (err) {
    return makeErrorResult(
      typeof flagKey === 'string' ? flagKey : '',
      'GENERAL',
      err instanceof Error ? err.message : 'unexpected evaluation error',
    );
  }
}

/**
 * Evaluate all flags in the store in deterministic sorted key order.
 * Never throws on invalid contexts.
 */
export function evaluateBulk(
  store: FlagStore,
  rawContext?: EvaluationContext,
): BulkEvaluationResult {
  const ctxResult = validateEvaluationContext(rawContext);
  const flags: EvaluationResult[] = [];

  for (const key of store.keys) {
    const flag = store.getFlag(key);
    if (flag === undefined) {
      continue;
    }
    if (!ctxResult.ok) {
      flags.push(makeErrorResult(key, 'INVALID_CONTEXT', ctxResult.error, flag.metadata));
      continue;
    }
    try {
      flags.push(evaluateValidatedFlag(flag, ctxResult.value));
    } catch (err) {
      flags.push(
        makeErrorResult(
          key,
          'GENERAL',
          err instanceof Error ? err.message : 'unexpected evaluation error',
          flag.metadata,
        ),
      );
    }
  }

  const out: BulkEvaluationResult = { flags };
  if (store.metadata !== undefined) {
    out.metadata = { ...store.metadata };
  }
  return out;
}
