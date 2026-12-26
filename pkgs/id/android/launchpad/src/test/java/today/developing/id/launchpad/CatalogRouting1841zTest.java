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
        assertTrue(CatalogRouting.isCanonicalSuperRoute("super", null, 0, ""));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "main", 0, ""));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", null, 3, ""));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", null, 0, "windward"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("irc", null, 0, ""));

        assertTrue(CatalogRouting.isFlagshipLaunch("super", CatalogRouting.SUPER_URL));
        assertFalse(CatalogRouting.isFlagshipLaunch("irc", CatalogRouting.SUPER_URL));

        assertEquals(
                CatalogRouting.SUPER_URL,
                CatalogRouting.resolveDestination("super", null, 0, "", "https://example.invalid/"));
        assertEquals(
                CatalogRouting.STORE + "irc/play/?room=lobby",
                CatalogRouting.playerUrl("irc", "lobby"));
        assertEquals(
                CatalogRouting.STORE + "super/",
                CatalogRouting.listingUrl("super"));
    }

    @Test
    public void urlPredicatesAndExtractorsParseStoreAndPlayerRoutesSafely() {
        assertTrue(CatalogRouting.isHostedOriginUrl(CatalogRouting.SUPER_URL));
        assertTrue(CatalogRouting.isSuperUrl(CatalogRouting.SUPER_URL));
        assertFalse(CatalogRouting.isHostedOriginUrl("https://evil.example/try/super/"));

        String listing = CatalogRouting.STORE + "windward/";
        assertTrue(CatalogRouting.isStoreListingUrl(listing));
        assertEquals("windward", CatalogRouting.extractListingId(listing));
        assertEquals("windward", CatalogRouting.extractListingIdFromStoreUrl(listing));

        String player = CatalogRouting.STORE + "irc/play/?room=general";
        assertEquals("irc", CatalogRouting.extractPlayerAppId(player));
        assertEquals("irc", CatalogRouting.extractAppIdFromPlayerUrl(player));
        assertEquals("general", CatalogRouting.extractPlayerRoom(player));

        assertNull(CatalogRouting.extractListingId("https://other.example/try/store/windward/"));
        assertNull(CatalogRouting.extractPlayerAppId("https://other.example/try/store/irc/play/"));
        assertNull(CatalogRouting.extractPlayerRoom(CatalogRouting.STORE + "irc/play/"));
    }

    @Test
    public void safeLaunchPathAndOfflineEligibilityEnforceGuardrails() {
        assertTrue(CatalogRouting.isSafeLaunchPath("/try/super/"));
        assertTrue(CatalogRouting.isSafeLaunchPath("/try/store/irc/play/"));
        assertFalse(CatalogRouting.isSafeLaunchPath(null));
        assertFalse(CatalogRouting.isSafeLaunchPath("https://external.example/"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/../etc/passwd"));

        assertTrue(CatalogRouting.isOfflineEligible(
                true, "super", null, 0, "", CatalogRouting.SUPER_URL, true));
        assertFalse(CatalogRouting.isOfflineEligible(
                false, "super", null, 0, "", CatalogRouting.SUPER_URL, true));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "super", null, 0, "", CatalogRouting.SUPER_URL, false));
    }
}
