import {
  identityNeedsRefresh,
  meResponseCarriesName,
  parseIdentityMeResponse,
  parseIdentityNameResponse,
  parseIdentityRegisterResponse,
} from "./identity-refresh";
import { fetchWorldGet, fetchWorldRequest } from "./world-http";

const IDENTITY_TOKEN_KEY = "id_identity_token";
const IDENTITY_NAME_KEY = "id_identity_name";
const IDENTITY_CLIENT_ID_KEY = "id_identity_client_id";
const IDENTITY_REFRESHED_AT_KEY = "id_identity_refreshed_at";

/** How often to re-validate identity with the server (milliseconds). */
export const IDENTITY_REFRESH_INTERVAL_MS = 24 * 60 * 60 * 1000; // 24 hours

/**
 * Server token lifetime (milliseconds): identity.rs rejects a token
 * older than 30 days, and every successful validation returns a fresh
 * token that resets the clock — so a stored session expires
 * SESSION_TTL after the refreshed-at stamp was written.
 */
export const IDENTITY_SESSION_TTL_MS = 30 * 24 * 60 * 60 * 1000; // 30 days

/**
 * Warn when this much (or less) of the session remains. The window is
 * deliberately wider than the 24h refresh cadence: a session whose
 * refreshes keep succeeding never enters it, so reaching the window
 * means refreshes have been failing or the user has been away, and
 * three days leaves room to act before the token actually expires.
 */
export const IDENTITY_EXPIRY_WARNING_WINDOW_MS = 3 * 24 * 60 * 60 * 1000; // 3 days

/** Expiry instant (epoch ms) for a session refreshed at `refreshedAtMs`. */
export function sessionExpiryMs(refreshedAtMs: number | null): number | null {
  if (refreshedAtMs === null || !Number.isFinite(refreshedAtMs) || refreshedAtMs <= 0) return null;
  return refreshedAtMs + IDENTITY_SESSION_TTL_MS;
}

/** Milliseconds until expiry, or null when either timestamp is unusable. */
export function sessionTimeToExpiryMs(nowMs: number, refreshedAtMs: number | null): number | null {
  if (!Number.isFinite(nowMs)) return null;
  const expiry = sessionExpiryMs(refreshedAtMs);
  return expiry === null ? null : expiry - nowMs;
}

/** True when a usable refreshed-at stamp exists and its session TTL has elapsed. */
export function isSessionExpired(nowMs: number, refreshedAtMs: number | null): boolean {
  const remaining = sessionTimeToExpiryMs(nowMs, refreshedAtMs);
  return remaining !== null && remaining <= 0;
}

/**
 * True only inside the warning window: the session is still valid
 * (time remains) but expiry is close. Never warns for a missing or
 * unparseable stamp (nothing to count down from), a session with
 * plenty of time left, or an already-expired session (re-registering
 * on the next validation is the remedy there, not a warning).
 */
export function isSessionExpiryWarningDue(nowMs: number, refreshedAtMs: number | null): boolean {
  const remaining = sessionTimeToExpiryMs(nowMs, refreshedAtMs);
  return remaining !== null && remaining > 0 && remaining <= IDENTITY_EXPIRY_WARNING_WINDOW_MS;
}

/** The stored refreshed-at stamp as epoch ms, or null when absent/bad. */
export function storedRefreshedAtMs(): number | null {
  try {
    const stamp = temporary ? String(temporarySince) : localStorage.getItem(IDENTITY_REFRESHED_AT_KEY);
    if (stamp === null) return null;
    const parsed = Number(stamp);
    return Number.isFinite(parsed) && parsed > 0 ? parsed : null;
  } catch {
    return null;
  }
}

export interface SessionExpiryStatus {
  expiresAtMs: number | null;
  timeToExpiryMs: number | null;
  warningDue: boolean;
}

/** Expiry status of the currently stored session, as of `nowMs`. */
export function sessionExpiryStatus(nowMs: number = Date.now()): SessionExpiryStatus {
  const refreshedAtMs = storedRefreshedAtMs();
  return {
    expiresAtMs: sessionExpiryMs(refreshedAtMs),
    timeToExpiryMs: sessionTimeToExpiryMs(nowMs, refreshedAtMs),
    warningDue: isSessionExpiryWarningDue(nowMs, refreshedAtMs),
  };
}

/** Stored identity state from localStorage. */
export interface IdentityState {
  token: string;
  clientId: string;
  name: string | null;
}

// A restricted WebView can throw on the localStorage getter itself.
// Keep a complete identity for the page lifetime if persistence fails.
let temporary: IdentityState | null = null;
let temporarySince = 0;

export function isTemporaryIdentity(): boolean {
  return temporary !== null;
}

/** Clear both in-memory fallback and persisted browser identity keys. */
export function clearStoredIdentity(): void {
  temporary = null;
  temporarySince = 0;
  try {
    localStorage.removeItem(IDENTITY_TOKEN_KEY);
    localStorage.removeItem(IDENTITY_CLIENT_ID_KEY);
    localStorage.removeItem(IDENTITY_NAME_KEY);
    localStorage.removeItem(IDENTITY_REFRESHED_AT_KEY);
  } catch {
    // Restricted WebViews may deny localStorage access; in-memory state is already cleared.
  }
}

export function getStoredIdentity(): IdentityState | null {
  if (temporary) return { ...temporary };
  try {
    const token = localStorage.getItem(IDENTITY_TOKEN_KEY);
    const clientId = localStorage.getItem(IDENTITY_CLIENT_ID_KEY);
    if (!token || !clientId) return null;
    return { token, clientId, name: localStorage.getItem(IDENTITY_NAME_KEY) };
  } catch {
    return null;
  }
}

function writeName(name: string | null): void {
  if (name) localStorage.setItem(IDENTITY_NAME_KEY, name);
  else localStorage.removeItem(IDENTITY_NAME_KEY);
}

export function saveIdentity(token: string, clientId: string, name: string | null): void {
  const now = Date.now();
  try {
    // Avoid pairing a new token with a previous client ID on a partial write.
    if (localStorage.getItem(IDENTITY_CLIENT_ID_KEY) !== clientId) {
      localStorage.removeItem(IDENTITY_TOKEN_KEY);
      localStorage.setItem(IDENTITY_CLIENT_ID_KEY, clientId);
    }
    localStorage.setItem(IDENTITY_TOKEN_KEY, token);
    writeName(name);
    localStorage.setItem(IDENTITY_REFRESHED_AT_KEY, now.toString());
    temporary = null;
  } catch {
    temporary = { token, clientId, name };
    temporarySince = now;
  }
}

function updateStoredName(name: string | null): void {
  if (temporary) {
    temporary.name = name;
    return;
  }
  try {
    writeName(name);
  } catch {
    // The server already confirmed this change. The active session can
    // use the new name even when the local cache cannot be updated.
  }
}

export function needsRefresh(): boolean {
  try {
    const stamp = temporary ? String(temporarySince) : localStorage.getItem(IDENTITY_REFRESHED_AT_KEY);
    return identityNeedsRefresh(stamp, Date.now(), IDENTITY_REFRESH_INTERVAL_MS);
  } catch {
    return true;
  }
}

/**
 * Ensure we have a valid identity. Checks localStorage first,
 * validates with server, registers if needed.
 * Returns the identity state or null on failure.
 */
export async function ensureIdentity(): Promise<IdentityState | null> {
  // Check localStorage for existing identity
  const stored = getStoredIdentity();
  if (stored) {
    // Validate token with server
    try {
      const resp = await fetchWorldGet(fetch, `/api/identity/me?token=${encodeURIComponent(stored.token)}`);
      if (resp.ok) {
        const rawBody: unknown = await resp.json();
        const data = parseIdentityMeResponse(rawBody);
        // A wrong-shape me body carrying no name field at all must not
        // wipe the stored display name (#7838): the parser maps an
        // absent name to null, so presence is checked on the raw body.
        const nameCarried = meResponseCarriesName(rawBody);
        // Server returns a refreshed token on each validation, resetting the
        // 30-day expiry clock. Save it so the client stays authenticated as
        // long as they visit within every 30 days.
        if (data.token) {
          stored.token = data.token;
          saveIdentity(stored.token, stored.clientId, nameCarried ? data.name : stored.name);
        }
        // Update name from server (may have changed via another tab/session)
        const serverName = data.name;
        if (nameCarried && serverName !== stored.name) {
          updateStoredName(serverName);
          stored.name = serverName;
        }
        console.log("[id] Identity validated:", stored.clientId, stored.name);
        return stored;
      }
      // The server reports an invalid/expired token with 401. Outages,
      // rate limits and proxy errors must never rotate our client ID.
      if (resp.status !== 401) return stored;
      // Token invalid — fall through to register
      console.log("[id] Stored token invalid, re-registering");
    } catch (err) {
      console.warn("[id] Identity check failed:", err);
      // Network error — use stored identity optimistically
      return stored;
    }
  }

  // Register new identity
  try {
    const resp = await fetchWorldRequest(fetch, "/api/identity/register", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name: null }),
    });
    if (!resp.ok) {
      console.error("[id] Identity registration failed:", resp.status);
      return null;
    }
    const data = parseIdentityRegisterResponse(await resp.json());
    const identity: IdentityState = {
      token: data.token,
      clientId: data.clientId,
      name: data.name,
    };
    saveIdentity(identity.token, identity.clientId, identity.name);
    console.log("[id] New identity registered:", identity.clientId);
    return identity;
  } catch (err) {
    console.error("[id] Identity registration error:", err);
    return null;
  }
}

/**
 * One-click session refresh for the expiry warning: re-validates with
 * the server through the existing ensureIdentity flow, which stores
 * the fresh token (resetting the 30-day clock) without any navigation.
 * Returns the refreshed identity, or null on failure.
 */
export async function refreshSession(): Promise<IdentityState | null> {
  return ensureIdentity();
}

/**
 * Update the display name on the server and in localStorage.
 * A confirmed clear has name: null. A failed request returns null.
 */
export async function updateDisplayName(token: string, name: string | null): Promise<{ name: string | null } | null> {
  try {
    const resp = await fetchWorldRequest(fetch, "/api/identity/name", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ token, name: name || null }),
    });
    if (!resp.ok) {
      console.error("[id] Name update failed:", resp.status);
      return null;
    }
    const data = parseIdentityNameResponse(await resp.json());
    const updatedName = data.name;
    updateStoredName(updatedName);
    console.log("[id] Display name updated:", updatedName);
    return data;
  } catch (err) {
    console.error("[id] Name update error:", err);
    return null;
  }
}
