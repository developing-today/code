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

    private static String productTitle(String id) {
        switch (id) {
            case "irc": return "Chat";
            case "phpbb": return "Forums";
            case "obsidian": return "Vault";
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
            if (id.equals("phpbb")) return "forum";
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

    private static final java.util.Set<String> GAMES = new java.util.HashSet<>(java.util.Arrays.asList(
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

    private static final java.util.Set<String> FIXTURES =
            java.util.Collections.unmodifiableSet(new java.util.HashSet<>(
                    java.util.Arrays.asList("burrow", "colony", "cells", "orbit")));

    static boolean isGame(JSONObject x) {
        if (x == null || x.optBoolean("hidden")) return false;
        String id = x.optString("id");
        if (FIXTURES.contains(id) || !"id".equals(x.optString("namespace"))) return false;
        String path = x.optString("launch");
        return "game".equals(x.optString("category")) || CatalogRouting.isCourse(id) || GAMES.contains(id) || path.startsWith("/try/reach/") || path.startsWith("/try/realms/");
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
            "irc", "phpbb", "obsidian");

    static int priority(JSONObject item) {
        if (!item.optBoolean("hidden") && "id".equals(item.optString("namespace"))
                && item.optBoolean("playable", true) && !item.optBoolean("degraded")
                && item.optString("launch").startsWith("/try/")) {
            int index = PICKS.indexOf(item.optString("id"));
            if (index >= 0) return index;
            if ("featured".equals(item.optString("qualityTier"))) return PICKS.size();
        }
        return item.optBoolean("featured") ? PICKS.size() : PICKS.size() + 1;
    }

    static boolean featured(JSONObject item) {
        return priority(item) <= PICKS.size();
    }

    static boolean matches(JSONObject x, String query, String filter) {
        if (x == null) return false;
        String activeFilter = filter == null ? "All" : filter;
        if ("Featured".equals(activeFilter) && !featured(x)) return false;
        if ("Racing".equals(activeFilter) && (!isGame(x) || !(CatalogRouting.isCourse(x.optString("id"))
                || values(x, "tags").contains("racing") || values(x, "tags").contains("sailing")))) return false;
        if ("Games".equals(activeFilter) && !isGame(x)) return false;
        if ("Platforms".equals(activeFilter) && !"platform".equals(x.optString("kind"))) return false;
        if ("Apps".equals(activeFilter) && !"app".equals(x.optString("kind"))) return false;
        if ("Community".equals(activeFilter) && "id".equals(x.optString("namespace"))) return false;
        String trimmed = query == null ? "" : query.trim();
        if (trimmed.isEmpty()) return true;
        String index = (x.optString("title") + " " + x.optString("name") + " " + x.optString("namespace")
                + " " + x.optString("description") + " " + x.optString("id") + " " + x.optString("audience")
                + " " + values(x, "platforms") + " " + values(x, "required") + " " + values(x, "optional")
                + " " + values(x, "tags") + " " + values(x, "genres"))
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
                    if (room != null && (!validRoom(room) || !(id.equals("irc") || id.equals("phpbb")))) return null;
                    return new Target(id, room);
                }
            }
        } catch (IllegalArgumentException | IOException | JSONException invalid) {
            return null;
        }
        return null;
    }
}
