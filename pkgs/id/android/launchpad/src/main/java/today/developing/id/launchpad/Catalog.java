package today.developing.id.launchpad;

import android.content.Context;
import android.util.AtomicFile;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.URI;
import java.net.URL;
import java.net.URLDecoder;
import java.nio.charset.StandardCharsets;
import java.text.Normalizer;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;

import javax.net.ssl.HttpsURLConnection;

/** Public metadata only. Identity, synced records, and discussions live in their respective players. */
final class Catalog {
    static final String ORIGIN = CatalogRouting.ORIGIN;
    static final String STORE = CatalogRouting.STORE;
    private static final int LIMIT = 8 * 1024 * 1024;

    private Catalog() {}

    private static AtomicFile file(Context context) {
        return new AtomicFile(new File(context.getFilesDir(), "catalog-v1.json"));
    }

    private static String read(InputStream stream) throws IOException {
        try (InputStream input = stream; ByteArrayOutputStream result = new ByteArrayOutputStream()) {
            byte[] buffer = new byte[16384];
            int n;
            while ((n = input.read(buffer)) != -1) {
                if (result.size() + n > LIMIT) throw new IOException("Catalog is too large");
                result.write(buffer, 0, n);
            }
            return result.toString("UTF-8");
        }
    }

    static JSONObject refresh(Context context) throws IOException, JSONException {
        HttpsURLConnection request = (HttpsURLConnection) new URL(STORE + "api").openConnection();
        request.setInstanceFollowRedirects(false);
        request.setConnectTimeout(7500);
        request.setReadTimeout(12000);
        request.setUseCaches(false);
        request.setRequestProperty("Accept", "application/json");
        JSONObject info;
        try {
            if (request.getResponseCode() != 200) throw new IOException("Catalog unavailable");
            JSONObject data = new JSONObject(read(request.getInputStream()));
            if (!Boolean.TRUE.equals(data.getJSONObject("actor").opt("guest"))) {
                throw new IOException("Public catalog expected");
            }
            info = publicSnapshot(data, System.currentTimeMillis());
        } finally {
            request.disconnect();
        }
        try {
            persist(context, info.toString().getBytes(StandardCharsets.UTF_8));
        } catch (IOException ignored) {
            // Still usable for this session, e.g. if device storage is full.
        }
        return info;
    }

    static JSONObject publicSnapshot(JSONObject data, long time) throws JSONException {
        if (data == null) throw new JSONException("Missing catalog");
        JSONArray rows = data.getJSONArray("listings");
        if (rows.length() == 0) throw new JSONException("No listings");
        HashSet<String> ids = new HashSet<>();
        for (int i = 0; i < rows.length(); i++) {
            JSONObject x = rows.getJSONObject(i);
            String id = x.getString("id");
            if (!validId(id) || !ids.add(id) || x.getString("title").isEmpty()
                    || x.getString("namespace").isEmpty() || x.optBoolean("hidden")) {
                throw new JSONException("Invalid catalog entry");
            }
            // Previously cached listings may still have old display names.
            String title = productTitle(id);
            if (title != null && "id".equals(x.getString("namespace"))) x.put("title", title);
        }
        return new JSONObject().put("listings", rows).put("aliases", data.optJSONObject("aliases"))
                .put("updated", time);
    }

    private static synchronized void persist(Context context, byte[] bytes) throws IOException {
        AtomicFile target = file(context);
        FileOutputStream stream = target.startWrite();
        try {
            stream.write(bytes);
            target.finishWrite(stream);
        } catch (IOException problem) {
            target.failWrite(stream);
            throw problem;
        }
    }

    static synchronized JSONObject cached(Context context) {
        try {
            JSONObject data = new JSONObject(read(file(context).openRead()));
            return publicSnapshot(data, data.getLong("updated"));
        } catch (IOException | JSONException unavailable) {
            // The seed is generated from ID's packaged Roc inventory, never a captured response.
            try {
                return bundled(new JSONArray(read(context.getAssets().open("packaged.json"))));
            } catch (IOException | JSONException missing) {
                return null;
            }
        }
    }

    static String platformDisplayName(String raw) {
        if (raw == null) return "";
        switch (raw) {
            case "web-wasm": return "Web Runtime";
            case "roc-web-wasm": return "Web";
            case "roc-world": return "Plaza World";
            case "roc-world-pure": return "Pure World";
            case "roc-stdio": return "Terminal";
            case "roc-html": return "HTML";
            case "roc-gopher": return "Gopher";
            case "roc-gemini": return "Gemini";
            case "roc-telnet": return "Telnet";
            case "roc-ssh": return "SSH";
            case "roc-egui": return "egui";
            case "roc-iced": return "Iced";
            case "roc-slint": return "Slint";
            case "bevy":
            case "roc-bevy":
            case "id-bevy-presenter": return "Bevy";
            case "desktop":
            case "roc-desktop":
            case "id-native-shell": return "Desktop";
            case "android-launchpad": return "Android";
            default: return raw;
        }
    }

    static boolean isNonWebPlatform(String raw) {
        if (raw == null) return false;
        switch (raw) {
            case "roc-stdio":
            case "roc-ssh":
            case "roc-telnet":
            case "roc-gemini":
            case "roc-gopher":
            case "bevy":
            case "roc-bevy":
            case "id-bevy-presenter":
            case "desktop":
            case "roc-desktop":
            case "id-native-shell":
            case "roc-egui":
            case "roc-iced":
            case "roc-slint":
                return true;
            default:
                return false;
        }
    }

    static String platformDocsUrl(String raw) {
        if (raw == null || raw.isEmpty()) return ORIGIN + "/try/platforms/";
        switch (raw) {
            case "roc-stdio":
            case "roc-ssh":
            case "roc-telnet":
            case "roc-gemini":
            case "roc-gopher":
            case "roc-html":
            case "roc-world":
            case "roc-world-pure":
            case "roc-web-wasm":
            case "roc-slint":
            case "id-native-shell":
            case "id-bevy-presenter":
            case "android-launchpad":
                return ORIGIN + "/try/platforms/?id=" + raw;
            case "bevy":
            case "roc-bevy":
            case "desktop":
            case "roc-desktop":
            case "roc-egui":
            case "roc-iced":
                return ORIGIN + "/try/platforms/?id=id-native-shell";
            default:
                return validId(raw) ? ORIGIN + "/try/platforms/?id=" + raw : ORIGIN + "/try/platforms/";
        }
    }

    static final class PlatformAccess {
        final String platformId;
        final String label;
        final String summary;
        final String url;

        PlatformAccess(String platformId, String label, String summary, String url) {
            this.platformId = platformId == null ? "" : platformId;
            this.label = label == null ? "" : label;
            this.summary = summary == null ? "" : summary;
            this.url = url == null ? "" : url;
        }

        @Override public boolean equals(Object other) {
            if (this == other) return true;
            if (!(other instanceof PlatformAccess)) return false;
            PlatformAccess that = (PlatformAccess) other;
            return platformId.equals(that.platformId)
                    && label.equals(that.label)
                    && summary.equals(that.summary)
                    && url.equals(that.url);
        }

        @Override public int hashCode() {
            return Objects.hash(platformId, label, summary, url);
        }

        @Override public String toString() {
            return "PlatformAccess{platformId=" + platformId + ", label=" + label + ", url=" + url + "}";
        }
    }

    static String platformAccessInstructions(String raw) {
        return platformAccessInstructions(raw, "");
    }

    static String platformAccessInstructions(String raw, String appId) {
        if (raw == null) return "";
        String id = validId(appId) ? appId : "this-app";
        switch (raw) {
            case "roc-stdio":
                return "Terminal: build & run pkgs/id/apps/" + id + "/stdio/" + id
                        + "-stdio (ASCII, Unicode, or Kitty graphics).";
            case "roc-ssh":
                return "SSH: connect to an ID world SSH host (id serve --world --world-ssh-port 2222) and launch "
                        + id + ".";
            case "roc-telnet":
                return "Telnet: connect to an ID telnet host (id serve --telnet-port 2323) and select "
                        + id + ".";
            case "roc-gemini":
                return "Gemini: open " + ORIGIN + "/try/platforms/?id=roc-gemini (or gemini://developing.today/apps/"
                        + id + ").";
            case "roc-gopher":
                return "Gopher: open " + ORIGIN + "/try/platforms/?id=roc-gopher (or gopher://developing.today/1/apps/"
                        + id + ").";
            case "bevy":
            case "roc-bevy":
            case "id-bevy-presenter":
                return "Bevy: run cargo run -p id-native-shell from a repo checkout for " + id
                        + " (see " + ORIGIN + "/try/platforms/?id=id-native-shell).";
            case "desktop":
            case "roc-desktop":
            case "id-native-shell":
            case "roc-egui":
            case "roc-iced":
            case "roc-slint":
                return "Desktop: run cargo run -p id-native-shell from a repo checkout for " + id
                        + " (see " + ORIGIN + "/try/platforms/?id=id-native-shell).";
            default:
                return "";
        }
    }

    static java.util.List<PlatformAccess> nonWebPlatformLinks(JSONObject row) {
        if (row == null) return java.util.Collections.emptyList();
        JSONArray a = row.optJSONArray("platforms");
        if (a == null) return java.util.Collections.emptyList();
        String appId = row.optString("id", "");
        java.util.Map<String, PlatformAccess> byLabel = new java.util.LinkedHashMap<>();
        for (int i = 0; i < a.length(); i++) {
            String raw = a.optString(i, "");
            if (!isNonWebPlatform(raw)) continue;
            String label = platformDisplayName(raw);
            String summary = platformAccessInstructions(raw, appId);
            String url = platformDocsUrl(raw);
            if (label.isEmpty() || summary.isEmpty() || url.isEmpty()) continue;
            if (!byLabel.containsKey(label)) {
                byLabel.put(label, new PlatformAccess(raw, label, summary, url));
            }
        }
        return java.util.Collections.unmodifiableList(new java.util.ArrayList<>(byLabel.values()));
    }

    static String nonWebPlatformSummary(JSONObject row) {
        java.util.List<PlatformAccess> items = nonWebPlatformLinks(row);
        if (items.isEmpty()) return "";
        StringBuilder b = new StringBuilder();
        for (PlatformAccess item : items) {
            if (b.length() > 0) b.append("\n");
            b.append(item.summary);
        }
        return b.toString();
    }

    static String platformLabels(JSONObject row) {
        if (row == null) return "";
        JSONArray a = row.optJSONArray("platforms");
        if (a == null) return "";
        java.util.LinkedHashSet<String> seen = new java.util.LinkedHashSet<>();
        for (int i = 0; i < a.length(); i++) {
            String raw = a.optString(i, "");
            if (raw.isEmpty()) continue;
            seen.add(platformDisplayName(raw));
        }
        StringBuilder b = new StringBuilder();
        for (String label : seen) {
            if (b.length() > 0) b.append(" · ");
            b.append(label);
        }
        return b.toString();
    }

    private static String productTitle(String id) {
        switch (id) {
            case "irc": return "Chat";
            case "forums":
            case "phpbb": return "Forums";
            case "vault":
            case "obsidian": return "Vault";
            case "web-wasm": return "Web Runtime";
            case "roc-world": return "Plaza World";
            case "roc-world-pure": return "Pure World";
            case "roc-stdio": return "Terminal";
            case "roc-html": return "HTML";
            case "roc-gopher": return "Gopher";
            case "roc-gemini": return "Gemini";
            case "roc-telnet": return "Telnet";
            case "roc-ssh": return "SSH";
            default: return null;
        }
    }

    static JSONObject bundled(JSONArray seed) throws JSONException {
        if (seed == null) throw new JSONException("Missing seed");
        JSONObject aliases = new JSONObject();
        for (int i = 0; i < seed.length(); i++) {
            JSONObject x = seed.getJSONObject(i);
            String id = x.getString("id");
            aliases.put(id, id);
            String title = productTitle(id);
            if (title != null && !aliases.has(title.toLowerCase(Locale.ROOT))) {
                aliases.put(title.toLowerCase(Locale.ROOT), id);
            }
            x.put("kind", "app").put("namespace", "id").put("name", id)
                    .put("optional", x.optJSONArray("permissions"))
                    .put("launch", x.optBoolean("service")
                            ? "/try/services/" + id + "/" : "/try/player/?app=" + id);
        }
        return publicSnapshot(new JSONObject().put("listings", seed).put("aliases", aliases), 0L);
    }

    static boolean validId(String id) {
        return CatalogRouting.validId(id);
    }

    static String listingUrl(String id) {
        return CatalogRouting.listingUrl(id);
    }

    static boolean validRoom(String room) {
        return CatalogRouting.validRoom(room);
    }

    static String discussion(JSONObject x) {
        if (x == null) return null;
        String id = x.optString("id");
        if (x.optString("namespace").equals("id") && x.optString("launch").startsWith("/try/player/?app=")) {
            if (id.equals("forums") || id.equals("phpbb")) return "forum";
            if (id.equals("irc")) return "chat";
            return validRoom(id) ? id : null;
        }
        return validId(id) && validRoom("app-" + id) ? "app-" + id : null;
    }

    /** A bundled module adds an explicit offline choice without replacing
     * the hosted destination, even when connectivity appears unavailable. */
    static final class LaunchOptions {
        final String primaryUrl, primaryLabel, offlineId, hint;

        LaunchOptions(JSONObject item, String room, boolean installed) {
            String id = item.optString("id"), path = item.optString("launch");
            primaryUrl = destination(item, room);
            boolean review = primaryUrl.equals(listingUrl(id));
            // Keep rooms hosted and never execute publisher code from the network.
            boolean local = CatalogRouting.isOfflineEligible(installed, id, item.optString("kind"),
                    item.optInt("shards", 1), path, room, review);
            offlineId = local ? id : null;
            primaryLabel = review ? "View in store" : room != null ? "Join room" : local ? "Live" : "Launch";
            hint = review ? "Review this release in the store before opening it."
                    : local ? "Live syncs automatically with Cloudflare. Offline caches saves on this device until you reconnect."
                    : "Opens inside Launchpad. Requires a connection.";
        }

        boolean hasOfflineOption() {
            return offlineId != null;
        }

        boolean requiresStoreReview() {
            return "View in store".equals(primaryLabel);
        }

        boolean isRoomLaunch() {
            return "Join room".equals(primaryLabel);
        }
    }

    private static final java.util.Set<String> LEGACY_GAMES = new java.util.HashSet<>(java.util.Arrays.asList(
            ("ant-colony-sim artillery-wind asteroids atc-sequencing aurora-reach backgammon "
                    + "basalt-borough battleship bellhop-peak binairo brass-darts bricks bridge bridge-builder "
                    + "bulls-and-cows burrow-bell cairn cave-copter checkers chess chip8 cistern-keep citadel-race "
                    + "cloud-cobbler codenames comet-rally compass-flip connect-four coral-casino crank-castle craps "
                    + "crest-tricks cribbage crown-crossing cube-drills delta-works dockyard-dash domino-docks "
                    + "domino-topple drift-salvage driftline eight-queens elevator-dispatch emberhold epidemic-grid "
                    + "euchre-table falling-sand-lab farkle faultline fifteen-puzzle fillomino fish-tank-sim "
                    + "fleet-five freecell futoshiki galley-rush garden gilded-draw gin-rummy glass-orchard "
                    + "glimmer-otter go gravity-slalom hanabi harbor-auction hearts holdem honey-run ice-crown "
                    + "kakuro knight-tour lantern-boxes lantern-karts lantern-lanes lantern-logic liars-dice "
                    + "light-trails loomdeep mancala marble-roll mastermind masyu maze-race mexican-train "
                    + "minesweeper mini-crossword moon-wheel morris-mill night-ferryman nonogram-picross "
                    + "oh-hell orbit-arcade orbit-sweep orchard-eights pacifism paddle-ball pair-paths pairs-parlor "
                    + "paper-comet particle-playground patience pebble-sow peg-solitaire pentomino-tiling "
                    + "pig-picnic pinball-table pinochle pinwheel-pier pipe-puzzle poker-dice prism-quay "
                    + "pyramid-sun quarry-four rain-diver reef-rush reversi rhythm-lanes ribbon-rush "
                    + "river-crossing rummy-500 rune-caverns set-daily shikaku shogi shutter-nine signal-loom "
                    + "skat sky-courier slitherlink slipstream-sleds sokoban space-invaders spades "
                    + "spider-solitaire summit-bluff summit-dice switchback tents-and-trees territory "
                    + "tic-tac-toe tidal-abbey tide-lines tide-merge tower-defense-grid traffic-flow-sim "
                    + "traffic-jam trio-drop tunnel-digger twelve-bridges twin-banco twinstick-arena "
                    + "vault-dice vector-tank velvet-twenty-one volt-vault wildfire-spread window-tax "
                    + "word-search yacht").split(" ")));

    private static final java.util.Set<String> ARCADE_GENRES = new java.util.HashSet<>(java.util.Arrays.asList(
            "arcade", "action", "beat-em-up", "bullet-heaven", "maze", "platformer",
            "precision-platformer", "shooter"));
    private static final java.util.Set<String> PUZZLE_GENRES = new java.util.HashSet<>(java.util.Arrays.asList(
            "puzzle", "logic", "word", "stealth-puzzle", "deduction", "falling-sand", "match-3"));
    private static final java.util.Set<String> STRATEGY_GENRES = new java.util.HashSet<>(java.util.Arrays.asList(
            "strategy", "tactics", "board", "card", "deckbuilder", "dice", "economy", "incremental"));

    static final String[] FILTERS = {
            "All", "Featured", "Installed", "Games", "Arcade", "Puzzle",
            "Strategy", "Racing", "Utilities", "Platforms", "Community"
    };

    enum SortMode {
        FEATURED("Featured"),
        ALPHA("A–Z"),
        RECENT("Recent");

        final String label;
        SortMode(String label) { this.label = label; }

        static SortMode fromName(String name) {
            if (name == null) return FEATURED;
            for (SortMode mode : values()) {
                if (mode.name().equals(name) || mode.label.equals(name)) return mode;
            }
            return FEATURED;
        }
    }

    private static final java.util.Set<String> FIXTURES =
            java.util.Collections.unmodifiableSet(new java.util.HashSet<>(
                    java.util.Arrays.asList("burrow", "colony", "cells", "orbit")));

    static String category(JSONObject x) {
        return x == null ? "" : x.optString("category", "").trim().toLowerCase(Locale.ROOT);
    }

    static String primaryGenre(JSONObject x) {
        return x == null ? "" : x.optString("primaryGenre", "").trim().toLowerCase(Locale.ROOT);
    }

    static String qualityTier(JSONObject x) {
        return x == null ? "" : x.optString("qualityTier", "").trim().toLowerCase(Locale.ROOT);
    }

    static boolean hasProgression(JSONObject x) {
        return x != null && x.optBoolean("hasProgression", false);
    }

    static boolean hasReplayOverlay(JSONObject x) {
        return x != null && x.optBoolean("hasReplayOverlay", false);
    }

    static String cabinetIcon(JSONObject x) {
        return x == null ? "" : x.optString("cabinetIcon", "").trim();
    }

    private static boolean hasAnyGenre(JSONObject x, java.util.Set<String> wanted) {
        if (x == null) return false;
        String primary = primaryGenre(x);
        if (!primary.isEmpty() && wanted.contains(primary)) return true;
        JSONArray genres = x.optJSONArray("genres");
        if (genres != null) {
            for (int i = 0; i < genres.length(); i++) {
                String g = genres.optString(i, "").trim().toLowerCase(Locale.ROOT);
                if (wanted.contains(g)) return true;
            }
        }
        return false;
    }

    static boolean isGame(JSONObject x) {
        if (x == null || x.optBoolean("hidden")) return false;
        String id = x.optString("id");
        if (FIXTURES.contains(id) || !"id".equals(x.optString("namespace"))) return false;
        if (CatalogRouting.isCourse(id)) return true;
        String cat = category(x);
        // Derive from authoritative catalog category first; fall back to path/legacy set only for old cached JSON.
        if (!cat.isEmpty()) return "game".equals(cat);
        String path = x.optString("launch");
        if (path.startsWith("/try/reach/") || path.startsWith("/try/realms/")) {
            return true;
        }
        return LEGACY_GAMES.contains(id);
    }

    static boolean isUtility(JSONObject x) {
        if (x == null || x.optBoolean("hidden")) return false;
        String cat = category(x);
        if (!cat.isEmpty()) return "utility".equals(cat) || "tool".equals(cat);
        return "app".equals(x.optString("kind")) && !isGame(x) && !x.optBoolean("service");
    }

    /** Human-readable category label for directory rows and details views. */
    static String typeLabel(JSONObject x) {
        if (x == null) return "App";
        if ("platform".equals(x.optString("kind"))) return "Platform";
        if (isGame(x)) {
            String genre = primaryGenre(x);
            if ("arcade".equals(genre) || "beat-em-up".equals(genre) || "bullet-heaven".equals(genre)
                    || "precision-platformer".equals(genre)) return "Arcade";
            if ("puzzle".equals(genre) || "logic".equals(genre) || "stealth-puzzle".equals(genre)
                    || "word".equals(genre) || "deduction".equals(genre)) return "Puzzle";
            if ("board".equals(genre)) return "Board";
            if ("card".equals(genre) || "deckbuilder".equals(genre)) return "Card";
            if ("dice".equals(genre)) return "Dice";
            if ("roguelike".equals(genre)) return "Roguelike";
            if ("tactics".equals(genre) || "strategy".equals(genre)) return "Strategy";
            return "Game";
        }
        String cat = category(x);
        if ("utility".equals(cat)) return "Utility";
        if ("tool".equals(cat)) return "Tool";
        if ("simulation".equals(cat)) return "Sim";
        if ("social".equals(cat)) return "Social";
        return "App";
    }

    /** Publisher uploads and multi-shard releases must be reviewed in the store. */
    static String destination(JSONObject x, String room) {
        if (x == null) return null;
        return CatalogRouting.resolveDestination(
                x.optString("id"),
                x.optString("namespace"),
                x.optInt("shards", 1),
                x.optString("launch"),
                room);
    }

    static String values(JSONObject row, String key) {
        if (row == null || key == null) return "";
        JSONArray a = row.optJSONArray(key);
        StringBuilder b = new StringBuilder();
        if (a != null) for (int i = 0; i < a.length(); i++) {
            if (i > 0) b.append(" · ");
            b.append(a.optString(i));
        }
        return b.toString();
    }

    private static final java.util.List<String> PICKS = java.util.Arrays.asList(
            "super", "windward", "summit-circuit", "driftline", "asteroids", "cloud-cobbler",
            "sky-courier", "pacifism", "flight", "powder-gates", "skyline-roll", "dockyard-dash",
            "chess", "checkers", "comet-rally", "space-invaders", "aurora-reach", "sprite-studio",
            "irc", "forums", "vault", "phpbb", "obsidian");

    static int priority(JSONObject item) {
        if (!item.optBoolean("hidden") && "id".equals(item.optString("namespace"))
                && item.optBoolean("playable", true) && !item.optBoolean("degraded")
                && item.optString("launch").startsWith("/try/")) {
            int index = PICKS.indexOf(item.optString("id"));
            if (index >= 0) return index;
            if ("featured".equals(qualityTier(item))) return PICKS.size();
        }
        return item.optBoolean("featured") ? PICKS.size() : PICKS.size() + 1;
    }

    static boolean featured(JSONObject item) {
        return priority(item) <= PICKS.size();
    }

    static java.util.Comparator<JSONObject> comparator(SortMode mode, Map<String, Long> recentPlayed) {
        SortMode active = mode == null ? SortMode.FEATURED : mode;
        java.util.Comparator<JSONObject> byFeatured = java.util.Comparator
                .comparingInt(Catalog::priority)
                .thenComparing(x -> x.optString("title"), String.CASE_INSENSITIVE_ORDER);
        if (active == SortMode.ALPHA) {
            return java.util.Comparator
                    .comparing((JSONObject x) -> x.optString("title"), String.CASE_INSENSITIVE_ORDER)
                    .thenComparing(x -> x.optString("id"));
        }
        if (active == SortMode.RECENT) {
            Map<String, Long> times = recentPlayed == null ? java.util.Collections.emptyMap() : recentPlayed;
            return (a, b) -> {
                Long rawA = times.get(a.optString("id"));
                Long rawB = times.get(b.optString("id"));
                long ta = rawA != null ? rawA : 0L;
                long tb = rawB != null ? rawB : 0L;
                int cmp = Long.compare(tb, ta);
                return cmp != 0 ? cmp : byFeatured.compare(a, b);
            };
        }
        return byFeatured;
    }

    private static final int MAX_RECENT = 100;
    private static final String RECENT_PREFS = "recent.v1";
    private static final String RECENT_KEY = "played";
    private static final java.util.Set<String> RACING_TAGS = new java.util.HashSet<>(
            java.util.Arrays.asList("racing", "sailing"));

    private static boolean hasAnyTag(JSONObject x, java.util.Set<String> wanted) {
        if (x == null) return false;
        JSONArray tags = x.optJSONArray("tags");
        if (tags == null) return false;
        for (int i = 0; i < tags.length(); i++) {
            String t = tags.optString(i, "").trim().toLowerCase(Locale.ROOT);
            if (wanted.contains(t)) return true;
        }
        return false;
    }

    static Map<String, Long> parseRecentJson(String raw) {
        Map<String, Long> result = new HashMap<>();
        if (raw == null || raw.isEmpty()) return result;
        try {
            JSONObject obj = new JSONObject(raw);
            java.util.List<Map.Entry<String, Long>> valid = new java.util.ArrayList<>();
            java.util.Iterator<String> keys = obj.keys();
            while (keys.hasNext()) {
                String id = keys.next();
                if (!validId(id)) continue;
                Object value = obj.opt(id);
                if (!(value instanceof Integer || value instanceof Long
                        || value instanceof Short || value instanceof Byte)) {
                    continue;
                }
                long ts = ((Number) value).longValue();
                if (ts > 0L) valid.add(new java.util.AbstractMap.SimpleImmutableEntry<>(id, ts));
            }
            if (valid.size() > MAX_RECENT) {
                valid.sort((a, b) -> Long.compare(b.getValue(), a.getValue()));
            }
            int count = Math.min(valid.size(), MAX_RECENT);
            for (int i = 0; i < count; i++) {
                Map.Entry<String, Long> entry = valid.get(i);
                result.put(entry.getKey(), entry.getValue());
            }
        } catch (JSONException ignored) {}
        return result;
    }

    static String encodeRecentJson(Map<String, Long> map) {
        JSONObject obj = new JSONObject();
        if (map == null || map.isEmpty()) return obj.toString();
        java.util.List<Map.Entry<String, Long>> entries = new java.util.ArrayList<>();
        for (Map.Entry<String, Long> entry : map.entrySet()) {
            String key = entry.getKey();
            Long value = entry.getValue();
            if (validId(key) && value != null && value > 0L) {
                entries.add(entry);
            }
        }
        entries.sort((a, b) -> Long.compare(b.getValue(), a.getValue()));
        int count = Math.min(entries.size(), MAX_RECENT);
        for (int i = 0; i < count; i++) {
            Map.Entry<String, Long> entry = entries.get(i);
            try {
                obj.put(entry.getKey(), entry.getValue());
            } catch (JSONException ignored) {}
        }
        return obj.toString();
    }

    static Map<String, Long> loadRecentPlays(Context context) {
        if (context == null) return new HashMap<>();
        String raw = context.getSharedPreferences(RECENT_PREFS, Context.MODE_PRIVATE).getString(RECENT_KEY, null);
        return parseRecentJson(raw);
    }

    static void recordRecentPlay(Context context, String id) {
        if (context == null || !validId(id)) return;
        Map<String, Long> map = loadRecentPlays(context);
        map.put(id, System.currentTimeMillis());
        context.getSharedPreferences(RECENT_PREFS, Context.MODE_PRIVATE).edit()
                .putString(RECENT_KEY, encodeRecentJson(map)).apply();
    }

    static boolean matches(JSONObject x, String query, String filter) {
        return matches(x, query, filter, null);
    }

    static boolean matches(JSONObject x, String query, String filter, java.util.Set<String> installedIds) {
        if (x == null) return false;
        String activeFilter = filter == null ? "All" : filter;
        if ("Featured".equals(activeFilter) && !featured(x)) return false;
        if (("Installed".equals(activeFilter) || "Offline".equals(activeFilter))
                && (installedIds == null || !installedIds.contains(x.optString("id")))) return false;
        if ("Games".equals(activeFilter) && !isGame(x)) return false;
        if ("Arcade".equals(activeFilter) && (!isGame(x) || !hasAnyGenre(x, ARCADE_GENRES))) return false;
        if ("Puzzle".equals(activeFilter) && (!isGame(x) || !hasAnyGenre(x, PUZZLE_GENRES))) return false;
        if ("Strategy".equals(activeFilter) && (!isGame(x) || !hasAnyGenre(x, STRATEGY_GENRES))) return false;
        if ("Racing".equals(activeFilter) && (!isGame(x) || !(CatalogRouting.isCourse(x.optString("id"))
                || hasAnyTag(x, RACING_TAGS)))) return false;
        if ("Utilities".equals(activeFilter) && !isUtility(x)) return false;
        if ("Platforms".equals(activeFilter) && !"platform".equals(x.optString("kind"))) return false;
        if ("Apps".equals(activeFilter) && !"app".equals(x.optString("kind"))) return false;
        if ("Community".equals(activeFilter) && "id".equals(x.optString("namespace"))) return false;
        String trimmed = query == null ? "" : query.trim();
        if (trimmed.isEmpty()) return true;
        String index = (x.optString("title") + " " + x.optString("name") + " " + x.optString("namespace")
                + " " + x.optString("description") + " " + x.optString("id") + " " + x.optString("audience")
                + " " + category(x) + " " + primaryGenre(x) + " " + qualityTier(x)
                + " " + values(x, "platforms") + " " + platformLabels(x) + " " + values(x, "required") + " " + values(x, "optional")
                + " " + values(x, "tags") + " " + values(x, "genres") + " " + values(x, "mechanics"))
                .toLowerCase(Locale.ROOT);
        for (String word : trimmed.toLowerCase(Locale.ROOT).split("\\s+")) {
            if (!index.contains(word)) return false;
        }
        return true;
    }

    /** Saved catalog view state: search text, tab filter and list scroll.
     * Pure, so the save/restore round trip is testable without a Bundle. */
    static final class ViewState {
        final String query, filter;
        final int position, offset;

        ViewState(String query, String filter, int position, int offset) {
            this.query = query == null ? "" : query;
            this.filter = filter == null || filter.isEmpty() ? "All" : filter;
            this.position = Math.max(0, position);
            this.offset = Math.min(0, offset);
        }

        /** First-visible index to restore, clamped to the visible list;
         * -1 when there is nothing to scroll to (empty catalog). */
        int restorePosition(int visibleCount) {
            return visibleCount <= 0 ? -1 : Math.min(position, visibleCount - 1);
        }

        boolean hasActiveQuery() {
            return !query.trim().isEmpty();
        }

        boolean hasActiveFilter() {
            return !"All".equals(filter);
        }

        boolean isDefault() {
            return !hasActiveQuery() && !hasActiveFilter() && position == 0 && offset == 0;
        }

        @Override public boolean equals(Object other) {
            if (this == other) return true;
            if (!(other instanceof ViewState)) return false;
            ViewState that = (ViewState) other;
            return position == that.position && offset == that.offset
                    && query.equals(that.query) && filter.equals(that.filter);
        }

        @Override public int hashCode() {
            return Objects.hash(query, filter, position, offset);
        }

        @Override public String toString() {
            return "ViewState{query=" + query + ", filter=" + filter
                    + ", position=" + position + ", offset=" + offset + "}";
        }
    }

    static final class Target {
        final String id;
        final String room;

        Target(String id, String room) {
            this.id = id;
            this.room = room;
        }

        boolean hasRoom() {
            return room != null && !room.isEmpty();
        }

        String url() {
            return listingUrl(id) + (room == null ? "" : "&room=" + room);
        }

        @Override public boolean equals(Object other) {
            if (this == other) return true;
            if (!(other instanceof Target)) return false;
            Target that = (Target) other;
            return Objects.equals(id, that.id) && Objects.equals(room, that.room);
        }

        @Override public int hashCode() {
            return Objects.hash(id, room);
        }

        @Override public String toString() {
            return "Target{id=" + id + ", room=" + room + "}";
        }
    }

    static URI publicLink(String text) {
        if (text == null || text.length() > 4096) return null;
        URI uri;
        try {
            uri = URI.create(text.trim());
        } catch (IllegalArgumentException invalid) {
            return null;
        }
        if (!"https".equals(uri.getScheme()) || !ORIGIN.equals("https://" + uri.getRawAuthority())
                || uri.getRawFragment() != null) return null;
        return uri;
    }

    static Map<String, String> parameters(URI uri) throws IOException {
        if (uri == null) return null;
        Map<String, String> q = new HashMap<>();
        if (uri.getRawQuery() == null) return q;
        for (String item : uri.getRawQuery().split("&", -1)) {
            String[] pair = item.split("=", 2);
            if (pair.length != 2 || pair[1].isEmpty()) return null;
            String value = URLDecoder.decode(pair[1], "UTF-8");
            if (q.put(pair[0], Normalizer.normalize(value, Normalizer.Form.NFC)) != null) return null;
        }
        return q;
    }

    // Recognize shared canonical links and existing NFC publisher / alias links.
    // Resolve against the local inventory. Shared text never starts a browser or a player.
    static Target shared(JSONObject catalog, String text) {
        if (catalog == null) return null;
        try {
            URI uri = publicLink(text);
            if (uri == null || uri.getRawQuery() == null) return null;
            boolean player = "/try/player/".equals(uri.getRawPath());
            if (!player && !"/try/store/".equals(uri.getRawPath())) return null;
            Map<String, String> q = parameters(uri);
            if (q == null) return null;
            String room = q.remove("room");
            String id = q.remove(player ? "app" : "id");
            String alias = player ? null : q.remove("alias");
            String namespace = player ? null : q.remove("namespace");
            String name = player ? null : q.remove("name");
            if (!q.isEmpty() || (namespace == null) != (name == null)
                    || (id == null ? 0 : 1) + (alias == null ? 0 : 1) + (name == null ? 0 : 1) != 1) return null;
            if (alias != null) id = catalog.getJSONObject("aliases").getString(alias);
            JSONArray rows = catalog.getJSONArray("listings");
            for (int i = 0; i < rows.length(); i++) {
                JSONObject x = rows.getJSONObject(i);
                if (x.getString("id").equals(id) || (name != null && namespace.equals(x.optString("namespace"))
                        && name.equals(x.optString("name")))) {
                    id = x.getString("id");
                    if (room != null && (!validRoom(room) || !CatalogRouting.supportsRoom(id))) return null;
                    return new Target(id, room);
                }
            }
        } catch (IllegalArgumentException | IOException | JSONException invalid) {
            return null;
        }
        return null;
    }
}
