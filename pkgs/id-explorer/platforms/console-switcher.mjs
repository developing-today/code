// Console Switcher & Deep-Link Route Helpers (Epic #31813 M1).
//
// Coordinates safe switching between registered systems/adapters and
// cartridges while guaranteeing save persistence on exit, clean eject(),
// and strict per-(systemId, profileId, sha256) save isolation.

import { assertAdapterContract } from "./adapter-contract.mjs";
import { createMemorySaveStore } from "./save-envelope.mjs";

const KEBAB_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const SHA256_RE = /^[0-9a-f]{64}$/;
const SHA256_PREFIX_RE = /^[0-9a-f]{8,64}$/;

/**
 * Build canonical system cabinet route: /try/system/<systemId>/
 */
export function buildSystemRoute(systemId) {
  if (typeof systemId !== "string" || !KEBAB_RE.test(systemId)) {
    throw new Error(`Invalid systemId for route: ${String(systemId)}`);
  }
  return `/try/system/${systemId}/`;
}

/**
 * Build canonical cartridge deep link: /try/system/<systemId>/cart/<slug>/?sha256=<prefix>
 */
export function buildCartRoute(systemId, slug, sha256Prefix = null) {
  if (typeof systemId !== "string" || !KEBAB_RE.test(systemId)) {
    throw new Error(`Invalid systemId for route: ${String(systemId)}`);
  }
  if (typeof slug !== "string" || !KEBAB_RE.test(slug)) {
    throw new Error(`Invalid cartridge slug for route: ${String(slug)}`);
  }
  const base = `/try/system/${systemId}/cart/${slug}/`;
  if (sha256Prefix === null || sha256Prefix === undefined || sha256Prefix === "") {
    return base;
  }
  if (typeof sha256Prefix !== "string" || !SHA256_PREFIX_RE.test(sha256Prefix)) {
    throw new Error(`Invalid sha256 prefix for route: ${String(sha256Prefix)}`);
  }
  return `${base}?sha256=${sha256Prefix}`;
}

/**
 * Strictly parse /try/system/<systemId>/[cart/<slug>/][?sha256=<prefix>].
 * Rejects path traversal, encoded slashes/dots, duplicate query params,
 * and invalid identifiers.
 */
export function parseConsoleRoute(pathname, search = "") {
  if (typeof pathname !== "string" || !pathname.startsWith("/")) {
    return { ok: false, reason: "pathname must start with '/'" };
  }
  if (/%2e|%2f|%5c|\.\.|\\/i.test(pathname) || /%2e|%2f|%5c|\.\./i.test(search)) {
    return { ok: false, reason: "route contains forbidden traversal or encoded separator" };
  }

  const cartMatch = /^\/try\/system\/([^/]+)\/cart\/([^/]+)\/?$/.exec(pathname);
  const sysMatch = /^\/try\/system\/([^/]+)\/?$/.exec(pathname);
  if (!cartMatch && !sysMatch) {
    return { ok: false, reason: "route does not match /try/system/<systemId>/" };
  }

  const systemId = cartMatch ? cartMatch[1] : sysMatch[1];
  if (!KEBAB_RE.test(systemId)) {
    return { ok: false, reason: `invalid systemId in route: ${systemId}` };
  }

  let slug = null;
  if (cartMatch) {
    slug = cartMatch[2];
    if (!KEBAB_RE.test(slug)) {
      return { ok: false, reason: `invalid cartridge slug in route: ${slug}` };
    }
  }

  let sha256Prefix = null;
  if (typeof search === "string" && search.length > 0) {
    const raw = search.startsWith("?") ? search.slice(1) : search;
    if (raw.length > 0) {
      const params = new URLSearchParams(raw);
      for (const key of params.keys()) {
        if (key !== "sha256") {
          return { ok: false, reason: `unexpected query parameter: ${key}` };
        }
      }
      if (params.getAll("sha256").length > 1) {
        return { ok: false, reason: "duplicate sha256 query parameter" };
      }
      const val = params.get("sha256");
      if (val !== null) {
        if (!SHA256_PREFIX_RE.test(val)) {
          return { ok: false, reason: "sha256 query parameter must be 8-64 lowercase hex chars" };
        }
        sha256Prefix = val;
      }
    }
  }

  return {
    ok: true,
    value: Object.freeze({
      kind: slug ? "cart" : "system",
      systemId,
      slug,
      sha256Prefix,
    }),
  };
}

/**
 * Create a console switcher coordinating adapters, registry, catalog, and saves.
 */
export function createConsoleSwitcher({
  registry,
  catalog,
  adapterFactories = {},
  saveStore = createMemorySaveStore(),
}) {
  if (!registry || typeof registry.get !== "function") {
    throw new TypeError("createConsoleSwitcher requires a SystemRegistry");
  }
  if (!catalog || typeof catalog.findBySystem !== "function") {
    throw new TypeError("createConsoleSwitcher requires a CartridgeCatalog");
  }

  let activeSystem = null;
  let activeAdapter = null;
  let activeCart = null;

  function saveCurrentIfActive() {
    if (!activeAdapter || !activeSystem || !activeCart) {
      return { ok: true, envelope: null, skipped: true };
    }
    if (!activeSystem.capabilities.save) {
      return { ok: true, envelope: null, skipped: true };
    }
    let snap;
    try {
      snap = activeAdapter.snapshot();
    } catch (err) {
      return {
        ok: false,
        code: "snapshot_failed",
        reason: err instanceof Error ? err.message : "adapter threw during snapshot()",
      };
    }
    if (!snap || !snap.ok || !snap.envelope) {
      return {
        ok: false,
        code: snap?.code || "snapshot_failed",
        reason: snap?.reason || "failed to snapshot active cartridge",
      };
    }
    let putRes;
    try {
      putRes = saveStore.put(snap.envelope);
    } catch (err) {
      return {
        ok: false,
        code: "save_failed",
        reason: err instanceof Error ? err.message : "saveStore.put() threw",
      };
    }
    if (!putRes || !putRes.ok) {
      return {
        ok: false,
        code: putRes?.code || "save_failed",
        reason: putRes?.reason || "failed to persist save envelope",
      };
    }
    return { ok: true, envelope: snap.envelope, key: putRes.key };
  }

  return Object.freeze({
    getState: () =>
      Object.freeze({
        system: activeSystem,
        adapter: activeAdapter,
        cartridge: activeCart,
      }),
    getSaveStore: () => saveStore,
    listSupportedCarts(systemId = activeSystem?.systemId ?? null) {
      if (!systemId) return Object.freeze([]);
      const sys = registry.get(systemId);
      if (!sys) return Object.freeze([]);
      return Object.freeze(catalog.findBySystem(sys.systemId, sys.profileId));
    },
    /**
     * Switch to a target system and cartridge bytes (validated AND loaded BEFORE tearing down current).
     */
    switchTo({ systemId, cartridgeId = null, romBytes }) {
      const targetSys = registry.get(systemId);
      if (!targetSys) {
        return { ok: false, code: "unknown_system", reason: `unknown systemId '${systemId}'` };
      }
      if (targetSys.status === "blocked-license" || targetSys.status === "ineligible") {
        return {
          ok: false,
          code: "system_unavailable",
          reason: `system '${systemId}' is ${targetSys.status}`,
        };
      }
      const factory = adapterFactories[systemId];
      if (typeof factory !== "function") {
        return { ok: false, code: "missing_adapter", reason: `no adapter registered for '${systemId}'` };
      }

      let targetCart = null;
      if (cartridgeId !== null) {
        targetCart = catalog.get(cartridgeId);
        if (!targetCart) {
          return {
            ok: false,
            code: "unknown_cartridge",
            reason: `unknown cartridgeId '${cartridgeId}'`,
          };
        }
        if (
          targetCart.systemId !== targetSys.systemId ||
          targetCart.profileId !== targetSys.profileId
        ) {
          return {
            ok: false,
            code: "cartridge_system_mismatch",
            reason: `cartridge '${cartridgeId}' does not match ${targetSys.systemId}/${targetSys.profileId}`,
          };
        }
      }

      const nextAdapter = factory(targetSys);
      if (activeAdapter && nextAdapter === activeAdapter) {
        return {
          ok: false,
          code: "reused_adapter_instance",
          reason: "adapterFactory must return a distinct staging adapter instance for atomic switching",
        };
      }
      const contractDesc = assertAdapterContract(nextAdapter);

      // Snapshot nextAdapter.describe() once PRE-COMMIT and verify strict save-key
      // segment format + runtimeId/profileId/family binding to targetSys before
      // validate(), load(), snapshot(), pause(), or eject().
      let nextDesc;
      try {
        nextDesc = nextAdapter.describe();
      } catch (err) {
        return {
          ok: false,
          code: "adapter_describe_failed",
          reason: err instanceof Error ? err.message : "adapter threw during describe()",
        };
      }
      if (!nextDesc || typeof nextDesc !== "object") {
        return {
          ok: false,
          code: "adapter_system_mismatch",
          reason: "adapter.describe() must return a descriptor object",
        };
      }
      const lookupSystemId = nextDesc.systemId;
      const lookupProfileId = nextDesc.profileId;
      const descRuntimeId = nextDesc.runtimeId;
      if (
        typeof lookupSystemId !== "string" ||
        !KEBAB_RE.test(lookupSystemId) ||
        typeof lookupProfileId !== "string" ||
        !KEBAB_RE.test(lookupProfileId) ||
        typeof descRuntimeId !== "string" ||
        !KEBAB_RE.test(descRuntimeId)
      ) {
        return {
          ok: false,
          code: "adapter_system_mismatch",
          reason: "adapter.describe() returned invalid save-key identity segments",
        };
      }
      const sameFamily =
        lookupSystemId === targetSys.systemId ||
        registry.get(lookupSystemId)?.runtimeId === targetSys.runtimeId;
      if (
        descRuntimeId !== targetSys.runtimeId ||
        lookupProfileId !== targetSys.profileId ||
        !sameFamily ||
        contractDesc.systemId !== lookupSystemId ||
        contractDesc.profileId !== lookupProfileId ||
        contractDesc.runtimeId !== descRuntimeId
      ) {
        return {
          ok: false,
          code: "adapter_system_mismatch",
          reason: `adapter descriptor '${lookupSystemId}/${lookupProfileId}' (${descRuntimeId}) does not match target '${targetSys.systemId}/${targetSys.profileId}' (${targetSys.runtimeId})`,
        };
      }

      // Validate target ROM BEFORE touching or ejecting the active console.
      let validation;
      try {
        validation = nextAdapter.validate(romBytes, { profileId: targetSys.profileId });
      } catch (err) {
        return {
          ok: false,
          code: "validate_threw",
          reason: err instanceof Error ? err.message : "adapter threw during validate()",
        };
      }
      if (!validation || !validation.ok) {
        return {
          ok: false,
          code: validation?.code || "invalid_rom",
          reason: validation?.reason || "ROM validation failed",
        };
      }

      if (targetCart) {
        if (typeof validation.digest !== "string" || validation.digest !== targetCart.sha256) {
          return {
            ok: false,
            code: "digest_mismatch",
            reason: `ROM digest '${String(validation.digest)}' does not match manifest '${targetCart.sha256}'`,
          };
        }
      } else if (typeof validation.digest !== "string" || !SHA256_RE.test(validation.digest)) {
        return {
          ok: false,
          code: "invalid_digest",
          reason: `ROM digest '${String(validation.digest)}' must be 64 lowercase hex chars`,
        };
      }

      // Load new ROM on nextAdapter BEFORE saving/pausing/ejecting activeAdapter.
      let loadRes;
      try {
        loadRes = nextAdapter.load(romBytes, {
          cartId: targetCart ? targetCart.cartridgeId : `${targetSys.systemId}/custom`,
          profileId: targetSys.profileId,
        });
      } catch (err) {
        return {
          ok: false,
          code: "load_failed",
          reason: err instanceof Error ? err.message : "adapter threw during load()",
        };
      }
      if (!loadRes || !loadRes.ok) {
        return {
          ok: false,
          code: loadRes?.code || "load_failed",
          reason: loadRes?.reason || "adapter failed to load ROM",
        };
      }

      // Persist prior save (capturing any store error cleanly) and stop/eject prior adapter.
      const saveRes = saveCurrentIfActive();
      if (activeAdapter) {
        activeAdapter.pause();
        activeAdapter.eject();
      }

      activeSystem = targetSys;
      activeAdapter = nextAdapter;
      activeCart = targetCart ?? Object.freeze({
        cartridgeId: `${targetSys.systemId}/custom`,
        systemId: targetSys.systemId,
        profileId: targetSys.profileId,
        sha256: validation.digest,
      });

      // Automatically restore an existing matching save if one is present.
      // Mirror system/system.mjs (resolveSaveLookupIdentity): reuse the pre-validated
      // nextDesc snapshot (zero post-commit TOCTOU describe() call) so shared-family
      // adapters (e.g. CHIP-8/Super-CHIP/XO-CHIP) resolve their family save key while
      // strictly isolating by profileId and never throwing uncaught post-commit.
      let restored = false;
      let restoreError = null;
      if (targetSys.capabilities.save && activeCart.sha256) {
        let existing = null;
        if (KEBAB_RE.test(lookupSystemId) && KEBAB_RE.test(lookupProfileId)) {
          try {
            existing = saveStore.get(lookupSystemId, lookupProfileId, activeCart.sha256);
            if (
              !existing &&
              (lookupSystemId !== targetSys.systemId || lookupProfileId !== targetSys.profileId) &&
              KEBAB_RE.test(targetSys.systemId) &&
              KEBAB_RE.test(targetSys.profileId)
            ) {
              existing = saveStore.get(targetSys.systemId, targetSys.profileId, activeCart.sha256);
            }
          } catch (err) {
            restoreError = {
              code: "save_lookup_failed",
              reason: err instanceof Error ? err.message : "saveStore.get() threw during restore lookup",
            };
            existing = null;
          }
        }
        if (existing) {
          try {
            const restoreRes = nextAdapter.restore(existing);
            restored = Boolean(restoreRes && restoreRes.ok);
          } catch (err) {
            restored = false;
            restoreError = {
              code: "restore_failed",
              reason: err instanceof Error ? err.message : "adapter threw during restore()",
            };
          }
        }
      }

      return {
        ok: true,
        system: activeSystem,
        cartridge: activeCart,
        restored,
        ...(saveRes.ok ? {} : { saveError: { code: saveRes.code, reason: saveRes.reason } }),
        ...(restoreError ? { restoreError } : {}),
      };
    },
    saveActive: () => saveCurrentIfActive(),
    ejectActive() {
      if (!activeAdapter) {
        activeSystem = null;
        activeCart = null;
        return { ok: true, ejected: false };
      }
      const saveRes = saveCurrentIfActive();
      activeAdapter.pause();
      activeAdapter.eject();
      activeAdapter = null;
      activeSystem = null;
      activeCart = null;
      return {
        ok: true,
        ejected: true,
        ...(saveRes.ok ? {} : { saveError: { code: saveRes.code, reason: saveRes.reason } }),
      };
    },
  });
}
