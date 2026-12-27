package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

public final class CatalogIcons1045zTest {

    private static final Set<Integer> GENRE_TINTS = new HashSet<>(Arrays.asList(
            0xff2563eb, 0xff0d9488, 0xff7c3aed, 0xffd97706,
            0xffdb2777, 0xff059669, 0xff4f46e5, 0xffdc2626
    ));

    private static String repeatChar(char c, int count) {
        StringBuilder sb = new StringBuilder(count);
        for (int i = 0; i < count; i++) {
            sb.append(c);
        }
        return sb.toString();
    }

    @Test
    public void constantsMatchAssetAndUrlLayout() {
        assertEquals("try/store/cabinet-icons/", CatalogIcons.ASSET_PREFIX);
        assertEquals("/try/store/cabinet-icons/", CatalogIcons.URL_PREFIX);
        assertEquals("try/store/cabinet-icons/genres/default.svg", CatalogIcons.DEFAULT_ICON);
    }

    @Test
    public void normalizeAssetPathAcceptsValidAppAndGenrePathsAtBoundaryLengths() {
        String maxStem = "a" + repeatChar('9', 79);
        assertEquals(80, maxStem.length());
        assertEquals(
                CatalogIcons.ASSET_PREFIX + "0.svg",
                CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "0.svg"));
        assertEquals(
                CatalogIcons.ASSET_PREFIX + maxStem + ".svg",
                CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + maxStem + ".svg"));
        assertEquals(
                CatalogIcons.ASSET_PREFIX + "genres/" + maxStem + ".svg",
                CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "genres/" + maxStem + ".svg"));
        assertEquals(
                CatalogIcons.ASSET_PREFIX + "genres/arcade_01-beta.svg",
                CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "genres/arcade_01-beta.svg"));
    }

    @Test
    public void normalizeAssetPathRejectsUnsafeInputsTraversalAndOversizedStems() {
        String tooLong = "a" + repeatChar('b', 80);
        assertNull(CatalogIcons.normalizeAssetPath(null));
        assertNull(CatalogIcons.normalizeAssetPath(""));
        assertNull(CatalogIcons.normalizeAssetPath("try/store/cabinet-icons/app.svg"));
        assertNull(CatalogIcons.normalizeAssetPath("https://example.com/try/store/cabinet-icons/app.svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + tooLong + ".svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "genres/" + tooLong + ".svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "../secret.svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "genres/../secret.svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "genres/sub/app.svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "app.svg?v=1"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "app.svg#frag"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "app\\bad.svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "/app.svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "app.png"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "App.svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "-app.svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "_app.svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "app .svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "app\t.svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "app\u007f.svg"));
    }

    @Test
    public void appIconPathPrefersValidCabinetIconAndFallsBackToNormalizedId() throws Exception {
        assertNull(CatalogIcons.appIconPath(null));

        JSONObject explicit = new JSONObject()
                .put("id", "ignored-id")
                .put("cabinetIcon", CatalogIcons.URL_PREFIX + "custom_app-1.svg");
        assertEquals(
                CatalogIcons.ASSET_PREFIX + "custom_app-1.svg",
                CatalogIcons.appIconPath(explicit));

        JSONObject invalidExplicit = new JSONObject()
                .put("id", "  Super_Arcade-9  ")
                .put("cabinetIcon", CatalogIcons.URL_PREFIX + "../evil.svg");
        assertEquals(
                CatalogIcons.ASSET_PREFIX + "super_arcade-9.svg",
                CatalogIcons.appIconPath(invalidExplicit));

        JSONObject bothInvalid = new JSONObject()
                .put("id", "-bad-id")
                .put("cabinetIcon", "https://example.com/icon.svg");
        assertNull(CatalogIcons.appIconPath(bothInvalid));
    }

    @Test
    public void genreIconPathFallsBackFromPrimaryGenreToCategoryToDefault() throws Exception {
        assertEquals(CatalogIcons.DEFAULT_ICON, CatalogIcons.genreIconPath(null));

        JSONObject withPrimaryGenre = new JSONObject()
                .put("primaryGenre", "puzzle")
                .put("category", "arcade");
        assertEquals(
                CatalogIcons.ASSET_PREFIX + "genres/puzzle.svg",
                CatalogIcons.genreIconPath(withPrimaryGenre));

        JSONObject badGenreGoodCategory = new JSONObject()
                .put("primaryGenre", "../bad")
                .put("category", "tools");
        assertEquals(
                CatalogIcons.ASSET_PREFIX + "genres/tools.svg",
                CatalogIcons.genreIconPath(badGenreGoodCategory));

        JSONObject neitherValid = new JSONObject()
                .put("primaryGenre", "../bad")
                .put("category", "bad/cat");
        assertEquals(CatalogIcons.DEFAULT_ICON, CatalogIcons.genreIconPath(neitherValid));
    }

    @Test
    public void monogramHandlesMultiWordDelimitersFallbacksAndSymbols() throws Exception {
        assertEquals("?", CatalogIcons.monogram(null));
        assertEquals("?", CatalogIcons.monogram(new JSONObject()));
        assertEquals("?", CatalogIcons.monogram(new JSONObject().put("title", "   ").put("id", "  ")));

        assertEquals("SA", CatalogIcons.monogram(new JSONObject().put("title", "Super Arcade Deluxe")));
        assertEquals("RG", CatalogIcons.monogram(new JSONObject().put("title", "retro-golf_99")));
        assertEquals("P", CatalogIcons.monogram(new JSONObject().put("title", "  pong  ")));
        assertEquals("AB", CatalogIcons.monogram(new JSONObject().put("title", "--- !!! alpha --- beta")));
        assertEquals("ID", CatalogIcons.monogram(new JSONObject().put("title", "   ").put("id", "id_demo")));
        assertEquals("#", CatalogIcons.monogram(new JSONObject().put("title", "###")));
    }

    @Test
    public void badgeColorIsDeterministicAndAlwaysInPalette() throws Exception {
        assertEquals(0xff2563eb, CatalogIcons.badgeColor(null));

        String[] probes = {
                "", "arcade", "puzzle", "strategy", "simulation",
                "very-long-genre-name-that-overflows-32bit-hash-sign-bit-1234567890"
        };
        for (String probe : probes) {
            JSONObject item = new JSONObject().put("primaryGenre", probe).put("id", "app-" + probe);
            int first = CatalogIcons.badgeColor(item);
            int second = CatalogIcons.badgeColor(item);
            assertEquals(first, second);
            assertTrue("Tint must belong to GENRE_TINTS for " + probe, GENRE_TINTS.contains(first));
        }
    }

    @Test
    public void bindAndBindPathGuardNullOrNonPositiveSizeWithoutInitializingAndroidRuntime() {
        CatalogIcons.bind(null, null, null, 0);
        CatalogIcons.bind(null, null, new JSONObject(), -16);
        CatalogIcons.bindPath(null, null, CatalogIcons.DEFAULT_ICON, "ID", 0xff2563eb, 0);
        CatalogIcons.bindPath(null, null, null, "?", 0xff2563eb, -1);
    }
}
