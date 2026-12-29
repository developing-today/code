package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotEquals;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import java.net.URI;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;

public final class Catalog0847zTest {

    private static JSONObject makeListing(String id, String title, String namespace, String kind, String launch)
            throws JSONException {
        JSONObject item = new JSONObject();
        item.put("id", id);
        item.put("title", title);
        item.put("name", title);
        item.put("namespace", namespace);
        item.put("kind", kind);
        item.put("launch", launch);
        return item;
    }

    @Test
    public void publicSnapshotNormalizesCoreIdTitlesAndSkipsHidden() throws Exception {
        JSONArray listings = new JSONArray();
        listings.put(makeListing("irc", "IRC", "id", "web", "/try/irc/"));
        listings.put(makeListing("phpbb", "phpBB", "id", "web", "/try/phpbb/"));
        listings.put(makeListing("obsidian", "Obsidian", "id", "web", "/try/obsidian/"));

        JSONObject payload = new JSONObject();
        payload.put("listings", listings);

        JSONObject snap = Catalog.publicSnapshot(payload, 1735116720000L);
        assertEquals(1735116720000L, snap.getLong("updated"));
        JSONArray out = snap.getJSONArray("listings");
        assertEquals(3, out.length());
        assertEquals("Chat", out.getJSONObject(0).getString("title"));
        assertEquals("Forums", out.getJSONObject(1).getString("title"));
        assertEquals("Vault", out.getJSONObject(2).getString("title"));

        // A hidden entry fails the whole snapshot closed: the public
        // catalog must never carry delisted listings.
        JSONObject hidden = makeListing("secret-app", "Secret", "id", "web", "/try/secret/");
        hidden.put("hidden", true);
        listings.put(hidden);
        try {
            Catalog.publicSnapshot(payload, 1735116720000L);
            fail("Expected JSONException for a hidden listing");
        } catch (JSONException expected) {
            assertTrue(expected.getMessage().length() > 0);
        }
    }

    @Test(expected = JSONException.class)
    public void publicSnapshotRejectsDuplicateIds() throws Exception {
        JSONArray listings = new JSONArray();
        listings.put(makeListing("snake", "Snake", "arcade", "game", "/try/player/?app=snake"));
        listings.put(makeListing("snake", "Snake 2", "arcade", "game", "/try/player/?app=snake"));
        JSONObject payload = new JSONObject();
        payload.put("listings", listings);
        Catalog.publicSnapshot(payload, 100L);
    }

    @Test(expected = JSONException.class)
    public void publicSnapshotRejectsEmptyListings() throws Exception {
        JSONObject payload = new JSONObject();
        payload.put("listings", new JSONArray());
        Catalog.publicSnapshot(payload, 100L);
    }

    @Test
    public void bundledSeedBuildsSnapshotWithZeroTimestamp() throws Exception {
        JSONArray seed = new JSONArray();
        JSONObject row = new JSONObject();
        row.put("id", "chess");
        row.put("title", "Chess");
        row.put("namespace", "arcade");
        seed.put(row);

        JSONObject bundled = Catalog.bundled(seed);
        assertEquals(0L, bundled.getLong("updated"));
        JSONArray out = bundled.getJSONArray("listings");
        assertEquals(1, out.length());
        assertEquals("chess", out.getJSONObject(0).getString("id"));
    }

    @Test
    public void discussionMapsSpecialAndRegularListings() throws Exception {
        assertEquals("forum", Catalog.discussion(makeListing("phpbb", "Forums", "id", "web", "/try/player/?app=phpbb")));
        assertEquals("chat", Catalog.discussion(makeListing("irc", "Chat", "id", "web", "/try/player/?app=irc")));
        assertEquals("app-chess", Catalog.discussion(makeListing("chess", "Chess", "arcade", "game", "/try/player/?app=chess")));
    }

    @Test
    public void sortModeFromNameFallsBackToFeatured() {
        assertEquals(Catalog.SortMode.FEATURED, Catalog.SortMode.fromName(null));
        assertEquals(Catalog.SortMode.FEATURED, Catalog.SortMode.fromName(""));
        assertEquals(Catalog.SortMode.FEATURED, Catalog.SortMode.fromName("unknown"));
        assertEquals(Catalog.SortMode.ALPHA, Catalog.SortMode.fromName("ALPHA"));
        assertEquals(Catalog.SortMode.RECENT, Catalog.SortMode.fromName("RECENT"));
    }

    @Test
    public void comparatorOrdersRecentAndAlphaDeterministically() throws Exception {
        JSONObject alpha = makeListing("alpha", "Alpha", "arcade", "game", "/try/player/?app=alpha");
        JSONObject zeta = makeListing("zeta", "Zeta", "arcade", "game", "/try/player/?app=zeta");
        Map<String, Long> recent = new HashMap<>();
        recent.put("alpha", 1000L);
        recent.put("zeta", 2000L);

        List<JSONObject> byRecent = Arrays.asList(alpha, zeta);
        Collections.sort(byRecent, Catalog.comparator(Catalog.SortMode.RECENT, recent));
        assertEquals("zeta", byRecent.get(0).getString("id"));

        List<JSONObject> byAlpha = Arrays.asList(zeta, alpha);
        Collections.sort(byAlpha, Catalog.comparator(Catalog.SortMode.ALPHA, recent));
        assertEquals("alpha", byAlpha.get(0).getString("id"));
    }

    @Test
    public void recentJsonRoundTripsAndIgnoresMalformedEntries() {
        assertTrue(Catalog.parseRecentJson(null).isEmpty());
        assertTrue(Catalog.parseRecentJson("not-json").isEmpty());

        Map<String, Long> input = new HashMap<>();
        input.put("chess", 1700000001000L);
        input.put("tetris", 1700000002000L);
        String encoded = Catalog.encodeRecentJson(input);
        Map<String, Long> decoded = Catalog.parseRecentJson(encoded);

        assertEquals(2, decoded.size());
        assertEquals(Long.valueOf(1700000001000L), decoded.get("chess"));
        assertEquals(Long.valueOf(1700000002000L), decoded.get("tetris"));
    }

    @Test
    public void matchesSupportsQueryAndInstalledFilter() throws Exception {
        JSONObject item = makeListing("chess", "Chess Arena", "arcade", "game", "/try/player/?app=chess");
        Set<String> installed = new HashSet<>(Collections.singletonList("chess"));

        assertTrue(Catalog.matches(item, "chess", "All", installed));
        assertTrue(Catalog.matches(item, "arena", "Installed", installed));
        assertFalse(Catalog.matches(item, "arena", "Installed", Collections.emptySet()));
        assertFalse(Catalog.matches(item, "nonexistent", "All", installed));
    }

    @Test
    public void viewStateEqualityAndRestorePositionClamp() {
        Catalog.ViewState def = new Catalog.ViewState("", "All", 0, 0);
        assertTrue(def.isDefault());
        assertFalse(def.hasActiveQuery());
        assertFalse(def.hasActiveFilter());
        assertEquals(-1, def.restorePosition(0));

        Catalog.ViewState active = new Catalog.ViewState("chess", "Games", 10, 4);
        assertFalse(active.isDefault());
        assertTrue(active.hasActiveQuery());
        assertTrue(active.hasActiveFilter());
        assertEquals(2, active.restorePosition(3));
        assertEquals(active, new Catalog.ViewState("chess", "Games", 10, 4));
        assertEquals(active.hashCode(), new Catalog.ViewState("chess", "Games", 10, 4).hashCode());
        assertNotEquals(def, active);
    }

    @Test
    public void targetPublicLinkAndSharedResolution() throws Exception {
        Catalog.Target bare = new Catalog.Target("chess", null);
        assertFalse(bare.hasRoom());
        assertNotNull(bare.url());

        Catalog.Target withRoom = new Catalog.Target("chess", "lobby-1");
        assertTrue(withRoom.hasRoom());
        assertTrue(withRoom.url().contains("room=lobby-1"));
        assertEquals(withRoom, new Catalog.Target("chess", "lobby-1"));
        assertNotEquals(bare, withRoom);

        URI uri = Catalog.publicLink(Catalog.ORIGIN + "/try/player/?app=chess&room=lobby-1");
        assertNotNull(uri);
        Map<String, String> params = Catalog.parameters(uri);
        assertEquals("chess", params.get("app"));
        assertEquals("lobby-1", params.get("room"));
        assertNull(Catalog.publicLink("https://evil.example.com/try/player/?app=chess"));

        JSONArray listings = new JSONArray();
        listings.put(makeListing("chess", "Chess", "arcade", "game", "/try/player/?app=chess"));
        listings.put(makeListing("phpbb", "Forums", "id", "web", "/try/player/?app=phpbb"));
        JSONObject catalog = new JSONObject();
        catalog.put("listings", listings);
        Catalog.Target resolved = Catalog.shared(catalog, Catalog.ORIGIN + "/try/player/?app=phpbb&room=lobby-1");
        assertNotNull(resolved);
        assertEquals("phpbb", resolved.id);
        assertEquals("lobby-1", resolved.room);
        // Rooms attach only to the discussion listings (irc/phpbb); a room
        // on any other listing fails closed, as CatalogTest pins.
        assertNull(Catalog.shared(catalog, Catalog.ORIGIN + "/try/player/?app=chess&room=lobby-1"));
    }
}
