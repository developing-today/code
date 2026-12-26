package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public class ViewerControlsVisibility2034zTest {
    @Test public void startsEdgeToEdgeByDefault() {
        assertTrue(ViewerControlsVisibility.START_FULL);
    }

    @Test public void nullInputsNeverTriggerNewPageTransition() {
        assertFalse(ViewerControlsVisibility.newPage(null, null));
        assertFalse(ViewerControlsVisibility.newPage(null, "https://developing.today/doc"));
        assertFalse(ViewerControlsVisibility.newPage("https://developing.today/doc", null));
    }

    @Test public void reloadsAndFragmentOnlyChangesStayOnSameDocument() {
        String base = "https://developing.today/try/doc/abc";
        assertFalse(ViewerControlsVisibility.newPage(base, base));
        assertFalse(ViewerControlsVisibility.newPage(base, base + "#section-1"));
        assertFalse(ViewerControlsVisibility.newPage(base + "#section-1", base));
        assertFalse(ViewerControlsVisibility.newPage(base + "#section-1", base + "#section-2"));
        assertFalse(ViewerControlsVisibility.newPage(base + "#a#b", base + "#c"));
        assertFalse(ViewerControlsVisibility.newPage("", "#anchor"));
    }

    @Test public void pathQueryHostAndSchemeChangesDetectNewPage() {
        assertTrue(ViewerControlsVisibility.newPage(
                "https://developing.today/try/doc/a",
                "https://developing.today/try/doc/b"));
        assertTrue(ViewerControlsVisibility.newPage(
                "https://developing.today/try/doc/a?v=1#top",
                "https://developing.today/try/doc/a?v=2#top"));
        assertTrue(ViewerControlsVisibility.newPage(
                "https://developing.today/try/doc/a",
                "https://other.example/try/doc/a"));
        assertTrue(ViewerControlsVisibility.newPage(
                "http://developing.today/try/doc/a",
                "https://developing.today/try/doc/a"));
        assertTrue(ViewerControlsVisibility.newPage("", "https://developing.today/"));
    }
}
