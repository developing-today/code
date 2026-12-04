import type { AuthDeps, CallerContext } from "../auth.ts";
import { FailClosed } from "../errors.ts";
import type { RouteDef } from "../router.ts";

export const routes: RouteDef[] = [
  {
    method: "GET",
    path: "/v1/feed/ainventory-sources",
    door: "feed",
    handler: async (req: Request, ctx: CallerContext | null, deps: AuthDeps) => {
      if (!ctx) throw new FailClosed(401, "missing_token", "the feed door requires an authenticated caller");
      if (new URL(req.url).search !== "")
        throw new FailClosed(400, "unsupported_query", "this route accepts no query parameters");
      if (!deps.ainventorySources) {
        throw new FailClosed(
          503,
          "ainventory_source_store_not_configured",
          "the fleet-config D1 read path is unavailable",
        );
      }
      try {
        return Response.json({
          route: "fleet-config-ainventory-sources",
          batches: await deps.ainventorySources.listDriveWorkbooks(),
        });
      } catch {
        throw new FailClosed(503, "ainventory_source_read_failed", "the fleet-config D1 read failed closed");
      }
    },
  },
];
