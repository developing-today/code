export * as Generate from "./generate.js";

import {
  ai,
  AI,
  AIError,
  Media,
  Message,
  type GenerationOptionsFields,
  type LLMRequest,
  type StreamEvent,
  type TextResponse,
  type ToolChoice,
  type ToolEntryInput,
  type Usage,
  type VideoAspectRatio,
  type VideoModel,
  type VideoStatus,
} from "@opencode/ai/effect";
import type {
  DecisionRequest,
  DecisionResult,
  ImageRequest,
  ImageResult,
  VideoRequest,
} from "@opencode/schema/generate";
import { SessionID } from "@opencode/schema/session-id";
import { absurd, Cause, Context, Effect, Exit, Layer, Result, Schema, Stream } from "effect";
import { Api, RequestExecutor } from "@opencode/ai/internal";
import { makeLocationNode } from "@opencode/util/effect/app-node";
import { aiClient, requestExecutor } from "./effect/app-node-platform.js";
import { Integration } from "./integration.js";
import { ModelResolver } from "./model-resolver.js";
import { ModelRoute } from "./model-route.js";
import { ModelRouteLog } from "./model-route-log.js";
import { SessionMembershipGate } from "./session/runner/membership-gate.js";
import { MuseAttestation } from "./muse-attestation.js";
import { Model } from "./model.js";
import { ModelRetry } from "./model-retry.js";
import { SessionUsage } from "./session/usage.js";

export interface TextInput {
  readonly prompt: string;
  readonly model?: Model.Ref;
}

/** The caller-facing wire standards the façade doors speak (#1146). */
export type Dialect = "chat" | "responses" | "messages";

/**
 * One stateless chat completion for an external harness (the server's
 * OpenAI-compatible door, #1405): a full message history plus optional
 * tool definitions, resolved and executed exactly like `text` — through
 * ModelResolver (in-process route resolution) and the LLM client — with
 * no Session created or stored.
 */
export interface CompletionInput {
  readonly model?: Model.Ref;
  readonly system?: string;
  readonly messages: ReadonlyArray<Message | Message.Input>;
  readonly tools?: ReadonlyArray<ToolEntryInput>;
  readonly toolChoice?: ToolChoice.Input;
  readonly generation?: GenerationOptionsFields;
  /** The dialect of the door the call arrived through, when it arrived through one. */
  readonly dialect?: Dialect;
  /**
   * The caller's request body exactly as the door received it. Only consulted
   * by the native-shape pass-through fast path (see `passthroughDialect`):
   * when the resolved model's native dialect matches `dialect`, this body —
   * not the translated canonical request — is what the provider receives.
   */
  readonly rawBody?: string;
}

export class ModelSelectionError extends Schema.TaggedError<ModelSelectionError>()("Generate.ModelSelectionError", {
  message: Schema.String,
}) {}

export interface VideoInput {
  readonly model: Model.Ref;
  readonly prompt: string;
  readonly start?: Media.ImageAsset;
  readonly end?: Media.ImageAsset;
  readonly references?: readonly Media.Asset[];
  readonly duration?: number;
  readonly aspect?: VideoAspectRatio;
  readonly resolution?: string;
  readonly sound?: boolean;
}

/** A public video request, whose media arrives as inline files. */
export function videoInput(input: VideoRequest): VideoInput {
  return {
    ...input,
    start: input.start && Media.image(Media.base64(input.start.data, input.start.mime)),
    end: input.end && Media.image(Media.base64(input.end.data, input.end.mime)),
    references: input.references?.map((file) => Media.base64(file.data, file.mime)),
  };
}

/** A finished video. `stream` downloads it as it is read, so a long video is never held in memory. */
export interface VideoFile {
  readonly mime: string;
  readonly width?: number;
  readonly height?: number;
  readonly stream: Stream.Stream<Uint8Array, Error>;
}

export class UnavailableError extends Schema.TaggedError<UnavailableError>()("Generate.UnavailableError", {
  message: Schema.String,
  service: Schema.optional(Schema.String),
}) {}

/** A membership-gate refusal (#2253): the resolved provider's declared membership
 * caps stayed full past the bounded wait, so this candidate was never attempted.
 * Kept distinct from `UnavailableError` so the failover walk can tell "never
 * attempted, move on" from a provider failure — and so callers never mistake it
 * for the provider's own `tier_limit_exceeded` answer, which it replaces. */
export class MembershipFullError extends Schema.TaggedError<MembershipFullError>()("Generate.MembershipFullError", {
  message: Schema.String,
  service: Schema.optional(Schema.String),
}) {}

/**
 * A quota / rate-limit failure from the provider (#1441, design §2):
 * the attempt was refused because a quota is exhausted or a rate limit
 * was hit, so the façade must answer 429 — not the generic 502 — with
 * this message (which carries the provider's reset hint, when it gave
 * one) preserved verbatim. Distinguished at the Generate boundary,
 * where the provider's typed failure is still available, so HTTP
 * handlers never have to re-classify from message text.
 */
export class QuotaError extends Schema.TaggedError<QuotaError>()("Generate.QuotaError", {
  message: Schema.String,
  service: Schema.optional(Schema.String),
}) {}

/**
 * An attestation denial from the muse backend (#1443): the upstream
 * answered 403 `client_attestation_denied` despite the facade's
 * backend-scoped tool aliasing (see MuseAttestation). The muse door
 * answers this case with a CLI-door fallback and a 200; the facade has
 * no CLI door, so the denial surfaces as a distinct provider failure -
 * failover-eligible, never quota-classified, never retried against the
 * same target - and the handlers map it to the design §2 502 envelope
 * like any other upstream failure.
 */
export class AttestationError extends Schema.TaggedError<AttestationError>()("Generate.AttestationError", {
  message: Schema.String,
  service: Schema.optional(Schema.String),
}) {}

/**
 * The quota/rate-limit classification the routing and demotion
 * machinery already uses (session runner's `failureHint` /
 * `isQuotaFailure`, model-route bench hints): the provider classified
 * the failure as quota-exceeded or rate-limited, or it arrived as an
 * HTTP 429 — the status `classifyProviderFailure` maps to exactly
 * those two tags, so the status check only catches 429s a protocol
 * constructed without going through that classifier. Auth failures
 * are deliberately NOT quota: they keep their existing mapping.
 */
export const isQuotaFailure = (error: AIError): boolean =>
  error.reason._tag === "QuotaExceeded" || error.reason._tag === "RateLimit" || error.reason.http?.status === 429;

export class ModelNotFoundError extends Schema.TaggedError<ModelNotFoundError>()("Generate.ModelNotFoundError", {
  providerID: Schema.String,
  modelID: Schema.String,
  message: Schema.String,
}) {}

/** The model exists but cannot serve this request, such as a chat model asked for images. */
export class UnsupportedModelError extends Schema.TaggedError<UnsupportedModelError>()(
  "Generate.UnsupportedModelError",
  {
    providerID: Schema.String,
    modelID: Schema.String,
    capability: Schema.String,
    message: Schema.String,
  },
) {}

export class InvalidRequestError extends Schema.TaggedError<InvalidRequestError>()("Generate.InvalidRequestError", {
  message: Schema.String,
  field: Schema.optional(Schema.String),
}) {}

export const ProviderFailure = Schema.Literals([
  "authentication",
  "rate_limit",
  "content_filter",
  "invalid_request",
  "overloaded",
  "provider",
]);

/** The provider rejected or failed the request after it was sent. */
export class ProviderRequestError extends Schema.TaggedError<ProviderRequestError>()("Generate.ProviderRequestError", {
  providerID: Schema.String,
  reason: ProviderFailure,
  message: Schema.String,
  status: Schema.optional(Schema.Int),
  retryAfterMs: Schema.optional(Schema.Int),
}) {}

export type Error =
  | ModelNotFoundError
  | UnsupportedModelError
  | InvalidRequestError
  | ProviderRequestError
  | UnavailableError;

/** What the OpenAI-compatible doors' `complete` and `stream` fail with. */
export type CompletionError =
  | ModelSelectionError
  | UnavailableError
  | MembershipFullError
  | QuotaError
  | AttestationError;

export interface Interface {
  /** One stateless completion for the OpenAI-compatible doors (#1405), with route failover and ledgering. */
  readonly complete: (input: CompletionInput) => Effect.Effect<TextResponse, CompletionError>;
  readonly stream: (input: CompletionInput) => Stream.Stream<StreamEvent, AIError | CompletionError>;
  readonly text: (input: TextInput) => Effect.Effect<string, Error>;
  readonly image: (input: ImageRequest) => Effect.Effect<ImageResult, Error>;
  readonly decisions: (input: DecisionRequest) => Effect.Effect<DecisionResult, Error>;
  /**
   * A video is a job: `start` submits it and returns the provider's job ID, which `status`, `result` and `cancel` read.
   * `result` returns every video the job made, at least one.
   */
  readonly video: {
    readonly start: (input: VideoInput) => Effect.Effect<{ readonly id: string }, Error>;
    readonly status: (model: Model.Ref, id: string) => Effect.Effect<VideoStatus, Error>;
    readonly result: (model: Model.Ref, id: string) => Effect.Effect<readonly VideoFile[], Error>;
    /** Fails with `InvalidRequestError` when the provider has no way to cancel a job. */
    readonly cancel: (model: Model.Ref, id: string) => Effect.Effect<void, Error>;
  };
}

export class Service extends Context.Service<Service, Interface>()("@opencode/Generate") {}

// Image and decision clients are built here, on the shared request executor, so only Generate depends on them.
/**
 * The native dialect each wire protocol serves, for the protocols whose wire
 * shape IS one of the door dialects (spec §3, PR #1156): the protocol's body
 * is built directly on that dialect's fields and its stream is that dialect's
 * grammar, so a caller's payload in the dialect is a payload the provider
 * already speaks. Vendor variants qualify only where that holds exactly
 * (e.g. `alibaba-chat`/`zai-chat` reuse the OpenAI chat body fields and
 * stream; `meta-responses`/`xai-responses` reuse the Open Responses body).
 * Protocols with their own wire shape (gemini, bedrock-converse, cohere-chat,
 * mistral-chat, …) are absent: no declared native dialect means mismatch —
 * the safe default is translation.
 */
const NATIVE_DIALECTS: ReadonlyMap<string, Dialect> = new Map([
  ["openai-chat", "chat"],
  ["alibaba-chat", "chat"],
  ["zai-chat", "chat"],
  ["venice-chat", "chat"],
  ["open-responses", "responses"],
  ["openai-responses", "responses"],
  ["meta-responses", "responses"],
  ["xai-responses", "responses"],
  ["alibaba-responses", "responses"],
  ["anthropic-messages", "messages"],
  ["alibaba-messages", "messages"],
  ["meta-messages", "messages"],
  ["zai-messages", "messages"],
]);

/** The provider endpoint path each door dialect targets, when the route declares a plain path. */
const DOOR_PATHS: Readonly<Record<Dialect, string>> = {
  chat: "/chat/completions",
  responses: "/responses",
  messages: "/messages",
};

/**
 * Whether a call that arrived in `dialect` may take the native-shape
 * pass-through fast path against this resolved model (spec §3): the match is
 * judged against the resolved concrete model, after route selection. Any
 * doubt is a mismatch — an undeclared protocol dialect, a transport that is
 * not the HTTP JSON transport (a WebSocket-only route cannot take an HTTP
 * body verbatim), or a declared endpoint path that does not end at the
 * dialect's own path all fall back to translation, unchanged.
 */
export const passthroughDialect = (
  resolved: ModelResolver.Resolved,
  dialect: Dialect | undefined,
): Dialect | undefined => {
  if (dialect === undefined) return undefined;
  const api = Api.record(resolved.model.api);
  if (NATIVE_DIALECTS.get(api.protocol.id) !== dialect) return undefined;
  if (api.transport.id !== "http-json") return undefined;
  const path = api.path;
  if (typeof path === "string" && !path.endsWith(DOOR_PATHS[dialect])) return undefined;
  return dialect;
};

const isWhitespace = (char: string | undefined) => char === " " || char === "\t" || char === "\n" || char === "\r";

/** End index (exclusive) of the JSON string starting at `start` (a `"`), or -1 when unterminated. */
const stringEnd = (raw: string, start: number): number => {
  for (let index = start + 1; index < raw.length; index++) {
    if (raw[index] === "\\") index++;
    else if (raw[index] === '"') return index + 1;
  }
  return -1;
};

/** End index (exclusive) of the JSON value starting at `start`, or -1 when malformed. */
const valueEnd = (raw: string, start: number): number => {
  const char = raw[start];
  if (char === '"') return stringEnd(raw, start);
  if (char === "{" || char === "[") {
    const open = char;
    const close = open === "{" ? "}" : "]";
    let depth = 0;
    for (let index = start; index < raw.length; index++) {
      const current = raw[index];
      if (current === '"') {
        const end = stringEnd(raw, index);
        if (end === -1) return -1;
        index = end - 1;
      } else if (current === open) depth++;
      else if (current === close) {
        depth--;
        if (depth === 0) return index + 1;
      }
    }
    return -1;
  }
  let index = start;
  while (
    index < raw.length &&
    !isWhitespace(raw[index]) &&
    raw[index] !== "," &&
    raw[index] !== "}" &&
    raw[index] !== "]"
  )
    index++;
  return index > start ? index : -1;
};

/**
 * The pass-through body: the caller's raw body with exactly two fields
 * adapted, every other byte — provider extensions, field order, whitespace —
 * untouched.
 *
 * - `model` is replaced with the resolved concrete model's upstream ID. It
 *   is a façade-local selector (a route name or caller-facing ref), never
 *   the upstream's ID (spec §3: the single named exception to verbatim).
 * - `stream` is set to `true` when the caller did not already send
 *   `stream: true` (a `false` value is rewritten in place; an absent field
 *   is inserted after the opening brace). This codebase's provider layer is
 *   SSE-only on the wire — every protocol body hardcodes `stream: true` and
 *   non-streaming responses are folded from the stream — so a verbatim
 *   `stream: false` body would be unanswerable by the transport that must
 *   carry it. The door's streaming/non-streaming shape is unaffected: it is
 *   decided by what the caller asked the door for, not by this field.
 *
 * Returns undefined when the body cannot be adapted faithfully (not a JSON
 * object, no string `model` field, a duplicate `model` field, or a
 * non-boolean `stream`): any doubt falls back to the translation path.
 */
export const rewriteRawBody = (raw: string, modelID: string): string | undefined => {
  let index = 0;
  while (isWhitespace(raw[index])) index++;
  if (raw[index] !== "{") return undefined;
  const insertAt = index + 1;
  index++;
  const edits: Array<{ start: number; end: number; text: string }> = [];
  let modelSeen = false;
  let streamSeen = false;
  while (true) {
    while (isWhitespace(raw[index])) index++;
    if (raw[index] === "}") break;
    if (raw[index] !== '"') return undefined;
    const keyStart = index;
    const keyEnd = stringEnd(raw, index);
    if (keyEnd === -1) return undefined;
    let key: unknown;
    try {
      key = JSON.parse(raw.slice(keyStart, keyEnd));
    } catch {
      return undefined;
    }
    index = keyEnd;
    while (isWhitespace(raw[index])) index++;
    if (raw[index] !== ":") return undefined;
    index++;
    while (isWhitespace(raw[index])) index++;
    const start = index;
    const end = valueEnd(raw, start);
    if (end === -1) return undefined;
    if (key === "model") {
      if (modelSeen || raw[start] !== '"') return undefined;
      modelSeen = true;
      let current: unknown;
      try {
        current = JSON.parse(raw.slice(start, end));
      } catch {
        return undefined;
      }
      if (current !== modelID) edits.push({ start, end, text: JSON.stringify(modelID) });
    } else if (key === "stream") {
      streamSeen = true;
      const value = raw.slice(start, end);
      if (value === "false") edits.push({ start, end, text: "true" });
      else if (value !== "true") return undefined;
    }
    index = end;
    while (isWhitespace(raw[index])) index++;
    if (raw[index] === ",") {
      index++;
      continue;
    }
    if (raw[index] === "}") break;
    return undefined;
  }
  if (!modelSeen) return undefined;
  if (!streamSeen) edits.push({ start: insertAt, end: insertAt, text: `"stream":true,` });
  const ordered = edits.toSorted((left, right) => right.start - left.start);
  let result = raw;
  for (const edit of ordered) result = result.slice(0, edit.start) + edit.text + result.slice(edit.end);
  return result;
};

/**
 * Whether a provider failure is a shape-class rejection (spec §3): the
 * provider answered 400/422 with a dialect error. Quota and auth failures
 * carry their own error tags, so they never match — they follow the ordinary
 * demotion/failover path, never the translation retry.
 */
export const isShapeRejection = (error: AIError): boolean => {
  const status = error.reason.http?.status;
  return error.reason._tag === "InvalidRequest" && (status === 400 || status === 422);
};

/**
 * Compose a route's carried system prompt with the caller's own system text
 * (#1413): the route prompt leads, separated by a blank line — the exact
 * composition the design-code door applied to its persona prompt — and a
 * caller with no system text gets the route prompt alone. An undefined route
 * prompt leaves the caller's text untouched.
 */
export const applyRouteSystem = (
  routeSystem: string | undefined,
  callerSystem: string | undefined,
): string | undefined =>
  routeSystem === undefined ? callerSystem : callerSystem ? `${routeSystem}\n\n${callerSystem}` : routeSystem;

export const layer = Layer.effect(
  Service,
  Effect.gen(function* () {
    const llm = yield* AI.Service;
    const resolver = yield* ModelResolver.Service;
    const models = yield* Model.Service;
    const executor = yield* RequestExecutor.Service;

    const resolve = Effect.fn("Generate.resolve")(function* (requested?: Model.Ref) {
      const resolved = yield* resolver.resolve(requested).pipe(
        Effect.catchTag("SessionRunnerModel.RouteUnavailableError", (error) =>
          Effect.fail(new UnavailableError({ message: error.message, service: ModelRoute.PROVIDER_ID })),
        ),
        Effect.catchTag(
          [
            "SessionRunnerModel.VariantUnavailableError",
            "SessionRunnerModel.UnsupportedPackageError",
            "SessionRunnerModel.ModelConfigurationError",
            "SessionRunnerModel.ModelInitializationError",
            "SessionRunnerModel.UnresolvedProviderVariablesError",
            "SessionRunnerModel.UnsupportedCompactionError",
            "SessionRunnerModel.AliasResolutionError",
            "SessionRunnerModel.UnsupportedTierError",
            "SessionRunnerModel.TierLimitExceededError",
          ],
          (error) => {
            const mapped: CompletionError = requested
              ? new ModelSelectionError({ message: error.message })
              : new UnavailableError({
                  message: error.message,
                  service:
                    error._tag === "SessionRunnerModel.UnsupportedTierError" ||
                    error._tag === "SessionRunnerModel.TierLimitExceededError"
                      ? ModelRoute.PROVIDER_ID
                      : error.providerID,
                });
            return Effect.fail(mapped);
          },
        ),
      );
      if (!resolved)
        return yield* new ModelSelectionError({
          message: requested
            ? `Model unavailable: ${requested.providerID}/${requested.id}`
            : "No model specified and no supported model is available",
        });
      return resolved;
    });

    const canonicalRequest = (resolved: ModelResolver.Resolved, input: CompletionInput, rawBody?: string) =>
      ai.request({
        ...input.generation,
        model: resolved.model,
        system: input.system,
        messages: input.messages,
        tools: input.tools,
        toolChoice: input.toolChoice,
        // Gateways require session attribution even for a stateless call; no Session is stored.
        http: {
          headers: { "x-opencode-session": SessionID.create() },
          ...(rawBody === undefined ? {} : { rawBody }),
        },
      });

    // The pass-through fast path (spec §3): on a dialect match the caller's
    // raw body, rewritten only as `rewriteRawBody` documents, is the body
    // the provider receives. Route selection has already happened above —
    // the same resolver, gates and demotion as the translated path — and
    // the attempt below is ledgered identically whichever path runs.
    // A route's carried system prompt (#1413) leads the caller's own system
    // text and suppresses the fast path: a verbatim body cannot carry a
    // prompt the caller never sent, so a persona route always runs the
    // translated path.
    const buildFor = (resolved: ModelResolver.Resolved, input: CompletionInput) => {
      const routeSystem = resolved.routing?.system;
      const withSystem =
        routeSystem === undefined ? input : { ...input, system: applyRouteSystem(routeSystem, input.system) };
      // Muse attestation aliasing (#1443): judged against each resolved
      // candidate, exactly like the pass-through match — only the muse
      // backend (provider `meta`) is subject to Meta's subscription-key
      // attestation gate, so only a muse candidate's shell/bash tool
      // names are presented upstream under the door's aliases, on the
      // translated input and on the raw pass-through body alike. Every
      // other candidate keeps the design §9.1 rule: tool names
      // preserved verbatim. The messages dialect is the door's absent
      // front and is never aliased.
      const museTarget =
        String(resolved.ref.providerID) === MuseAttestation.PROVIDER_ID && input.dialect !== "messages";
      const attestation = museTarget ? MuseAttestation.plan(MuseAttestation.toolNames(withSystem.tools)) : undefined;
      const effective = attestation ? MuseAttestation.aliasInput(withSystem, attestation) : withSystem;
      const rawBody =
        attestation && withSystem.rawBody !== undefined && (input.dialect === "chat" || input.dialect === "responses")
          ? (MuseAttestation.aliasRawBody(withSystem.rawBody, input.dialect, attestation) ?? withSystem.rawBody)
          : withSystem.rawBody;
      const raw =
        routeSystem === undefined && rawBody !== undefined && passthroughDialect(resolved, input.dialect) !== undefined
          ? rewriteRawBody(rawBody, String(resolved.model.id))
          : undefined;
      return { resolved, raw, effective, request: canonicalRequest(resolved, effective, raw), attestation, museTarget };
    };

    const build = Effect.fn("Generate.build")(function* (input: CompletionInput) {
      const resolved = yield* resolve(input.model);
      return buildFor(resolved, input);
    });

    const unavailable =
      (resolved: ModelResolver.Resolved, museTarget = false) =>
      (error: AIError): CompletionError =>
        museTarget && MuseAttestation.isAttestationDenial(error)
          ? new AttestationError({ message: error.message, service: resolved.ref.providerID })
          : isQuotaFailure(error)
            ? new QuotaError({ message: error.message, service: resolved.ref.providerID })
            : new UnavailableError({ message: error.message, service: resolved.ref.providerID });

    const observe = (resolved: ModelResolver.Resolved) =>
      ModelRouteLog.observer(
        {
          routeID: resolved.routing?.routeID ?? "",
          providerID: resolved.ref.providerID,
          modelID: resolved.ref.id,
          variant: resolved.ref.variant,
          credentialID: resolved.servingCredentialID ?? resolved.routing?.credentialID,
          startedAt: Date.now(),
        },
        (snapshot) => ModelRoute.observeRateLimit(resolved.ref, snapshot, Date.now(), resolved.routing?.credentialID),
      );

    const tokensOf = (usage: Usage | undefined) => (usage === undefined ? undefined : SessionUsage.tokens(usage));

    /** One ledgered attempt against a resolved model (spec §7): every façade
     * attempt lands in route_attempt with usage accounting, session_id NULL,
     * exactly as a session attempt does — pass-through attempts included. */
    const attempt = Effect.fn("Generate.attempt")(function* (
      resolved: ModelResolver.Resolved,
      request: LLMRequest,
      oneShot = false,
    ): Generator<Effect.Effect<any, any, any>, TextResponse, any> {
      const observed = observe(resolved);
      const started = Date.now();
      // Membership gate (#2253): a capped provider meters this start against its
      // shared account; past the bounded wait the attempt fails as unavailable so
      // the failover walk below moves to the next candidate instead of spending
      // a request the provider would refuse. The slot releases when the call
      // settles, on every exit.
      const gated = yield* SessionMembershipGate.gate({
        membership: resolved.membership,
        routeID: resolved.routing?.routeID ?? "",
        lastResort: false,
      });
      if (gated === undefined)
        return yield* new MembershipFullError({
          message: `Membership caps reached for ${resolved.ref.providerID}; failing over`,
          service: resolved.ref.providerID,
        });
      // Plain text requests retry what the provider never received (ModelRetry.retryOneShot); the doors don't.
      const call = llm.generate(request, observed.options({}));
      const done = (oneShot ? call.pipe(ModelRetry.retryOneShot) : call).pipe(
        Effect.onExit((exit) =>
          Effect.sync(() => {
            const tokens = Exit.isSuccess(exit) ? tokensOf(exit.value.usage) : undefined;
            observed.done(Exit.isSuccess(exit) ? "success" : Exit.hasInterrupts(exit) ? "interrupted" : "failure", {
              failure: Exit.isSuccess(exit) ? undefined : Cause.squash(exit.cause),
              outputStarted: Exit.isSuccess(exit) && Message.text(exit.value.message).length > 0,
              firstOutputAt: Exit.isSuccess(exit) ? started : undefined,
              tokens,
            });
            if (tokens) ModelRoute.recordRequest(resolved.ref, tokens);
          }),
        ),
      );
      return yield* done.pipe(
        Effect.ensuring(Effect.sync(() => SessionMembershipGate.release(resolved.membership, gated))),
      ) as typeof done;
    });

    type Built = ReturnType<typeof buildFor>;
    /** The candidate walk ran out: the last candidate tried and its failure, for the caller to map. */
    interface Exhausted {
      readonly resolved: ModelResolver.Resolved;
      readonly museTarget: boolean;
      readonly failure: AIError | MembershipFullError;
    }

    const walk = Effect.fn("Generate.walk")(function* (start: Built, input: CompletionInput, oneShot = false) {
      let built = start;
      // Route failover (spec §3; #1413): when the resolved model is a route
      // candidate and its attempt fails, the route's remaining candidates
      // are tried in configured order — the primary→fallback walk the
      // design-code door's recipes and the route proxy's callers depend on.
      // Each candidate is its own ledgered attempt; a direct (unrouted)
      // resolution has no fallback and fails exactly as before. The tried
      // set bounds the walk even if a fallback ever repeated a candidate.
      const tried = new Set<string>();
      while (true) {
        const { resolved, raw, effective, request, attestation, museTarget } = built;
        tried.add(`${resolved.ref.providerID}/${resolved.ref.id}`);
        // Returned tool calls are translated back under the caller's
        // own names whenever this candidate's attestation aliasing
        // engaged (#1443).
        const unalias = (response: TextResponse) =>
          attestation ? MuseAttestation.unaliasResponse(response, attestation) : response;
        const first = yield* Effect.result(
          attempt(resolved, request, oneShot) as Effect.Effect<TextResponse, AIError | MembershipFullError, never>,
        );
        if (Result.isSuccess(first)) return unalias(first.success);
        // A membership-gate refusal is not a provider failure: it must not ride
        // the shape-rejection retry against the same capped candidate (#2253).
        if (first.failure instanceof MembershipFullError) {
          const fallback = resolved.routing?.fallback;
          const next = fallback ? yield* Effect.result(fallback()) : undefined;
          const candidate = next && Result.isSuccess(next) ? next.success : undefined;
          if (!candidate || tried.has(`${candidate.ref.providerID}/${candidate.ref.id}`)) {
            const exhausted: Exhausted = { resolved, museTarget, failure: first.failure };
            return yield* Effect.fail(exhausted);
          }
          built = buildFor(candidate, input);
          continue;
        }
        let failure: AIError | MembershipFullError = first.failure;
        // Shape-rejection fallback (spec §3): a supposedly-native provider that
        // rejects the verbatim shape is retried ONCE through translation
        // against the same resolved model. Both tries are separate ledger
        // rows (each `attempt` records its own), so the retry is never a
        // silent second billing. Quota/auth failures never reach this branch.
        if (raw !== undefined && failure instanceof AIError && isShapeRejection(failure)) {
          const second = yield* Effect.result(
            attempt(resolved, canonicalRequest(resolved, effective), oneShot) as Effect.Effect<
              TextResponse,
              AIError | MembershipFullError,
              never
            >,
          );
          if (Result.isSuccess(second)) return unalias(second.success);
          failure = second.failure;
        }
        const fallback = resolved.routing?.fallback;
        const next = fallback ? yield* Effect.result(fallback()) : undefined;
        const candidate = next && Result.isSuccess(next) ? next.success : undefined;
        if (!candidate || tried.has(`${candidate.ref.providerID}/${candidate.ref.id}`)) {
          const exhausted: Exhausted = { resolved, museTarget, failure };
          return yield* Effect.fail(exhausted);
        }
        built = buildFor(candidate, input);
      }
    });

    const runComplete = Effect.fn("Generate.runComplete")(function* (input: CompletionInput) {
      const built = yield* build(input);
      // A gate refusal with candidates exhausted surfaces as the gate's own error.
      return yield* walk(built, input).pipe(
        Effect.mapError((exhausted) =>
          exhausted.failure instanceof AIError
            ? unavailable(exhausted.resolved, exhausted.museTarget)(exhausted.failure)
            : exhausted.failure,
        ),
      );
    });

    const complete: Interface["complete"] = (input) =>
      runComplete(input).pipe(
        Effect.catchTag("Integration.Authorization", () =>
          Effect.fail(new UnavailableError({ message: "Generation credentials are unavailable" })),
        ),
      );

    const attemptStream = (resolved: ModelResolver.Resolved, request: LLMRequest, onEvent: () => void) => {
      const observed = observe(resolved);
      let usage: Usage | undefined;
      let firstOutputAt: number | undefined;
      return llm.stream(request, observed.options({})).pipe(
        Stream.tap((event) =>
          Effect.sync(() => {
            onEvent();
            if (firstOutputAt === undefined) firstOutputAt = Date.now();
            if ((event.type === "step-finish" || event.type === "finish") && event.usage) usage = event.usage;
          }),
        ),
        Stream.onExit((exit) =>
          Effect.sync(() => {
            const tokens = Exit.isSuccess(exit) ? tokensOf(usage) : undefined;
            observed.done(Exit.isSuccess(exit) ? "success" : Exit.hasInterrupts(exit) ? "interrupted" : "failure", {
              failure: Exit.isSuccess(exit) ? undefined : Cause.squash(exit.cause),
              outputStarted: firstOutputAt !== undefined,
              firstOutputAt,
              tokens,
            });
            if (tokens) ModelRoute.recordRequest(resolved.ref, tokens);
          }),
        ),
      );
    };

    const stream: Interface["stream"] = (input) =>
      Stream.unwrap(
        Effect.gen(function* () {
          const built = yield* build(input);
          // The candidate that most recently served an attempt, so a failure
          // after a failover walk is attributed to the candidate that failed.
          let lastResolved = built.resolved;
          let lastMuseTarget = built.museTarget;
          // One candidate's stream: the pass-through shape-rejection retry,
          // then — only before any event has been emitted (a retry after
          // output would duplicate it) — failover to the route's next
          // candidate (#1413, spec §3), each its own ledgered attempt. The
          // depth cap bounds the walk even if a fallback ever cycled.
          const streamFor = (
            current: ReturnType<typeof buildFor>,
            depth: number,
          ): Stream.Stream<StreamEvent, AIError | CompletionError> => {
            const { resolved, raw, effective, request, attestation } = current;
            lastResolved = resolved;
            lastMuseTarget = current.museTarget;
            // Membership gate (#2253): this candidate's start is metered against
            // its provider's shared account before the stream opens; past the
            // bounded wait the walk moves to the next candidate without a
            // request, exactly as a pre-output failure does. The held slot
            // releases when the stream settles, on every exit.
            return Stream.unwrap(
              Effect.gen(function* () {
                const gated = yield* SessionMembershipGate.gate({
                  membership: resolved.membership,
                  routeID: resolved.routing?.routeID ?? "",
                  lastResort: false,
                });
                if (gated === undefined) {
                  const fallback = resolved.routing?.fallback;
                  const next = fallback && depth < 32 ? yield* Effect.result(fallback()) : undefined;
                  const candidate = next && Result.isSuccess(next) ? next.success : undefined;
                  return candidate
                    ? streamFor(buildFor(candidate, input), depth + 1)
                    : Stream.fail(
                        new MembershipFullError({
                          message: `Membership caps reached for ${resolved.ref.providerID}; failing over`,
                          service: resolved.ref.providerID,
                        }),
                      );
                }
                let emitted = 0;
                const primary = attemptStream(resolved, request, () => emitted++);
                const composed =
                  raw === undefined
                    ? primary
                    : primary.pipe(
                        Stream.catchCause((cause) => {
                          const error = Cause.squash(cause);
                          return emitted === 0 && error instanceof AIError && isShapeRejection(error)
                            ? attemptStream(resolved, canonicalRequest(resolved, effective), () => {})
                            : Stream.failCause(cause);
                        }),
                      );
                // Streamed tool events are translated back under the
                // caller's own names whenever this candidate's attestation
                // aliasing engaged (#1443).
                const renamed = attestation
                  ? composed.pipe(Stream.map((event) => MuseAttestation.unaliasEvent(event, attestation)))
                  : composed;
                return renamed.pipe(
                  Stream.onExit(() => Effect.sync(() => SessionMembershipGate.release(resolved.membership, gated))),
                  Stream.catchCause((cause) => {
                    const fallback = resolved.routing?.fallback;
                    if (emitted > 0 || !fallback || depth >= 32) return Stream.failCause(cause);
                    return Stream.unwrap(
                      Effect.gen(function* () {
                        const next = yield* Effect.result(fallback());
                        const candidate = Result.isSuccess(next) ? next.success : undefined;
                        return candidate ? streamFor(buildFor(candidate, input), depth + 1) : Stream.failCause(cause);
                      }),
                    );
                  }),
                );
              }),
            );
          };
          return streamFor(built, 0).pipe(
            Stream.mapError((error) =>
              error instanceof AIError ? unavailable(lastResolved, lastMuseTarget)(error) : error,
            ),
          );
        }).pipe(
          Effect.catchTag("Integration.Authorization", () =>
            Effect.fail(new UnavailableError({ message: "Generation credentials are unavailable" })),
          ),
        ),
      );

    const runText = Effect.fn("Generate.text")(function* (input: TextInput) {
      const resolved = yield* resolver.resolve(input.model).pipe(
        Effect.catchTag("SessionRunnerModel.RouteUnavailableError", (error) =>
          Effect.fail(new UnavailableError({ message: error.message, service: ModelRoute.PROVIDER_ID })),
        ),
        Effect.mapError((error) =>
          error._tag === "Generate.UnavailableError" ? error : resolutionError(input.model, "chat", error),
        ),
      );
      if (!resolved && input.model) return yield* missing(input.model, "chat");
      if (!resolved)
        return yield* new UnavailableError({ message: "No model specified and no supported model is available" });
      // Text runs the same ledgered candidate walk as the doors: route failover, the membership gate and the
      // attempt ledger, with the public API's error mapping on the candidate that failed last.
      const request: CompletionInput = { model: input.model, messages: [{ role: "user", content: input.prompt }] };
      const response = yield* walk(buildFor(resolved, request), request, true).pipe(
        Effect.mapError((exhausted) =>
          exhausted.failure instanceof AIError
            ? providerError(exhausted.resolved.ref, exhausted.failure)
            : new UnavailableError({ message: exhausted.failure.message, service: exhausted.failure.service }),
        ),
      );
      return Message.text(response.message);
    });

    // A ref no model of this type has: another type's model (422) or no model at all (404).
    const missing = Effect.fnUntraced(function* (ref: Model.Ref, type: Model.Type) {
      const other = (yield* models.available(["chat", "image", "video", "decision"])).find(
        (model) => model.providerID === ref.providerID && model.id === ref.id,
      );
      if (other)
        return yield* new UnsupportedModelError({
          providerID: ref.providerID,
          modelID: ref.id,
          capability: type,
          message: `${ref.providerID}/${ref.id} is a ${other.type ?? "chat"} model, not a ${type} model`,
        });
      return yield* new ModelNotFoundError({
        providerID: ref.providerID,
        modelID: ref.id,
        message: `Model not found: ${ref.providerID}/${ref.id}`,
      });
    });

    const image = Effect.fn("Generate.image")(function* (input: ImageRequest) {
      const model = yield* resolver
        .resolveImage(input.model)
        .pipe(Effect.mapError((error) => resolutionError(input.model, "image", error)));
      if (!model) return yield* missing(input.model, "image");
      // `ai.image.generate` turns an invalid request into a typed error; building it with `ai.image.request` would throw.
      const response = yield* ai.image
        .generate({
          model,
          prompt: input.prompt,
          images: input.images?.map((file) => Media.base64(file.data, file.mime)),
          n: input.n,
          aspect: input.aspect,
          resolution: input.resolution,
        })
        .pipe(
          Effect.provideService(AI.Service, llm),
          ModelRetry.retryOneShot,
          Effect.mapError((error) => providerError(input.model, error)),
        );
      // URL results are downloaded so every image comes back inline, like the request's own files.
      // Materializing also detects the type of a downloaded image from its bytes when the URL didn't say.
      const outputs = yield* Effect.forEach(response.images, (asset) =>
        asset.materialize().pipe(
          Effect.flatMap((image) =>
            image.base64().pipe(Effect.map((data) => ({ type: "image" as const, data, mime: image.mediaType }))),
          ),
          Effect.provideService(RequestExecutor.Service, executor),
          Effect.mapError((error) => providerError(input.model, error)),
        ),
      );
      const usage = response.usage;
      return {
        images: outputs,
        ...(usage?.inputTokens === undefined && usage?.outputTokens === undefined
          ? {}
          : { tokens: { input: usage.inputTokens, output: usage.outputTokens } }),
        ...(response.providerMetadata ? { native: plainJson(response.providerMetadata) } : {}),
      } satisfies ImageResult;
    });

    const decisions = Effect.fn("Generate.decisions")(function* (input: DecisionRequest) {
      const model = yield* resolver
        .resolveDecision(input.model)
        .pipe(Effect.mapError((error) => resolutionError(input.model, "decision", error)));
      if (!model) return yield* missing(input.model, "decision");
      const response = yield* ai.decision
        .generate({
          model,
          input: input.input.map((part) =>
            part.type === "file"
              ? { type: "media" as const, media: Media.base64(part.data, part.mime), filename: part.name }
              : part,
          ),
          questions: input.questions,
        })
        .pipe(
          Effect.provideService(AI.Service, llm),
          ModelRetry.retryOneShot,
          Effect.mapError((error) => providerError(input.model, error)),
        );
      const usage = response.usage;
      const cost = SessionUsage.reportedCost(usage);
      return {
        answers: response.answers,
        ...(cost === undefined ? {} : { cost }),
        ...(usage?.inputTokens === undefined && usage?.outputTokens === undefined
          ? {}
          : { tokens: { input: usage.inputTokens, output: usage.outputTokens } }),
        ...(response.providerMetadata ? { native: plainJson(response.providerMetadata) } : {}),
      } satisfies DecisionResult;
    });

    const video = Effect.fnUntraced(function* <A, R>(
      ref: Model.Ref,
      run: (model: VideoModel) => Effect.Effect<A, AIError, R>,
    ) {
      const model = yield* resolver
        .resolveVideo(ref)
        .pipe(Effect.mapError((error) => resolutionError(ref, "video", error)));
      if (!model) return yield* missing(ref, "video");
      return yield* run(model).pipe(
        Effect.provideService(AI.Service, llm),
        Effect.mapError((error) => providerError(ref, error)),
      );
    });

    const videoResult = Effect.fnUntraced(function* (ref: Model.Ref, id: string) {
      const response = yield* video(ref, (model) => ai.video.result(model, id));
      if (response.videos.length === 0)
        return yield* new ProviderRequestError({
          providerID: ref.providerID,
          reason: "provider",
          message: `${ref.providerID}/${ref.id} returned no video`,
        });
      return response.videos.map(
        (file): VideoFile => ({
          mime: file.mediaType,
          width: file.info?.width,
          height: file.info?.height,
          stream: file.stream().pipe(
            Stream.provideService(RequestExecutor.Service, executor),
            Stream.mapError((error) => providerError(ref, error)),
          ),
        }),
      );
    });

    const credentials = <A, E, R>(effect: Effect.Effect<A, E | Integration.AuthorizationError, R>) =>
      effect.pipe(
        Effect.catchTag(
          "Integration.Authorization",
          () => new UnavailableError({ message: "Generation credentials are unavailable" }),
        ),
      );

    return Service.of({
      text: (input) => credentials(runText(input)),
      complete,
      stream,
      image: (input) => credentials(image(input)),
      decisions: (input) => credentials(decisions(input)),
      video: {
        // Submitting is paid and not idempotent, so it is never retried.
        start: (input) => credentials(video(input.model, (model) => ai.video.start({ ...input, model }))),
        status: (model, id) => credentials(video(model, (resolved) => ai.video.status(resolved, id))),
        result: (model, id) => credentials(videoResult(model, id)),
        cancel: (model, id) => credentials(video(model, (resolved) => ai.video.cancel(resolved, id))),
      },
    });
  }),
);

// Provider metadata may hold undefined fields, which the JSON response schema rejects.
function plainJson(value: Record<string, unknown>): Record<string, unknown> {
  return JSON.parse(JSON.stringify(value));
}

function resolutionError(ref: Model.Ref | undefined, type: Model.Type, error: ModelResolver.Error) {
  if (error._tag === "Integration.Authorization") return error;
  if (!ref)
    return new UnavailableError({
      message: error.message,
      service:
        error._tag === "SessionRunnerModel.RouteUnavailableError" ||
        error._tag === "SessionRunnerModel.UnsupportedTierError" ||
        error._tag === "SessionRunnerModel.TierLimitExceededError"
          ? ModelRoute.PROVIDER_ID
          : error.providerID,
    });
  switch (error._tag) {
    case "SessionRunnerModel.VariantUnavailableError":
    case "SessionRunnerModel.UnsupportedTierError":
    case "SessionRunnerModel.TierLimitExceededError":
      return new InvalidRequestError({ message: error.message, field: "model.variant" });
    case "SessionRunnerModel.UnsupportedPackageError":
      return new UnsupportedModelError({
        providerID: ref.providerID,
        modelID: ref.id,
        capability: type,
        message: `${ref.providerID}/${ref.id} has no ${type} API opencode can call (package ${error.package})`,
      });
    case "SessionRunnerModel.ModelConfigurationError":
    case "SessionRunnerModel.ModelInitializationError":
    case "SessionRunnerModel.UnresolvedProviderVariablesError":
    case "SessionRunnerModel.UnsupportedCompactionError":
    case "SessionRunnerModel.AliasResolutionError":
    case "SessionRunnerModel.RouteUnavailableError":
      return new InvalidRequestError({ message: error.message, field: "model" });
    default:
      return absurd<never>(error);
  }
}

const providerFailure = {
  InvalidRequest: "invalid_request",
  Authentication: "authentication",
  RateLimit: "rate_limit",
  QuotaExceeded: "rate_limit",
  ContentPolicy: "content_filter",
  ProviderInternal: "provider",
  Transport: "provider",
  InvalidProviderOutput: "provider",
  UnknownProvider: "provider",
  Timeout: "provider",
} satisfies Record<Exclude<AIError["reason"]["_tag"], "UnsupportedOperation">, typeof ProviderFailure.Type>;

function providerError(ref: Model.Ref, error: AIError) {
  const reason = error.reason;
  if (reason._tag === "InvalidRequest" && reason.http === undefined)
    return new InvalidRequestError({ message: reason.message });
  if (reason._tag === "UnsupportedOperation") return new InvalidRequestError({ message: reason.message });
  const status = "http" in reason ? reason.http?.status : undefined;
  const retryAfterMs = "retryAfterMs" in reason ? reason.retryAfterMs : undefined;
  return new ProviderRequestError({
    providerID: ref.providerID,
    reason:
      reason._tag === "ProviderInternal" && (status === 503 || status === 529)
        ? "overloaded"
        : providerFailure[reason._tag],
    message: reason.message,
    ...(status === undefined ? {} : { status }),
    ...(retryAfterMs === undefined ? {} : { retryAfterMs }),
  });
}

export const node = makeLocationNode({
  service: Service,
  layer,
  deps: [ModelResolver.node, Model.node, aiClient, requestExecutor],
});
