package today.developing.id.launchpad;

/** Pure Java 8 canonical route predicates shared by Catalog and offline JVM tests. */
final class CatalogRouting {
    static final String ORIGIN = "https://id-launchpad.developing-today.workers.dev";
    static final String STORE = ORIGIN + "/try/store/";
    static final String SUPER_ID = "super";
    static final String SUPER_PATH = "/try/super/";
    static final String SUPER_URL = ORIGIN + SUPER_PATH;

    private CatalogRouting() {}

    static boolean validId(String id) {
        return id != null && id.matches("[a-z0-9][a-z0-9_-]{0,255}");
    }

    static boolean validRoom(String room) {
        return room != null && room.matches("[a-z0-9][a-z0-9_-]{0,47}");
    }

    static String listingUrl(String id) {
        if (!validId(id)) throw new IllegalArgumentException("Invalid listing ID");
        return STORE + "?id=" + id;
    }

    /** Exact canonical built-in Super listing pairing; hosted-only, single shard, no spoofs. */
    static boolean isCanonicalSuperRoute(String id, String namespace, int shards, String launch) {
        return SUPER_ID.equals(id)
                && "id".equals(namespace)
                && shards == 1
                && SUPER_PATH.equals(launch);
    }

    /** Matches LaunchOptions offline eligibility: canonical Super is always hosted-only. */
    static boolean isOfflineEligible(boolean installed, String id, String kind, int shards,
                                     String launch, String room, boolean review) {
        return installed && room == null && !review && "app".equals(kind)
                && id != null && id.matches("[a-z0-9-]+") && shards == 1
                && launch != null
                && (launch.equals("/try/player/?app=" + id) || launch.equals("/try/#" + id));
    }

    /** Resolves a listing destination while keeping publisher and non-single-shard releases in the store. */
    static String resolveDestination(String id, String namespace, int shards, String launch, String room) {
        if (!validId(id)) throw new IllegalArgumentException("Invalid listing ID");
        String safeNamespace = namespace == null ? "" : namespace;
        String safeLaunch = launch == null ? "" : launch;
        if (!"id".equals(safeNamespace) || shards != 1) {
            return listingUrl(id);
        }
        if (isCanonicalSuperRoute(id, safeNamespace, shards, safeLaunch)) {
            return SUPER_URL;
        }
        boolean flagship = safeLaunch.equals("/try/live/") || safeLaunch.equals("/try/reach/")
                || safeLaunch.equals("/try/haven/") || safeLaunch.equals("/try/sprites/")
                || safeLaunch.equals("/try/realms/") || safeLaunch.equals("/try/realms/hollow.html")
                || safeLaunch.equals("/try/realms/expedition.html") || safeLaunch.equals("/try/tables/")
                || safeLaunch.equals("/try/signal/") || safeLaunch.equals("/try/crew/")
                || safeLaunch.equals("/try/pages/") || safeLaunch.equals("/try/community/")
                || safeLaunch.equals("/try/reach/" + id + "/")
                || safeLaunch.equals("/try/realms/" + id + ".html");
        if (!(flagship || safeLaunch.equals("/try/") || safeLaunch.equals("/try/#" + id)
                || safeLaunch.equals("/try/player/?app=" + id)
                || safeLaunch.equals("/try/services/" + id + "/")
                || safeLaunch.equals("/try/platforms/?id=" + id)
                || safeLaunch.equals("/try/flight/") || safeLaunch.equals("/try/peers/")
                || safeLaunch.equals("/try/graph/")
                || safeLaunch.equals("/try/platforms/flight/flock-view/live.html"))) {
            return listingUrl(id);
        }
        String resolvedPath = safeLaunch;
        if (validRoom(room) && (id.equals("irc") || id.equals("phpbb"))
                && resolvedPath.equals("/try/player/?app=" + id)) {
            resolvedPath += "&room=" + room;
        }
        return ORIGIN + resolvedPath;
    }
}
