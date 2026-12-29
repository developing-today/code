package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;
import org.junit.Test;

public final class OfflineAssets0120zTest {
    private static final Set<String> CATALOG =
            new HashSet<String>(Arrays.asList("snake", "brick-breaker"));

    @Test
    public void idOriginPageAndSeedValidation() {
        assertTrue(OfflineAssets.isValidId("snake"));
        assertTrue(OfflineAssets.isValidId("brick-breaker-2"));
        assertFalse(OfflineAssets.isValidId("../escape"));
        assertFalse(OfflineAssets.isValidId("UpperCase"));
        assertFalse(OfflineAssets.isValidId(null));

        assertTrue(OfflineAssets.isLocalOrigin(OfflineAssets.ROOT + "catalog.json"));
        assertFalse(OfflineAssets.isLocalOrigin("https://example.com/try/player/"));

        assertEquals(OfflineAssets.ROOT + "?app=snake&offline=1", OfflineAssets.page("snake"));
        assertEquals(
                OfflineAssets.ROOT + "?app=snake&offline=1&seed=42",
                OfflineAssets.page("snake", "42"));
        assertNull(OfflineAssets.page("snake", "not-digits"));
        assertEquals(
                OfflineAssets.ROOT + "?app=snake&offline=1&seed=" + OfflineAssets.MAX_SEED,
                OfflineAssets.pageWithSeed("snake", OfflineAssets.MAX_SEED));

        try {
            OfflineAssets.pageWithSeed("snake", -1L);
            fail("Expected IllegalArgumentException for negative seed");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Seed"));
        }

        assertEquals(OfflineAssets.ROOT + "apps/snake-web.wasm", OfflineAssets.moduleUrl("snake"));
        assertEquals(OfflineAssets.PATH + "apps/snake-web.wasm", OfflineAssets.modulePath("snake"));
    }

    @Test
    public void resolveSeparatesPagesCommunityAssetsCatalogWasmAndBlocksTraversal() {
        String pageUrl = OfflineAssets.page("snake", "123");
        assertEquals("snake", OfflineAssets.pageId(pageUrl, CATALOG));
        assertNull(OfflineAssets.pageId(OfflineAssets.page("unlisted"), CATALOG));
        assertEquals(OfflineAssets.PATH + "index.html", OfflineAssets.resolve(pageUrl, true, CATALOG));
        assertNull(OfflineAssets.resolve(OfflineAssets.page("unlisted"), true, CATALOG));

        // Community assets resolve only for subresources (page=false).
        String community = "https://appassets.androidplatform.net/try/community/audio.mjs";
        assertTrue(OfflineAssets.isCommunityAsset(community));
        assertTrue(OfflineAssets.isCommunityAssetUrl(community));
        assertEquals("try/community/audio.mjs", OfflineAssets.resolve(community, false, CATALOG));
        assertNull(OfflineAssets.resolve(community, true, CATALOG));
        assertTrue(OfflineAssets.communityAssetCount() >= 5);
        assertTrue(OfflineAssets.staticFileCount() >= 8);

        // Pinned peer script maps to bare APK asset.
        assertEquals(
                OfflineAssets.PATH + "club/peers.mjs",
                OfflineAssets.resolve(OfflineAssets.ROOT + "club/peers.mjs?v=public1", false, CATALOG));

        // Catalog-gated wasm resolves only for listed apps; traversal is blocked.
        assertEquals(
                OfflineAssets.PATH + "apps/snake-web.wasm",
                OfflineAssets.resolve(OfflineAssets.moduleUrl("snake"), false, CATALOG));
        assertNull(OfflineAssets.resolve(OfflineAssets.moduleUrl("unlisted"), false, CATALOG));
        assertNull(OfflineAssets.resolve(OfflineAssets.ROOT + "../secrets.json", false, CATALOG));
    }

    @Test
    public void mimeTypesCoverAllOfflineAssetExtensions() {
        assertEquals("text/html", OfflineAssets.mime("try/player/index.html"));
        assertEquals("application/wasm", OfflineAssets.mime("try/player/apps/snake-web.wasm"));
        assertEquals("text/javascript", OfflineAssets.mime("try/player/club/peers.mjs"));
        assertEquals("text/css", OfflineAssets.mime("try/player/styles.css"));
        assertEquals("application/json", OfflineAssets.mime("try/player/catalog.json"));
        assertEquals("application/octet-stream", OfflineAssets.mime("try/player/data.bin"));
        assertEquals("application/octet-stream", OfflineAssets.mime(null));
    }
}
