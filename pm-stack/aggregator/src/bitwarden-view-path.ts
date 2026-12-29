import { defaultQuotaViewPath } from "./default-paths.ts";
import { requireHome } from "./home.ts";

/** Resolve the view destination without consulting passwd when HOME is absent. */
export function resolveBitwardenViewPath(explicitView: string | null, env: Record<string, string | undefined>): string {
  if (explicitView !== null) return explicitView;
  if (env.QUOTA_VIEW_PATH !== undefined) return env.QUOTA_VIEW_PATH;
  return defaultQuotaViewPath(requireHome("QUOTA_VIEW_PATH", env));
}
