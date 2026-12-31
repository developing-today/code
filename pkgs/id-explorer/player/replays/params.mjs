const SAFE_APP_RE = /^[a-z0-9][a-z0-9_-]{0,63}(?:\/[a-z0-9][a-z0-9_-]{0,63})?$/i;

export function parseReplayLibraryParams(search = "") {
  const params = search instanceof URLSearchParams ? search : new URLSearchParams(String(search ?? ""));
  const rawApp = (params.get("app") ?? "").trim();
  const appId = SAFE_APP_RE.test(rawApp) ? rawApp : null;
  const rawId = (params.get("id") ?? "").trim();
  const initialId = /^[a-f0-9]{64}$/.test(rawId) ? rawId : null;
  const rawOverlay = (params.get("overlay") ?? "").trim().toLowerCase();
  const overlay = rawOverlay === "1" || rawOverlay === "true" || rawOverlay === "yes";
  return { appId, initialId, overlay };
}

export function buildReciprocalLinks(appId = null) {
  const validApp = typeof appId === "string" && SAFE_APP_RE.test(appId.trim()) ? appId.trim() : null;
  const encoded = validApp ? encodeURIComponent(validApp) : "";
  return {
    storeUrl: validApp ? `/try/store/#app=${encoded}` : "/try/store/",
    leaderboardsUrl: validApp ? `/try/leaderboards/#app=${encoded}` : "/try/leaderboards/",
    superUrl: "/try/super/",
    allReplaysUrl: "/try/player/replays/",
  };
}
