package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import org.junit.Test;

import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;

public final class OfflineAssets1040zTest {

    private static final Set<String> CATALOG = new HashSet<>(Arrays.asList("notebook", "study", "checklist"));

    @Test
    public void idOriginAndUrlBuildersValidateStrictGrammar() {
        assertTrue(OfflineAssets.isValidId("notebook"));
        assertTrue(OfflineAssets.isValidId("app-123"));
        assertFalse(OfflineAssets.isValidId("-bad"));
        assertFalse(OfflineAssets.isValidId("BadCase"));
        assertFalse(OfflineAssets.isValidId("../escape"));
        assertFalse(OfflineAssets.isValidId(null));

        assertTrue(OfflineAssets.isLocalOrigin(OfflineAssets.ROOT));
        assertFalse(OfflineAssets.isLocalOrigin("https://example.com/try/player/"));
        assertFalse(OfflineAssets.isLocalOrigin(null));

        assertEquals(OfflineAssets.ROOT + "?app=study&offline=1", OfflineAssets.page("study"));
        assertNull(OfflineAssets.page("BAD"));

        assertEquals(OfflineAssets.ROOT + "?app=study&offline=1&seed=12345", OfflineAssets.page("study", "12345"));
        assertNull(OfflineAssets.page("study", "not-digits"));
        assertNull(OfflineAssets.page("study", "12345678901234567"));

        assertEquals(OfflineAssets.ROOT + "?app=study&offline=1&seed=0", OfflineAssets.pageWithSeed("study", 0L));
        assertEquals(OfflineAssets.ROOT + "apps/study-web.wasm", OfflineAssets.moduleUrl("study"));
        assertEquals(OfflineAssets.PATH + "apps/study-web.wasm", OfflineAssets.modulePath("study"));
    }

    @Test
    public void pageWithSeedAndModulePathRejectInvalidInputs() {
        try {
            OfflineAssets.pageWithSeed("study", -1L);
            fail("Expected IllegalArgumentException for negative seed");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Seed"));
        }

        try {
            OfflineAssets.pageWithSeed("study", OfflineAssets.MAX_SEED + 1L);
            fail("Expected IllegalArgumentException for seed above MAX_SEED");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Seed"));
        }

        try {
            OfflineAssets.modulePath("INVALID");
            fail("Expected IllegalArgumentException for invalid app ID");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid"));
        }
    }

    @Test
    public void resolveSeparatesPagesCommunityAssetsWasmAndStaticScripts() {
        String studyPage = OfflineAssets.page("study");
        assertEquals("study", OfflineAssets.pageId(studyPage, CATALOG));
        assertNull(OfflineAssets.pageId(OfflineAssets.page("unknown"), CATALOG));
        assertEquals(OfflineAssets.PATH + "index.html", OfflineAssets.resolve(studyPage, true, CATALOG));
        assertNull(OfflineAssets.resolve(OfflineAssets.page("unknown"), true, CATALOG));

        String communityAudio = "https://appassets.androidplatform.net/try/community/audio.mjs";
        assertTrue(OfflineAssets.isCommunityAsset(communityAudio));
        assertTrue(OfflineAssets.isCommunityAssetUrl(communityAudio));
        assertEquals("try/community/audio.mjs", OfflineAssets.resolve(communityAudio, false, CATALOG));
        assertNull(OfflineAssets.resolve(communityAudio, true, CATALOG));
        assertTrue(OfflineAssets.communityAssetCount() >= 5);
        assertTrue(OfflineAssets.staticFileCount() >= 8);

        assertEquals(
                OfflineAssets.PATH + "club/peers.mjs",
                OfflineAssets.resolve(OfflineAssets.ROOT + "club/peers.mjs?v=public1", false, CATALOG));
        assertEquals(
                OfflineAssets.PATH + "apps/checklist-web.wasm",
                OfflineAssets.resolve(OfflineAssets.moduleUrl("checklist"), false, CATALOG));
        assertNull(OfflineAssets.resolve(OfflineAssets.moduleUrl("unlisted"), false, CATALOG));
        assertEquals(
                OfflineAssets.PATH + "player.css",
                OfflineAssets.resolve(OfflineAssets.ROOT + "player.css", false, CATALOG));
        assertNull(OfflineAssets.resolve(OfflineAssets.ROOT + "../secret.txt", false, CATALOG));
    }

    @Test
    public void mimeMapsKnownExtensionsCaseInsensitively() {
        assertEquals("text/html", OfflineAssets.mime("try/player/INDEX.HTML"));
        assertEquals("text/html", OfflineAssets.mime("page.htm"));
        assertEquals("application/wasm", OfflineAssets.mime("apps/study-web.wasm"));
        assertEquals("text/javascript", OfflineAssets.mime("club/peers.mjs"));
        assertEquals("text/css", OfflineAssets.mime("player.css"));
        assertEquals("application/json", OfflineAssets.mime("catalog.json"));
        assertEquals("application/octet-stream", OfflineAssets.mime("data.bin"));
        assertEquals("application/octet-stream", OfflineAssets.mime(null));
    }
}
