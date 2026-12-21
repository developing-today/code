/**
 * OpenTelemetry semantic-convention `feature_flag.evaluation` event formatter.
 *
 * Strictly emits allowlisted semantic-convention attributes only — never dumps
 * arbitrary evaluation context attributes, flag values, or PII.
 *
 * Ref #25909.
 */

import type { EvaluationResult } from './evaluator.ts';
import { CONTROL_CHAR_PATTERN, hasControlChars, sha256Hex } from './schema.ts';

export type OtelFeatureFlagReason =
  | 'static'
  | 'disabled'
  | 'targeting_match'
  | 'split'
  | 'default'
  | 'error';

export type OtelFeatureFlagErrorType =
  | 'flag_not_found'
  | 'invalid_context'
  | 'parse_error'
  | 'type_mismatch'
  | 'general';

export interface OtelFeatureFlagEvaluationAttributes {
  'feature_flag.key': string;
  'feature_flag.provider.name': string;
  'feature_flag.result.reason': OtelFeatureFlagReason;
  'feature_flag.variant'?: string;
  'feature_flag.context.id'?: string;
  'feature_flag.error.type'?: OtelFeatureFlagErrorType;
}

export interface OtelFeatureFlagEvaluationEvent {
  name: 'feature_flag.evaluation';
  timestamp: string;
  attributes: OtelFeatureFlagEvaluationAttributes;
}

export interface FormatEvaluationEventOptions {
  providerName?: string;
  contextId?: string;
  /**
   * When true (default), hash `contextId` with full SHA-256 (prefixed `sha256:`)
   * so raw identifiers are never written to telemetry pipelines by default.
   * Pass `false` to explicitly opt out and emit raw `contextId`.
   */
  hashContextId?: boolean;
  /**
   * Optional timestamp override (ISO-8601 string or Date) for deterministic tests.
   */
  timestamp?: string | Date;
}

export const DEFAULT_PROVIDER_NAME = 'developing-today-ofrep';

const CONTROL_CHAR_GLOBAL = new RegExp(CONTROL_CHAR_PATTERN.source, 'g');

const REASON_MAP: Readonly<Record<EvaluationResult['reason'], OtelFeatureFlagReason>> = {
  STATIC: 'static',
  DISABLED: 'disabled',
  TARGETING_MATCH: 'targeting_match',
  SPLIT: 'split',
  DEFAULT: 'default',
  ERROR: 'error',
};

const ERROR_TYPE_MAP: Readonly<Record<string, OtelFeatureFlagErrorType>> = {
  FLAG_NOT_FOUND: 'flag_not_found',
  INVALID_CONTEXT: 'invalid_context',
  PARSE_ERROR: 'parse_error',
  TYPE_MISMATCH: 'type_mismatch',
  GENERAL: 'general',
};

function resolveTimestamp(input?: string | Date): string {
  if (input instanceof Date) {
    return input.toISOString();
  }
  if (typeof input === 'string' && input.length > 0) {
    return input;
  }
  return new Date().toISOString();
}

function stripControlChars(value: string): string {
  return value.replace(CONTROL_CHAR_GLOBAL, '');
}

function sanitizeContextId(
  contextId: string | undefined,
  hashContextId: boolean,
): string | undefined {
  if (typeof contextId !== 'string' || contextId.length === 0) {
    return undefined;
  }
  if (hashContextId) {
    return `sha256:${sha256Hex(contextId)}`;
  }
  if (hasControlChars(contextId)) {
    return undefined;
  }
  return contextId;
}

/**
 * Format a single evaluation result into an OpenTelemetry
 * `feature_flag.evaluation` event containing only allowlisted attributes.
 */
export function formatEvaluationEvent(
  result: EvaluationResult,
  options: FormatEvaluationEventOptions = {},
): OtelFeatureFlagEvaluationEvent {
  const providerName =
    typeof options.providerName === 'string' &&
    options.providerName.length > 0 &&
    !hasControlChars(options.providerName)
      ? options.providerName
      : DEFAULT_PROVIDER_NAME;

  const safeKey = typeof result.key === 'string' ? stripControlChars(result.key) : '';

  const attributes: OtelFeatureFlagEvaluationAttributes = {
    'feature_flag.key': safeKey,
    'feature_flag.provider.name': providerName,
    'feature_flag.result.reason': REASON_MAP[result.reason] ?? 'error',
  };

  if (result.reason === 'ERROR') {
    attributes['feature_flag.error.type'] = ERROR_TYPE_MAP[result.errorCode] ?? 'general';
  } else if (typeof result.variant === 'string' && result.variant.length > 0) {
    const safeVariant = stripControlChars(result.variant);
    if (safeVariant.length > 0) {
      attributes['feature_flag.variant'] = safeVariant;
    }
  }

  const safeContextId = sanitizeContextId(
    options.contextId,
    options.hashContextId ?? true,
  );
  if (safeContextId !== undefined) {
    attributes['feature_flag.context.id'] = safeContextId;
  }

  return {
    name: 'feature_flag.evaluation',
    timestamp: resolveTimestamp(options.timestamp),
    attributes,
  };
}

/**
 * Format a batch of evaluation results into OpenTelemetry
 * `feature_flag.evaluation` events.
 */
export function formatBulkEvaluationEvents(
  results: readonly EvaluationResult[],
  options: FormatEvaluationEventOptions = {},
): OtelFeatureFlagEvaluationEvent[] {
  return results.map((result) => formatEvaluationEvent(result, options));
}
