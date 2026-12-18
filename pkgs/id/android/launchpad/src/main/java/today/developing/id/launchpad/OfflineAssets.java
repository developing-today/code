package today.developing.id.launchpad;

import java.util.Set;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** HTTPS is a local WebView origin. Every response comes from the installed APK. */
final class OfflineAssets {
    static final String ROOT = "https://appassets.androidplatform.net/try/player/";
    static final String PATH = "try/player/";
    private static final String[] COMMUNITY = {"try/community/target.mjs",
            "try/community/appearance.mjs", "try/community/appearance.css",
            "try/community/portraits.mjs", "try/community/audio.mjs"};
    private static final String ID = "[a-z0-9][a-z0-9-]{0,79}";
    private static final Pattern PAGE = Pattern.compile("\\?app=(" + ID + ")(?:&offline=1)?(?:&seed=[0-9]{1,16})?");
    private static final Pattern MODULE = Pattern.compile("apps/(" + ID + ")-web\\.wasm");
    private static final Pattern SCRIPT = Pattern.compile("(?:club/)?[a-z0-9-]+\\.mjs");

    private OfflineAssets() {}

    static String page(String id) {
        // Preserve the web player's explicit offline choice on app switches.
        return ROOT + "?app=" + id + "&offline=1";
    }

    static String pageId(String url, Set<String> catalog) {
        if (url == null || !url.startsWith(ROOT)) return null;
        Matcher target = PAGE.matcher(url.substring(ROOT.length()));
        return target.matches() && catalog.contains(target.group(1)) ? target.group(1) : null;
    }

    // Match full, encoded URLs, before stripping any components or decoding.
    // The browser cannot select an arbitrary path or open a script as a page.
    static String resolve(String url, boolean page, Set<String> catalog) {
        if (!page) {
            for (String asset : COMMUNITY)
                if (("https://appassets.androidplatform.net/" + asset).equals(url)) return asset;
        }
        if (url == null || !url.startsWith(ROOT)) return null;
        if (page) return pageId(url, catalog) == null ? null : PATH + "index.html";
        String file = url.substring(ROOT.length());
        Matcher module = MODULE.matcher(file);
        if (module.matches() && catalog.contains(module.group(1))) return PATH + file;
        if (file.equals("catalog.json") || file.equals("player.css") || file.equals("styles.css")
                || file.equals("boards.css") || file.equals("checklist.css") || file.equals("vault.css")
                || file.equals("club/pair.css") || file.equals("club/garden.css")
                || SCRIPT.matcher(file).matches()) return PATH + file;
        return null;
    }

    static String mime(String path) {
        if (path.endsWith(".wasm")) return "application/wasm";
        if (path.endsWith(".mjs")) return "text/javascript";
        if (path.endsWith(".css")) return "text/css";
        if (path.endsWith(".json")) return "application/json";
        return "text/html";
    }
}
