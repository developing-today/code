package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

/**
 * Pure-JVM JUnit 4 unit tests for {@link CatalogRouting} canonical Super Roc routing,
 * flagship allowlists, room deep-links, and offline eligibility guards (Refs #5199).
 */
public final class CatalogRouting1539zTest {

    @Test
    public void canonicalSuperRouteRejectsSpoofedNamespaceShardsOrLaunchPath() {
        assertTrue(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "community", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 2, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/super"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super-clone", "id", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute(null, "id", 1, "/try/super/"));

        assertTrue(CatalogRouting.isSuperUrl(CatalogRouting.SUPER_URL));
        assertFalse(CatalogRouting.isSuperUrl(CatalogRouting.ORIGIN + "/try/super"));
        assertFalse(CatalogRouting.isSuperUrl(null));
        assertTrue(CatalogRouting.isHostedOriginUrl(CatalogRouting.SUPER_URL));
        assertFalse(CatalogRouting.isHostedOriginUrl("https://evil.example/try/super/"));
        assertFalse(CatalogRouting.isHostedOriginUrl(null));
    }

    @Test
    public void resolveDestinationRoutesSuperFlagshipsAndRoomCapablePlayers() {
        assertEquals(
                CatalogRouting.SUPER_URL,
                CatalogRouting.resolveDestination("super", "id", 1, "/try/super/", null));
        assertEquals(
                CatalogRouting.STORE + "?id=super",
                CatalogRouting.resolveDestination("super", "third-party", 1, "/try/super/", null));
        assertEquals(
                CatalogRouting.STORE + "?id=super",
                CatalogRouting.resolveDestination("super", "id", 3, "/try/super/", null));

        assertEquals(
                CatalogRouting.ORIGIN + "/try/live/races/?game=summit-circuit",
                CatalogRouting.resolveDestination(
                        "summit-circuit", "id", 1, "/try/live/races/?game=summit-circuit", null));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/player/?app=irc&room=lobby_1",
                CatalogRouting.resolveDestination(
                        "irc", "id", 1, "/try/player/?app=irc", "lobby_1"));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/player/?app=demo",
                CatalogRouting.resolveDestination(
                        "demo", "id", 1, "/try/player/?app=demo", "lobby_1"));
        assertEquals(
                CatalogRouting.STORE + "?id=demo",
                CatalogRouting.resolveDestination(
                        "demo", "id", 1, "/try/unlisted/route", null));

        try {
            CatalogRouting.resolveDestination("../bad", "id", 1, "/try/", null);
            fail("Expected IllegalArgumentException for invalid listing ID");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("Invalid listing ID"));
        }
    }

    @Test
    public void playerAndStoreUrlExtractorsValidateIdsAndRooms() {
        assertEquals(
                CatalogRouting.ORIGIN + "/try/player/?app=phpbb&room=general-chat",
                CatalogRouting.playerUrl("phpbb", "general-chat"));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/player/?app=phpbb",
                CatalogRouting.playerUrl("phpbb", "INVALID ROOM!"));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/player/?app=notes",
                CatalogRouting.playerUrl("notes", "general"));

        String storeUrl = CatalogRouting.listingUrl("notes-app");
        assertTrue(CatalogRouting.isStoreListingUrl(storeUrl));
        assertEquals("notes-app", CatalogRouting.extractListingId(storeUrl));
        assertEquals("notes-app", CatalogRouting.extractListingIdFromStoreUrl(storeUrl));
        assertNull(CatalogRouting.extractListingId(CatalogRouting.STORE + "?id=../escape"));
        assertNull(CatalogRouting.extractListingIdFromStoreUrl("https://other.example/try/store/?id=notes"));

        String ircRoomUrl = CatalogRouting.playerUrl("irc", "dev-room");
        assertEquals("irc", CatalogRouting.extractPlayerAppId(ircRoomUrl));
        assertEquals("dev-room", CatalogRouting.extractPlayerRoom(ircRoomUrl));
        assertEquals("irc", CatalogRouting.extractAppIdFromPlayerUrl(ircRoomUrl));

        assertNull(CatalogRouting.extractPlayerRoom(CatalogRouting.ORIGIN + "/try/player/?app=notes&room=dev"));
        assertNull(CatalogRouting.extractAppIdFromPlayerUrl(CatalogRouting.ORIGIN + "/try/player/?app=notes&room=dev"));
        assertNull(CatalogRouting.extractAppIdFromPlayerUrl(CatalogRouting.ORIGIN + "/try/player/?app=irc&foo=bar"));
    }

    @Test
    public void offlineEligibilityAndSafeLaunchPathEnforceSecurityBoundaries() {
        assertTrue(CatalogRouting.isOfflineEligible(
                true, "pong-mini", "app", 1, "/try/player/?app=pong-mini", null, false));
        assertTrue(CatalogRouting.isOfflineEligible(
                true, "pong-mini", "app", 1, "/try/#pong-mini", null, false));
        // Canonical Super is hosted-only (/try/super/) so it is never offline-eligible.
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "super", "app", 1, "/try/super/", null, false));
        // Underscore IDs, rooms, reviews, multi-shard, and uninstalled apps are ineligible.
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "pong_mini", "app", 1, "/try/player/?app=pong_mini", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "irc", "app", 1, "/try/player/?app=irc", "general", false));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "pong-mini", "app", 1, "/try/player/?app=pong-mini", null, true));
        assertFalse(CatalogRouting.isOfflineEligible(
                false, "pong-mini", "app", 1, "/try/player/?app=pong-mini", null, false));

        assertTrue(CatalogRouting.isSafeLaunchPath("/try/super/"));
        assertTrue(CatalogRouting.isSafeLaunchPath("/try/player/?app=demo"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/../etc/passwd"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try//double"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/bad\\slash"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/with space"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/other/path"));
        assertFalse(CatalogRouting.isSafeLaunchPath(null));
    }
}
