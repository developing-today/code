package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.Set;

import static org.junit.Assert.*;

public class OfflineAssets0054zTest {
    private static final Set<String> CATALOG = Collections.unmodifiableSet(
            new HashSet<>(Arrays.asList("calc", "notebook", "garden-01")));

    @Test
    public void isValidIdEnforcesLengthAndCharacterSet() {
        assertTrue(OfflineAssets.isValidId("a"));
        assertTrue(OfflineAssets.isValidId("0"));
        assertTrue(OfflineAssets.isValidId("garden-01"));
        assertTrue(OfflineAssets.isValidId("a" + "b".repeat(79)));

        assertFalse(OfflineAssets.isValidId(null));
        assertFalse(OfflineAssets.isValidId(""));
        assertFalse(OfflineAssets.isValidId("-leading"));
        assertFalse(OfflineAssets.isValidId("Upper"));
        assertFalse(OfflineAssets.isValidId("has_underscore"));
        assertFalse(OfflineAssets.isValidId("a" + "b".repeat(80)));
    }

    @Test
    public void isLocalOriginChecksHttpsPrefixOnly() {
        assertTrue(OfflineAssets.isLocalOrigin(OfflineAssets.ROOT));
        assertTrue(OfflineAssets.isLocalOrigin("https://appassets.androidplatform.net/"));
        assertTrue(OfflineAssets.isLocalOrigin("https://appassets.androidplatform.net/try/community/audio.mjs"));

        assertFalse(OfflineAssets.isLocalOrigin(null));
        assertFalse(OfflineAssets.isLocalOrigin(""));
        assertFalse(OfflineAssets.isLocalOrigin("http://appassets.androidplatform.net/"));
        assertFalse(OfflineAssets.isLocalOrigin("https://example.com/try/player/"));
    }

    @Test
    public void pageAndModuleUrlBuildersValidateIdAndSeed() {
        assertEquals(OfflineAssets.ROOT + "?app=calc&offline=1", OfflineAssets.page("calc"));
        assertNull(OfflineAssets.page("../bad"));

        assertEquals(OfflineAssets.ROOT + "?app=calc&offline=1&seed=0", OfflineAssets.page("calc", "0"));
        assertEquals(
                OfflineAssets.ROOT + "?app=calc&offline=1&seed=1234567890123456",
                OfflineAssets.page("calc", "1234567890123456"));
        assertNull(OfflineAssets.page("calc", null));
        assertNull(OfflineAssets.page("calc", ""));
        assertNull(OfflineAssets.page("calc", "-1"));
        assertNull(OfflineAssets.page("calc", "12345678901234567"));
        assertNull(OfflineAssets.page("calc", "12a"));
        assertNull(OfflineAssets.page("Bad", "42"));

        assertEquals(OfflineAssets.ROOT + "apps/calc-web.wasm", OfflineAssets.moduleUrl("calc"));
        assertNull(OfflineAssets.moduleUrl("calc/evil"));
    }

    @Test
    public void pageIdExtractsCatalogedAppWithOptionalOfflineAndSeed() {
        assertEquals("calc", OfflineAssets.pageId(OfflineAssets.ROOT + "?app=calc", CATALOG));
        assertEquals("calc", OfflineAssets.pageId(OfflineAssets.ROOT + "?app=calc&offline=1", CATALOG));
        assertEquals("calc", OfflineAssets.pageId(OfflineAssets.ROOT + "?app=calc&seed=99", CATALOG));
        assertEquals("calc", OfflineAssets.pageId(OfflineAssets.ROOT + "?app=calc&offline=1&seed=99", CATALOG));

        assertNull(OfflineAssets.pageId(OfflineAssets.ROOT + "?app=unknown&offline=1", CATALOG));
        assertNull(OfflineAssets.pageId(OfflineAssets.ROOT + "?app=calc&offline=1&extra=1", CATALOG));
        assertNull(OfflineAssets.pageId(OfflineAssets.ROOT + "?app=calc#frag", CATALOG));
        assertNull(OfflineAssets.pageId(null, CATALOG));
        assertNull(OfflineAssets.pageId(OfflineAssets.ROOT + "?app=calc", null));
        assertNull(OfflineAssets.pageId("https://example.com/try/player/?app=calc", CATALOG));
    }

    @Test
    public void resolveHandlesCommunityAssetsPeersQueryStaticFilesAndModules() {
        String[] community = {
                "try/community/target.mjs",
                "try/community/appearance.mjs",
                "try/community/appearance.css",
                "try/community/portraits.mjs",
                "try/community/audio.mjs"
        };
        for (String asset : community) {
            String url = "https://appassets.androidplatform.net/" + asset;
            assertTrue(OfflineAssets.isCommunityAsset(url));
            assertEquals(asset, OfflineAssets.resolve(url, false, CATALOG));
            assertNull(OfflineAssets.resolve(url, true, CATALOG));
        }
        assertFalse(OfflineAssets.isCommunityAsset(null));
        assertFalse(OfflineAssets.isCommunityAsset("https://appassets.androidplatform.net/try/community/other.mjs"));

        assertEquals(
                OfflineAssets.PATH + "index.html",
                OfflineAssets.resolve(OfflineAssets.page("notebook"), true, CATALOG));
        assertNull(OfflineAssets.resolve(OfflineAssets.page("unknown"), true, CATALOG));

        assertEquals(
                OfflineAssets.PATH + "club/peers.mjs",
                OfflineAssets.resolve(OfflineAssets.ROOT + "club/peers.mjs?v=public1", false, CATALOG));
        assertNull(OfflineAssets.resolve(OfflineAssets.ROOT + "club/peers.mjs?v=public1", true, CATALOG));
        assertNull(OfflineAssets.resolve(OfflineAssets.ROOT + "club/peers.mjs?v=public2", false, CATALOG));

        assertEquals(
                OfflineAssets.PATH + "apps/calc-web.wasm",
                OfflineAssets.resolve(OfflineAssets.moduleUrl("calc"), false, CATALOG));
        assertNull(OfflineAssets.resolve(OfflineAssets.moduleUrl("unknown"), false, CATALOG));
        assertNull(OfflineAssets.resolve(OfflineAssets.moduleUrl("calc"), false, null));

        assertEquals(OfflineAssets.PATH + "catalog.json", OfflineAssets.resolve(OfflineAssets.ROOT + "catalog.json", false, CATALOG));
        assertEquals(OfflineAssets.PATH + "club/garden.css", OfflineAssets.resolve(OfflineAssets.ROOT + "club/garden.css", false, CATALOG));
        assertEquals(OfflineAssets.PATH + "touch/pad.mjs", OfflineAssets.resolve(OfflineAssets.ROOT + "touch/pad.mjs", false, CATALOG));
        assertNull(OfflineAssets.resolve(OfflineAssets.ROOT + "../secret.mjs", false, CATALOG));
        assertNull(OfflineAssets.resolve(OfflineAssets.ROOT + "app.mjs?v=1", false, CATALOG));
        assertNull(OfflineAssets.resolve(null, false, CATALOG));
    }

    @Test
    public void mimeMapsExtensionsCaseInsensitivelyWithOctetStreamDefault() {
        assertEquals("text/html", OfflineAssets.mime("index.html"));
        assertEquals("text/html", OfflineAssets.mime("INDEX.HTM"));
        assertEquals("application/wasm", OfflineAssets.mime("apps/calc-web.WASM"));
        assertEquals("text/javascript", OfflineAssets.mime("club/peers.mjs"));
        assertEquals("text/css", OfflineAssets.mime("styles.CSS"));
        assertEquals("application/json", OfflineAssets.mime("catalog.JSON"));
        assertEquals("application/octet-stream", OfflineAssets.mime("icon.png"));
        assertEquals("application/octet-stream", OfflineAssets.mime(""));
        assertEquals("application/octet-stream", OfflineAssets.mime(null));
    }
}
