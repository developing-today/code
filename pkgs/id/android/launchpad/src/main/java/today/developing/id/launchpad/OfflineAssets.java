package today.developing.id.launchpad;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** HTTPS is a local WebView origin. Every response comes from the installed APK. */
final class OfflineAssets {
    static final String ROOT = "https://appassets.androidplatform.net/try/player/";
    static final String PATH = "try/player/";
    private static final String ORIGIN = "https://appassets.androidplatform.net/";
    private static final Map<String, String> COMMUNITY;
    // Exact APK resources only. No arbitrary graph, platform, Store or
    // community paths, request parameters or top-level navigations.
    private static final Set<String> SUPPORT = Collections.unmodifiableSet(new HashSet<>(Arrays.asList(
            "try/community/presence.mjs", "try/store/icon.svg", "try/player/replay.css",
            "try/src/ui-layout-prefs.mjs",
            "try/platforms/diagnostics-panel.mjs", "try/platforms/notices-panel.mjs",
            "try/platforms/first-load-notice.mjs", "try/platforms/system-registry.mjs",
            "try/graph/android-ordered.mjs", "try/graph/ordered-reads.mjs", "try/graph/ordered-cache.mjs",
            "try/graph/pack.mjs",
            "try/graph/blake3.mjs", "try/graph/batch.mjs", "try/graph/bundle-manifest.mjs",
            "try/graph/cache-summary.mjs", "try/graph/chunks.mjs", "try/graph/read-pull.mjs")));
    private static final Set<String> STATIC_FILES = Collections.unmodifiableSet(new HashSet<>(Arrays.asList(
            "catalog.json", "player.css", "styles.css",
            "boards.css", "checklist.css", "vault.css", "graph-explorer.css",
            "club/pair.css", "club/garden.css")));

    static {
        Map<String, String> community = new HashMap<>(8);
        for (String asset : new String[]{
                "try/community/target.mjs", "try/community/appearance.mjs",
                "try/community/appearance.css", "try/community/portraits.mjs",
                "try/community/audio.mjs"}) {
            community.put(ORIGIN + asset, asset);
        }
        COMMUNITY = Collections.unmodifiableMap(community);
    }
    private static final String ID = "[a-z0-9][a-z0-9-]{0,79}";
    private static final Pattern VALID_ID = Pattern.compile(ID);
    private static final Pattern VALID_SEED = Pattern.compile("[0-9]{1,16}");
    private static final Pattern PAGE = Pattern.compile("\\?app=(" + ID + ")(?:&offline=1)?(?:&seed=[0-9]{1,16})?");
    private static final Pattern MODULE = Pattern.compile("apps/(" + ID + ")-web\\.wasm");
    private static final Pattern SCRIPT = Pattern.compile("(?:(?:club|touch)/)?[a-z0-9-]+\\.mjs");

    private OfflineAssets() {}

    static boolean isValidId(String id) {
        return id != null && VALID_ID.matcher(id).matches();
    }

    static boolean isLocalOrigin(String url) {
        return url != null && url.startsWith(ORIGIN);
    }

    static String page(String id) {
        // Preserve the web player's explicit offline choice on app switches.
        if (!isValidId(id)) return null;
        return ROOT + "?app=" + id + "&offline=1";
    }

    static String page(String id, String seed) {
        if (!isValidId(id) || seed == null || !VALID_SEED.matcher(seed).matches()) return null;
        return ROOT + "?app=" + id + "&offline=1&seed=" + seed;
    }

    static String moduleUrl(String id) {
        if (!isValidId(id)) return null;
        return ROOT + "apps/" + id + "-web.wasm";
    }

    static boolean isCommunityAsset(String url) {
        return url != null && COMMUNITY.containsKey(url);
    }

    static String pageId(String url, Set<String> catalog) {
        if (url == null || catalog == null || !url.startsWith(ROOT)) return null;
        Matcher target = PAGE.matcher(url.substring(ROOT.length()));
        return target.matches() && catalog.contains(target.group(1)) ? target.group(1) : null;
    }

    // Match full, encoded URLs, before stripping any components or decoding.
    // The browser cannot select an arbitrary path or open a script as a page.
    static String resolve(String url, boolean page, Set<String> catalog) {
        if (url == null) return null;
        if (url.equals(ORIGIN + MachineAssets.NOTICES)) return MachineAssets.NOTICES;
        if (!page && url.startsWith(ORIGIN + "try/platforms/notices/")) {
            String file = url.substring((ORIGIN + "try/platforms/notices/").length());
            if (MachineAssets.noticeFile(file)) return "try/platforms/notices/" + file;
        }
        if (!page) {
            String community = COMMUNITY.get(url);
            if (community != null) return community;
            if (url.startsWith(ORIGIN)) {
                String asset = url.substring(ORIGIN.length());
                if (SUPPORT.contains(asset)) return asset;
            }
        }
        if (!url.startsWith(ROOT)) return null;
        if (page) return pageId(url, catalog) == null ? null : PATH + "index.html";
        String file = url.substring(ROOT.length());
        // pair.mjs pins its peer protocol for browser caches. The matching
        // script ships under its bare asset name in this APK.
        if ("club/peers.mjs?v=public1".equals(file)) return PATH + "club/peers.mjs";
        Matcher module = MODULE.matcher(file);
        if (catalog != null && module.matches() && catalog.contains(module.group(1))) return PATH + file;
        if (STATIC_FILES.contains(file) || SCRIPT.matcher(file).matches()) return PATH + file;
        return null;
    }

    static String mime(String path) {
        if (path == null) return "application/octet-stream";
        if (MachineAssets.NOTICES.equals(path)) return "text/plain";
        if ("try/store/icon.svg".equals(path)) return "image/svg+xml";
        String lower = path.toLowerCase(Locale.ROOT);
        if (lower.endsWith(".html") || lower.endsWith(".htm")) return "text/html";
        if (lower.endsWith(".wasm")) return "application/wasm";
        if (lower.endsWith(".mjs")) return "text/javascript";
        if (lower.endsWith(".css")) return "text/css";
        if (lower.endsWith(".json")) return "application/json";
        return "application/octet-stream";
    }

    /** Maximum decimal seed supported by the offline page URL grammar (16 digits). */
    static final long MAX_SEED = 9_999_999_999_999_999L;

    /** Builds a validated offline player URL with a deterministic seed parameter. */
    static String pageWithSeed(String id, long seed) {
        if (!isValidId(id)) throw new IllegalArgumentException("Invalid offline app ID");
        if (seed < 0 || seed > MAX_SEED) throw new IllegalArgumentException("Seed out of range");
        return page(id) + "&seed=" + seed;
    }

    /** Returns the APK asset path for an offline Roc/Wasm app module. */
    static String modulePath(String id) {
        if (!isValidId(id)) throw new IllegalArgumentException("Invalid offline app ID");
        return PATH + "apps/" + id + "-web.wasm";
    }

    /** True when a URL matches one of the bundled offline community module assets. */
    static boolean isCommunityAssetUrl(String url) {
        return url != null && COMMUNITY.containsKey(url);
    }

    static int communityAssetCount() {
        return COMMUNITY.size();
    }

    static int staticFileCount() {
        return STATIC_FILES.size();
    }
}
