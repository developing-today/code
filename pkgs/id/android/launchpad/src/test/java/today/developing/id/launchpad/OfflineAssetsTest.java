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
                "boards.css", "vault.css", "checklist.css", "club/pair.css", "club/garden.css",
                "runtime.mjs", "club/openings.mjs", "club/gallery.mjs")) {
            assertEquals("try/player/" + asset, OfflineAssets.resolve(ROOT + asset, false, IDS));
            assertNull(OfflineAssets.resolve(ROOT + asset, true, IDS));
        }
        String target = "https://appassets.androidplatform.net/try/community/target.mjs";
        assertEquals("try/community/target.mjs", OfflineAssets.resolve(target, false, IDS));
        assertNull(OfflineAssets.resolve(target, true, IDS));
        assertEquals("application/wasm", OfflineAssets.mime("apps/chess-web.wasm"));
        assertEquals("text/javascript", OfflineAssets.mime("club/openings.mjs"));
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

    @Test public void pageAndModuleBuildersFailClosedOnInvalidInputs() {
        assertNull(OfflineAssets.page(null));
        assertNull(OfflineAssets.page(""));
        assertNull(OfflineAssets.page("chess&room=1"));
        assertNull(OfflineAssets.page("../chess"));

        assertEquals(ROOT + "?app=chess&offline=1&seed=42", OfflineAssets.page("chess", "42"));
        assertEquals("try/player/index.html", OfflineAssets.resolve(OfflineAssets.page("chess", "42"), true, IDS));
        assertNull(OfflineAssets.page("chess", null));
        assertNull(OfflineAssets.page("chess", ""));
        assertNull(OfflineAssets.page("chess", "abc"));
        assertNull(OfflineAssets.page("chess", "12345678901234567"));
        assertNull(OfflineAssets.page("Upper", "42"));

        assertEquals(ROOT + "apps/chess-web.wasm", OfflineAssets.moduleUrl("chess"));
        assertEquals("try/player/apps/chess-web.wasm", OfflineAssets.resolve(OfflineAssets.moduleUrl("chess"), false, IDS));
        assertNull(OfflineAssets.moduleUrl(null));
        assertNull(OfflineAssets.moduleUrl("../chess"));

        assertTrue(OfflineAssets.isCommunityAsset("https://appassets.androidplatform.net/try/community/audio.mjs"));
        assertFalse(OfflineAssets.isCommunityAsset("https://appassets.androidplatform.net/try/community/other.mjs"));
        assertFalse(OfflineAssets.isCommunityAsset(null));

        assertEquals("application/wasm", OfflineAssets.mime("try/player/apps/CHESS-WEB.WASM"));
        assertEquals("text/html", OfflineAssets.mime("try/player/INDEX.HTML"));
        assertEquals("text/javascript", OfflineAssets.mime("try/player/PLAYER.MJS"));
        assertEquals("text/css", OfflineAssets.mime("try/player/STYLES.CSS"));
        assertEquals("application/json", OfflineAssets.mime("try/player/CATALOG.JSON"));
    }
}
