package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotEquals;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM regression suite for {@link CatalogIcons} covering SVG asset path
 * normalization, traversal/control-char rejection, app/genre fallback chains,
 * Unicode monogram generation, and deterministic badge tinting.
 */
public final class CatalogIcons0046zTest {

    @Test
    public void normalizeAssetPathAcceptsValidAppAndGenreSvgs() {
        assertEquals("try/store/cabinet-icons/chess.svg",
                CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/chess.svg"));
        assertEquals("try/store/cabinet-icons/tide_lines-01.svg",
                CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/tide_lines-01.svg"));
        assertEquals("try/store/cabinet-icons/genres/puzzle.svg",
                CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/genres/puzzle.svg"));
    }

    @Test
    public void normalizeAssetPathRejectsTraversalWhitespaceAndNonSvg() {
        assertNull(CatalogIcons.normalizeAssetPath(null));
        assertNull(CatalogIcons.normalizeAssetPath(""));
        assertNull(CatalogIcons.normalizeAssetPath("try/store/cabinet-icons/chess.svg"));
        assertNull(CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/../secret.svg"));
        assertNull(CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/chess.png"));
        assertNull(CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/chess.svg?v=1"));
        assertNull(CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/chess.svg#frag"));
        assertNull(CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/sub\\chess.svg"));
        assertNull(CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons//chess.svg"));
        assertNull(CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/chess .svg"));
        assertNull(CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/chess\n.svg"));
        assertNull(CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/Uppercase.svg"));
        assertNull(CatalogIcons.normalizeAssetPath("/try/store/cabinet-icons/genres/sub/a.svg"));
    }

    @Test
    public void appIconPathPrefersCabinetIconAndFallsBackToLowercaseId() throws Exception {
        assertNull(CatalogIcons.appIconPath(null));

        JSONObject explicit = new JSONObject()
                .put("id", "chess")
                .put("cabinetIcon", "/try/store/cabinet-icons/custom-chess.svg");
        assertEquals("try/store/cabinet-icons/custom-chess.svg", CatalogIcons.appIconPath(explicit));

        JSONObject invalidExplicitFallsBack = new JSONObject()
                .put("id", "Tide-Lines")
                .put("cabinetIcon", "https://evil.example/a.svg");
        assertEquals("try/store/cabinet-icons/tide-lines.svg",
                CatalogIcons.appIconPath(invalidExplicitFallsBack));

        JSONObject badBoth = new JSONObject()
                .put("id", "../bad")
                .put("cabinetIcon", "/other/x.svg");
        assertNull(CatalogIcons.appIconPath(badBoth));
    }

    @Test
    public void genreIconPathFallsBackToDefaultWhenMissingOrInvalid() throws Exception {
        assertEquals(CatalogIcons.DEFAULT_ICON, CatalogIcons.genreIconPath(null));
        assertEquals(CatalogIcons.DEFAULT_ICON, CatalogIcons.genreIconPath(new JSONObject()));

        JSONObject withCategory = new JSONObject().put("category", "board");
        String path = CatalogIcons.genreIconPath(withCategory);
        assertTrue(path.startsWith(CatalogIcons.ASSET_PREFIX + "genres/"));
        assertTrue(path.endsWith(".svg"));
    }

    @Test
    public void monogramExtractsUpToTwoUppercaseCodePoints() throws Exception {
        assertEquals("?", CatalogIcons.monogram(null));
        assertEquals("?", CatalogIcons.monogram(new JSONObject()));
        assertEquals("TL", CatalogIcons.monogram(new JSONObject().put("title", "Tide Lines")));
        assertEquals("CH", CatalogIcons.monogram(new JSONObject().put("title", "chess-hero-pro")));
        assertEquals("S", CatalogIcons.monogram(new JSONObject().put("title", "study")));
        assertEquals("NB", CatalogIcons.monogram(new JSONObject().put("id", "note_book")));
        assertEquals("!", CatalogIcons.monogram(new JSONObject().put("title", "!!!")));
    }

    @Test
    public void badgeColorIsDeterministicAndOpaque() throws Exception {
        int nullTint = CatalogIcons.badgeColor(null);
        assertEquals(0xff000000, nullTint & 0xff000000);

        JSONObject item = new JSONObject().put("id", "chess").put("category", "board");
        int first = CatalogIcons.badgeColor(item);
        int second = CatalogIcons.badgeColor(item);
        assertEquals(first, second);
        assertEquals(0xff000000, first & 0xff000000);
        assertNotEquals(0, first);
    }
}
