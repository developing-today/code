package today.developing.id.launchpad;

import org.junit.Test;
import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;

import static org.junit.Assert.*;

public class OfflineAssetsTest {
    private static final Set<String> IDS = new HashSet<>(Arrays.asList("chess", "bill-split", "x"));
    private static final String ROOT = OfflineAssets.ROOT;

    @Test public void everyBundledIdResolvesOnlyAsItsPageOrOwnBinary() {
        // Oracle: the same player document, and exactly one module per packaged app.
        for (String id : IDS) {
            String page = ROOT + "?app=" + id;
            assertEquals("try/player/index.html", OfflineAssets.resolve(page, true, IDS));
            assertEquals("try/player/index.html", OfflineAssets.resolve(page + "&seed=1208", true, IDS));
            assertEquals(page + "&offline=1", OfflineAssets.page(id));
            assertEquals("try/player/index.html", OfflineAssets.resolve(OfflineAssets.page(id), true, IDS));
            assertEquals("try/player/index.html", OfflineAssets.resolve(OfflineAssets.page(id) + "&seed=1", true, IDS));
            assertNull(OfflineAssets.resolve(page, false, IDS));
            String binary = "apps/" + id + "-web.wasm";
            assertEquals("try/player/" + binary, OfflineAssets.resolve(ROOT + binary, false, IDS));
            assertNull(OfflineAssets.resolve(ROOT + binary, true, IDS));
        }
        for (String asset : Arrays.asList("player.css", "styles.css", "player.mjs", "catalog.json",
                "boards.css", "vault.css", "checklist.css", "graph-explorer.css", "club/pair.css", "club/garden.css",
                "runtime.mjs", "club/openings.mjs", "club/gallery.mjs")) {
            assertEquals("try/player/" + asset, OfflineAssets.resolve(ROOT + asset, false, IDS));
            assertNull(OfflineAssets.resolve(ROOT + asset, true, IDS));
        }
        assertEquals("try/player/touch/view.mjs", OfflineAssets.resolve(ROOT + "touch/view.mjs", false, IDS));
        assertNull(OfflineAssets.resolve(ROOT + "touch/view.mjs", true, IDS));
        assertNull(OfflineAssets.resolve(ROOT + "touch/../view.mjs", false, IDS));
        String target = "https://appassets.androidplatform.net/try/community/target.mjs";
        assertEquals("try/community/target.mjs", OfflineAssets.resolve(target, false, IDS));
        assertNull(OfflineAssets.resolve(target, true, IDS));
        String layoutPrefs = "https://appassets.androidplatform.net/try/src/ui-layout-prefs.mjs";
        assertEquals("try/src/ui-layout-prefs.mjs", OfflineAssets.resolve(layoutPrefs, false, IDS));
        assertNull(OfflineAssets.resolve(layoutPrefs, true, IDS));
        assertNull(OfflineAssets.resolve(layoutPrefs + "?v=1", false, IDS));
        assertNull(OfflineAssets.resolve("https://appassets.androidplatform.net/try/src/other.mjs", false, IDS));
        assertEquals("application/wasm", OfflineAssets.mime("apps/chess-web.wasm"));
        assertEquals("text/javascript", OfflineAssets.mime("club/openings.mjs"));
        assertEquals("text/javascript", OfflineAssets.mime("try/src/ui-layout-prefs.mjs"));
        assertEquals("text/css", OfflineAssets.mime("try/player/graph-explorer.css"));
    }

    @Test public void onlyThePinnedPeerImportResolvesAsABundledScript() {
        // Oracle: the exact cache pin from pair.mjs resolves only as a local subresource.
        String versioned = ROOT + "club/peers.mjs?v=public1";
        assertEquals("try/player/club/peers.mjs", OfflineAssets.resolve(versioned, false, IDS));
        assertNull(OfflineAssets.resolve(versioned, true, IDS));
        for (String url : Arrays.asList(versioned + "&extra=1", versioned + "#x",
                ROOT + "club/peers.mjs?v=public2", ROOT + "club/gallery.mjs?v=public1",
                ROOT + "club/%70eers.mjs?v=public1", "https://example.org/try/player/club/peers.mjs?v=public1")) {
            assertNull(OfflineAssets.resolve(url, false, IDS));
        }
    }

    @Test public void unrelatedDocumentsAndUnknownAppsStayOutsideThePlayer() {
        // Oracle: no other origin, app, extra parameter or document is an APK route.
        for (String url : Arrays.asList("https://example.org/try/player/?app=chess",
                ROOT + "?app=unknown", ROOT + "apps/unknown-web.wasm", ROOT + "?app=chess&room=general",
                ROOT + "?app=chess&app=x", ROOT + "index.html", ROOT + "club/", ROOT + "archive.download",
                ROOT + "?app=chess&offline=0", ROOT + "?app=chess&offline=1&offline=1",
                ROOT + "club/private.css", ROOT + "../community/target.mjs",
                "https://appassets.androidplatform.net/try/community/target.mjs?extra",
                "https://appassets.androidplatform.net/try/community/other.mjs",
                ROOT + "../store/store.mjs", ROOT + "?app=chess&seed=foo", ROOT + "apps/%78-web.wasm")) {
            assertNull(OfflineAssets.resolve(url, true, IDS));
            assertNull(OfflineAssets.resolve(url, false, IDS));
        }
    }

    @Test public void nullInputsFailClosedWithoutThrowing() {
        assertNull(OfflineAssets.pageId(null, IDS));
        assertNull(OfflineAssets.pageId(ROOT + "?app=chess", null));
        assertNull(OfflineAssets.resolve(null, true, IDS));
        assertNull(OfflineAssets.resolve(null, false, IDS));
        assertNull(OfflineAssets.resolve(ROOT + "?app=chess", true, null));
        assertNull(OfflineAssets.resolve(ROOT + "apps/chess-web.wasm", false, null));
        assertEquals("try/player/player.css", OfflineAssets.resolve(ROOT + "player.css", false, null));
        assertEquals("application/octet-stream", OfflineAssets.mime(null));
    }

    @Test public void mimeFailsClosedForUnknownExtensionsAndValidatesIds() {
        assertEquals("text/html", OfflineAssets.mime("try/player/index.html"));
        assertEquals("text/css", OfflineAssets.mime("try/player/player.css"));
        assertEquals("application/json", OfflineAssets.mime("try/player/catalog.json"));
        assertEquals("application/octet-stream", OfflineAssets.mime("try/player/unknown.txt"));
        assertEquals("application/octet-stream", OfflineAssets.mime("try/player/icon.svg"));
        assertEquals("application/octet-stream", OfflineAssets.mime(""));

        assertTrue(OfflineAssets.isValidId("chess"));
        assertTrue(OfflineAssets.isValidId("bill-split"));
        assertTrue(OfflineAssets.isValidId("a".repeat(80)));
        assertFalse(OfflineAssets.isValidId(null));
        assertFalse(OfflineAssets.isValidId(""));
        assertFalse(OfflineAssets.isValidId("-leading-dash"));
        assertFalse(OfflineAssets.isValidId("Upper"));
        assertFalse(OfflineAssets.isValidId("chess&room=1"));
        assertFalse(OfflineAssets.isValidId("../chess"));
        assertFalse(OfflineAssets.isValidId("a".repeat(81)));
    }

    @Test public void localOriginHelperMatchesOnlyAppAssetsOrigin() {
        assertTrue(OfflineAssets.isLocalOrigin(OfflineAssets.page("chess")));
        assertTrue(OfflineAssets.isLocalOrigin("https://appassets.androidplatform.net/try/community/target.mjs"));
        assertFalse(OfflineAssets.isLocalOrigin("https://example.org/try/player/"));
        assertFalse(OfflineAssets.isLocalOrigin(""));
        assertFalse(OfflineAssets.isLocalOrigin(null));
    }
}
