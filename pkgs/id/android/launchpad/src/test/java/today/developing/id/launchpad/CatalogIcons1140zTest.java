package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

public final class CatalogIcons1140zTest {

    private static final Set<Integer> EXPECTED_TINTS = new HashSet<>(Arrays.asList(
            0xff2563eb, 0xff0d9488, 0xff7c3aed, 0xffd97706,
            0xffdb2777, 0xff059669, 0xff4f46e5, 0xffdc2626
    ));

    @Test
    public void normalizeAssetPathEnforcesSafeSvgLengthAndCharacterRules() {
        String maxStem = "a" + "b".repeat(79);
        assertEquals(80, maxStem.length());
        assertEquals(
                CatalogIcons.ASSET_PREFIX + maxStem + ".svg",
                CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + maxStem + ".svg"));
        assertEquals(
                CatalogIcons.ASSET_PREFIX + "genres/" + maxStem + ".svg",
                CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "genres/" + maxStem + ".svg"));

        String overStem = "a" + "b".repeat(80);
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + overStem + ".svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "-leading-dash.svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "_leading_under.svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "UpperCase.svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "nested/dir/app.svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "ctrl\u001f.svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "del\u007f.svg"));
    }

    @Test
    public void appIconPathNormalizesUpperCaseIdFallbackAndRejectsUnsafeId() throws Exception {
        JSONObject mixedCase = new JSONObject().put("id", "  Retro_Chess-2  ");
        assertEquals(CatalogIcons.ASSET_PREFIX + "retro_chess-2.svg", CatalogIcons.appIconPath(mixedCase));

        JSONObject badId = new JSONObject().put("id", "../escape");
        assertNull(CatalogIcons.appIconPath(badId));
    }

    @Test
    public void genreIconPathPrefersPrimaryGenreThenCategoryThenDefault() throws Exception {
        JSONObject both = new JSONObject()
                .put("primaryGenre", "  Puzzle ")
                .put("category", "arcade");
        assertEquals(CatalogIcons.ASSET_PREFIX + "genres/puzzle.svg", CatalogIcons.genreIconPath(both));

        JSONObject badGenreValidCategory = new JSONObject()
                .put("primaryGenre", "../bad")
                .put("category", "  Tools ");
        assertEquals(CatalogIcons.ASSET_PREFIX + "genres/tools.svg", CatalogIcons.genreIconPath(badGenreValidCategory));

        JSONObject bothInvalid = new JSONObject()
                .put("primaryGenre", "has space")
                .put("category", "also/bad");
        assertEquals(CatalogIcons.DEFAULT_ICON, CatalogIcons.genreIconPath(bothInvalid));
    }

    @Test
    public void monogramHandlesPunctuationOnlyUnicodeAndMultiTokenTitles() throws Exception {
        JSONObject multi = new JSONObject().put("title", "super-roc_arcade builder");
        assertEquals("SR", CatalogIcons.monogram(multi));

        JSONObject idFallback = new JSONObject().put("title", "   ").put("id", "2048-plus");
        assertEquals("2P", CatalogIcons.monogram(idFallback));

        JSONObject punctuationOnly = new JSONObject().put("title", "***");
        assertEquals("*", CatalogIcons.monogram(punctuationOnly));

        JSONObject accented = new JSONObject().put("title", "éclair café");
        assertEquals("ÉC", CatalogIcons.monogram(accented));
    }

    @Test
    public void badgeColorIsDeterministicAndAlwaysWithinPalette() throws Exception {
        assertEquals(0xff2563eb, CatalogIcons.badgeColor(null));

        JSONObject a = new JSONObject().put("primaryGenre", "arcade").put("id", "game-1");
        JSONObject b = new JSONObject().put("primaryGenre", "arcade").put("id", "game-2");
        int tintA = CatalogIcons.badgeColor(a);
        assertEquals(tintA, CatalogIcons.badgeColor(b));
        assertTrue(EXPECTED_TINTS.contains(tintA));

        JSONObject categoryOnly = new JSONObject().put("category", "utility");
        assertTrue(EXPECTED_TINTS.contains(CatalogIcons.badgeColor(categoryOnly)));

        JSONObject idOnly = new JSONObject().put("id", "solo-tool");
        assertTrue(EXPECTED_TINTS.contains(CatalogIcons.badgeColor(idOnly)));
    }
}
