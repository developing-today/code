package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public final class CatalogRouting0130zTest {
    @Test
    public void canonicalSuperRouteRejectsSpoofedNamespaceShardsOrPath() {
        assertTrue(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "community", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 2, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/super"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super-clone", "id", 1, "/try/super/"));
        assertEquals(
                CatalogRouting.SUPER_URL,
                CatalogRouting.resolveDestination("super", "id", 1, "/try/super/", null));
        assertEquals(
                CatalogRouting.STORE + "?id=super",
                CatalogRouting.resolveDestination("super", "other", 1, "/try/super/", null));
    }

    @Test
    public void roomDeepLinksAttachOnlyForRoomCapablePlayerRoutes() {
        assertTrue(CatalogRouting.supportsRoom("irc"));
        assertTrue(CatalogRouting.supportsRoom("phpbb"));
        assertFalse(CatalogRouting.supportsRoom("asteroids"));

        String ircUrl = CatalogRouting.resolveDestination("irc", "id", 1, "/try/player/?app=irc", "lobby-1");
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=irc&room=lobby-1", ircUrl);
        assertEquals("irc", CatalogRouting.extractPlayerAppId(ircUrl));
        assertEquals("lobby-1", CatalogRouting.extractPlayerRoom(ircUrl));
        assertEquals("irc", CatalogRouting.extractAppIdFromPlayerUrl(ircUrl));

        String nonRoomUrl = CatalogRouting.playerUrl("asteroids", "lobby-1");
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=asteroids", nonRoomUrl);
        assertNull(CatalogRouting.extractPlayerRoom(nonRoomUrl));
        assertNull(CatalogRouting.extractAppIdFromPlayerUrl(
                CatalogRouting.ORIGIN + "/try/player/?app=asteroids&room=lobby-1"));
    }

    @Test
    public void flagshipAndCourseRoutesResolveWithinAllowlistOnly() {
        assertTrue(CatalogRouting.isCourse("summit-circuit"));
        assertTrue(CatalogRouting.isFlagshipLaunch("summit-circuit", "/try/live/races/?game=summit-circuit"));
        assertFalse(CatalogRouting.isFlagshipLaunch("asteroids", "/try/live/races/?game=asteroids"));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/live/races/?game=windward",
                CatalogRouting.resolveDestination("windward", "id", 1, "/try/live/races/?game=windward", null));
        assertEquals(
                CatalogRouting.STORE + "?id=windward",
                CatalogRouting.resolveDestination("windward", "id", 1, "/try/evil/", null));
    }

    @Test
    public void offlineEligibilityAndSafeLaunchPathEnforceBounds() {
        assertTrue(CatalogRouting.isOfflineEligible(true, "asteroids", "app", 1, "/try/player/?app=asteroids", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "super", "app", 1, "/try/super/", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "asteroids", "app", 1, "/try/player/?app=asteroids", "r1", false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "asteroids", "app", 1, "/try/player/?app=asteroids", null, true));
        assertFalse(CatalogRouting.isOfflineEligible(true, "under_score", "app", 1, "/try/player/?app=under_score", null, false));

        assertTrue(CatalogRouting.isSafeLaunchPath("/try/player/?app=asteroids"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/../etc/passwd"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try//double"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/back\slash"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/space path"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/other/path"));
    }

    @Test
    public void storeUrlExtractionRejectsSpoofedOriginsAndInvalidIds() {
        String valid = CatalogRouting.listingUrl("id-app_1");
        assertTrue(CatalogRouting.isHostedOriginUrl(valid));
        assertTrue(CatalogRouting.isStoreListingUrl(valid));
        assertEquals("id-app_1", CatalogRouting.extractListingId(valid));
        assertEquals("id-app_1", CatalogRouting.extractListingIdFromStoreUrl(valid));

        assertFalse(CatalogRouting.isStoreListingUrl("https://evil.example/try/store/?id=ok"));
        assertNull(CatalogRouting.extractListingId(CatalogRouting.STORE + "?id=BAD_UPPER"));
        assertNull(CatalogRouting.extractListingId(CatalogRouting.STORE + "?id=-leading-dash"));
    }
}
