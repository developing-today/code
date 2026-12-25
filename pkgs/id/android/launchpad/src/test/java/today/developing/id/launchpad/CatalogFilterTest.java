package today.developing.id.launchpad;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

import static org.junit.Assert.*;

/**
 * Pure-JVM tests for category-first game classification against real packaged.json,
 * richer discovery filters, sort modes, recent-play persistence, icon path safety,
 * and PlayerActivity live fallback URL construction.
 */
public final class CatalogFilterTest {
    private static JSONArray loadPackaged() throws Exception {
        String assetsProp = System.getProperty("launchpad.assets");
        List<Path> candidates = new ArrayList<>();
        if (assetsProp != null && !assetsProp.isEmpty()) {
            candidates.add(Paths.get(assetsProp, "packaged.json"));
        }
        candidates.add(Paths.get("../../id-explorer/src/packaged.json"));
        candidates.add(Paths.get("pkgs/id-explorer/src/packaged.json"));
        for (Path p : candidates) {
            if (Files.isRegularFile(p)) {
                String text = new String(Files.readAllBytes(p), StandardCharsets.UTF_8);
                return new JSONArray(text);
            }
        }
        throw new AssertionError("packaged.json not found in " + candidates);
    }

    private static JSONObject listing(String id) throws Exception {
        return new JSONObject()
                .put("id", id)
                .put("name", id)
                .put("title", id)
                .put("namespace", "id")
                .put("kind", "app")
                .put("version", "0.1.0")
                .put("launch", "/try/player/?app=" + id);
    }

    @Test public void packagedGamesAndNewClassicsClassifyAccurately() throws Exception {
        JSONArray seed = loadPackaged();
        assertTrue("Expected real catalog with 300+ apps", seed.length() >= 300);

        Set<String> fixtures = new HashSet<>(Arrays.asList("burrow", "colony", "cells", "orbit"));
        Map<String, JSONObject> byId = new HashMap<>();
        int gameCount = 0;
        for (int i = 0; i < seed.length(); i++) {
            JSONObject item = seed.getJSONObject(i);
            item.put("namespace", "id").put("kind", "app")
                    .put("launch", item.optBoolean("service")
                            ? "/try/services/" + item.getString("id") + "/"
                            : "/try/player/?app=" + item.getString("id"));
            byId.put(item.getString("id"), item);
            String id = item.getString("id");
            assertNotNull("Icon path must normalize for " + id,
                    CatalogIcons.normalizeAssetPath(Catalog.cabinetIcon(item)));
            if (fixtures.contains(id)) {
                assertFalse("Fixture must stay excluded from isGame: " + id, Catalog.isGame(item));
            } else if ("game".equals(item.optString("category"))) {
                gameCount++;
                assertTrue("Expected isGame=true for " + id, Catalog.isGame(item));
                assertTrue("Expected Games filter match for " + id, Catalog.matches(item, "", "Games"));
            }
        }
        assertTrue("Expected 215+ packaged games (excluding fixtures), got " + gameCount, gameCount >= 215);

        String[] previouslyMissedClassics = {
                "berzerk-rooms", "bomber-arena", "cart-runner", "centipede-trail",
                "chomper-maze", "defender-scroll", "gauntlet-crawl", "hex-tactics",
                "horde-survival", "joust-flap", "lunar-lander", "missile-command",
                "rogue-fov-dungeon", "snake-arena", "sonar-hunt", "space-invaders",
                "street-brawler", "stunt-bike-trials", "tempest-tunnel", "tetromino-well",
                "vaultbreak"
        };
        for (String id : previouslyMissedClassics) {
            JSONObject item = byId.get(id);
            assertNotNull("Missing classic game in packaged.json: " + id, item);
            assertTrue("Classic must classify as game: " + id, Catalog.isGame(item));
            assertNotEquals("Classic must not be labeled plain App: " + id, "App", Catalog.typeLabel(item));
        }

        // Authoritative category="simulation" / "utility" overrides the legacy GAMES fallback set.
        for (String nonGame : new String[]{"ant-colony-sim", "bridge-builder", "codenames", "falling-sand-lab"}) {
            JSONObject item = byId.get(nonGame);
            assertNotNull(nonGame, item);
            assertFalse("Non-game category should override legacy set for " + nonGame, Catalog.isGame(item));
        }
    }

    @Test public void legacyFallbackStillWorksWhenCategoryIsAbsent() throws Exception {
        assertTrue(Catalog.isGame(listing("asteroids")));
        assertTrue(Catalog.isGame(listing("chess")));
        assertFalse(Catalog.isGame(listing("burrow")));
    }

    @Test public void richerFiltersAndMetadataAccessorsMatchExpectedCategories() throws Exception {
        List<String> filterList = Arrays.asList(Catalog.FILTERS);
        for (String expected : new String[]{
                "All", "Featured", "Installed", "Games", "Arcade", "Puzzle",
                "Strategy", "Racing", "Utilities", "Platforms", "Community"
        }) {
            assertTrue("Missing filter tab: " + expected, filterList.contains(expected));
        }

        JSONObject arcade = listing("chomper-maze")
                .put("category", "game")
                .put("primaryGenre", "arcade")
                .put("genres", new JSONArray().put("arcade").put("maze"))
                .put("qualityTier", "featured")
                .put("hasProgression", true)
                .put("hasReplayOverlay", true)
                .put("cabinetIcon", "/try/store/cabinet-icons/chomper-maze.svg");
        JSONObject puzzle = listing("sudoku")
                .put("category", "game")
                .put("primaryGenre", "puzzle");
        JSONObject strategy = listing("hex-tactics")
                .put("category", "game")
                .put("primaryGenre", "tactics");
        JSONObject utility = listing("text-counter")
                .put("category", "utility");

        Set<String> installed = new HashSet<>(Collections.singletonList("chomper-maze"));
        assertTrue(Catalog.matches(arcade, "", "Arcade", installed));
        assertTrue(Catalog.matches(arcade, "", "Installed", installed));
        assertTrue(Catalog.matches(arcade, "", "Offline", installed));
        assertFalse(Catalog.matches(arcade, "", "Installed", null));
        assertFalse(Catalog.matches(puzzle, "", "Installed", installed));
        assertTrue(Catalog.matches(puzzle, "", "Puzzle", installed));
        assertFalse(Catalog.matches(puzzle, "", "Arcade", installed));
        assertTrue(Catalog.matches(strategy, "", "Strategy", installed));
        assertTrue(Catalog.matches(utility, "", "Utilities", installed));
        assertFalse(Catalog.matches(arcade, "", "Utilities", installed));

        assertEquals("arcade", Catalog.primaryGenre(arcade));
        assertEquals("featured", Catalog.qualityTier(arcade));
        assertTrue(Catalog.hasProgression(arcade));
        assertTrue(Catalog.hasReplayOverlay(arcade));
        assertEquals("Arcade", Catalog.typeLabel(arcade));
        assertEquals("Puzzle", Catalog.typeLabel(puzzle));
        assertEquals("Strategy", Catalog.typeLabel(strategy));
        assertEquals("Utility", Catalog.typeLabel(utility));
        assertTrue(Catalog.matches(arcade, "featured arcade", "All", installed));
    }

    @Test public void sortModesAndRecentPlayEncodingRoundTripSafely() throws Exception {
        JSONObject a = listing("alpha").put("title", "Alpha").put("featured", false);
        JSONObject z = listing("zeta").put("title", "Zeta").put("featured", true);
        JSONObject m = listing("mid").put("title", "Mid").put("featured", false);
        List<JSONObject> items = new ArrayList<>(Arrays.asList(m, a, z));

        items.sort(Catalog.comparator(Catalog.SortMode.FEATURED, null));
        assertEquals("zeta", items.get(0).getString("id"));

        items.sort(Catalog.comparator(Catalog.SortMode.ALPHA, null));
        assertEquals("alpha", items.get(0).getString("id"));
        assertEquals("mid", items.get(1).getString("id"));
        assertEquals("zeta", items.get(2).getString("id"));

        Map<String, Long> recent = new HashMap<>();
        recent.put("mid", 5000L);
        recent.put("alpha", 9000L);
        items.sort(Catalog.comparator(Catalog.SortMode.RECENT, recent));
        assertEquals("alpha", items.get(0).getString("id"));
        assertEquals("mid", items.get(1).getString("id"));
        assertEquals("zeta", items.get(2).getString("id"));

        String encoded = Catalog.encodeRecentJson(recent);
        Map<String, Long> decoded = Catalog.parseRecentJson(encoded);
        assertEquals(Long.valueOf(9000L), decoded.get("alpha"));
        assertEquals(Long.valueOf(5000L), decoded.get("mid"));
        assertTrue(Catalog.parseRecentJson("not json").isEmpty());
        assertEquals(Catalog.SortMode.FEATURED, Catalog.SortMode.fromName("unknown"));
        assertEquals(Catalog.SortMode.RECENT, Catalog.SortMode.fromName("Recent"));

        // Cap at 100 entries keeping newest.
        Map<String, Long> huge = new HashMap<>();
        for (int i = 0; i < 150; i++) huge.put("app-" + i, (long) (i + 1));
        Map<String, Long> capped = Catalog.parseRecentJson(Catalog.encodeRecentJson(huge));
        assertEquals(100, capped.size());
        assertTrue(capped.containsKey("app-149"));
        assertFalse(capped.containsKey("app-0"));
    }

    @Test public void catalogIconsValidatePathsAndComputeFallbacks() throws Exception {
        assertEquals("try/store/cabinet-icons/asteroids.svg",
                CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/asteroids.svg"));
        assertEquals("try/store/cabinet-icons/genres/arcade.svg",
                CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/genres/arcade.svg"));

        String[] bad = {
                null, "", "asteroids.svg",
                "/try/store/cabinet-icons/../secret.svg",
                "/try/store/cabinet-icons/sub/a.svg",
                "/try/store/cabinet-icons/a.svg?x=1",
                "/try/store/cabinet-icons/a.svg#frag",
                "/try/store/cabinet-icons/a.png",
                "/try/store/cabinet-icons/a\\b.svg",
                "https://evil.example/try/store/cabinet-icons/a.svg"
        };
        for (String value : bad) {
            assertNull("Should reject unsafe icon path: " + value, CatalogIcons.normalizeAssetPath(value));
        }

        JSONObject item = listing("star-swarm").put("title", "Star Swarm")
                .put("primaryGenre", "arcade").put("category", "game");
        assertEquals("try/store/cabinet-icons/star-swarm.svg", CatalogIcons.appIconPath(item));
        assertEquals("try/store/cabinet-icons/genres/arcade.svg", CatalogIcons.genreIconPath(item));
        assertEquals("SS", CatalogIcons.monogram(item));
        assertEquals(CatalogIcons.badgeColor(item), CatalogIcons.badgeColor(item));
        assertEquals("?", CatalogIcons.monogram(null));
        assertEquals(CatalogIcons.DEFAULT_ICON, CatalogIcons.genreIconPath(null));
    }

    @Test public void playerActivityLiveFallbackBuildsSafeHostedUrl() {
        assertEquals(Catalog.ORIGIN + "/try/player/?app=asteroids",
                PlayerActivity.liveFallbackUrl("asteroids", null));
        assertEquals(Catalog.ORIGIN + "/try/player/?app=chess",
                PlayerActivity.liveFallbackUrl(null, "https://appassets.androidplatform.net/try/player/?app=chess&offline=1"));
        assertEquals(Catalog.ORIGIN + "/try/player/?app=sudoku",
                PlayerActivity.liveFallbackUrl(null, "sudoku"));
        assertNull(PlayerActivity.liveFallbackUrl(null, "../evil"));
        assertNull(PlayerActivity.liveFallbackUrl(null, "https://evil.example/?app=bad%20id"));
        assertNull(PlayerActivity.liveFallbackUrl(null, null));
    }
}
