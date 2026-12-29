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

public final class OfflineAssets1645zTest {

    @Test
    public void idOriginAndUrlBuildersValidateInputsAndSeeds() {
        assertTrue(OfflineAssets.isValidId("snake"));
        assertTrue(OfflineAssets.isValidId("go9-classic"));
        assertFalse(OfflineAssets.isValidId(null));
        assertFalse(OfflineAssets.isValidId(""));
        assertFalse(OfflineAssets.isValidId("-leading"));
        assertFalse(OfflineAssets.isValidId("UPPER"));
        assertFalse(OfflineAssets.isValidId("../etc"));

        assertTrue(OfflineAssets.isLocalOrigin(OfflineAssets.ROOT + "catalog.json"));
        assertFalse(OfflineAssets.isLocalOrigin("https://example.com/try/player/"));
        assertFalse(OfflineAssets.isLocalOrigin(null));

        assertEquals(OfflineAssets.ROOT + "?app=snake&offline=1", OfflineAssets.page("snake"));
        assertNull(OfflineAssets.page("BAD"));
        assertEquals(OfflineAssets.ROOT + "?app=snake&offline=1&seed=42", OfflineAssets.page("snake", "42"));
        assertNull(OfflineAssets.page("snake", null));
        assertNull(OfflineAssets.page("snake", "abc"));
        assertNull(OfflineAssets.page("snake", "12345678901234567"));

        assertEquals(OfflineAssets.ROOT + "?app=snake&offline=1&seed=0", OfflineAssets.pageWithSeed("snake", 0L));
        assertEquals(
                OfflineAssets.ROOT + "?app=snake&offline=1&seed=" + OfflineAssets.MAX_SEED,
                OfflineAssets.pageWithSeed("snake", OfflineAssets.MAX_SEED)
        );
        try {
            OfflineAssets.pageWithSeed("snake", -1L);
            fail("Expected IllegalArgumentException for negative seed");
        } catch (IllegalArgumentException expected) {
            // expected
        }
        try {
            OfflineAssets.pageWithSeed("snake", OfflineAssets.MAX_SEED + 1L);
            fail("Expected IllegalArgumentException for seed > MAX_SEED");
        } catch (IllegalArgumentException expected) {
            // expected
        }

        assertEquals(OfflineAssets.ROOT + "apps/snake-web.wasm", OfflineAssets.moduleUrl("snake"));
        assertEquals(OfflineAssets.PATH + "apps/snake-web.wasm", OfflineAssets.modulePath("snake"));
        assertNull(OfflineAssets.moduleUrl("bad/id"));
    }

    @Test
    public void resolveSeparatesPageNavigationsFromSubresourcesAndMapsCommunityAssets() {
        Set<String> catalog = new HashSet<>(Arrays.asList("snake", "reversi"));
        String snakePage = OfflineAssets.page("snake");
        String seededPage = OfflineAssets.page("snake", "999");

        assertEquals("snake", OfflineAssets.pageId(snakePage, catalog));
        assertEquals("snake", OfflineAssets.pageId(seededPage, catalog));
        assertNull(OfflineAssets.pageId(OfflineAssets.page("unknown"), catalog));
        assertNull(OfflineAssets.pageId(snakePage, null));

        // Page requests only resolve to index.html for cataloged apps.
        assertEquals(OfflineAssets.PATH + "index.html", OfflineAssets.resolve(snakePage, true, catalog));
        assertNull(OfflineAssets.resolve(OfflineAssets.ROOT + "catalog.json", true, catalog));
        assertNull(OfflineAssets.resolve(OfflineAssets.page("unknown"), true, catalog));

        // Subresource requests resolve cataloged wasm, static files, scripts, peers.mjs?v=public1, and community assets.
        assertEquals(
                OfflineAssets.PATH + "apps/snake-web.wasm",
                OfflineAssets.resolve(OfflineAssets.moduleUrl("snake"), false, catalog)
        );
        assertNull(OfflineAssets.resolve(OfflineAssets.moduleUrl("unknown"), false, catalog));
        assertEquals(
                OfflineAssets.PATH + "catalog.json",
                OfflineAssets.resolve(OfflineAssets.ROOT + "catalog.json", false, catalog)
        );
        assertEquals(
                OfflineAssets.PATH + "club/peers.mjs",
                OfflineAssets.resolve(OfflineAssets.ROOT + "club/peers.mjs?v=public1", false, catalog)
        );
        assertEquals(
                OfflineAssets.PATH + "touch/pad.mjs",
                OfflineAssets.resolve(OfflineAssets.ROOT + "touch/pad.mjs", false, catalog)
        );

        String communityUrl = "https://appassets.androidplatform.net/try/community/audio.mjs";
        assertTrue(OfflineAssets.isCommunityAsset(communityUrl));
        assertTrue(OfflineAssets.isCommunityAssetUrl(communityUrl));
        assertEquals("try/community/audio.mjs", OfflineAssets.resolve(communityUrl, false, Collections.emptySet()));
        assertNull(OfflineAssets.resolve(communityUrl, true, catalog));
        assertEquals(5, OfflineAssets.communityAssetCount());
        assertEquals(8, OfflineAssets.staticFileCount());
    }

    @Test
    public void mimeMapsKnownExtensionsCaseInsensitivelyAndFallsBackToOctetStream() {
        assertEquals("text/html", OfflineAssets.mime("try/player/index.html"));
        assertEquals("text/html", OfflineAssets.mime("INDEX.HTM"));
        assertEquals("application/wasm", OfflineAssets.mime("apps/snake-web.wasm"));
        assertEquals("text/javascript", OfflineAssets.mime("club/peers.MJS"));
        assertEquals("text/css", OfflineAssets.mime("player.css"));
        assertEquals("application/json", OfflineAssets.mime("catalog.json"));
        assertEquals("application/octet-stream", OfflineAssets.mime("archive.bin"));
        assertEquals("application/octet-stream", OfflineAssets.mime(null));
    }
}
