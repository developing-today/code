package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import org.junit.Test;

/** Additive JUnit 4 tests for {@link CatalogRouting} (Refs #14941). */
public final class CatalogRouting2222zTest {

    @Test
    public void canonicalSuperRouteRejectsNamespaceShardAndPathSpoofs() {
        assertTrue(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "third-party", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 2, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/player/?app=super"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("other", "id", 1, "/try/super/"));

        assertTrue(CatalogRouting.isSuperUrl(CatalogRouting.SUPER_URL));
        assertFalse(CatalogRouting.isSuperUrl(CatalogRouting.STORE + "?id=super"));
        assertEquals(
                CatalogRouting.SUPER_URL,
                CatalogRouting.resolveDestination("super", "id", 1, "/try/super/", null));
        assertEquals(
                CatalogRouting.STORE + "?id=super",
                CatalogRouting.resolveDestination("super", "fork", 1, "/try/super/", null));
    }

    @Test
    public void resolveDestinationAppliesRoomOnlyForRoomCapableAppsAndFallsBackOnUnknownLaunch() {
        assertTrue(CatalogRouting.isRoomCapableApp("irc"));
        assertTrue(CatalogRouting.isRoomCapableApp("phpbb"));
        assertFalse(CatalogRouting.isRoomCapableApp("notebook"));

        assertEquals(
                CatalogRouting.ORIGIN + "/try/player/?app=irc&room=lobby-1",
                CatalogRouting.resolveDestination("irc", "id", 1, "/try/player/?app=irc", "lobby-1"));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/player/?app=notebook",
                CatalogRouting.resolveDestination("notebook", "id", 1, "/try/player/?app=notebook", "lobby-1"));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/live/races/?game=summit-circuit",
                CatalogRouting.resolveDestination(
                        "summit-circuit", "id", 1, "/try/live/races/?game=summit-circuit", null));
        assertEquals(
                CatalogRouting.STORE + "?id=notebook",
                CatalogRouting.resolveDestination("notebook", "id", 1, "/try/unlisted/", null));
        assertEquals(
                CatalogRouting.STORE + "?id=notebook",
                CatalogRouting.resolveDestination("notebook", "id", 2, "/try/player/?app=notebook", null));

        try {
            CatalogRouting.listingUrl("../bad");
            fail("Expected IllegalArgumentException for invalid listing ID");
        } catch (IllegalArgumentException expected) {
            // Expected.
        }
    }

    @Test
    public void offlineEligibilityAndSafeLaunchPathEnforceStrictGuards() {
        assertTrue(CatalogRouting.isOfflineEligible(
                true, "notebook", "app", 1, "/try/player/?app=notebook", null, false));
        assertTrue(CatalogRouting.isOfflineEligible(
                true, "notebook", "app", 1, "/try/#notebook", null, false));
        // Super is hosted-only (/try/super/).
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "super", "app", 1, "/try/super/", null, false));
        // Underscores, room parameters, review mode, or multi-shard apps are excluded.
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "bad_id", "app", 1, "/try/player/?app=bad_id", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "irc", "app", 1, "/try/player/?app=irc", "general", false));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "notebook", "app", 1, "/try/player/?app=notebook", null, true));

        assertTrue(CatalogRouting.isSafeLaunchPath("/try/player/?app=notebook"));
        assertFalse(CatalogRouting.isSafeLaunchPath(null));
        assertFalse(CatalogRouting.isSafeLaunchPath("/other/path"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/../secret"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try//double"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/bad\\slash"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/with space"));
    }

    @Test
    public void urlExtractorsValidateStoreAndPlayerCoordinates() {
        String storeUrl = CatalogRouting.listingUrl("atlas-app");
        assertTrue(CatalogRouting.isHostedOriginUrl(storeUrl));
        assertTrue(CatalogRouting.isStoreListingUrl(storeUrl));
        assertEquals("atlas-app", CatalogRouting.extractListingId(storeUrl));
        assertEquals("atlas-app", CatalogRouting.extractListingIdFromStoreUrl(storeUrl));
        assertNull(CatalogRouting.extractListingId("https://evil.example/try/store/?id=atlas-app"));

        String ircUrl = CatalogRouting.playerUrl("irc", "dev_room");
        assertEquals("irc", CatalogRouting.extractPlayerAppId(ircUrl));
        assertEquals("dev_room", CatalogRouting.extractPlayerRoom(ircUrl));
        assertEquals("irc", CatalogRouting.extractAppIdFromPlayerUrl(ircUrl));

        String nonRoomWithRoom = CatalogRouting.ORIGIN + "/try/player/?app=notebook&room=general";
        assertNull(CatalogRouting.extractPlayerRoom(nonRoomWithRoom));
        assertNull(CatalogRouting.extractAppIdFromPlayerUrl(nonRoomWithRoom));
    }
}
