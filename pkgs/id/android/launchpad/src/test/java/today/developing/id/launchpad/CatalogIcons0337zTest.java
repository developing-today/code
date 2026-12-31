package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;

/**
 * Pure-JVM contract tests for {@link CatalogIcons} asset path normalization,
 * app icon fallback resolution, monogram generation, and deterministic badge tinting.
 */
public final class CatalogIcons0337zTest {

    @Test
    public void normalizeAssetPathAcceptsSafeSvgAndRejectsTraversalOrControlChars() {
        assertEquals(
                "try/store/cabinet-icons/tetris.svg",
                CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/tetris.svg"));
        assertEquals(
                "try/store/cabinet-icons/genres/puzzle.svg",
                CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/genres/puzzle.svg"));

        assertNull(CatalogIcons.normalizeAssetPath(null));
        assertNull(CatalogIcons.normalizeAssetPath(""));
        assertNull(CatalogIcons.normalizeAssetPath("https://example.com/icon.svg"));
        assertNull(CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/../secret.svg"));
        assertNull(CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/foo\\bar.svg"));
        assertNull(CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/a.svg?v=1"));
        assertNull(CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/a.svg#frag"));
        assertNull(CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/a.png"));
        assertNull(CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/UPPER.svg"));
        assertNull(CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/space name.svg"));
    }

    @Test
    public void appIconPathPrefersExplicitCabinetIconThenFallsBackToId() throws Exception {
        assertNull(CatalogIcons.appIconPath(null));

        JSONObject explicit = new JSONObject()
                .put("id", "fallback-app")
                .put("cabinetIcon", "/try/store/cabinet-icons/custom_icon.svg");
        assertEquals("try/store/cabinet-icons/custom_icon.svg", CatalogIcons.appIconPath(explicit));

        JSONObject fromId = new JSONObject()
                .put("id", "  Arcade-One  ")
                .put("cabinetIcon", "invalid://bad");
        assertEquals("try/store/cabinet-icons/arcade-one.svg", CatalogIcons.appIconPath(fromId));

        JSONObject badBoth = new JSONObject()
                .put("id", "../escape")
                .put("cabinetIcon", "");
        assertNull(CatalogIcons.appIconPath(badBoth));
    }

    @Test
    public void monogramAndBadgeColorHandleMultiWordNullAndDeterministicHashing() throws Exception {
        assertEquals("?", CatalogIcons.monogram(null));
        assertEquals("?", CatalogIcons.monogram(new JSONObject()));
        assertEquals("SA", CatalogIcons.monogram(new JSONObject().put("title", "Super Arcade")));
        assertEquals("S", CatalogIcons.monogram(new JSONObject().put("title", "Super")));
        assertEquals("RL", CatalogIcons.monogram(new JSONObject().put("title", "rogue-lite")));
        assertEquals("C", CatalogIcons.monogram(new JSONObject().put("title", "Chess")));
        assertEquals("IC", CatalogIcons.monogram(new JSONObject().put("id", "id_core")));

        assertEquals(0xff2563eb, CatalogIcons.badgeColor(null));
        JSONObject itemA = new JSONObject().put("id", "tetris");
        JSONObject itemB = new JSONObject().put("id", "tetris");
        assertEquals(CatalogIcons.badgeColor(itemA), CatalogIcons.badgeColor(itemB));
    }
}
