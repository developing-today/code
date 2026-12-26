package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure JVM unit tests for CatalogRouting ID/room validation, flagship Super routing,
 * URL extraction helpers, and offline launch eligibility.
 */
public final class CatalogRouting1841zTest {
    @Test
    public void validIdAndRoomEnforceSlugAndLengthRules() {
        assertTrue(CatalogRouting.validId("super"));
        assertTrue(CatalogRouting.validId("summit-circuit"));
        assertTrue(CatalogRouting.validId("app_01"));
        assertFalse(CatalogRouting.validId(null));
        assertFalse(CatalogRouting.validId(""));
        assertFalse(CatalogRouting.validId("../escape"));
        assertFalse(CatalogRouting.validId("UpperCase"));

        assertTrue(CatalogRouting.validRoom("general"));
        assertTrue(CatalogRouting.validRoom("dev-room_2"));
        assertFalse(CatalogRouting.validRoom(null));
        assertFalse(CatalogRouting.validRoom(""));
        assertFalse(CatalogRouting.validRoom("bad/room"));
    }

    @Test
    public void roomCapableAppsAndCoursesMatchCanonicalSets() {
        assertTrue(CatalogRouting.supportsRoom("irc"));
        assertTrue(CatalogRouting.supportsRoom("phpbb"));
        assertTrue(CatalogRouting.isRoomCapableApp("irc"));
        assertFalse(CatalogRouting.supportsRoom("super"));
        assertFalse(CatalogRouting.supportsRoom(null));

        assertTrue(CatalogRouting.isCourse("summit-circuit"));
        assertTrue(CatalogRouting.isCourse("windward"));
        assertTrue(CatalogRouting.isCourse("powder-gates"));
        assertTrue(CatalogRouting.isCourse("skyline-roll"));
        assertFalse(CatalogRouting.isCourse("super"));
        assertFalse(CatalogRouting.isCourse("unknown-course"));
    }

    @Test
    public void canonicalSuperRouteAndFlagshipLaunchResolveExpectedDestinations() {
        // Canonical Super: id "super", namespace "id", one shard, launch /try/super/.
        assertTrue(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, CatalogRouting.SUPER_PATH));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "main", 1, CatalogRouting.SUPER_PATH));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 3, CatalogRouting.SUPER_PATH));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/live/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("irc", "id", 1, CatalogRouting.SUPER_PATH));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", null, 0, ""));

        assertTrue(CatalogRouting.isFlagshipLaunch("windward", "/try/live/races/?game=windward"));
        assertTrue(CatalogRouting.isFlagshipLaunch("irc", "/try/live/"));
        assertFalse(CatalogRouting.isFlagshipLaunch("irc", "/try/live/races/?game=irc"));
        assertFalse(CatalogRouting.isFlagshipLaunch("irc", CatalogRouting.SUPER_URL));
        assertFalse(CatalogRouting.isFlagshipLaunch(null, "/try/live/"));

        assertEquals(CatalogRouting.SUPER_URL,
                CatalogRouting.resolveDestination("super", "id", 1, CatalogRouting.SUPER_PATH, null));
        // A publisher namespace or a multi-shard release stays in the store.
        assertEquals(CatalogRouting.listingUrl("super"),
                CatalogRouting.resolveDestination("super", null, 0, "", null));
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=irc&room=lobby",
                CatalogRouting.resolveDestination("irc", "id", 1, "/try/player/?app=irc", "lobby"));
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=irc&room=lobby",
                CatalogRouting.playerUrl("irc", "lobby"));
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=windward",
                CatalogRouting.playerUrl("windward", "lobby"));
        assertEquals(CatalogRouting.STORE + "?id=super", CatalogRouting.listingUrl("super"));
    }

    @Test
    public void urlPredicatesAndExtractorsParseStoreAndPlayerRoutesSafely() {
        assertTrue(CatalogRouting.isHostedOriginUrl(CatalogRouting.SUPER_URL));
        assertTrue(CatalogRouting.isSuperUrl(CatalogRouting.SUPER_URL));
        assertFalse(CatalogRouting.isHostedOriginUrl("https://evil.example/try/super/"));

        String listing = CatalogRouting.STORE + "?id=windward";
        assertTrue(CatalogRouting.isStoreListingUrl(listing));
        assertEquals("windward", CatalogRouting.extractListingId(listing));
        assertEquals("windward", CatalogRouting.extractListingIdFromStoreUrl(listing));
        assertFalse(CatalogRouting.isStoreListingUrl(CatalogRouting.STORE + "windward/"));

        String player = CatalogRouting.playerUrl("irc", "general");
        assertEquals("irc", CatalogRouting.extractPlayerAppId(player));
        assertEquals("irc", CatalogRouting.extractAppIdFromPlayerUrl(player));
        assertEquals("general", CatalogRouting.extractPlayerRoom(player));

        assertNull(CatalogRouting.extractListingId("https://other.example/try/store/?id=windward"));
        assertNull(CatalogRouting.extractPlayerAppId("https://other.example/try/player/?app=irc"));
        assertNull(CatalogRouting.extractPlayerRoom(CatalogRouting.playerUrl("irc", null)));
    }

    @Test
    public void safeLaunchPathAndOfflineEligibilityEnforceGuardrails() {
        assertTrue(CatalogRouting.isSafeLaunchPath("/try/super/"));
        assertTrue(CatalogRouting.isSafeLaunchPath("/try/player/?app=irc"));
        assertFalse(CatalogRouting.isSafeLaunchPath(null));
        assertFalse(CatalogRouting.isSafeLaunchPath("https://external.example/"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/../etc/passwd"));

        // (installed, id, kind, shards, launch, room, review)
        assertTrue(CatalogRouting.isOfflineEligible(
                true, "asteroids", "app", 1, "/try/player/?app=asteroids", null, false));
        assertTrue(CatalogRouting.isOfflineEligible(
                true, "asteroids", "app", 1, "/try/#asteroids", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(
                false, "asteroids", "app", 1, "/try/player/?app=asteroids", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "asteroids", "app", 1, "/try/player/?app=asteroids", null, true));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "asteroids", "app", 1, "/try/player/?app=asteroids", "lobby", false));
        // Canonical Super is always hosted-only.
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "super", "app", 1, CatalogRouting.SUPER_PATH, null, false));
    }
}
