package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public class ViewerControlsVisibility0054zTest {

    @Test
    public void startFullDefaultsToTrue() {
        assertTrue(ViewerControlsVisibility.START_FULL);
    }

    @Test
    public void newPageReturnsFalseWhenEitherUrlIsNull() {
        String url = "https://appassets.androidplatform.net/try/player/?app=notebook&offline=1";
        assertFalse(ViewerControlsVisibility.newPage(null, null));
        assertFalse(ViewerControlsVisibility.newPage(null, url));
        assertFalse(ViewerControlsVisibility.newPage(url, null));
    }

    @Test
    public void newPageIgnoresReloadsAndFragmentChanges() {
        String base = "https://appassets.androidplatform.net/try/player/?app=notebook&offline=1";
        assertFalse(ViewerControlsVisibility.newPage(base, base));
        assertFalse(ViewerControlsVisibility.newPage(base, base + "#cell-1"));
        assertFalse(ViewerControlsVisibility.newPage(base + "#cell-1", base + "#cell-2"));
        assertFalse(ViewerControlsVisibility.newPage(base + "#cell-2", base));
        assertFalse(ViewerControlsVisibility.newPage(base, base + "#"));
        assertFalse(ViewerControlsVisibility.newPage(base + "#a#b", base + "#c#d"));
    }

    @Test
    public void newPageDetectsQueryPathOriginAndEmptyTransitions() {
        String notebook = "https://appassets.androidplatform.net/try/player/?app=notebook&offline=1";
        String calc = "https://appassets.androidplatform.net/try/player/?app=calc&offline=1";
        assertTrue(ViewerControlsVisibility.newPage(notebook, calc));
        assertTrue(ViewerControlsVisibility.newPage(notebook + "#top", calc + "#top"));
        assertTrue(ViewerControlsVisibility.newPage(
                "https://appassets.androidplatform.net/try/player/a",
                "https://appassets.androidplatform.net/try/player/b"));
        assertTrue(ViewerControlsVisibility.newPage(
                "http://appassets.androidplatform.net/try/player/?app=notebook",
                "https://appassets.androidplatform.net/try/player/?app=notebook"));
        assertTrue(ViewerControlsVisibility.newPage("", notebook));
        assertTrue(ViewerControlsVisibility.newPage(notebook, ""));
    }
}
