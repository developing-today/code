package today.developing.id.launchpad;

import java.util.regex.Pattern;

/** Pure Java 8 canonical route predicates shared by Catalog and offline JVM tests. */
final class CatalogRouting {
    static final String ORIGIN = "https://id-launchpad.developing-today.workers.dev";
    static final String STORE = ORIGIN + "/try/store/";
    static final String SUPER_ID = "super";
    static final String SUPER_PATH = "/try/super/";
    static final String SUPER_URL = ORIGIN + SUPER_PATH;
    private static final Pattern ID_PATTERN = Pattern.compile("[a-z0-9][a-z0-9_-]{0,255}");
    private static final Pattern ROOM_PATTERN = Pattern.compile("[a-z0-9][a-z0-9_-]{0,47}");
    private static final Pattern OFFLINE_ID_PATTERN = Pattern.compile("[a-z0-9-]+");
    // Registry IDs, including the two additional CHIP-8 profiles and GB Color.
    // The asset contract test checks each one against the bundled registry.
    static final java.util.Set<String> MACHINES = java.util.Collections.unmodifiableSet(
            new java.util.HashSet<>(java.util.Arrays.asList(
                    "wasm4", "chip8", "superchip", "xochip", "tic80", "uxn", "zmachine", "glulx",
                    "pico8", "microw8", "pyxel", "vircon32", "liko12", "zzt", "makecode-arcade",
                    "lowres-nx", "nes", "gb", "gbc", "gba", "dos", "snes", "genesis", "psx", "n64")));
    private static final Pattern MACHINE_PATH = Pattern.compile(
            "/try/system/([a-z0-9-]{1,32})/(?:cart/[a-z0-9]++(?:-[a-z0-9]++)*+/)?");

    static boolean machinePath(String path) {
        if (path == null || path.length() > 320) return false;
        if (path.equals("/try/system/")) return true;
        java.util.regex.Matcher match = MACHINE_PATH.matcher(path);
        return match.matches() && MACHINES.contains(match.group(1));
    }

    static boolean machineLaunch(String id, String launch) {
        String machine = "chip-8".equals(id) ? "chip8" : "wasm-4".equals(id) ? "wasm4" : id;
        return MACHINES.contains(machine) && ("/try/system/" + machine + "/").equals(launch);
    }

    private CatalogRouting() {}
    static boolean validId(String id) {
        return id != null && ID_PATTERN.matcher(id).matches();
    }
    static boolean validRoom(String room) {
        return room != null && ROOM_PATTERN.matcher(room).matches();
    }
    /** Returns true iff the given listing ID supports hosted room query parameters. */
    static boolean supportsRoom(String id) {
        return "irc".equals(id) || "forums".equals(id) || "phpbb".equals(id);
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
    static boolean isCourse(String id) {
        return "summit-circuit".equals(id) || "windward".equals(id)
                || "powder-gates".equals(id) || "skyline-roll".equals(id);
    }
    /** Returns true iff launch is an allowlisted first-party flagship route for id. */
    static boolean isFlagshipLaunch(String id, String launch) {
        if (id == null || launch == null) return false;
        return (isCourse(id) && launch.equals("/try/live/races/?game=" + id))
                || launch.equals("/try/live/") || launch.equals("/try/reach/")
                || launch.equals("/try/haven/") || launch.equals("/try/sprites/")
                || launch.equals("/try/realms/") || launch.equals("/try/realms/hollow.html")
                || launch.equals("/try/realms/expedition.html") || launch.equals("/try/tables/")
                || launch.equals("/try/signal/") || launch.equals("/try/crew/")
                || launch.equals("/try/pages/") || launch.equals("/try/community/")
                || launch.equals("/try/reach/" + id + "/")
                || launch.equals("/try/realms/" + id + ".html");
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
        boolean flagship = isFlagshipLaunch(id, safeLaunch);
        if (!(flagship || machineLaunch(id, safeLaunch) || safeLaunch.equals("/try/") || safeLaunch.equals("/try/#" + id)
                || safeLaunch.equals("/try/player/?app=" + id)
                || safeLaunch.equals("/try/services/" + id + "/")
                || safeLaunch.equals("/try/platforms/?id=" + id)
                || safeLaunch.equals("/try/runtimes/v1/?id=" + id)
                || safeLaunch.equals("/try/flight/") || safeLaunch.equals("/try/peers/")
                || safeLaunch.equals("/try/graph/")
                || safeLaunch.equals("/try/platforms/flight/flock-view/live.html"))) {
            return listingUrl(id);
        }
        String resolvedPath = safeLaunch;
        if (validRoom(room) && supportsRoom(id)
                && resolvedPath.equals("/try/player/?app=" + id)) {
            resolvedPath += "&room=" + room;
        }
        return ORIGIN + resolvedPath;
    }
    /** True when the listing ID supports optional room deep-links in the web player. */
    static boolean isRoomCapableApp(String id) {
        return supportsRoom(id);
    }
    /** True when a URL targets this Launchpad's hosted origin with a path separator. */
    static boolean isHostedOriginUrl(String url) {
        return url != null && url.startsWith(ORIGIN + "/");
    }
    /** True when a URL is the exact canonical hosted Super Roc app URL. */
    static boolean isSuperUrl(String url) {
        return SUPER_URL.equals(url);
    }
    /** Builds a hosted player URL for a valid listing ID, appending room only when supported and valid. */
    static String playerUrl(String id, String room) {
        if (!validId(id)) throw new IllegalArgumentException("Invalid listing ID");
        String path = "/try/player/?app=" + id;
        if (isRoomCapableApp(id) && validRoom(room)) {
            path += "&room=" + room;
        }
        return ORIGIN + path;
    }
    /** Extracts a validated listing ID from a hosted store URL, or null if unmatched or invalid. */
    static String extractListingId(String url) {
        if (url == null) return null;
        String prefix = STORE + "?id=";
        if (!url.startsWith(prefix)) return null;
        String candidate = url.substring(prefix.length());
        return validId(candidate) ? candidate : null;
    }
    /** True when the URL is a canonical hosted store listing URL with a valid listing ID. */
    static boolean isStoreListingUrl(String url) {
        return extractListingId(url) != null;
    }
    /** Extracts a validated app ID from a hosted player URL, or null if unmatched or invalid. */
    static String extractPlayerAppId(String url) {
        if (url == null) return null;
        String prefix = ORIGIN + "/try/player/?app=";
        if (!url.startsWith(prefix)) return null;
        String rest = url.substring(prefix.length());
        int amp = rest.indexOf('&');
        String candidate = amp >= 0 ? rest.substring(0, amp) : rest;
        return validId(candidate) ? candidate : null;
    }
    /** Extracts a validated room parameter from a hosted player URL when the app supports rooms. */
    static String extractPlayerRoom(String url) {
        String appId = extractPlayerAppId(url);
        if (appId == null || !supportsRoom(appId)) return null;
        String prefix = ORIGIN + "/try/player/?app=" + appId + "&room=";
        if (!url.startsWith(prefix)) return null;
        String candidate = url.substring(prefix.length());
        return validRoom(candidate) ? candidate : null;
    }
    /** Matches LaunchOptions offline eligibility: canonical Super is always hosted-only. */
    static boolean isOfflineEligible(boolean installed, String id, String kind, int shards,
                                     String launch, String room, boolean review) {
        return installed && room == null && !review && "app".equals(kind)
                && validId(id) && OFFLINE_ID_PATTERN.matcher(id).matches() && shards == 1
                && launch != null
                && (launch.equals("/try/player/?app=" + id) || launch.equals("/try/#" + id));
    }
    /** True iff launch is a normalized, control-free, traversal-free relative /try/ path. */
    static boolean isSafeLaunchPath(String launch) {
        if (launch == null || !launch.startsWith("/try/")) return false;
        if (launch.contains("..") || launch.contains("//") || launch.contains("\\")) return false;
        for (int i = 0; i < launch.length(); i++) {
            char c = launch.charAt(i);
            if (c <= 0x20 || c == 0x7f) return false;
        }
        return true;
    }
    /** Extracts a validated listing ID from a canonical store URL, or null on any spoof/mismatch. */
    static String extractListingIdFromStoreUrl(String url) {
        String prefix = STORE + "?id=";
        if (url == null || !url.startsWith(prefix)) return null;
        String candidate = url.substring(prefix.length());
        return validId(candidate) ? candidate : null;
    }
    /** Extracts a validated app ID from a canonical hosted player URL (with optional valid room), or null. */
    static String extractAppIdFromPlayerUrl(String url) {
        String prefix = ORIGIN + "/try/player/?app=";
        if (url == null || !url.startsWith(prefix)) return null;
        String tail = url.substring(prefix.length());
        int amp = tail.indexOf('&');
        if (amp < 0) {
            return validId(tail) ? tail : null;
        }
        String appId = tail.substring(0, amp);
        if (!validId(appId) || !isRoomCapableApp(appId)) return null;
        String rest = tail.substring(amp + 1);
        if (!rest.startsWith("room=")) return null;
        String room = rest.substring("room=".length());
        return validRoom(room) ? appId : null;
    }
}
