package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.Set;
import org.junit.Test;

public final class OfflineAssets2049zTest {

    private static final Set<String> CATALOG = Collections.unmodifiableSet(
            new HashSet<>(Arrays.asList("word-search", "snake", "go9")));

    @Test
    public void validatesIdsOriginsSeedsAndAssetUrls() {
        assertTrue(OfflineAssets.isValidId("word-search"));
        assertTrue(OfflineAssets.isValidId("a"));
        assertFalse(OfflineAssets.isValidId("WordSearch"));
        assertFalse(OfflineAssets.isValidId("../escape"));
        assertFalse(OfflineAssets.isValidId(""));
        assertFalse(OfflineAssets.isValidId(null));

        assertTrue(OfflineAssets.isLocalOrigin(OfflineAssets.ROOT + "catalog.json"));
        assertFalse(OfflineAssets.isLocalOrigin("https://example.com/try/player/"));

        assertEquals(OfflineAssets.ROOT + "?app=snake&offline=1", OfflineAssets.page("snake"));
        assertEquals(OfflineAssets.ROOT + "?app=snake&offline=1&seed=42", OfflineAssets.page("snake", "42"));
        assertNull(OfflineAssets.page("snake", "not-a-seed"));
        assertEquals(OfflineAssets.ROOT + "?app=snake&offline=1&seed=9999999999999999",
                OfflineAssets.pageWithSeed("snake", OfflineAssets.MAX_SEED));
        assertEquals(OfflineAssets.ROOT + "apps/go9-web.wasm", OfflineAssets.moduleUrl("go9"));
        assertEquals("try/player/apps/go9-web.wasm", OfflineAssets.modulePath("go9"));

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
    }

    @Test
    public void resolveSeparatesPagesModulesScriptsAndCommunityAssets() {
        String pageUrl = OfflineAssets.page("word-search", "12345");
        assertEquals("word-search", OfflineAssets.pageId(pageUrl, CATALOG));
        assertEquals("try/player/index.html", OfflineAssets.resolve(pageUrl, true, CATALOG));
        assertNull(OfflineAssets.resolve(OfflineAssets.page("unknown-app"), true, CATALOG));

        assertEquals("try/player/apps/snake-web.wasm",
                OfflineAssets.resolve(OfflineAssets.moduleUrl("snake"), false, CATALOG));
        assertNull(OfflineAssets.resolve(OfflineAssets.moduleUrl("unknown-app"), false, CATALOG));

        assertEquals("try/player/club/peers.mjs",
                OfflineAssets.resolve(OfflineAssets.ROOT + "club/peers.mjs?v=public1", false, CATALOG));
        assertEquals("try/player/catalog.json",
                OfflineAssets.resolve(OfflineAssets.ROOT + "catalog.json", false, CATALOG));
        assertEquals("try/player/touch/pad.mjs",
                OfflineAssets.resolve(OfflineAssets.ROOT + "touch/pad.mjs", false, CATALOG));
        assertNull(OfflineAssets.resolve(OfflineAssets.ROOT + "../secret.txt", false, CATALOG));

        String communityUrl = "https://appassets.androidplatform.net/try/community/audio.mjs";
        assertTrue(OfflineAssets.isCommunityAsset(communityUrl));
        assertTrue(OfflineAssets.isCommunityAssetUrl(communityUrl));
        assertEquals("try/community/audio.mjs", OfflineAssets.resolve(communityUrl, false, CATALOG));
        assertNull(OfflineAssets.resolve(communityUrl, true, CATALOG));
        assertEquals(5, OfflineAssets.communityAssetCount());
        assertEquals(8, OfflineAssets.staticFileCount());
    }

    @Test
    public void mimeMapsKnownExtensionsAndFallsBackToOctetStream() {
        assertEquals("text/html", OfflineAssets.mime("index.html"));
        assertEquals("text/html", OfflineAssets.mime("PAGE.HTM"));
        assertEquals("application/wasm", OfflineAssets.mime("apps/go9-web.wasm"));
        assertEquals("text/javascript", OfflineAssets.mime("try/community/target.mjs"));
        assertEquals("text/css", OfflineAssets.mime("player.css"));
        assertEquals("application/json", OfflineAssets.mime("catalog.json"));
        assertEquals("application/octet-stream", OfflineAssets.mime("data.bin"));
        assertEquals("application/octet-stream", OfflineAssets.mime(null));
    }
}
