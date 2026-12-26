package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

/** Pure-JVM JUnit 4 regression tests for {@link CatalogRouting} invariants (Lane B 1436z). */
public final class CatalogRouting1436zTest {

    @Test
    public void validatesListingAndRoomIdentifiers() {
        assertTrue(CatalogRouting.validId("super"));
        assertTrue(CatalogRouting.validId("a0_b-1"));
        assertFalse(CatalogRouting.validId(null));
        assertFalse(CatalogRouting.validId(""));
        assertFalse(CatalogRouting.validId("-leading-dash"));
        assertFalse(CatalogRouting.validId("UPPERCASE"));
        assertFalse(CatalogRouting.validId("bad/path"));

        assertTrue(CatalogRouting.validRoom("lobby-1"));
        assertFalse(CatalogRouting.validRoom(null));
        assertFalse(CatalogRouting.validRoom(""));
        assertFalse(CatalogRouting.validRoom("_leading"));

        assertTrue(CatalogRouting.supportsRoom("irc"));
        assertTrue(CatalogRouting.supportsRoom("phpbb"));
        assertFalse(CatalogRouting.supportsRoom("super"));
        assertTrue(CatalogRouting.isRoomCapableApp("irc"));
        assertFalse(CatalogRouting.isRoomCapableApp("asteroids"));
    }

    @Test
    public void canonicalSuperRouteRejectsSpoofsAndStaysHostedOnly() {
        assertTrue(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "thirdparty", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 2, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/player/?app=super"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("other", "id", 1, "/try/super/"));

        assertEquals(
                CatalogRouting.SUPER_URL,
                CatalogRouting.resolveDestination("super", "id", 1, "/try/super/", null));
        assertTrue(CatalogRouting.isSuperUrl(CatalogRouting.SUPER_URL));
        assertFalse(CatalogRouting.isSuperUrl(CatalogRouting.ORIGIN + "/try/super"));

        // Canonical Super is hosted-only: launch="/try/super/" is never offline-eligible.
        assertFalse(CatalogRouting.isOfflineEligible(true, "super", "app", 1, "/try/super/", null, false));
        assertTrue(CatalogRouting.isOfflineEligible(true, "asteroids", "app", 1, "/try/player/?app=asteroids", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "asteroids", "app", 1, "/try/player/?app=asteroids", "lobby", false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "asteroids", "app", 1, "/try/player/?app=asteroids", null, true));
        assertFalse(CatalogRouting.isOfflineEligible(true, "bad_underscore", "app", 1, "/try/player/?app=bad_underscore", null, false));
    }

    @Test
    public void resolvesFlagshipPlayerAndStoreFallbackDestinations() {
        assertTrue(CatalogRouting.isCourse("summit-circuit"));
        assertTrue(CatalogRouting.isFlagshipLaunch("summit-circuit", "/try/live/races/?game=summit-circuit"));
        assertFalse(CatalogRouting.isFlagshipLaunch("other", "/try/live/races/?game=other"));

        assertEquals(
                CatalogRouting.ORIGIN + "/try/player/?app=irc&room=general",
                CatalogRouting.resolveDestination("irc", "id", 1, "/try/player/?app=irc", "general"));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/player/?app=asteroids",
                CatalogRouting.resolveDestination("asteroids", "id", 1, "/try/player/?app=asteroids", "general"));
        // Publisher or multi-shard entries fall back to store listing URL.
        assertEquals(
                CatalogRouting.STORE + "?id=community-app",
                CatalogRouting.resolveDestination("community-app", "alice", 1, "/try/player/?app=community-app", null));
        assertEquals(
                CatalogRouting.STORE + "?id=multi-shard",
                CatalogRouting.resolveDestination("multi-shard", "id", 3, "/try/player/?app=multi-shard", null));
    }

    @Test
    public void extractsAndValidatesStorePlayerAndLaunchPaths() {
        String storeUrl = CatalogRouting.listingUrl("asteroids");
        assertTrue(CatalogRouting.isHostedOriginUrl(storeUrl));
        assertTrue(CatalogRouting.isStoreListingUrl(storeUrl));
        assertEquals("asteroids", CatalogRouting.extractListingId(storeUrl));
        assertEquals("asteroids", CatalogRouting.extractListingIdFromStoreUrl(storeUrl));
        assertNull(CatalogRouting.extractListingId("https://evil.example/try/store/?id=asteroids"));

        String ircUrl = CatalogRouting.playerUrl("irc", "dev-1");
        assertEquals("irc", CatalogRouting.extractPlayerAppId(ircUrl));
        assertEquals("dev-1", CatalogRouting.extractPlayerRoom(ircUrl));
        assertEquals("irc", CatalogRouting.extractAppIdFromPlayerUrl(ircUrl));
        assertNull(CatalogRouting.extractAppIdFromPlayerUrl(CatalogRouting.ORIGIN + "/try/player/?app=asteroids&room=dev-1"));

        assertTrue(CatalogRouting.isSafeLaunchPath("/try/super/"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/../etc/passwd"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try//double"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/bad\\slash"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/has space"));
        assertFalse(CatalogRouting.isSafeLaunchPath("https://evil.example/try/"));
    }
}
