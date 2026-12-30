package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotEquals;
import static org.junit.Assert.assertNull;

public final class CatalogIcons0752zTest {

    @Test
    public void normalizeAssetPathAcceptsSafeAppAndGenreSvgs() {
        assertEquals(
                CatalogIcons.ASSET_PREFIX + "chess.svg",
                CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "chess.svg"));
        assertEquals(
                CatalogIcons.ASSET_PREFIX + "genres/arcade.svg",
                CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "genres/arcade.svg"));
    }

    @Test
    public void normalizeAssetPathRejectsTraversalWhitespaceAndNonSvg() {
        assertNull(CatalogIcons.normalizeAssetPath(null));
        assertNull(CatalogIcons.normalizeAssetPath(""));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "../secret.svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "a\\b.svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "chess.svg?v=1"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "chess.svg#top"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "genres//arcade.svg"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "chess.png"));
        assertNull(CatalogIcons.normalizeAssetPath(CatalogIcons.URL_PREFIX + "chess .svg"));
        assertNull(CatalogIcons.normalizeAssetPath("https://example.com/try/store/cabinet-icons/chess.svg"));
    }

    @Test
    public void appIconPathPrefersValidCabinetIconAndFallsBackToId() throws Exception {
        assertNull(CatalogIcons.appIconPath(null));

        JSONObject explicit = new JSONObject()
                .put("id", "chess")
                .put("cabinetIcon", CatalogIcons.URL_PREFIX + "custom-chess.svg");
        assertEquals(CatalogIcons.ASSET_PREFIX + "custom-chess.svg", CatalogIcons.appIconPath(explicit));

        JSONObject invalidExplicit = new JSONObject()
                .put("id", "chess")
                .put("cabinetIcon", CatalogIcons.URL_PREFIX + "../bad.svg");
        assertEquals(CatalogIcons.ASSET_PREFIX + "chess.svg", CatalogIcons.appIconPath(invalidExplicit));
    }

    @Test
    public void genreIconPathFallsBackToDefaultIconOnNullOrUnknown() {
        assertEquals(CatalogIcons.DEFAULT_ICON, CatalogIcons.genreIconPath(null));
        assertEquals(CatalogIcons.DEFAULT_ICON, CatalogIcons.genreIconPath(new JSONObject()));
    }

    @Test
    public void monogramHandlesMultiWordHyphenatedIdAndEmptyInputs() throws Exception {
        assertEquals("?", CatalogIcons.monogram(null));
        assertEquals("?", CatalogIcons.monogram(new JSONObject()));
        assertEquals("SA", CatalogIcons.monogram(new JSONObject().put("title", "Super Arcade")));
        assertEquals("TD", CatalogIcons.monogram(new JSONObject().put("title", "tower-defense-grid")));
        assertEquals("CH", CatalogIcons.monogram(new JSONObject().put("id", "chess-hub")));
        assertEquals("!", CatalogIcons.monogram(new JSONObject().put("title", "!!!")));
    }

    @Test
    public void badgeColorIsDeterministicForSameMetadata() throws Exception {
        JSONObject a = new JSONObject().put("id", "chess").put("title", "Chess");
        JSONObject b = new JSONObject().put("id", "chess").put("title", "Chess");
        assertEquals(CatalogIcons.badgeColor(a), CatalogIcons.badgeColor(b));
        assertNotEquals(0, CatalogIcons.badgeColor(null));
    }
}
