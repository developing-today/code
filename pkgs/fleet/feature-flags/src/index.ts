/**
 * Public exports for `@developing-today/feature-flags`.
 *
 * Ref #25909.
 */

export {
  CONTROL_CHAR_PATTERN,
  FLAG_KEY_PATTERN,
  FORBIDDEN_KEYS,
  MAX_IN_VALUES,
  MAX_JSON_DEPTH,
  canonicalJson,
  cloneJsonValue,
  clonePlainObject,
  computeBucketPercent,
  computeFlagSetEtag,
  hasControlChars,
  isForbiddenKey,
  isPlainObject,
  isValidFlagKey,
  sha256Bytes,
  sha256Hex,
  validateFlagDefinition,
  validateFlagSet,
  type FlagDefinition,
  type FlagMetadata,
  type FlagSet,
  type FlagState,
  type FlagType,
  type FlagValue,
  type JsonArray,
  type JsonObject,
  type JsonPrimitive,
  type JsonValue,
  type RolloutAllocation,
  type TargetingCondition,
  type TargetingOperator,
  type TargetingRule,
  type ValidatedFlagDefinition,
  type ValidatedFlagSet,
  type ValidationIssue,
  type ValidationResult,
} from "./schema.ts";

export {
  FlagSchemaError,
  createFlagStore,
  createFlagStoreFromJson,
  evaluateBulk,
  evaluateFlag,
  tryCreateFlagStore,
  validateEvaluationContext,
  type BulkEvaluationResult,
  type ContextValidationResult,
  type EvaluationContext,
  type EvaluationError,
  type EvaluationErrorCode,
  type EvaluationOptions,
  type EvaluationReason,
  type EvaluationResult,
  type EvaluationSuccess,
  type FlagStore,
  type NormalizedEvaluationContext,
} from "./evaluator.ts";

export {
  DEFAULT_MAX_BODY_BYTES,
  OFREP_BULK_PATH,
  OFREP_SINGLE_PREFIX,
  handleOfrepRequest,
  type OfrepHandlerOptions,
} from "./ofrep.ts";

export {
  DEFAULT_PROVIDER_NAME,
  formatBulkEvaluationEvents,
  formatEvaluationEvent,
  type FormatEvaluationEventOptions,
  type OtelFeatureFlagErrorType,
  type OtelFeatureFlagEvaluationAttributes,
  type OtelFeatureFlagEvaluationEvent,
  type OtelFeatureFlagReason,
} from "./otel.ts";
