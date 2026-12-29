package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM regression tests for {@link CatalogRouting} canonical Super routing,
 * room-capable player URLs, safe launch path validation, and offline eligibility.
 */
public final class CatalogRouting1125zTest {

    @Test
    public void canonicalSuperRouteRejectsSpoofsAndResolvesHostedSuperUrl() {
        assertTrue(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "community", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 2, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/player/?app=super"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("other", "id", 1, "/try/super/"));

        String resolved = CatalogRouting.resolveDestination("super", "id", 1, "/try/super/", null);
        assertEquals(CatalogRouting.SUPER_URL, resolved);
        assertTrue(CatalogRouting.isSuperUrl(resolved));
        assertTrue(CatalogRouting.isHostedOriginUrl(resolved));

        // Non-id namespace or multi-shard listing stays in the hosted store.
        String nonId = CatalogRouting.resolveDestination("super", "third-party", 1, "/try/super/", null);
        assertEquals(CatalogRouting.listingUrl("super"), nonId);
        assertTrue(CatalogRouting.isStoreListingUrl(nonId));
        assertEquals("super", CatalogRouting.extractListingId(nonId));
        assertEquals("super", CatalogRouting.extractListingIdFromStoreUrl(nonId));
    }

    @Test
    public void roomCapableAppsAppendValidatedRoomsAndRejectUnsupportedOnes() {
        assertTrue(CatalogRouting.isRoomCapableApp("irc"));
        assertTrue(CatalogRouting.isRoomCapableApp("phpbb"));
        assertFalse(CatalogRouting.isRoomCapableApp("super"));
        assertFalse(CatalogRouting.isRoomCapableApp("notes"));

        String ircRoomUrl = CatalogRouting.playerUrl("irc", "general_1");
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=irc&room=general_1", ircRoomUrl);
        assertEquals("irc", CatalogRouting.extractPlayerAppId(ircRoomUrl));
        assertEquals("irc", CatalogRouting.extractAppIdFromPlayerUrl(ircRoomUrl));
        assertEquals("general_1", CatalogRouting.extractPlayerRoom(ircRoomUrl));

        // Non-room-capable app ignores room parameter.
        String notesUrl = CatalogRouting.playerUrl("notes", "general");
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=notes", notesUrl);
        assertEquals("notes", CatalogRouting.extractPlayerAppId(notesUrl));
        assertNull(CatalogRouting.extractPlayerRoom(notesUrl));

        // Invalid room parameter is stripped and rejected on extraction.
        String badRoom = CatalogRouting.ORIGIN + "/try/player/?app=irc&room=../admin";
        assertNull(CatalogRouting.extractPlayerRoom(badRoom));
        assertNull(CatalogRouting.extractAppIdFromPlayerUrl(badRoom));
    }

    @Test
    public void offlineEligibilityAndSafeLaunchPathsEnforceBoundaries() {
        assertTrue(CatalogRouting.isOfflineEligible(
                true, "notes", "app", 1, "/try/player/?app=notes", null, false));
        assertTrue(CatalogRouting.isOfflineEligible(
                true, "notes", "app", 1, "/try/#notes", null, false));

        // Canonical Super is hosted-only and never offline-eligible.
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "super", "app", 1, "/try/super/", null, false));
        // Room deep-links, review builds, uninstalled apps, or multi-shard apps stay online.
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "irc", "app", 1, "/try/player/?app=irc", "lobby", false));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "notes", "app", 1, "/try/player/?app=notes", null, true));
        assertFalse(CatalogRouting.isOfflineEligible(
                false, "notes", "app", 1, "/try/player/?app=notes", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "notes", "app", 2, "/try/player/?app=notes", null, false));

        assertTrue(CatalogRouting.isSafeLaunchPath("/try/super/"));
        assertTrue(CatalogRouting.isSafeLaunchPath("/try/player/?app=notes"));
        assertFalse(CatalogRouting.isSafeLaunchPath(null));
        assertFalse(CatalogRouting.isSafeLaunchPath("/other/path"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/../etc/passwd"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try//double"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/back\slash"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/with space"));
    }
}
