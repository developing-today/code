package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.Set;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

public final class OfflineAssets0658zTest {

    @Test
    public void idOriginAndUrlBuildersValidateInputs() {
        assertTrue(OfflineAssets.isValidId("a"));
        assertTrue(OfflineAssets.isValidId("app-1"));

        StringBuilder maxId = new StringBuilder();
        for (int i = 0; i < 80; i++) maxId.append('a');
        assertTrue(OfflineAssets.isValidId(maxId.toString()));
        assertFalse(OfflineAssets.isValidId(maxId.append('a').toString()));

        assertFalse(OfflineAssets.isValidId(null));
        assertFalse(OfflineAssets.isValidId(""));
        assertFalse(OfflineAssets.isValidId("-bad"));
        assertFalse(OfflineAssets.isValidId("bad_underscore"));
        assertFalse(OfflineAssets.isValidId("BadCase"));

        assertTrue(OfflineAssets.isLocalOrigin(OfflineAssets.ROOT));
        assertTrue(OfflineAssets.isLocalOrigin("https://appassets.androidplatform.net/try/community/audio.mjs"));
        assertFalse(OfflineAssets.isLocalOrigin("http://appassets.androidplatform.net/try/player/"));
        assertFalse(OfflineAssets.isLocalOrigin(CatalogRouting.ORIGIN + "/try/player/"));
        assertFalse(OfflineAssets.isLocalOrigin(null));

        assertEquals(OfflineAssets.ROOT + "?app=demo&offline=1", OfflineAssets.page("demo"));
        assertNull(OfflineAssets.page("BAD"));

        assertEquals(
                OfflineAssets.ROOT + "?app=demo&offline=1&seed=1234567890123456",
                OfflineAssets.page("demo", "1234567890123456"));
        assertNull(OfflineAssets.page("demo", null));
        assertNull(OfflineAssets.page("demo", ""));
        assertNull(OfflineAssets.page("demo", "12345678901234567"));
        assertNull(OfflineAssets.page("demo", "abc"));

        assertEquals(
                OfflineAssets.ROOT + "?app=demo&offline=1&seed=0",
                OfflineAssets.pageWithSeed("demo", 0L));
        assertEquals(
                OfflineAssets.ROOT + "?app=demo&offline=1&seed=" + OfflineAssets.MAX_SEED,
                OfflineAssets.pageWithSeed("demo", OfflineAssets.MAX_SEED));
        try {
            OfflineAssets.pageWithSeed("demo", -1L);
            fail("Expected IllegalArgumentException for negative seed");
        } catch (IllegalArgumentException expected) {
            // expected
        }
        try {
            OfflineAssets.pageWithSeed("demo", OfflineAssets.MAX_SEED + 1L);
            fail("Expected IllegalArgumentException for oversized seed");
        } catch (IllegalArgumentException expected) {
            // expected
        }
        try {
            OfflineAssets.pageWithSeed("BAD", 1L);
            fail("Expected IllegalArgumentException for invalid id");
        } catch (IllegalArgumentException expected) {
            // expected
        }

        assertEquals(OfflineAssets.ROOT + "apps/demo-web.wasm", OfflineAssets.moduleUrl("demo"));
        assertNull(OfflineAssets.moduleUrl("BAD"));
        assertEquals(OfflineAssets.PATH + "apps/demo-web.wasm", OfflineAssets.modulePath("demo"));
        try {
            OfflineAssets.modulePath("BAD");
            fail("Expected IllegalArgumentException for invalid modulePath id");
        } catch (IllegalArgumentException expected) {
            // expected
        }
    }

    @Test
    public void communityAndStaticAssetInventoryMatchesAllowlist() {
        assertEquals(5, OfflineAssets.communityAssetCount());
        assertEquals(8, OfflineAssets.staticFileCount());

        String[] communityUrls = new String[]{
                "https://appassets.androidplatform.net/try/community/target.mjs",
                "https://appassets.androidplatform.net/try/community/appearance.mjs",
                "https://appassets.androidplatform.net/try/community/appearance.css",
                "https://appassets.androidplatform.net/try/community/portraits.mjs",
                "https://appassets.androidplatform.net/try/community/audio.mjs"
        };
        for (String url : communityUrls) {
            assertTrue(OfflineAssets.isCommunityAsset(url));
            assertTrue(OfflineAssets.isCommunityAssetUrl(url));
        }
        assertFalse(OfflineAssets.isCommunityAsset("https://appassets.androidplatform.net/try/community/other.mjs"));
        assertFalse(OfflineAssets.isCommunityAssetUrl(null));
    }

    @Test
    public void pageIdAndResolveEnforceCatalogAndSubresourceRules() {
        Set<String> catalog = new HashSet<>(Arrays.asList("notebook", "synth-1"));

        assertEquals("notebook", OfflineAssets.pageId(OfflineAssets.ROOT + "?app=notebook", catalog));
        assertEquals("notebook", OfflineAssets.pageId(OfflineAssets.page("notebook"), catalog));
        assertEquals("synth-1", OfflineAssets.pageId(OfflineAssets.page("synth-1", "99"), catalog));
        assertNull(OfflineAssets.pageId(OfflineAssets.page("uninstalled"), catalog));
        assertNull(OfflineAssets.pageId(OfflineAssets.page("notebook"), null));
        assertNull(OfflineAssets.pageId(OfflineAssets.ROOT + "?app=notebook&extra=1", catalog));

        assertEquals(
                OfflineAssets.PATH + "index.html",
                OfflineAssets.resolve(OfflineAssets.page("notebook"), true, catalog));
        assertNull(OfflineAssets.resolve(OfflineAssets.page("uninstalled"), true, catalog));
        assertNull(OfflineAssets.resolve(
                "https://appassets.androidplatform.net/try/community/audio.mjs", true, catalog));

        assertEquals(
                "try/community/audio.mjs",
                OfflineAssets.resolve(
                        "https://appassets.androidplatform.net/try/community/audio.mjs", false, catalog));
        assertEquals(
                OfflineAssets.PATH + "club/peers.mjs",
                OfflineAssets.resolve(OfflineAssets.ROOT + "club/peers.mjs?v=public1", false, catalog));
        assertEquals(
                OfflineAssets.PATH + "apps/notebook-web.wasm",
                OfflineAssets.resolve(OfflineAssets.moduleUrl("notebook"), false, catalog));
        assertNull(OfflineAssets.resolve(
                OfflineAssets.moduleUrl("uninstalled"), false, catalog));
        assertEquals(
                OfflineAssets.PATH + "catalog.json",
                OfflineAssets.resolve(OfflineAssets.ROOT + "catalog.json", false, Collections.<String>emptySet()));
        assertEquals(
                OfflineAssets.PATH + "touch/pad.mjs",
                OfflineAssets.resolve(OfflineAssets.ROOT + "touch/pad.mjs", false, catalog));
        assertNull(OfflineAssets.resolve(OfflineAssets.ROOT + "../secret.mjs", false, catalog));
        assertNull(OfflineAssets.resolve(OfflineAssets.ROOT + "other/script.mjs", false, catalog));
    }

    @Test
    public void mimeMapsKnownExtensionsAndFallsBackToOctetStream() {
        assertEquals("text/html", OfflineAssets.mime("try/player/index.html"));
        assertEquals("text/html", OfflineAssets.mime("PAGE.HTM"));
        assertEquals("application/wasm", OfflineAssets.mime("apps/demo-web.wasm"));
        assertEquals("text/javascript", OfflineAssets.mime("club/peers.mjs"));
        assertEquals("text/css", OfflineAssets.mime("player.css"));
        assertEquals("application/json", OfflineAssets.mime("catalog.json"));
        assertEquals("application/octet-stream", OfflineAssets.mime("blob.bin"));
        assertEquals("application/octet-stream", OfflineAssets.mime(null));
    }
}
