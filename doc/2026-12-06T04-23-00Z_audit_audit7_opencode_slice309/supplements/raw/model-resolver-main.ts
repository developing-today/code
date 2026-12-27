export * as ModelResolver from "./model-resolver.js";

import { makeLocationNode } from "@opencode/util/effect/app-node";
import {
  DecisionModel,
  DecisionModelCompatibility,
  DecisionModelSchema,
  ImageModel,
  ImageModelSchema,
  LanguageModel,
  ProviderConfigurationError,
  VideoModel,
  VideoModelSchema,
} from "@opencode/ai/effect";
import { Api, Auth, mergeTransport, ProviderShared, type ProviderPackage } from "@opencode/ai/internal";
import type { CacheFormat } from "@opencode/schema/model-compatibility";
import { Context, Effect, Layer, Option, Result, Schema, Struct } from "effect";
import { AISDK } from "./aisdk.js";
import { Credential } from "./credential.js";
import { Integration } from "./integration.js";
import { Capabilities, Compatibility, ID, Info, Model, Ref, VariantID } from "./model.js";
import type { RuntimeInfo } from "./model.js";
import { Npm } from "@opencode/util/npm";
import { Provider } from "./provider.js";
import { Config } from "./config.js";
import { ModelAlias } from "./model-alias.js";
import { Location } from "./location.js";
import { ModelRoute } from "./model-route.js";
import { ModelRouteExpansion } from "./model-route-expansion.js";
import { ModelRouteAutonomy } from "./model-route-autonomy.js";
import { ModelRouteLog } from "./model-route-log.js";
import { ModelPlan } from "./model-plan.js";
import { QuotaCurrent } from "./quota-current.js";
import { ModelUsage } from "./model-usage.js";
import { QuotaSnapshot } from "./quota-snapshot.js";
import { Global } from "@opencode/util/global";
import { ownValue } from "./util/record.js";

export class VariantUnavailableError extends Schema.TaggedError<VariantUnavailableError>()(
  "SessionRunnerModel.VariantUnavailableError",
  {
    providerID: Provider.ID,
    modelID: ID,
    variant: VariantID,
  },
) {
  override get message() {
    return `Variant unavailable for ${this.providerID}/${this.modelID}: ${this.variant}`;
  }
}

/** A D1 effort tier could not select any configured member before provider dispatch. */
export class UnsupportedTierError extends Schema.TaggedError<UnsupportedTierError>()(
  "SessionRunnerModel.UnsupportedTierError",
  {
    routeID: ID,
    requested: Schema.String,
    tier: Schema.Literals(["low", "medium", "high"]).pipe(Schema.optional),
    reason: Schema.Literals(["unknown-tier", "no-supported-members", "conflicting-path-mappings"]),
    skipped: Schema.Array(
      Schema.Struct({
        door: Provider.ID,
        model: ID,
        reason: Schema.String,
      }),
    ),
  },
) {
  override get message() {
    return `Effort tier ${JSON.stringify(this.requested)} is unsupported for route ${this.routeID}`;
  }
}

/** A D1 route rejected a request locally because every supported member exceeds its tier cap. */
export class TierLimitExceededError extends Schema.TaggedError<TierLimitExceededError>()(
  "SessionRunnerModel.TierLimitExceededError",
  {
    routeID: ID,
    tier: Schema.Literals(["low", "medium", "high"]),
    reason: Schema.Literal("tier-limit-exceeded"),
    metric: Schema.Literals(["input", "output", "cache", "total"]),
    requested: Schema.Int.check(Schema.isGreaterThan(0)),
    limit: Schema.Int.check(Schema.isGreaterThan(0)),
  },
) {
  override get message() {
    return `Request exceeds ${this.tier} tier ${this.metric} limit for route ${this.routeID}: ${this.requested} > ${this.limit}`;
  }
}

export class UnsupportedPackageError extends Schema.TaggedError<UnsupportedPackageError>()(
  "SessionRunnerModel.UnsupportedPackageError",
  {
    providerID: Provider.ID,
    modelID: ID,
    package: Schema.String,
  },
) {
  override get message() {
    return `Unsupported package for ${this.providerID}/${this.modelID}: ${this.package}`;
  }
}

export const InitializationPhase = Schema.Literals(["load", "init", "construct"]);
export type InitializationPhase = typeof InitializationPhase.Type;

/** Provider settings are missing, conflicting, or unsupported; the provider's own message tells the user what to fix. */
export class ModelConfigurationError extends Schema.TaggedError<ModelConfigurationError>()(
  "SessionRunnerModel.ModelConfigurationError",
  {
    providerID: Provider.ID,
    modelID: ID,
    package: Schema.String,
    detail: Schema.String,
  },
) {
  override get message() {
    return `Cannot initialize ${this.providerID}/${this.modelID}: ${this.detail}`;
  }
}

/** A supported package failed unexpectedly while loading or constructing the model. */
export class ModelInitializationError extends Schema.TaggedError<ModelInitializationError>()(
  "SessionRunnerModel.ModelInitializationError",
  {
    providerID: Provider.ID,
    modelID: ID,
    package: Schema.String,
    phase: InitializationPhase,
    detail: Schema.String,
  },
) {
  override get message() {
    return `Cannot initialize ${this.providerID}/${this.modelID}: ${this.detail}`;
  }
}

export class UnresolvedProviderVariablesError extends Schema.TaggedError<UnresolvedProviderVariablesError>()(
  "SessionRunnerModel.UnresolvedProviderVariablesError",
  {
    providerID: Provider.ID,
    modelID: ID,
    variables: Schema.Array(Schema.String),
  },
) {
  override get message() {
    return `Cannot initialize ${this.providerID}/${this.modelID}: ${this.variables.join(", ")} ${this.variables.length === 1 ? "is" : "are"} required to resolve the provider endpoint`;
  }
}

export class UnsupportedCompactionError extends Schema.TaggedError<UnsupportedCompactionError>()(
  "SessionRunnerModel.UnsupportedCompactionError",
  {
    providerID: Provider.ID,
    modelID: ID,
    route: Schema.String,
  },
) {
  override get message() {
    return `Provider compaction is not supported by ${this.providerID}/${this.modelID} (${this.route})`;
  }
}

export class RouteUnavailableError extends Schema.TaggedError<RouteUnavailableError>()(
  "SessionRunnerModel.RouteUnavailableError",
  { routeID: ID, providerID: Schema.optional(Provider.ID) },
) {
  override get message() {
    return `No model is available for route ${this.providerID ?? ModelRoute.PROVIDER_ID}/${this.routeID}`;
  }
}

/** The requested ref names a model alias that cannot be resolved (a cycle or a depth
 * overrun); the alias configuration is at fault, so the failure names it instead of
 * silently falling back to the unresolved ref (#2567). */
export class AliasResolutionError extends Schema.TaggedError<AliasResolutionError>()(
  "SessionRunnerModel.AliasResolutionError",
  { providerID: Provider.ID, modelID: ID, detail: Schema.String },
) {
  override get message() {
    return `Model alias resolution failed for ${this.providerID}/${this.modelID}: ${this.detail}`;
  }
}

export type Error =
  | AliasResolutionError
  | VariantUnavailableError
  | UnsupportedTierError
  | TierLimitExceededError
  | UnsupportedPackageError
  | ModelConfigurationError
  | ModelInitializationError
  | UnresolvedProviderVariablesError
  | UnsupportedCompactionError
  | RouteUnavailableError
  | Integration.AuthorizationError;

export interface Resolved {
  /** Route-level model for provider requests; its id is the provider API model id, which may differ from the catalog id. */
  readonly model: LanguageModel;
  /** Selected catalog identity. Durable records and displays must use this, never the API model id. */
  readonly ref: Ref;
  /** Catalog capabilities used to shape requests before provider lowering. */
  readonly capabilities: Capabilities;
  /** Catalog pricing in dollars per million tokens. */
  readonly cost: Info["cost"];
  /** Catalog token limits used by Core for context management. */
  readonly limit: Info["limit"];
  /** Model policy overrides the provider policy; omitted means summary compaction. */
  readonly compaction?: Provider.Compaction;
  /** Prompt-cache settings from the provider, model and variant; omitted keeps the provider defaults. */
  readonly cache?: Provider.Cache;
  /** Provider transport policy; omitted means HTTP. */
  readonly transport?: Provider.Transport;
  /** Milliseconds without streamed data before a WebSocket exchange fails; `false` disables the limit. */
  readonly chunkTimeout?: number | false;
  /** The stored credential that served this resolution, captured by load() from the connection it
   * built the request from (#6): present on direct resolutions as well as routed ones, so attempt
   * records attribute usage to the credential that actually served (#1106). Absent when an env
   * connection served. For routed resolutions it matches `routing.credentialID`. */
  readonly servingCredentialID?: Credential.ID;
  /** The membership account this resolution draws from (#2253), present only when the
   * provider declares membership caps on its definition: the provider id and its
   * canonical provider when it declares one. Every consumer that starts a request
   * against this resolution — the session runner, the generation façade — meters
   * the start against the one shared account accumulator before dispatching. */
  readonly membership?: { readonly providerID: string; readonly canonical?: string };
  /** The integration method that minted the serving credential (#1119), captured from the same
   * active connection as `servingCredentialID`. Error classification uses it to gate
   * method-specific diagnoses on the method that actually served, instead of guessing
   * the method from an error body. Absent when an env connection served or the
   * credential carries no method (key credentials). */
  readonly servingMethodID?: Integration.MethodID;
  /** Selection and health data for a configured OpenCode model route. */
  readonly routing?: {
    readonly routeID: ID;
    readonly target: Ref;
    /** The addressed route's carried system prompt (#1413), when it declares one. */
    readonly system?: string;
    readonly policy: ModelRoute.Policy;
    /** Requests per target before failing over. */
    readonly attempts: number;
    /** Start the next target if this one is silent after this long. */
    readonly hedgeAfterMs?: number;
    /** The route's autonomy level: a route races its next target once a target keeps giving up only at `adaptive` and up. */
    readonly autonomy?: ModelRouteAutonomy.Level;
    /** The active stored credential for the target's integration, when there is one (#6). */
    readonly credentialID?: Credential.ID;
    /** The half-open bench probe this resolution claimed at pick time (#1123), when it claimed
     * one (#1478): the claim is spent before any request runs, so a consumer that resolves a
     * model it never attempts must hand the claim back with
     * `ModelRoute.releaseBenchProbe(target, credentialID, claimedAt, token)` — the credential named
     * here is the one the claim was spent on, which may differ from the serving credential
     * above. A consumer that does attempt the model settles the claim through
     * `ModelRoute.completed` / `ModelRoute.failed` like the session runner does. The token
     * names the pick's spend (#1486): every scope the pick claimed shares it. */
    readonly probeClaim?: {
      readonly claimedAt: number;
      readonly token: number;
      readonly credentialID?: Credential.ID;
    };
    /** Epoch ms of the earliest re-admission among this route's excluded candidates,
     * present only when this resolution seated a last-resort target with nothing ready
     * (#1806): a failed attempt with no failover candidate retries at this instant
     * instead of re-resolving into the same wall on the short retry schedule. */
    readonly recheckAt?: number;
    /**
     * Activates the next eligible stored credential on the target's own integration and
     * re-resolves the same target on it (#6 credential failover). Eligibility is the Phase A
     * gate: not credential-cooling, not quota-known-full, not credential-demoted. The
     * credential that served this resolution is the one excluded, even if another session
     * has since activated a different credential. Returns undefined when no other stored
     * credential is eligible.
     */
    readonly credentialFallback?: () => Effect.Effect<Resolved | undefined, Error>;
    readonly fallback: () => Effect.Effect<Resolved | undefined, Error>;
    /** Set just after a session failed over: the target it came from, which a hedge races instead of
     * the next fallback while the session is still new on the alternate. */
    readonly origin?: () => Effect.Effect<Resolved | undefined, Error>;
  };
}

export type MediaError =
  | VariantUnavailableError
  | UnsupportedPackageError
  | ModelConfigurationError
  | ModelInitializationError
  | UnresolvedProviderVariablesError
  | Integration.AuthorizationError;

export interface Interface {
  /** `requestTokens` has the same meaning as on `resolveModel`: it also sizes the
   * default selection, so a session with no explicit model still filters route
   * targets by their per-target ceilings (#891). */
  readonly resolve: (
    requested?: Ref,
    requestTokens?: number,
    /** The session asking, when this resolution serves a session (#2622): without it
     * `cascade.kind` is undefined and the #566 root-start gate cannot judge a
     * default-model start. Session-less callers (e.g. generate) omit it. */
    sessionID?: string,
    /** The session's parent session id, when it is a subsession (#566). */
    parentID?: string,
  ) => Effect.Effect<Resolved | undefined, Error>;
  /** `sessionID` enables per-session target stickiness for routes with a non-ordered selection mode.
   * `requestTokens` is the request's context size in tokens, when known: a route target whose ceiling
   * the request does not fit is skipped like any other ineligible target. */
  readonly resolveModel: (
    model: Info,
    variant?: VariantID,
    sessionID?: string,
    requestTokens?: number,
    /** The session's parent session id, when it is a subsession (#566): placement
     * distinguishes root-session starts from subsessions through it. */
    parentID?: string,
  ) => Effect.Effect<Resolved, Error>;
  /** The model used when nothing is selected: the configured default, or the first available text model. */
  readonly fallback: () => Effect.Effect<Info | undefined>;
  /** An enabled image model by ref, or undefined when no image model has that ref. */
  readonly resolveImage: (ref: Ref) => Effect.Effect<ImageModel | undefined, MediaError>;
  /** An enabled video model by ref, or undefined when no video model has that ref. */
  readonly resolveVideo: (ref: Ref) => Effect.Effect<VideoModel | undefined, MediaError>;
  /** An enabled decision model by ref, or undefined when no decision model has that ref. */
  readonly resolveDecision: (ref: Ref) => Effect.Effect<DecisionModel | undefined, MediaError>;
}

export class Service extends Context.Service<Service, Interface>()("@opencode/ModelResolver") {}

// Variant resolution adds request-local overlays without changing the committed model snapshot.
export const withVariant = (
  model: Info,
  variantID: VariantID | undefined,
): Effect.Effect<Info, VariantUnavailableError> => {
  const id = chosenVariant(model, variantID);
  const variant = model.variants?.find((item) => item.id === id);
  if (!variant && id !== undefined)
    return Effect.fail(
      new VariantUnavailableError({
        providerID: model.providerID,
        modelID: model.id,
        variant: id,
      }),
    );
  return Effect.succeed(
    variant
      ? {
          ...model,
          // Config accepts unknown variant keys, so drop `cache` here too; a variant can't change the prompt cache.
          settings: Provider.mergeOverlay(
            model.settings,
            Provider.modelSettings(variant.settings && Struct.omit(variant.settings, ["cache"])),
          ),
          headers: Provider.mergeHeaders(model.headers, variant.headers),
          body: Provider.mergeOverlay(model.body, variant.body),
        }
      : model,
  );
};

// The model's configured default effort (provider model config `defaultVariant`) applies when a
// request names no variant or asks for the default, which is what clients send when the user picked
// none; `lockVariant` applies it to every request. Without one, the default is the provider's own.
// A configured variant the model does not offer is ignored rather than failing every request.
const chosenVariant = (model: Info, requested: VariantID | undefined) => {
  const configured =
    model.defaultVariant !== undefined && model.variants?.some((item) => item.id === model.defaultVariant)
      ? model.defaultVariant
      : undefined;
  if (configured !== undefined && (model.lockVariant || requested === undefined || requested === "default"))
    return configured;
  return requested === "default" ? undefined : requested;
};

export interface Dependencies {
  readonly loadPackage?: (specifier: string) => Effect.Effect<ProviderPackage.Definition, Provider.LoadError>;
  readonly loadAISDK?: (model: RuntimeInfo) => Effect.Effect<LanguageModel, AISDK.InitError>;
}

export const fromCatalogModel = (
  model: RuntimeInfo,
  credential?: Credential.Value,
  dependencies?: Dependencies,
): Effect.Effect<
  LanguageModel,
  | UnsupportedPackageError
  | ModelConfigurationError
  | ModelInitializationError
  | UnresolvedProviderVariablesError
  | UnsupportedCompactionError
> =>
  resolveCatalogModel(model, credential, dependencies).pipe(
    Effect.flatMap((resolved) => validateProviderVariables(model, resolved)),
    Effect.flatMap((resolved) => {
      // Reject provider compaction policies up front so the misconfiguration surfaces before any step runs.
      const compact = Api.record(resolved.api).compact;
      if (model.settings?.compaction?.type !== "native" || compact?.trigger || compact?.endpoint)
        return Effect.succeed(resolved);
      return Effect.fail(
        new UnsupportedCompactionError({ providerID: model.providerID, modelID: model.id, route: resolved.api.name }),
      );
    }),
  );

const resolveCatalogModel = Effect.fn("ModelResolver.resolveCatalogModel")(function* (
  model: RuntimeInfo,
  credential?: Credential.Value,
  dependencies?: Dependencies,
) {
  if (Provider.isAISDK(model.package)) {
    const resolved = prepareRuntimeModel(model);
    const loadAISDK = dependencies?.loadAISDK;
    if (!loadAISDK) return yield* unsupported(resolved);
    const settings = yield* prepareProviderSettings(
      resolved,
      Provider.mergeOverlay(
        resolved.settings,
        nativeCredentialSettings(resolved, resolved.package ?? "", credential),
      ) ?? {},
    );
    return yield* loadAISDK({ ...resolved, settings }).pipe(
      Effect.mapError((error) => initialization(resolved, "init", error.cause)),
    );
  }
  const { resolved, configured, module, settings } = yield* loadCatalogPackage(model, credential, dependencies);
  const built = yield* Effect.try({
    try: () => module.model(resolved.modelID ?? resolved.id, settings),
    catch: (cause) => constructionError(resolved, cause),
  });
  // Packages check their settings and read the environment when the base URL is read; read it now so a misconfigured
  // model fails here, before any step runs.
  const api = yield* Api.resolveBaseURL(built).pipe(Effect.mapError((cause) => constructionError(resolved, cause)));
  const runtime = api === built.api ? built : LanguageModel.update(built, { api });
  return yield* Effect.try({
    try: () => {
      const timeouts = Provider.timeouts(configured, resolved.family);
      const base = resolved.compatibility
        ? capabilities(runtime.capabilities, resolved.compatibility)
        : runtime.capabilities;
      return LanguageModel.update(runtime, {
        provider: resolved.canonical ?? resolved.providerID,
        // The catalog's freeform formats decide whether the AI package sends a tool as raw text, and with which grammar.
        capabilities: { ...base, tools: { ...base?.tools, freeform: model.capabilities.freeform ?? [] } },
        compatibility: resolved.compatibility
          ? Object.assign({}, runtime.compatibility, Struct.omit(resolved.compatibility, CAPABILITY_KEYS))
          : runtime.compatibility,
        // Timeouts and body encoding are transport policy, so they land on the model's options instead of package settings.
        options: {
          ...runtime.options,
          ...mergeTransport(runtime.options, {
            http: {
              timeout: { total: timeouts.timeout, headers: timeouts.headerTimeout, chunk: timeouts.chunkTimeout },
              encoding: defaultEncoding(resolved, configured, ProviderShared.baseURL(runtime)),
              tls: Provider.tls(configured),
            },
          }),
        },
      });
    },
    catch: (cause) => constructionError(resolved, cause),
  });
});

// Config `compatibility` keys the AI package reads as model capabilities.
const CAPABILITY_KEYS = [
  "supportsPromptCacheKey",
  "streamUsage",
  "supportsEffortUpdates",
  "supportsSystemUpdates",
] as const;

const capabilities = (base: LanguageModel["capabilities"], compatibility: Compatibility) => ({
  ...base,
  ...("supportsPromptCacheKey" in compatibility && base?.cache !== false
    ? { cache: { ...base?.cache, affinity: compatibility.supportsPromptCacheKey } }
    : {}),
  ...("streamUsage" in compatibility ? { streamUsage: compatibility.streamUsage } : {}),
  ...("supportsEffortUpdates" in compatibility
    ? { reasoning: { ...base?.reasoning, updates: compatibility.supportsEffortUpdates } }
    : {}),
  ...("supportsSystemUpdates" in compatibility ? { systemUpdates: compatibility.supportsSystemUpdates } : {}),
});

const gzipProviders = new Set<string>([Provider.ID.opencode, "opencode-go"]);

const isOpencodeHost = (value: string | undefined) => {
  if (!value || !URL.canParse(value)) return false;
  const url = new URL(value);
  if (url.protocol !== "https:") return false;
  const host = url.hostname.toLowerCase();
  return host === "opencode.ai" || host.endsWith(".opencode.ai");
};

const defaultEncoding = (
  resolved: RuntimeInfo,
  configured: Readonly<Record<string, unknown>>,
  baseURL: string | undefined,
) => {
  const explicit = Provider.encoding(configured);
  if (explicit !== undefined) return explicit;
  if (["1", "true"].includes(globalThis.process?.env?.OPENCODE_DISABLE_GZIP?.toLowerCase() ?? "")) return undefined;
  return gzipProviders.has(resolved.canonical ?? resolved.providerID) && isOpencodeHost(baseURL)
    ? ("gzip" as const)
    : undefined;
};

/** Settings and package loading shared by every model type: credentials, variables, canonical provider, overlays. */
const loadCatalogPackage = Effect.fn("ModelResolver.loadCatalogPackage")(function* (
  model: RuntimeInfo,
  credential?: Credential.Value,
  dependencies?: Dependencies,
) {
  const resolved = prepareRuntimeModel(model);
  const configured = resolved.settings ?? {};
  const specifier = Provider.packageName(resolved.package);
  if (!specifier || Provider.isAISDK(specifier)) return yield* unsupported(resolved);
  const mapped = yield* prepareProviderSettings(resolved, Provider.nativeSettings(configured));
  const module = yield* (dependencies?.loadPackage ?? Provider.loadPackage)(specifier).pipe(
    Effect.mapError((error) => initialization(resolved, "load", error.cause)),
  );
  const settings = {
    ...(credential ? Struct.omit(mapped, ["accessToken", "apiKey", "authToken"]) : mapped),
    ...(resolved.canonical === undefined ? {} : { provider: resolved.canonical }),
    ...nativeCredentialSettings(resolved, specifier, credential),
    headers: resolved.headers,
    body: resolved.body,
  };
  return { resolved, configured, module, settings };
});

/**
 * Builds an image or decision model from its catalog package. The entrypoint (`providers/<P>/images`) exports the
 * same `model(modelID, settings)` as chat; a package that returns another kind of model cannot serve this type.
 */
const fromCatalogMedia = Effect.fn("ModelResolver.fromCatalogMedia")(function* <Runtime>(
  model: RuntimeInfo,
  is: (value: unknown) => value is Runtime,
  credential?: Credential.Value,
  dependencies?: Dependencies,
) {
  const { resolved, configured, module, settings } = yield* loadCatalogPackage(model, credential, dependencies);
  const timeouts = Provider.timeouts(configured, resolved.family);
  const tls = Provider.tls(configured);
  const runtime: unknown = yield* Effect.try({
    try: () => module.model(resolved.modelID ?? resolved.id, settings),
    catch: (cause) => constructionError(resolved, cause),
  });
  // Catalog and config compatibility tell a decision route how its host takes media, as chat does above.
  const mediaInput = resolved.compatibility?.mediaInput;
  const adapted =
    runtime instanceof DecisionModel && mediaInput !== undefined
      ? new DecisionModel({
          ...runtime,
          compatibility: DecisionModelCompatibility.make({ ...runtime.compatibility, mediaInput }),
        })
      : runtime;
  if (!is(adapted)) return yield* unsupported(resolved);
  if (!(adapted instanceof DecisionModel || adapted instanceof ImageModel || adapted instanceof VideoModel))
    return adapted;
  // Media and decision models are plain classes with readonly fields, so copy onto the same prototype.
  const copy: Runtime = Object.assign(Object.create(Object.getPrototypeOf(adapted)), adapted, {
    transport: mergeTransport(adapted.transport, {
      http: {
        timeout: { total: timeouts.timeout, headers: timeouts.headerTimeout, chunk: timeouts.chunkTimeout },
        tls,
      },
    }),
  });
  return copy;
});

const constructionError = (model: RuntimeInfo, cause: unknown) =>
  cause instanceof ProviderConfigurationError
    ? new ModelConfigurationError({
        providerID: model.providerID,
        modelID: model.id,
        package: model.package ?? "unknown",
        detail: cause.message,
      })
    : initialization(model, "construct", cause);

const isImageModel = Schema.is(ImageModelSchema);
const isDecisionModel = Schema.is(DecisionModelSchema);
const isVideoModel = Schema.is(VideoModelSchema);

function prepareRuntimeModel(model: RuntimeInfo) {
  if (model.settings?.apiKey !== "") return model;
  return { ...model, settings: Struct.omit(model.settings, ["apiKey"]) };
}

function validateProviderVariables(
  model: RuntimeInfo,
  resolved: LanguageModel,
): Effect.Effect<LanguageModel, UnresolvedProviderVariablesError> {
  const baseURL = Api.record(resolved.api).baseURL;
  if (typeof baseURL !== "string") return Effect.succeed(resolved);
  const failure = unresolvedProviderVariables(model, baseURL);
  return failure ? Effect.fail(failure) : Effect.succeed(resolved);
}

function prepareProviderSettings(
  model: RuntimeInfo,
  settings: Readonly<Record<string, unknown>>,
): Effect.Effect<Readonly<Record<string, unknown>>, UnresolvedProviderVariablesError> {
  const baseURL = settings.baseURL;
  if (typeof baseURL !== "string") return Effect.succeed(settings);
  return prepareProviderURL(model, baseURL, settings).pipe(
    Effect.map((prepared) => (prepared === baseURL ? settings : { ...settings, baseURL: prepared })),
  );
}

function prepareProviderURL(
  model: RuntimeInfo,
  baseURL: string,
  settings: Readonly<Record<string, unknown>>,
): Effect.Effect<string, UnresolvedProviderVariablesError> {
  if (!baseURL.includes("${")) return Effect.succeed(baseURL);
  // Catalog Bedrock URLs are model settings while `region` is a provider setting, so they only meet here.
  const prepared = baseURL.replace(
    /\$\{([^}]+)\}/g,
    (placeholder, name: string) =>
      (name === "AWS_REGION" && typeof settings.region === "string" ? settings.region : ownValue(process.env, name)) ??
      placeholder,
  );
  const failure = unresolvedProviderVariables(model, prepared);
  return failure ? Effect.fail(failure) : Effect.succeed(prepared);
}

function unresolvedProviderVariables(model: RuntimeInfo, baseURL: string) {
  const variables = new Set(Array.from(baseURL.matchAll(/\$\{([^}]+)\}/g), (match) => match[1]));
  if (variables.size === 0) return;
  return new UnresolvedProviderVariablesError({
    providerID: model.providerID,
    modelID: model.id,
    variables: Array.from(variables),
  });
}

const nativeCredentialSettings = (model: RuntimeInfo, specifier: string, credential: Credential.Value | undefined) => {
  if (!credential) return {};
  if (credential.type === "key") return { apiKey: credential.key };
  if (credential.type === "oauth") return tokenSettings(specifier, credential.access);
  // The Bedrock plugin projects the saved profile into settings; SigV4 keeps an ambient bearer token from taking over.
  if (specifier.startsWith("@opencode/ai/providers/amazon-bedrock")) return { auth: "sigv4" };
  // The Azure plugin's request hooks replace this with an Entra ID token from the Azure CLI; it only gets the
  // request past the package's own credential check.
  if (model.providerID === Provider.ID.azure) return tokenSettings(specifier, "azure-cli");
  return {};
};

const tokenSettings = (specifier: string, token: string) => {
  if (specifier === "@opencode/ai/providers/anthropic" || specifier === "@opencode/ai/providers/anthropic-compatible")
    return { authToken: token };
  if (
    specifier === "@opencode/ai/providers/google-vertex" ||
    specifier.startsWith("@opencode/ai/providers/google-vertex/")
  )
    return { accessToken: token };
  return { apiKey: token };
};

const unsupported = (model: RuntimeInfo) =>
  new UnsupportedPackageError({
    providerID: model.providerID,
    modelID: model.id,
    package: model.package ?? "unknown",
  });

const initialization = (model: RuntimeInfo, phase: InitializationPhase, cause: unknown) =>
  new ModelInitializationError({
    providerID: model.providerID,
    modelID: model.id,
    package: model.package ?? "unknown",
    phase,
    detail: causeMessage(cause) ?? `${phase} failed for ${model.package ?? "unknown"}`,
  });

// Unexpected throws still carry the most useful diagnosis in their message; a stack or an unknown value does not.
const causeMessage = (cause: unknown): string | undefined => {
  if (typeof cause === "string") return cause.trim() || undefined;
  if (!(cause instanceof globalThis.Error)) return undefined;
  const message = cause.message.trim();
  if (message) return message;
  return causeMessage(cause.cause);
};

export const resolveModel = (
  model: Info,
  variant: VariantID | undefined,
  credential?: Credential.Value,
  dependencies?: Dependencies,
) => withVariant(model, variant).pipe(Effect.flatMap((model) => fromCatalogModel(model, credential, dependencies)));

export const hasPackage = (model: Info) => Boolean(model.package) || ModelRoute.definition(model) !== undefined;

const refreshQuotaGate = (
  targets: readonly Model.Ref[],
  credentialByProvider: Map<string, Credential.ID>,
  dataDir: string | undefined,
  now: number,
  location?: string,
) =>
  Effect.gen(function* () {
    const targetProviders = new Set<string>(
      targets
        .map((target) => target.providerID)
        .filter((providerID) => ModelRoute.shouldFeedQuota(now, location, providerID)),
    );
    if (targetProviders.size === 0) return;
    const dueTargets = targets.filter((target) => targetProviders.has(target.providerID));
    let plans: readonly ModelPlan.Plan[] = [];
    try {
      plans = ModelPlan.readStore(dataDir).plans;
    } catch {
      return;
    }
    // Only plans that still feed the gate (#1340): ended plans are store history, not capacity.
    const relevantPlans = plans.filter((plan) => targetProviders.has(plan.providerID) && ModelPlan.feedsGate(plan));
    // Ended plans derive no replacement snapshot, so reconcile the retained gate state
    // against the plans that still feed it before any early return below (#1340).
    for (const providerID of targetProviders)
      ModelRoute.reconcileQuotaGate(
        providerID,
        new Set(relevantPlans.filter((plan) => plan.providerID === providerID).map((plan) => plan.id)),
      );
    if (relevantPlans.length === 0) return;

    const windows = relevantPlans.flatMap((plan) =>
      plan.quotas
        .filter((window) => window.windowHours !== undefined || (plan.coverage === "credits" && window.unit === "usd"))
        .map((window) => ({ plan, window })),
    );
    if (windows.length === 0) return;

    yield* ModelRouteLog.withDb((db) =>
      Effect.gen(function* () {
        const rowsByWindow = new Map<string, readonly (ModelUsage.TargetRow & { credentialID: string | null })[]>();
        for (const { plan, window } of windows) {
          const key = `${plan.id}:${window.name}`;
          if (rowsByWindow.has(key)) continue;
          rowsByWindow.set(key, yield* ModelRouteLog.targetUsage(db, QuotaSnapshot.usageSince(plan, window, now)));
        }
        for (const target of dueTargets) {
          const activeCredentialID = credentialByProvider.get(target.providerID);
          // Held credentials keep being fed after failover activates a sibling: their fresh
          // balance observations are the only way a balance hold on an inactive credential
          // can ever reach its release check.
          const heldCredentialIDs = ModelRoute.heldCredentialIDs(target.providerID)
            .map((id) => Credential.ID.make(id))
            .filter((id) => id !== activeCredentialID);
          const feed = (credentialID: Credential.ID | undefined) => {
            // Snapshots stay plan/provider-scoped, but the totals they are derived from are scoped
            // to what they will gate (#1106): a credential's snapshot sums only that credential's
            // rows, so one credential's usage can never mark another known-full. Unattributed rows
            // (credentialID null: env-served, or recorded before the column existed) never feed a
            // credential's totals; they feed only the provider scope, whose totals keep the
            // provider-wide sum this gate always used.
            const snapshots = QuotaSnapshot.deriveAll(
              relevantPlans.filter((plan) => plan.providerID === target.providerID),
              (plan, window) =>
                ModelUsage.sum(
                  (rowsByWindow.get(`${plan.id}:${window.name}`) ?? []).filter(
                    (row) =>
                      row.providerID === plan.providerID &&
                      (credentialID === undefined || row.credentialID === credentialID),
                  ),
                ),
              now,
              { now, balanceDeadThreshold: ModelRoute.currentConstants(location).quotaGate.balanceDeadThreshold },
            );
            if (snapshots.length === 0) return;
            const snapshot = QuotaSnapshot.gatingSnapshot(
              snapshots,
              now,
              ModelRoute.currentConstants(location).quotaGate.balanceDeadThreshold,
            );
            if (!snapshot) return;
            if (credentialID) {
              ModelRoute.observeCredentialQuota(target, credentialID, snapshot, now, location);
            } else {
              ModelRoute.observeProviderQuota(target, snapshot, now, location);
            }
          };
          feed(activeCredentialID);
          for (const held of heldCredentialIDs) feed(held);
        }
      }),
    ).pipe(Effect.orDie);
  });

/** The attempt-reported half of the quota gate's re-judgement (#1974): a reactive
 * quota skip is a judgement from one attempt's error, and the fleet's measured quota
 * snapshot — the gatherer's `quota-current.json` (code#1151), rewritten every ~15
 * minutes from the providers' own endpoints — outranks it. On the same feed cadence
 * as the plan-derived gate above — but on this pass's OWN feed stamps (code#8086: a stamp shared
 * with the gate is consumed by the gate's earlier run in the same resolution, which
 * starved this pass in production), each due target's skips are re-judged against the
 * freshest gathered reading for its model: headroom lifts the skip, a full reading
 * leaves it standing, and a provider the snapshot does not carry is left alone.
 * Nothing here spends an attempt to learn the answer; the reading is the evidence.
 *
 * The plant half rides the same pass (code#8086): the re-judgement above only
 * ever LIFTS holds, so a leg whose window the gatherer already reads at 100%
 * kept absorbing attempts until one of its own failures happened to plant a
 * reactive skip — the plant now comes from the reading itself, before any
 * attempt: `plantGatheredQuotaWall` holds the target out while the freshest
 * reading shows its window full, and lifts the plant on the first later
 * reading that shows room. A stale or missing snapshot plants nothing, and
 * selection falls back to attempt + bench exactly as before. */
const refreshQuotaSkips = (targets: readonly Model.Ref[], now: number, location?: string) =>
  Effect.sync(() => {
    const due = targets.filter((target) => ModelRoute.shouldFeedGatheredQuota(now, location, target.providerID));
    if (due.length === 0) return;
    const readings = QuotaCurrent.readSnapshot(Global.Path.state);
    if (readings.length === 0) return;
    for (const target of due) {
      ModelRoute.releaseQuotaSkipsForCurrent(target, readings, now, location);
      ModelRoute.plantGatheredQuotaWall(target, readings, now, location);
      ModelRoute.plantGatheredNearEmptyWall(target, readings, now, location);
      ModelRoute.observeGatheredProviderWall(target, readings, now, location);
    }
  });

/** Resolves catalog selections into runtime models for the current Location. */
export const layer = Layer.effect(
  Service,
  Effect.gen(function* () {
    const providers = yield* Provider.Service;
    const models = yield* Model.Service;
    const integrations = yield* Integration.Service;
    const npm = yield* Npm.Service;
    const aisdk = yield* AISDK.Service;
    const location = yield* Effect.serviceOption(Location.Service);
    const locationDirectory = Option.match(location, {
      onNone: () => undefined,
      onSome: (value) => value.directory as string,
    });
    const config = yield* Effect.serviceOption(Config.Service);
    const global = yield* Effect.serviceOption(Global.Service);
    const dataDir = Option.match(global, { onNone: () => undefined, onSome: (g) => g.data });
    const dependencies: Dependencies = {
      loadPackage: (specifier) => Provider.loadPackage(specifier, npm),
      loadAISDK: (model) => aisdk.model(model),
    };
    const prepare = Effect.fn("ModelResolver.prepare")(function* (
      selected: Info,
      variant?: VariantID,
      cacheFormat?: CacheFormat,
    ) {
      const provider = yield* providers.get(selected.providerID);
      const integrationID = provider?.integrationID ?? Integration.ID.make(selected.providerID);
      const connection = yield* integrations.connection.active(integrationID);
      const credential = connection ? yield* integrations.connection.resolve(connection) : undefined;
      const selectedVariant = yield* withVariant(selected, variant);
      const runtimeInfo: RuntimeInfo = {
        ...selectedVariant,
        // A route target's declared cache format overrides the model's own compatibility for this
        // resolution only; the catalog model stays as configured.
        ...(cacheFormat === undefined ? {} : { compatibility: { ...selectedVariant.compatibility, cacheFormat } }),
        settings: Provider.mergeOverlay(provider?.settings, Provider.modelSettings(selectedVariant.settings)),
      };
      return { provider, connection, credential, runtimeInfo };
    });
    const load = Effect.fn("ModelResolver.resolveModel")(function* (
      selected: Info,
      variant?: VariantID,
      cacheFormat?: CacheFormat,
    ) {
      const { provider, connection, credential, runtimeInfo } = yield* prepare(selected, variant, cacheFormat);
      const model = yield* fromCatalogModel(runtimeInfo, credential, dependencies);
      const runtime =
        provider?.activation === "enabled" &&
        credential === undefined &&
        !hasConfiguredAuth(runtimeInfo) &&
        usesAPIKeyAuth(runtimeInfo.package)
          ? LanguageModel.update(model, { api: Api.record(model.api).with({ auth: Auth.none }) })
          : model;
      return {
        resolved: {
          model: runtime,
          ref: Ref.make({
            id: selected.id,
            providerID: selected.providerID,
            ...(variant === undefined ? {} : { variant }),
          }),
          capabilities: selected.capabilities,
          cost: selected.cost,
          limit: selected.limit,
          compaction: runtimeInfo.settings?.compaction,
          cache: runtimeInfo.settings?.cache,
          // The WebSocket transport can't present a client certificate, so `tls` keeps the model on HTTP.
          transport: Provider.tls(provider?.settings ?? {}) ? "http" : provider?.settings?.transport,
          chunkTimeout: Provider.timeout(provider?.settings?.chunkTimeout),
          // Membership caps declared on the provider definition (#2253): a direct
          // resolution meters against the same shared account as a routed one.
          ...(provider &&
          ModelRoute.membershipLimits(
            selected.providerID,
            provider.canonical === undefined ? undefined : String(provider.canonical),
            locationDirectory,
          )
            ? {
                membership: {
                  providerID: selected.providerID,
                  ...(provider.canonical === undefined ? {} : { canonical: String(provider.canonical) }),
                },
              }
            : {}),
          ...(connection?.type === "credential" ? { servingCredentialID: connection.id } : {}),
          ...(connection?.type === "credential" && connection.methodID !== undefined
            ? { servingMethodID: connection.methodID }
            : {}),
        } satisfies Resolved,
        // #6: the credential that actually served this load, captured from the same active
        // connection the request was built from. Callers must use this — never a snapshot of
        // the active credential taken earlier — for serving attribution and failover
        // exclusion: a concurrent session may have activated a different credential in
        // between, and benching or excluding the wrong one is the failure this prevents.
        servingCredentialID: connection?.type === "credential" ? connection.id : undefined,
      };
    });
    const loadMedia = Effect.fnUntraced(function* <Runtime>(
      ref: Ref,
      type: Model.Type,
      is: (value: unknown) => value is Runtime,
    ) {
      const info = (yield* models.available([type])).find(
        (model) => model.providerID === ref.providerID && model.id === ref.id,
      );
      if (!info) return undefined;
      const { provider, credential, runtimeInfo } = yield* prepare(info, ref.variant);
      // Same no-key rule as chat in `load`. A built image or decision model can't have its auth swapped like chat,
      // so the package gets `apiKey: false` up front and builds the model without auth.
      const keyless =
        provider?.activation === "enabled" &&
        credential === undefined &&
        !hasConfiguredAuth(runtimeInfo) &&
        usesAPIKeyAuth(runtimeInfo.package);
      return yield* fromCatalogMedia(
        keyless ? { ...runtimeInfo, settings: { ...runtimeInfo.settings, apiKey: false } } : runtimeInfo,
        is,
        credential,
        dependencies,
      );
    });
    const fallback = Effect.fn("ModelResolver.fallback")(function* () {
      const model = yield* models.default();
      if (model && hasPackage(model)) return model;
      return (yield* models.available()).find((model) => hasPackage(model) && Model.supportsText(model));
    });
    // Cross-route cascade (#1014, PR2): when a route exhausts, the session re-enters
    // through a parent route that nests it instead of dying on the sub-route. Tried
    // targets are tracked by provider/model/effort ref across definitions —
    // per-definition index sets cannot seed a parent's tried set — and visited
    // routes keep the upward walk from re-entering a route the chain already
    // exhausted. `chain` holds every route the cascade has stood on, nearest
    // last, so a parent that itself exhausts continues to its own parents and
    // then to the remaining parents of the routes below it, in proximity order.
    interface CascadeState {
      readonly triedRefs: Set<string>;
      readonly visitedRoutes: Set<string>;
      readonly chain: Array<{
        readonly definition: ModelRoute.Definition;
        readonly tried: ReadonlySet<number>;
      }>;
      // Typed load failures recorded at cascade boundaries, in attempt order.
      // When no route in the cascade resolves, the first one surfaces instead
      // of a bare RouteUnavailableError, so configuration and authorization
      // failures keep their identity for session error classification.
      readonly loadErrors: Array<Error>;
      /** The claiming session's kind for the #566 root-start gate, carried through
       * the cascade so fallback branches judge starts exactly as the initial
       * resolution does. Undefined when no session claims the resolution. */
      readonly kind?: ModelRoute.SessionKind;
    }
    // The effort a target would serve a request for `requestedVariant` at: its
    // own fixed variant, else the requested variant as the target's remap
    // translates it, else the target's default. Undefined means the model's own
    // default effort. Shared by the bench candidacy read in resolveRouteWithin
    // and the tried key below, so both judge a leg by the same effort.
    const cascadeServedVariant = (
      definition: ModelRoute.Definition,
      index: number,
      requestedVariant: VariantID | undefined,
    ): string | undefined => {
      const target = definition.targets[index];
      if (!target) return undefined;
      if (target.variant) return target.variant;
      const targetVariants = definition.targetVariants[index];
      if (requestedVariant === undefined) return targetVariants?.default;
      const tier = ModelRouteExpansion.canonicalEffortTier(String(requestedVariant));
      if (tier !== undefined) {
        const rung = ModelRoute.effortForTarget(definition, index, tier);
        if (rung !== undefined) return typeof rung === "string" ? rung : undefined;
      }
      const remapped = targetVariants?.map?.[requestedVariant];
      if (remapped === false) return undefined;
      if (typeof remapped === "string") return remapped;
      return requestedVariant;
    };
    // Within-call tried identity (#10367, design point 1): provider / model /
    // effort, in the traffic-key shape model-route.ts uses for its per-effort
    // traffic maps. A leg tried at one effort no longer skips the same model
    // reached at another effort through another pool or fallback chain in the
    // same call's walk; the same effort reached again still prunes. The
    // cross-call bench keeps its coarser provider/model key — seeding its
    // granularity by failure class is design point 2, a later slice.
    const cascadeRefKey = (
      definition: ModelRoute.Definition,
      index: number,
      requestedVariant: VariantID | undefined,
    ): string => {
      const target = definition.targets[index];
      const effort = cascadeServedVariant(definition, index, requestedVariant);
      return `${target.providerID}/${target.id}@${effort ?? "default"}`;
    };
    const resolveRouteWithin = (
      selected: Info,
      definition: ModelRoute.Definition,
      requestedVariant: VariantID | undefined,
      triedTargets: Set<number>,
      allowCooling: boolean,
      sessionID: string | undefined,
      requestTokens: number | undefined,
      cascade: CascadeState,
      // Whether the last-resort set may seat a quota-dead target when nothing
      // undead remains. Initial resolution allows it (code#8086); the fallback
      // cascade's last-resort pass does not — a quota-dead target stays
      // unseated there so a walled route still stops cleanly (#1806, #7073).
      allowQuotaDeadLastResort = true,
    ): Effect.Effect<Resolved | undefined, Error> =>
      Effect.gen(function* () {
        const now = Date.now();
        // The effort a target would serve this request at (cascadeServedVariant,
        // shared with the within-call tried key). Bench reads are addressed at
        // this leg (door × model × effort): a sibling effort's traffic bench must
        // neither hold this leg out nor be invisible to it. The pick below
        // re-derives the same value with the catalog source in hand (a target
        // that lacks the requested variant natively serves its default); the
        // candidacy read here cannot consult the catalog, so it judges by the
        // remap alone.
        const servedVariantFor = (index: number): string | undefined =>
          cascadeServedVariant(definition, index, requestedVariant);
        let lastError: Error | undefined;
        // The active stored credential per target provider (#6): the ready filter gates on the
        // credential that would actually serve the target, not only on the target itself.
        // This snapshot is gate input only — serving attribution comes from load() itself,
        // because the active credential can change between this read and the load.
        const credentialByProvider = new Map<string, Credential.ID>();
        // Each target provider's canonical provider (#2253): membership caps are
        // declared on the canonical account and shared by its aliases, so the
        // ready filter and the Resolved both name it.
        const canonicalByProvider = new Map<string, string>();
        // Every stored credential per target provider, active first (#1806): the ready
        // filter below gates a leaf on its *effective* credential — the first stored
        // credential that could actually serve it — not on the active one alone. The
        // active-only snapshot judged a multi-credential leaf by a credential that
        // would never serve it, stranding leaves whose active credential was
        // credential-cooling or quota-blocked while a sibling credential was healthy.
        const credentialsByProvider = new Map<string, Array<Credential.ID>>();
        for (const target of definition.targets) {
          if (credentialByProvider.has(target.providerID)) continue;
          const provider = yield* providers.get(target.providerID);
          if (provider?.canonical !== undefined) canonicalByProvider.set(target.providerID, String(provider.canonical));
          const integrationID = provider?.integrationID ?? Integration.ID.make(target.providerID);
          const connection = yield* integrations.connection.active(integrationID);
          if (connection?.type === "credential") {
            credentialByProvider.set(target.providerID, connection.id);
            const info = yield* Effect.suspend(() => integrations.get(integrationID)).pipe(
              Effect.catchCause(() => Effect.succeed(undefined)),
            );
            const stored = (info?.connections ?? []).flatMap((item) =>
              item.type === "credential" && item.id !== connection.id ? [item.id] : [],
            );
            credentialsByProvider.set(target.providerID, [connection.id, ...stored]);
          }
        }
        yield* refreshQuotaGate(definition.targets, credentialByProvider, dataDir, now, locationDirectory);
        yield* refreshQuotaSkips(definition.targets, now, locationDirectory);
        // The credential a target's eligibility is judged by at `at`: the active one
        // when it can serve, else the first stored sibling that can (not credential-
        // cooling beyond a due probe, not quota-blocked). `activate` is set only in
        // that sibling case — the pick then activates it before load, the same switch
        // credentialFallback performs after a served failure (#6). When every stored
        // credential is blocked, the active one is returned, so the exclusion reasons
        // and the last-resort known-full handling below behave exactly as before.
        const effectiveCredential = (
          target: ModelRoute.Target,
          at: number,
        ): { readonly id: Credential.ID; readonly activate: boolean } | undefined => {
          const candidates = credentialsByProvider.get(target.providerID);
          if (!candidates || candidates.length === 0) return undefined;
          for (const id of candidates) {
            const cooling =
              ModelRoute.credentialCooldownUntil(target, id, at) > at && !ModelRoute.probeDue(target, id, at);
            if (cooling) continue;
            if (ModelRoute.credentialQuotaBlocked(id, at, locationDirectory) !== undefined) continue;
            return { id, activate: id !== candidates[0] };
          }
          return { id: candidates[0], activate: false };
        };
        const makeResolved = (
          current: Resolved,
          // The target `current` resolved, whose own first-output wait applies under nestedTimeout own.
          targetIndex: number,
          origin: (() => Effect.Effect<Resolved | undefined, Error>) | undefined,
          credentialFallback: (() => Effect.Effect<Resolved | undefined, Error>) | undefined,
          // The credential load() actually served this resolution with (#6), authoritative
          // even when undefined (an env connection served): the credentialByProvider
          // snapshot is only the ready filter's gate input, never serving attribution.
          servingCredentialID: Credential.ID | undefined,
          // The bench probe claim the pick spent (#1478), when it spent one: only the
          // resolution that walked away with the pick carries it — credential-fallback
          // re-resolutions of the same target spend no new claim and pass none.
          probeClaim?: { readonly claimedAt: number; readonly token: number; readonly credentialID?: Credential.ID },
          // The last-resort seat's recheck instant (#1806), when this pick seated one.
          recheckAt?: number,
        ): Resolved => {
          const branch = {
            tried: new Set(triedTargets),
            kind: cascade.kind,
            triedRefs: new Set(cascade.triedRefs),
            visitedRoutes: new Set(cascade.visitedRoutes),
            chain: [...cascade.chain],
            loadErrors: [...cascade.loadErrors],
          };
          return {
            ...current,
            // The membership caps the picked target's provider declares (#2253),
            // resolved at pick time so the runner's gate needs nothing else. An
            // uncapped provider carries none.
            ...(ModelRoute.membershipLimits(
              current.ref.providerID,
              canonicalByProvider.get(current.ref.providerID),
              locationDirectory,
            )
              ? {
                  membership: {
                    providerID: current.ref.providerID,
                    ...(canonicalByProvider.get(current.ref.providerID)
                      ? { canonical: canonicalByProvider.get(current.ref.providerID) }
                      : {}),
                  },
                }
              : {}),
            // The alias advertises the safest shared request shape. Pricing and provider metadata stay
            // tied to the concrete target that answered.
            capabilities: selected.capabilities,
            limit: selected.limit,
            // A native provider checkpoint is not portable across the route's targets.
            compaction: undefined,
            routing: {
              routeID: definition.id,
              target: current.ref,
              ...(definition.system ? { system: definition.system } : {}),
              policy: ModelRoute.targetPolicy(definition, targetIndex),
              // Two requests by default: a single transient failure on a steady target is retried before the
              // route moves on. Rate limits skip the retry (see the runner). Set 1 to fail over at once.
              attempts: definition.attempts ?? 2,
              ...(definition.hedgeAfterMs ? { hedgeAfterMs: definition.hedgeAfterMs } : {}),
              autonomy: definition.autonomy,
              ...(servingCredentialID ? { credentialID: servingCredentialID } : {}),
              ...(probeClaim ? { probeClaim } : {}),
              ...(recheckAt !== undefined ? { recheckAt } : {}),
              fallback: () => {
                // Branch-local cascade state (#1014 Codex P2): a fallback call is a
                // speculative branch as often as it is the primary's next step — a
                // hedge explores it before the primary settles. Each call starts
                // from the state as of this resolution, so a hedge exploration
                // cannot consume the parent route (visited marks, tried refs) the
                // primary's own fallback still needs; progression continues
                // through the Resolved each call returns and its own fallback.
                const branchTried = new Set(branch.tried);
                const branchState: CascadeState = {
                  kind: branch.kind,
                  triedRefs: new Set(branch.triedRefs),
                  visitedRoutes: new Set(branch.visitedRoutes),
                  chain: [...branch.chain],
                  loadErrors: [...branch.loadErrors],
                };
                return resolveRouteWithin(
                  selected,
                  definition,
                  requestedVariant,
                  branchTried,
                  false,
                  sessionID,
                  requestTokens,
                  branchState,
                ).pipe(
                  // An exhausted-with-load-failures route is a cascade boundary,
                  // not a fatal error (#1014 Codex P2): record the typed failure
                  // and let the parents try; it re-surfaces below if nothing in
                  // the cascade resolves. Defects still propagate (Effect.catch
                  // only handles typed failures).
                  Effect.catch((error) => {
                    branchState.loadErrors.push(error);
                    return Effect.succeed(undefined);
                  }),
                  Effect.flatMap((next) =>
                    next
                      ? Effect.succeed(next)
                      : cascadeToParent(
                          definition,
                          branchTried,
                          requestedVariant,
                          sessionID,
                          requestTokens,
                          branchState,
                        ),
                  ),
                  // Cross-route substitution (#12228): with the route and its
                  // parents exhausted, an open door of the same class beats
                  // re-seating a cooling door of this route in the last-resort
                  // pass below — the same principle that seats a healthy
                  // parent ahead of a cooling in-route target. For the walled
                  // doors the policy names (quota, auth) the last-resort pass
                  // cannot seat them anyway, so substitution is the only
                  // productive step left before the structured ending.
                  Effect.flatMap((next) =>
                    next
                      ? Effect.succeed(next)
                      : cascadeToSubstitute(definition, requestedVariant, sessionID, requestTokens, branchState),
                  ),
                  // Last resort, last (#7073): when no ready candidate remains
                  // anywhere in the cascade — every untried target cooling or
                  // quota-walled — seat the least-bad remaining target of this
                  // route instead of refusing, exactly as initial resolution
                  // does (allowCooling). Case (b) died here: the 404's fallback
                  // found popesdrew credential-cooling and the luna credential
                  // ~57s from recovery, and the turn ended even though the
                  // cascade still had candidates. The pass runs only after the
                  // parents' ready candidates, so a healthy parent seat always
                  // wins over a cooling in-route one; the tried set keeps
                  // progression terminating through the usable set. The pass
                  // seats only targets that are not quota-dead in any scope:
                  // cooling targets (a credential bench minutes or hours
                  // deep, like the incident's) are seatable, quota-dead ones
                  // stay unseated so a quota-walled route still stops
                  // cleanly (#1806).
                  Effect.flatMap((resolved) =>
                    resolved
                      ? Effect.succeed(resolved)
                      : resolveRouteWithin(
                          selected,
                          definition,
                          requestedVariant,
                          new Set(branchTried),
                          true,
                          sessionID,
                          requestTokens,
                          branchState,
                          false,
                        ).pipe(
                          Effect.catch((error) => {
                            branchState.loadErrors.push(error);
                            return Effect.succeed(undefined);
                          }),
                        ),
                  ),
                  Effect.flatMap((resolved) =>
                    resolved
                      ? Effect.succeed(resolved)
                      : branchState.loadErrors.length > 0
                        ? Effect.fail(branchState.loadErrors[0])
                        : Effect.succeed(undefined),
                  ),
                );
              },
              ...(origin ? { origin } : {}),
              ...(credentialFallback ? { credentialFallback } : {}),
            },
          };
        };
        // A target whose remap sits the requested level out is never used at it, not even as a last resort.
        const sitsOut = (index: number) =>
          requestedVariant !== undefined && definition.targetVariants[index]?.map?.[requestedVariant] === false;
        const effortTier =
          requestedVariant === undefined
            ? undefined
            : ModelRouteExpansion.canonicalEffortTier(String(requestedVariant));
        if (effortTier !== undefined && definition.targetTierLimits !== undefined && requestTokens !== undefined) {
          const applicable = definition.targets.flatMap((_, index) => {
            const rung = ModelRoute.effortForTarget(definition, index, effortTier);
            return sitsOut(index) || rung === false ? [] : [index];
          });
          const exceededTargets = applicable.filter((index) =>
            ModelRoute.overLimit(definition, index, requestTokens, requestedVariant),
          );
          if (applicable.length > 0 && exceededTargets.length === applicable.length) {
            const limits = exceededTargets
              .map((index) => definition.targetTierLimits?.[index]?.[effortTier]?.total)
              .filter((limit): limit is number => limit !== undefined && limit !== null);
            if (limits.length > 0) {
              const limit = Math.max(...limits);
              return yield* new TierLimitExceededError({
                routeID: definition.id,
                tier: effortTier,
                reason: "tier-limit-exceeded",
                metric: "total",
                requested: requestTokens,
                limit,
              });
            }
          }
        }
        while (triedTargets.size < definition.targets.length) {
          const indexes = definition.targets.flatMap((_, index) =>
            triedTargets.has(index) || sitsOut(index) ? [] : [index],
          );
          const unavailable = new Map<number, string>(
            definition.targets.flatMap((_, index) =>
              !triedTargets.has(index) && sitsOut(index) ? [[index, "sits-out-level"] as const] : [],
            ),
          );
          const overLimit = new Set<number>();
          // The #566 root-start gate, judged per target: only a NEW root session
          // is gated — a session this route already serves on the target (its
          // sticky pick or its continuity current) is running, not starting, and
          // subsessions are never root-start gated (their stop is the known-full
          // gate at 100%). No session at all means no start to judge.
          const rootStartBlockFor = (index: number) => {
            if (cascade.kind !== "root" || sessionID === undefined) return undefined;
            const target = definition.targets[index];
            if (ModelRoute.sessionTarget(definition.id, sessionID) === index) return undefined;
            if (ModelRoute.continuityOf(definition.id, sessionID)?.current === `${target.providerID}/${target.id}`)
              return undefined;
            return ModelRoute.rootStartBlocked(target, effectiveCredential(target, now)?.id, now, locationDirectory);
          };
          const ready = indexes.filter((index) => {
            const target = definition.targets[index];
            const until = ModelRoute.cooldownUntil(target, now, locationDirectory, servedVariantFor(index));
            // A fixed route only fails over: provider holds, skips and budgets are rules and above.
            const rules = ModelRouteAutonomy.usesRules(definition.autonomy);
            const scope = ModelRoute.scopeOf(definition, [], locationDirectory);
            // A user's "avoid" holds on every route; learned skips and budgets are rules the route opted into.
            // The two are reported distinctly (#1976): "user-skip" is only the operator's own
            // override; a learned reactive quota skip is "quota-skip" — the shared label sent
            // one diagnosis hunting for an operator record that never existed.
            const isUserSkipped = ModelRoute.userSkipped(target, now, scope);
            const isSkipped = isUserSkipped || (rules && ModelRoute.skipped(target, now, scope));
            const isOverBudget = rules && ModelRoute.overBudget(target, definition.budgets?.[index], now, scope);
            // A target whose ceiling the request does not fit is skipped at every level, like a
            // cooldown or a provider hold rather than a soft budget: the request cannot be served
            // there. It is checked last so a target excluded for any existing reason keeps that
            // reason, and only a limit-only exclusion is attributed to the limit.
            const isOverLimit = ModelRoute.overLimit(definition, index, requestTokens, requestedVariant);
            if (isOverLimit) overLimit.add(index);
            const credentialID = effectiveCredential(target, now)?.id;
            const limited = rules ? ModelRoute.limitedUntil(target, now, credentialID) : 0;
            // An upstream tier-limit answer holds the provider's whole membership
            // account out (#2253 backstop): every target of the account is excluded
            // until the stated reset, whatever its own per-target holds say.
            const membershipHeld = ModelRoute.membershipHeldUntil(
              target.providerID,
              canonicalByProvider.get(target.providerID),
              now,
            );
            // A burst hold steers new sessions away but leaves a session on the target it is already using.
            const kept =
              limited > now &&
              ModelRoute.keepsThrough(definition.id, sessionID, target, now, credentialID, locationDirectory);
            const credentialUntil = credentialID
              ? ModelRoute.credentialCooldownUntil(target, credentialID, now, servedVariantFor(index))
              : 0;
            const quotaBlock = credentialID
              ? ModelRoute.credentialQuotaBlocked(credentialID, now, locationDirectory)
              : undefined;
            const providerBlock = ModelRoute.providerQuotaBlocked(target, now, locationDirectory);
            const rootStartBlock = rootStartBlockFor(index);
            // Half-open probe (#1123): a bench whose known quota window reset has passed admits
            // one probe attempt instead of excluding the leaf until the ladder expires. This
            // admission is tentative — the claim is spent only when selection actually picks
            // the target, below — so a probe is never consumed by a target the route passed over.
            // probeDue is self-gating (a quota bench must be standing past its reset; a
            // probe-pending auth bench, code#9950, is due precisely because its cooldown
            // has lapsed). While a probe is outstanding the scope admits nothing else.
            const targetProbe = ModelRoute.probeDue(target, undefined, now, servedVariantFor(index));
            const credentialProbe =
              credentialID !== undefined && ModelRoute.probeDue(target, credentialID, now, servedVariantFor(index));
            const targetProbeHeld = ModelRoute.probeInFlight(target, undefined, now, servedVariantFor(index));
            const credentialProbeHeld =
              credentialID !== undefined &&
              ModelRoute.probeInFlight(target, credentialID, now, servedVariantFor(index));
            if (until > now && !targetProbe) unavailable.set(index, `cooldown-until:${until}`);
            else if (credentialUntil > now && !credentialProbe)
              unavailable.set(index, `credential-cooldown-until:${credentialUntil}`);
            else if (targetProbeHeld) unavailable.set(index, "bench-probe-in-flight");
            else if (credentialProbeHeld) unavailable.set(index, "credential-bench-probe-in-flight");
            else if (quotaBlock) unavailable.set(index, `quota-known-full-until:${quotaBlock.until ?? "unknown"}`);
            else if (providerBlock)
              unavailable.set(index, `provider-quota-known-full-until:${providerBlock.until ?? "unknown"}`);
            else if (rootStartBlock)
              unavailable.set(index, `root-start-blocked-until:${rootStartBlock.until ?? "unknown"}`);
            else if (membershipHeld > now) unavailable.set(index, `membership-held-until:${membershipHeld}`);
            else if (limited > now && !kept) unavailable.set(index, `provider-limit-until:${limited}`);
            else if (isSkipped) unavailable.set(index, isUserSkipped ? "user-skip" : "quota-skip");
            else if (isOverBudget) unavailable.set(index, "soft-budget");
            else if (isOverLimit) unavailable.set(index, "over-limit");
            return (
              (until <= now || targetProbe) &&
              (credentialUntil <= now || credentialProbe) &&
              !targetProbeHeld &&
              !credentialProbeHeld &&
              quotaBlock === undefined &&
              providerBlock === undefined &&
              rootStartBlock === undefined &&
              membershipHeld <= now &&
              (limited <= now || kept) &&
              !isSkipped &&
              !isOverBudget &&
              !isOverLimit
            );
          });
          // Budgets and skips are soft limits: if every remaining target is excluded, try the
          // configured tree as a last resort rather than refusing a turn. A known-full
          // credential is not a soft limit (#6): the last resort excludes one while any
          // remaining target's credential is not known-full. Context ceilings are
          // hard limits — the request cannot be served over a target's ceiling — so over-limit
          // targets stay excluded even in the last resort, and they are filtered out
          // before the non-full choice so an over-limit target cannot mask a
          // known-full-but-fitting target as the last resort.
          const usable = indexes.filter((index) => !overLimit.has(index));
          const nonFull = usable.filter((index) => {
            const target = definition.targets[index];
            const credentialID = effectiveCredential(target, now)?.id;
            // Dead in any scope counts as full for this preference (code#8086):
            // a credential-less leaf’s exhaustion lives only in its target bench, and
            // a provider gate or a quota bench on the serving credential is the same
            // answer in another scope. Consulting the credential gate alone let the
            // last resort seat legs whose quota was exhausted for weeks over legs
            // that were merely benched and about to serve again. lastResortDead
            // folds those quota reads together with the leg's own long traffic
            // bench (door × model × effort): a window-length retry-after the
            // provider stated in traffic is a window, and the leg is out — not
            // merely cooling — while it stands (Drew, 2026-11-14).
            if (ModelRoute.lastResortDead(target, credentialID, now, locationDirectory, servedVariantFor(index)))
              return false;
            if (ModelRoute.providerQuotaBlocked(target, now, locationDirectory) !== undefined) return false;
            if (credentialID === undefined) return true;
            return ModelRoute.credentialQuotaBlocked(credentialID, now, locationDirectory) === undefined;
          });
          // No pool-level hard exclusion (Drew, 2026-11-07): a pool cannot run out —
          // only a leaf’s own model, credential, or provider can — so the last resort
          // is the usable set itself, preferring targets that are not quota-dead in
          // any scope while any such target remains. One carve-out, Drew 2026-11-14:
          // a leg out under a long traffic bench is never dealt, even as a last
          // resort — the provider stated its wait in traffic, and dealing anyway is
          // what burned fresh sessions into the Go doors' throttle (one 429 each,
          // bench re-planted, hundreds of attempts an hour). The doctrine above
          // governs quota reads, and they keep their grace here: a quota-gated or
          // short-benched leg may still be dealt when nothing undead remains. A
          // long-benched leg may not; when every usable leg is one, the last
          // resort is empty and the turn is refused rather than dealt into the wall.
          const longBenched = (index: number) => {
            const target = definition.targets[index];
            return ModelRoute.longTrafficBenched(
              target,
              effectiveCredential(target, now)?.id,
              now,
              locationDirectory,
              servedVariantFor(index),
            );
          };
          // An auth-benched leg is never dealt either, even as a last resort
          // (#2555): an entitlement refusal cannot heal by itself, so the leg is
          // dead until a credential or plan change — dealing it re-plants the
          // bench and burns the attempt, hundreds of times an hour when a route
          // whose other doors are quota-full has only the dead leg left. Its
          // re-admission is the bench expiry's single probe (code#9950). When
          // every usable leg is long-benched or auth-benched, this filter
          // leaves the last resort empty and the turn is refused, exactly as
          // the long-bench carve-out already provides.
          const authBenched = (index: number) => {
            const target = definition.targets[index];
            return ModelRoute.authBenched(
              target,
              effectiveCredential(target, now)?.id,
              now,
              locationDirectory,
              servedVariantFor(index),
            );
          };
          const lastResort = allowQuotaDeadLastResort
            ? nonFull.length > 0
              ? nonFull
              : usable.filter((index) => !longBenched(index) && !authBenched(index))
            : nonFull;
          // A root start is refused rather than seated on a root-start-blocked
          // pool (#566): the gate's answer is redirect-or-refuse, never a
          // last-resort start above the threshold.
          const startable =
            cascade.kind === "root" ? lastResort.filter((index) => rootStartBlockFor(index) === undefined) : lastResort;
          const eligible = ready.length > 0 ? ready : allowCooling ? startable : [];
          // A last-resort seat (nothing ready) carries the earliest moment an
          // excluded candidate re-admits (#1806): the untried candidates'
          // recorded exclusion instants and every non-eligible target's bench
          // end (tried targets included — the candidate a cascade already
          // spent is exactly the one a retry should wait for).
          const lastResortRecheckAt =
            ready.length === 0 && allowCooling && eligible.length > 0
              ? definition.targets.reduce<number | undefined>((earliest, target, candidate) => {
                  if (eligible.includes(candidate)) return earliest;
                  if (sitsOut(candidate) || overLimit.has(candidate)) return earliest;
                  const reason = unavailable.get(candidate);
                  const stated = reason ? /until:(\d+)$/.exec(reason) : null;
                  const benchEnd = ModelRoute.cooldownUntil(target, now, locationDirectory);
                  const skipEnd = ModelRoute.quotaSkipUntil(target, now, locationDirectory);
                  const instant = Math.min(
                    stated ? Number(stated[1]) : Number.POSITIVE_INFINITY,
                    benchEnd > now ? benchEnd : Number.POSITIVE_INFINITY,
                    skipEnd !== undefined && skipEnd > now ? skipEnd : Number.POSITIVE_INFINITY,
                  );
                  if (!Number.isFinite(instant) || instant <= now) return earliest;
                  return earliest === undefined || instant < earliest ? instant : earliest;
                }, undefined)
              : undefined;
          // The session's pinned member (#2671) leads only while it is healthy: ready (not benched,
          // held, avoided or over budget) and not quota-demoted. Anything less — including the
          // last-resort pass, where nothing is ready — falls back to the pool's normal order.
          const pinned = sessionID === undefined ? undefined : ModelRoute.pinnedLeaf(definition, sessionID);
          const preferred =
            pinned !== undefined &&
            ready.includes(pinned) &&
            !ModelRoute.demoted(
              definition.targets[pinned],
              now,
              effectiveCredential(definition.targets[pinned], now)?.id,
              locationDirectory,
            )
              ? pinned
              : undefined;
          const selection = ModelRoute.nextTargetWithPath(
            definition,
            new Set(eligible),
            triedTargets,
            sessionID,
            sessionID !== undefined,
            requestedVariant,
            unavailable,
            Math.random,
            (index) => effectiveCredential(definition.targets[index], now)?.id,
            locationDirectory,
            preferred,
          );
          if (selection === undefined) break;
          const index = selection.index;
          triedTargets.add(index);
          const target = definition.targets[index];
          const probeToken = ModelRoute.nextProbeClaimToken();
          // Spend a due bench's probe claim on the target selection actually picked (#1123):
          // exactly one resolution walks away with it, and its outcome (completed/failed in
          // the runner) is what ends or renews the bench. Claims on scopes that are not due
          // — an ordinary eligible target — are refused and change nothing. One token
          // names the pick's spend on every scope it claims (#1486).
          const targetClaimed = ModelRoute.claimBenchProbe(target, undefined, now, probeToken, servedVariantFor(index));
          const probeCredential = effectiveCredential(target, now)?.id;
          const credentialClaimed = probeCredential
            ? ModelRoute.claimBenchProbe(target, probeCredential, now, probeToken, servedVariantFor(index))
            : false;
          // The claim this pick walked away with (#1478): stamped on the Resolved below so a
          // consumer that never attempts the model can release it, and one that does attempt
          // it knows the claim is its to settle. The release is token-guarded, so naming
          // both scopes is safe — a scope this pick did not claim does not match and no-ops.
          const probeClaim =
            targetClaimed || credentialClaimed
              ? { claimedAt: now, token: probeToken, ...(probeCredential ? { credentialID: probeCredential } : {}) }
              : undefined;
          const source = yield* models.get(target.providerID, target.id);
          if (!source?.enabled) {
            // This pick spent a probe claim but will never be attempted: hand it back
            // (#1486, review follow-up) instead of stranding it until the bench expires.
            if (probeClaim) {
              ModelRoute.releaseBenchProbe(target, undefined, probeClaim.claimedAt, probeClaim.token);
              if (probeClaim.credentialID)
                ModelRoute.releaseBenchProbe(target, probeClaim.credentialID, probeClaim.claimedAt, probeClaim.token);
            }
            continue;
          }
          // The pick was judged on its effective credential (#1806): when that is a
          // stored sibling of the blocked active credential, activate it before the
          // load so the load actually serves on it — the same switch
          // credentialFallback performs after a served failure (#6).
          const effective = effectiveCredential(target, now);
          if (effective?.activate) {
            yield* Effect.suspend(() => integrations.connection.activate(effective.id)).pipe(
              Effect.catchCause(() => Effect.void),
            );
          }
          const targetVariants = definition.targetVariants[index];
          // A requested route variant runs the target at its remap, else at the same variant when the
          // target has it natively. A target that can do neither sits the level out: its remap says
          // false, so it was never a candidate (config/plugin/model-routes.ts routeVariants and expand).
          const remapped = requestedVariant === undefined ? undefined : targetVariants?.map?.[requestedVariant];
          const effortTier =
            requestedVariant === undefined
              ? undefined
              : ModelRouteExpansion.canonicalEffortTier(String(requestedVariant));
          const pathEffortRung =
            effortTier === undefined ? undefined : ModelRoute.effortForPath(definition, selection, effortTier);
          const effortRung =
            effortTier === undefined ? undefined : (pathEffortRung ?? targetVariants?.effort?.[effortTier]);
          const mapped =
            effortTier !== undefined && targetVariants?.effort !== undefined
              ? typeof effortRung === "string"
                ? effortRung
                : undefined
              : requestedVariant !== undefined
                ? remapped === false
                  ? undefined
                  : typeof ownValue(targetVariants?.map ?? {}, requestedVariant) === "string"
                    ? (ownValue(targetVariants?.map ?? {}, requestedVariant) as string)
                    : source.variants.some((item) => item.id === requestedVariant)
                      ? requestedVariant
                      : undefined
                : targetVariants?.default;
          const hasEffortRung =
            effortTier !== undefined && (pathEffortRung !== undefined || targetVariants?.effort !== undefined);
          const servedVariant = hasEffortRung
            ? typeof effortRung === "string"
              ? VariantID.make(effortRung)
              : undefined
            : (target.variant ?? (mapped === undefined ? undefined : VariantID.make(mapped)));
          const sourceForLoad = hasEffortRung ? { ...source, defaultVariant: undefined, lockVariant: false } : source;
          const resolved = yield* Effect.result(
            load(sourceForLoad, servedVariant, definition.targetCacheFormats?.[index]?.cacheFormat),
          );
          if (Result.isFailure(resolved)) {
            // The pick's probe claim settles here too (#1486): the target scope benches as
            // before, and a credential-scope claim from the same pick renews with it.
            ModelRoute.failed(
              target,
              definition.health,
              now,
              undefined,
              undefined,
              locationDirectory,
              probeClaim,
              servedVariant,
            );
            lastError = resolved.failure;
            // A request never went out, but the reason a configured target could not be used is
            // worth its own record: this is where a broken target shows up as resolution failures.
            const reason = resolved.failure as { _tag?: string; message?: string };
            ModelRouteLog.record({
              kind: "attempt",
              row: {
                time_started: now,
                time_ended: Date.now(),
                session_id: sessionID,
                route_id: definition.id,
                provider_id: target.providerID,
                model_id: target.id,
                variant: target.variant,
                outcome: "resolution-failure",
                error_tag: reason._tag,
                error_message: reason.message,
                retryable: false,
                output_started: false,
              },
            });
            continue;
          }
          const current = resolved.success.resolved;
          // The credential that served this resolution, as captured by load() itself (#6):
          // attribution and failover exclusion use this, never the credentialByProvider
          // snapshot — a concurrent session may have switched the active credential
          // between the snapshot and this load, and the two can name different credentials.
          const servingCredentialID = resolved.success.servingCredentialID;
          // #6 credential failover for this target: activate the next eligible stored credential
          // on the target's own integration and re-resolve the same target on it. The opencode-go
          // Lab -> Personal fall-through is this same path; there is no special case.
          // The fallback excludes the credential that served this resolved target, captured
          // at resolution time — not whatever happens to be active when the fallback runs:
          // another session may already have activated a healthy credential after this one
          // resolved, and that credential stays an eligible candidate (#6).
          // The chain also carries every credential it has already served (`attempted`):
          // eligibility is health-based, so a credential whose short cooldown expires
          // mid-chain would otherwise become a candidate again and the walk could cycle
          // between two credentials indefinitely instead of reaching route fallback.
          // Each credential is tried at most once per chain; a fresh resolution starts
          // a fresh chain (#1379, Codex review on PR #1392).
          const credentialFallback =
            (servingID: Credential.ID | undefined, attempted?: ReadonlySet<Credential.ID>) =>
            (): Effect.Effect<Resolved | undefined, Error> =>
              Effect.gen(function* () {
                const tried: ReadonlySet<Credential.ID> =
                  attempted ?? new Set(servingID === undefined ? [] : [servingID]);
                const provider = yield* providers.get(target.providerID);
                const integrationID = provider?.integrationID ?? Integration.ID.make(target.providerID);
                const info = yield* integrations.get(integrationID);
                const at = Date.now();
                const candidates = (info?.connections ?? []).filter(
                  (connection) =>
                    connection.type === "credential" &&
                    connection.id !== servingID &&
                    !tried.has(connection.id) &&
                    ModelRoute.credentialCooldownUntil(target, connection.id, at, servedVariant) <= at &&
                    ModelRoute.credentialQuotaBlocked(connection.id, at, locationDirectory) === undefined &&
                    !ModelRoute.demoted(target, at, connection.id, locationDirectory),
                );
                for (const candidate of candidates) {
                  if (candidate.type !== "credential") continue;
                  yield* integrations.connection.activate(candidate.id);
                  // The catalog source still carries the previous credential's account-scoped
                  // headers (the OpenAI plugin bakes chatgpt-account-id into the catalog
                  // headers at load time): re-derive them from the credential just activated,
                  // or the retry pairs the new credential's token with the old account (#870).
                  const value = yield* integrations.connection
                    .resolve(candidate)
                    .pipe(Effect.orElseSucceed(() => undefined));
                  const account = value?.metadata?.accountID;
                  const sourceEntries = Object.entries(sourceForLoad.headers ?? {});
                  // Only a catalog that already carries the account header gets it rewritten:
                  // other providers' credentials can also expose an accountID metadata value
                  // (the OpenCode provider stores user.id there), and it must not leak into a
                  // chatgpt-account-id header on a non-ChatGPT catalog (#870).
                  const hadAccountHeader = sourceEntries.some(([name]) => name.toLowerCase() === "chatgpt-account-id");
                  const headers = Object.fromEntries(
                    sourceEntries.filter(([name]) => name.toLowerCase() !== "chatgpt-account-id"),
                  );
                  const refreshed =
                    hadAccountHeader && typeof account === "string"
                      ? { ...sourceForLoad, headers: { ...headers, "chatgpt-account-id": account } }
                      : { ...sourceForLoad, headers };
                  const retried = yield* Effect.result(
                    load(refreshed, servedVariant, definition.targetCacheFormats?.[index]?.cacheFormat),
                  );
                  if (Result.isFailure(retried)) continue;
                  // Attribution follows the credential load() actually served on, which is
                  // the candidate just activated unless a concurrent session switched again
                  // mid-load (#6).
                  const nextTried = new Set(tried);
                  nextTried.add(candidate.id);
                  if (retried.success.servingCredentialID !== undefined)
                    nextTried.add(retried.success.servingCredentialID);
                  return makeResolved(
                    retried.success.resolved,
                    index,
                    undefined,
                    credentialFallback(retried.success.servingCredentialID, nextTried),
                    retried.success.servingCredentialID,
                  );
                }
                return undefined;
              });
          // A session that just moved off its origin races that origin rather than the next fallback.
          const home =
            sessionID === undefined ? undefined : ModelRoute.hedgeHome(definition.id, sessionID, locationDirectory);
          const homeIndex =
            home === undefined ? -1 : definition.targets.findIndex((item) => `${item.providerID}/${item.id}` === home);
          const origin =
            homeIndex >= 0 && homeIndex !== index
              ? () =>
                  resolveRouteWithin(
                    selected,
                    definition,
                    requestedVariant,
                    new Set(definition.targets.flatMap((_, position) => (position === homeIndex ? [] : [position]))),
                    false,
                    sessionID,
                    requestTokens,
                    cascade,
                  )
              : undefined;
          return makeResolved(
            current,
            index,
            origin,
            credentialFallback(servingCredentialID),
            servingCredentialID,
            probeClaim,
            lastResortRecheckAt,
          );
        }
        if (lastError) return yield* Effect.fail(lastError);
        return undefined;
      });

    // Re-enter through the nearest route that nests an exhausted route (#1014, PR2).
    // A parent nests the exhausted route when one of its expanded groups carries the
    // route's id; the parent's tried set is seeded by target ref, so every leaf the
    // chain already attempted — including the whole nested subtree — stays excluded,
    // and the parent's remaining leaves answer in the parent's own proximity order.
    // Nesting distance from a candidate ancestor down to the exhausted route:
    // the longest chain of node route references that reaches it (1 = nests it
    // directly). A grandparent whose expanded groups also carry the exhausted
    // route's id still reaches it through the parent as well, so the longest
    // chain — not catalog order — decides proximity (#1014 Codex P2).
    const nestingDepth = (
      definitions: ReadonlyMap<string, ModelRoute.Definition>,
      from: ModelRoute.Definition,
      targetID: string,
      cache: Map<string, number | undefined>,
      seen: ReadonlySet<string> = new Set(),
    ): number | undefined => {
      // Expanded node lists already contain every descendant, so an uncached
      // recursion re-traverses each descendant per ancestor and blows up
      // exponentially on deep hierarchies: memoize per (route, target).
      const key = `${String(from.id)}>${targetID}`;
      if (cache.has(key)) return cache.get(key);
      let depth: number | undefined;
      for (const node of from.nodes) {
        if (!node.routeID) continue;
        if (node.routeID === targetID) depth = Math.max(depth ?? 0, 1);
        else if (!seen.has(node.routeID)) {
          const child = definitions.get(node.routeID);
          if (!child) continue;
          const below = nestingDepth(
            definitions,
            child,
            targetID,
            cache,
            new Set([...seen, String(from.id), node.routeID]),
          );
          if (below !== undefined) depth = Math.max(depth ?? 0, below + 1);
        }
      }
      cache.set(key, depth);
      return depth;
    };

    const cascadeToParent = (
      from: ModelRoute.Definition,
      fromTried: ReadonlySet<number>,
      requestedVariant: VariantID | undefined,
      sessionID: string | undefined,
      requestTokens: number | undefined,
      cascade: CascadeState,
    ): Effect.Effect<Resolved | undefined, Error> =>
      Effect.gen(function* () {
        for (const index of fromTried) {
          if (from.targets[index]) cascade.triedRefs.add(cascadeRefKey(from, index, requestedVariant));
        }
        if (!cascade.chain.some((entry) => String(entry.definition.id) === String(from.id)))
          cascade.chain.push({ definition: from, tried: fromTried });
        // Fallback discovery is execution, not picker discovery (#230): a hidden
        // parent route still cascades, so candidates are the enabled records.
        const available = yield* models.all().pipe(
          Effect.map((list) => list.filter((model) => model.enabled)),
          Effect.catchCause(() => Effect.succeed([] as readonly Info[])),
        );
        const definitions = new Map<string, ModelRoute.Definition>();
        for (const candidate of available) {
          if (candidate.providerID !== ModelRoute.PROVIDER_ID) continue;
          const definition = ModelRoute.definition(candidate);
          if (definition) definitions.set(String(definition.id), definition);
        }
        const depthCache = new Map<string, number | undefined>();
        for (let position = cascade.chain.length - 1; position >= 0; position--) {
          const nested = cascade.chain[position].definition;
          const parents = available
            .flatMap((candidate, order) => {
              if (candidate.providerID !== ModelRoute.PROVIDER_ID) return [];
              const parent = ModelRoute.definition(candidate);
              if (!parent || cascade.visitedRoutes.has(String(parent.id))) return [];
              // A parent that does not offer the requested variant must not be
              // entered: its leaves would silently run at their default
              // settings. The selected route's variant gate applies to every
              // route the cascade re-enters through (#1014 Codex P2).
              if (requestedVariant && !candidate.variants.some((item) => item.id === requestedVariant)) return [];
              const depth = nestingDepth(definitions, parent, String(nested.id), depthCache);
              return depth === undefined ? [] : [{ candidate, parent, depth, order }];
            })
            .sort((a, b) => a.depth - b.depth || a.order - b.order);
          for (const { candidate, parent } of parents) {
            if (cascade.visitedRoutes.has(String(parent.id))) continue;
            cascade.visitedRoutes.add(String(parent.id));
            const seed = new Set(
              parent.targets.flatMap((target, index) =>
                cascade.triedRefs.has(cascadeRefKey(parent, index, requestedVariant)) ? [index] : [],
              ),
            );
            // A parent whose remaining targets all fail to load is exhausted,
            // not fatal: the cascade continues upward instead of dying on the
            // failure (#1014 Codex P2).
            const resolved = yield* resolveRouteWithin(
              candidate,
              parent,
              requestedVariant,
              seed,
              false,
              sessionID,
              requestTokens,
              cascade,
            ).pipe(
              Effect.catch((error) => {
                cascade.loadErrors.push(error);
                return Effect.succeed(undefined);
              }),
            );
            if (resolved) return resolved;
            const above = yield* cascadeToParent(parent, seed, requestedVariant, sessionID, requestTokens, cascade);
            if (above) return above;
          }
        }
        return undefined;
      });

    // Cross-route substitution (#12228, Drewry's 2026-11-22 policy): when a route
    // and every parent that nests it are exhausted — the whole route is walled —
    // the walk may enter another route, but only one of the same cost/capability
    // class as the session's own route (config `class`). Substitution never crosses
    // classes: a session never lands on a more expensive or differently-capable
    // route by failing over, and ACP routes substitute only within ACP because
    // they declare their own class. A route that declares no class substitutes
    // nothing and is never substituted into, so undeclared routes keep exactly
    // the pre-substitution behaviour. Candidates are ordered by measured record:
    // each candidate's untried targets' answered/attempted counts over the
    // retained outcome window (the in-process successor of the five-door
    // measurement), Laplace-smoothed so an unmeasured route scores 1/2 — between
    // a proven door and a failing one — with catalog order breaking ties, as in
    // the parent cascade. The tried set carries over by ref, so a door already
    // attempted in this walk is never re-dealt under the substitute. Entering a
    // substitute is recorded as a decision on the route left behind — from, to
    // and class — so a session's record shows the substitution; a silent swap
    // would be a defect.
    const cascadeToSubstitute = (
      from: ModelRoute.Definition,
      requestedVariant: VariantID | undefined,
      sessionID: string | undefined,
      requestTokens: number | undefined,
      cascade: CascadeState,
    ): Effect.Effect<Resolved | undefined, Error> =>
      Effect.gen(function* () {
        if (!cascade.chain.some((entry) => String(entry.definition.id) === String(from.id)))
          cascade.chain.push({ definition: from, tried: new Set() });
        // The class that governs is the session's own route's: the first route
        // the walk stood on (the chain's head), not whichever route happens to
        // be serving when the walk runs out — a parent of another class that
        // nests the session's route must not widen where the session may land.
        const anchor = cascade.chain[0]?.definition ?? from;
        const routeClass = ModelRoute.routeClass(anchor);
        if (routeClass === undefined) return undefined;
        // Substitution discovery is execution, not picker discovery (#230), as
        // in the parent cascade: candidates are the enabled route records.
        const available = yield* models.all().pipe(
          Effect.map((list) => list.filter((model) => model.enabled)),
          Effect.catchCause(() => Effect.succeed([] as readonly Info[])),
        );
        const candidates = available
          .flatMap((candidate, order) => {
            if (candidate.providerID !== ModelRoute.PROVIDER_ID) return [];
            const substitute = ModelRoute.definition(candidate);
            if (!substitute || cascade.visitedRoutes.has(String(substitute.id))) return [];
            if (ModelRoute.routeClass(substitute) !== routeClass) return [];
            // The selected route's variant gate applies to every route the
            // cascade enters (#1014 Codex P2), substitutes included.
            if (requestedVariant && !candidate.variants.some((item) => item.id === requestedVariant)) return [];
            const untried = substitute.targets.filter(
              (target, index) => !cascade.triedRefs.has(cascadeRefKey(substitute, index, requestedVariant)),
            );
            if (untried.length === 0) return [];
            const record = untried.reduce(
              (total, target) => {
                const entry = ModelRoute.measured(target);
                return { answered: total.answered + entry.answered, attempts: total.attempts + entry.attempts };
              },
              { answered: 0, attempts: 0 },
            );
            return [{ candidate, substitute, score: (record.answered + 1) / (record.attempts + 2), order }];
          })
          .sort((a, b) => b.score - a.score || a.order - b.order);
        for (const { candidate, substitute } of candidates) {
          if (cascade.visitedRoutes.has(String(substitute.id))) continue;
          cascade.visitedRoutes.add(String(substitute.id));
          const seed = new Set(
            substitute.targets.flatMap((target, index) =>
              cascade.triedRefs.has(cascadeRefKey(substitute, index, requestedVariant)) ? [index] : [],
            ),
          );
          // A substitute whose remaining targets all fail to load is
          // exhausted, not fatal: the next candidate in measured order tries.
          const resolved = yield* resolveRouteWithin(
            candidate,
            substitute,
            requestedVariant,
            seed,
            false,
            sessionID,
            requestTokens,
            cascade,
          ).pipe(
            Effect.catch((error) => {
              cascade.loadErrors.push(error);
              return Effect.succeed(undefined);
            }),
          );
          if (resolved) {
            ModelRouteLog.record({
              kind: "decision",
              row: {
                time: Date.now(),
                session_id: sessionID,
                route_id: anchor.id,
                selection: anchor.nodes[0]?.selection ?? "ordered",
                variant: requestedVariant,
                candidates: candidates.map((entry) => String(entry.substitute.id)),
                chosen: String(substitute.id),
                reason: "cross-route-substitution",
                detail: { from: String(anchor.id), to: String(substitute.id), class: routeClass },
              },
            });
            return resolved;
          }
        }
        return undefined;
      });

    // Direct-model route attachment (#7073): a session launched on a bare
    // provider model carries no routing, so the runner's failover cascade —
    // gated on `model.routing` — can never engage and a startup provider
    // error (auth 401, routing 404, expired credential) is terminal even
    // when a configured route already lists that exact model as a target
    // with candidates behind it. When such a route exists, attach its
    // routing to the direct resolution: the selected model still serves
    // first (it is this resolution's target), and `fallback` enters the
    // route's own cascade with the direct target seeded as tried, then
    // continues to parent routes exactly like a routed resolution's
    // fallback. No containing route (or a route whose only target is the
    // selected model) leaves the resolution unrouted, unchanged.
    const attachDirectRoute = (
      selected: Info,
      variant: VariantID | undefined,
      sessionID: string | undefined,
      requestTokens: number | undefined,
      parentID: string | undefined,
    ): Effect.Effect<Resolved, Error> =>
      Effect.gen(function* () {
        const loaded = yield* load(selected, variant);
        const available = yield* models.all().pipe(
          Effect.map((list) => list.filter((model) => model.enabled)),
          Effect.catchCause(() => Effect.succeed([] as readonly Info[])),
        );
        const containing = available.flatMap((candidate) => {
          if (candidate.providerID !== ModelRoute.PROVIDER_ID) return [];
          const route = ModelRoute.definition(candidate);
          if (!route || route.targets.length < 2) return [];
          const index = route.targets.findIndex(
            (target) => target.providerID === selected.providerID && target.id === selected.id,
          );
          return index < 0 ? [] : [{ candidate, route, index }];
        });
        const first = containing[0];
        if (!first) return loaded.resolved;
        const { candidate, route, index } = first;
        const requestedVariant = chosenVariant(selected, variant);
        const cascade: CascadeState = {
          kind: sessionID === undefined ? undefined : ModelRoute.sessionKind(parentID),
          triedRefs: new Set([cascadeRefKey(route, index, requestedVariant)]),
          visitedRoutes: new Set([String(route.id)]),
          chain: [],
          loadErrors: [],
        };
        const seed = new Set([index]);
        return {
          ...loaded.resolved,
          routing: {
            routeID: route.id,
            target: loaded.resolved.ref,
            ...(route.system ? { system: route.system } : {}),
            policy: ModelRoute.targetPolicy(route, index),
            attempts: route.attempts ?? 2,
            ...(route.hedgeAfterMs ? { hedgeAfterMs: route.hedgeAfterMs } : {}),
            autonomy: route.autonomy,
            ...(loaded.servingCredentialID ? { credentialID: loaded.servingCredentialID } : {}),
            fallback: () => {
              const branchTried = new Set(seed);
              const branchState: CascadeState = {
                kind: cascade.kind,
                triedRefs: new Set(cascade.triedRefs),
                visitedRoutes: new Set(cascade.visitedRoutes),
                chain: [...cascade.chain],
                loadErrors: [...cascade.loadErrors],
              };
              return resolveRouteWithin(
                candidate,
                route,
                requestedVariant,
                branchTried,
                false,
                sessionID,
                requestTokens,
                branchState,
              ).pipe(
                Effect.catch((error) => {
                  branchState.loadErrors.push(error);
                  return Effect.succeed(undefined);
                }),
                Effect.flatMap((next) =>
                  next
                    ? Effect.succeed(next)
                    : cascadeToParent(route, branchTried, requestedVariant, sessionID, requestTokens, branchState),
                ),
                // Cross-route substitution (#12228), mirroring the routed
                // fallback exactly: the containing route's class governs, as
                // it governs the rest of this chain.
                Effect.flatMap((next) =>
                  next
                    ? Effect.succeed(next)
                    : cascadeToSubstitute(route, requestedVariant, sessionID, requestTokens, branchState),
                ),
                // Last resort, last (#2382): the routed fallback ends with
                // this pass (#7073) but the direct attachment was left
                // without it, so a direct launch whose route's remaining
                // targets are all cooling still died on its first startup
                // error. Mirror it exactly: after the parents' ready
                // candidates, seat a cooling non-quota-dead target of the
                // containing route; quota-dead targets stay unseated
                // (#1806).
                Effect.flatMap((resolved) =>
                  resolved
                    ? Effect.succeed(resolved)
                    : resolveRouteWithin(
                        candidate,
                        route,
                        requestedVariant,
                        new Set(branchTried),
                        true,
                        sessionID,
                        requestTokens,
                        branchState,
                        false,
                      ).pipe(
                        Effect.catch((error) => {
                          branchState.loadErrors.push(error);
                          return Effect.succeed(undefined);
                        }),
                      ),
                ),
                Effect.flatMap((resolved) =>
                  resolved
                    ? Effect.succeed(resolved)
                    : branchState.loadErrors.length > 0
                      ? Effect.fail(branchState.loadErrors[0])
                      : Effect.succeed(undefined),
                ),
              );
            },
          },
        } satisfies Resolved;
      });

    const resolveSelected = (
      selected: Info,
      variant?: VariantID,
      sessionID?: string,
      requestTokens?: number,
      parentID?: string,
    ) =>
      Effect.gen(function* () {
        const definition = ModelRoute.definition(selected);
        if (selected.providerID !== ModelRoute.PROVIDER_ID && !definition)
          return yield* attachDirectRoute(selected, variant, sessionID, requestTokens, parentID);
        if (!definition || definition.targets.length === 0)
          return yield* new RouteUnavailableError({ routeID: selected.id, providerID: selected.providerID });
        const effortEnabled =
          definition.targetVariants.some((target) => target.effort !== undefined) ||
          definition.nodes.some((node) => node.children.some((child) => child.effort !== undefined));
        let requestedVariant = chosenVariant(selected, variant);
        const requestedTier = variant === undefined || variant === "default" ? "medium" : String(variant);
        const effortTier = ModelRouteExpansion.canonicalEffortTier(requestedTier);
        if (effortTier !== undefined) {
          const conflicting = ModelRoute.conflictingEffortTargets(definition, effortTier);
          if (conflicting.length > 0)
            return yield* new UnsupportedTierError({
              routeID: selected.id,
              requested: requestedTier,
              tier: effortTier,
              reason: "conflicting-path-mappings",
              skipped: conflicting.flatMap((index) => {
                const target = definition.targets[index];
                return target
                  ? [
                      {
                        door: target.providerID,
                        model: target.id,
                        reason: "conflicting effective D1 mappings across nested paths",
                      },
                    ]
                  : [];
              }),
            });
        }
        if (effortEnabled) {
          const members: ModelRouteExpansion.EffortMember[] = [];
          for (const [index, target] of definition.targets.entries()) {
            const source = yield* models.get(target.providerID, target.id);
            const rungTable = {
              low: ModelRoute.effortForTarget(definition, index, "low") ?? false,
              medium: ModelRoute.effortForTarget(definition, index, "medium") ?? false,
              high: ModelRoute.effortForTarget(definition, index, "high") ?? false,
            };
            members.push({
              door: String(target.providerID),
              model: String(target.id),
              variants: source?.variants.map((item) => String(item.id)) ?? [],
              effort: rungTable,
            });
          }
          const resolution = ModelRouteExpansion.resolveEffortTier(members, requestedTier);
          if (resolution._tag === "unsupported-tier")
            return yield* new UnsupportedTierError({
              routeID: selected.id,
              requested: resolution.requested,
              ...(resolution.tier ? { tier: resolution.tier } : {}),
              reason: resolution.reason,
              skipped: resolution.skipped.map(({ door, model, reason }) => ({
                door: Provider.ID.make(door),
                model: ID.make(model),
                reason,
              })),
            });
          for (const skipped of resolution.skipped)
            ModelRouteLog.record({
              kind: "decision",
              row: {
                time: Date.now(),
                session_id: sessionID,
                route_id: String(definition.id),
                selection: "effort-tier",
                variant: resolution.tier,
                candidates: [`${skipped.door}/${skipped.model}`],
                reason: "unsupported-tier",
                detail: {
                  _tag: skipped._tag,
                  requested_tier: requestedTier,
                  canonical_tier: resolution.tier,
                  reason: skipped.reason,
                },
              },
            });
          requestedVariant = VariantID.make(resolution.tier);
        }
        // Legacy routes retain their free-form variant behavior. D1 routes normalize only their opt-in tier table.
        if (requestedVariant && !selected.variants.some((item) => item.id === requestedVariant)) {
          if (effortEnabled)
            return yield* new UnsupportedTierError({
              routeID: selected.id,
              requested: String(requestedVariant),
              tier: ModelRouteExpansion.canonicalEffortTier(String(requestedVariant)),
              reason: "no-supported-members",
              skipped: [],
            });
          return yield* new VariantUnavailableError({
            providerID: selected.providerID,
            modelID: selected.id,
            variant: requestedVariant,
          });
        }
        const cascade: CascadeState = {
          kind: sessionID === undefined ? undefined : ModelRoute.sessionKind(parentID),
          triedRefs: new Set(),
          visitedRoutes: new Set([String(definition.id)]),
          chain: [],
          loadErrors: [],
        };
        const initialTried = new Set<number>();
        return yield* resolveRouteWithin(
          selected,
          definition,
          requestedVariant,
          initialTried,
          true,
          sessionID,
          requestTokens,
          cascade,
        ).pipe(
          // Exhausted through load failures is a cascade boundary too (#1014
          // Codex P2): the parents still get their chance, and the typed
          // failure is recorded so it — not a bare RouteUnavailableError —
          // surfaces when no ancestor can serve the request either.
          Effect.catch((error) => {
            cascade.loadErrors.push(error);
            return Effect.succeed(undefined);
          }),
          Effect.flatMap((resolved) =>
            resolved
              ? Effect.succeed(resolved)
              : cascadeToParent(definition, initialTried, requestedVariant, sessionID, requestTokens, cascade),
          ),
          Effect.flatMap((resolved) =>
            resolved
              ? Effect.succeed(resolved)
              : cascade.loadErrors.length > 0
                ? Effect.fail(cascade.loadErrors[0])
                : Effect.fail(new RouteUnavailableError({ routeID: selected.id, providerID: selected.providerID })),
          ),
        );
      });

    return Service.of({
      resolve: Effect.fn("ModelResolver.resolve")(function* (requested, requestTokens, sessionID, parentID) {
        let target = requested;
        if (target && Option.isSome(config)) {
          const cfg = config.value;
          const entries = yield* cfg.entries();
          const aliases = Config.latest(entries, "aliases");
          if (aliases) {
            // Alias precedence is execution semantics (#230): a real model keeps
            // precedence over an alias whether or not it is picker-hidden.
            const availableModels = (yield* models.all()).filter((model) => model.enabled);
            const exists = ({ providerID, modelID }: { providerID: string; modelID: string }) =>
              availableModels.some((m) => m.providerID === providerID && m.id === modelID);
            const refStr = ModelAlias.refString(target);
            try {
              const res = ModelAlias.resolveRef(aliases, refStr, exists);
              target = Ref.make({
                providerID: Provider.ID.make(res.providerID),
                id: ID.make(res.id),
                ...(res.variant ? { variant: VariantID.make(res.variant) } : {}),
              });
            } catch (error) {
              if (error instanceof ModelAlias.AliasCycleError || error instanceof ModelAlias.AliasMaxDepthError)
                return yield* new AliasResolutionError({
                  providerID: target.providerID,
                  modelID: target.id,
                  detail: error.message,
                });
            }
          }
        }
        const selected = target ? yield* models.get(target.providerID, target.id) : yield* fallback();
        if (!selected) return undefined;
        return yield* resolveSelected(selected, target?.variant, sessionID, requestTokens, parentID);
      }),
      fallback,
      resolveModel: (selected, variant, sessionID, requestTokens, parentID) =>
        resolveSelected(selected, variant, sessionID, requestTokens, parentID),
      resolveImage: Effect.fn("ModelResolver.resolveImage")(function* (ref) {
        return yield* loadMedia(ref, "image", isImageModel);
      }),
      resolveVideo: Effect.fn("ModelResolver.resolveVideo")(function* (ref) {
        return yield* loadMedia(ref, "video", isVideoModel);
      }),
      resolveDecision: Effect.fn("ModelResolver.resolveDecision")(function* (ref) {
        return yield* loadMedia(ref, "decision", isDecisionModel);
      }),
    });
  }),
);

function hasConfiguredAuth(model: RuntimeInfo) {
  return [
    model.settings?.apiKey,
    model.settings?.gatewayApiKey,
    model.settings?.authToken,
    model.settings?.accessToken,
  ].some((value) => typeof value === "string" && value !== "");
}

const API_KEY_AUTH_PACKAGES: ReadonlySet<string> = new Set([
  "@ai-sdk/openai",
  "@ai-sdk/anthropic",
  "@ai-sdk/cerebras",
  "@ai-sdk/deepinfra",
  "@ai-sdk/openai-compatible",
  "@ai-sdk/google",
  "@ai-sdk/groq",
  "@ai-sdk/mistral",
  "@ai-sdk/togetherai",
  "@ai-sdk/xai",
  "@openrouter/ai-sdk-provider",
  "@ai-sdk/azure",
  "@opencode/ai/providers/openai",
  "@opencode/ai/providers/anthropic",
  "@opencode/ai/providers/anthropic-compatible",
  "@opencode/ai/providers/baseten",
  "@opencode/ai/providers/cerebras",
  "@opencode/ai/providers/cloudflare-ai-gateway",
  "@opencode/ai/providers/cloudflare-workers-ai",
  "@opencode/ai/providers/deepinfra",
  "@opencode/ai/providers/deepseek",
  "@opencode/ai/providers/fireworks",
  "@opencode/ai/providers/openai-compatible",
  "@opencode/ai/providers/openai-compatible/decisions",
  "@opencode/ai/providers/google",
  "@opencode/ai/providers/google/interactions",
  "@opencode/ai/providers/groq",
  "@opencode/ai/providers/mistral",
  "@opencode/ai/providers/togetherai",
  "@opencode/ai/providers/vercel-ai-gateway",
  "@opencode/ai/providers/xai",
  "@opencode/ai/providers/openrouter",
  "@opencode/ai/providers/azure",
]);

function usesAPIKeyAuth(packageName: string | undefined) {
  const name = Provider.packageName(packageName);
  if (name === undefined) return false;
  return (
    API_KEY_AUTH_PACKAGES.has(name) ||
    name.startsWith("@opencode/ai/providers/openai/") ||
    name.startsWith("@opencode/ai/providers/azure/")
  );
}

export const node = makeLocationNode({
  service: Service,
  layer,
  deps: [Provider.node, Model.node, Integration.node, Npm.node, AISDK.node, ModelRouteLog.node],
});
