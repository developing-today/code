package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JDK unit tests for {@link CatalogRouting} covering canonical Super Roc
 * app routing, flagship/course resolution, room deep-links, offline eligibility,
 * and path safety predicates. Refs #788.
 */
public final class CatalogRouting20261230_0033zTest {

    @Test
    public void canonicalSuperRouteRejectsSpoofedNamespaceShardsAndPaths() {
        assertTrue(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/super/"));
        assertEquals(
                CatalogRouting.SUPER_URL,
                CatalogRouting.resolveDestination("super", "id", 1, "/try/super/", null));
        assertTrue(CatalogRouting.isSuperUrl(CatalogRouting.SUPER_URL));
        assertFalse(CatalogRouting.isSuperUrl(CatalogRouting.SUPER_URL + "?spoof=1"));

        // Non-id namespace, multi-shard, or alternate path must stay in store.
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "community", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 2, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/player/?app=super"));
        assertEquals(
                CatalogRouting.STORE + "?id=super",
                CatalogRouting.resolveDestination("super", "community", 1, "/try/super/", null));
        assertEquals(
                CatalogRouting.STORE + "?id=super",
                CatalogRouting.resolveDestination("super", "id", 2, "/try/super/", null));
    }

    @Test
    public void flagshipAndCourseLaunchesResolveWhileUnlistedPathsFallBackToStore() {
        assertTrue(CatalogRouting.isCourse("summit-circuit"));
        assertTrue(CatalogRouting.isCourse("windward"));
        assertFalse(CatalogRouting.isCourse("unknown-course"));

        assertEquals(
                CatalogRouting.ORIGIN + "/try/live/races/?game=summit-circuit",
                CatalogRouting.resolveDestination(
                        "summit-circuit", "id", 1, "/try/live/races/?game=summit-circuit", null));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/realms/hollow.html",
                CatalogRouting.resolveDestination("hollow", "id", 1, "/try/realms/hollow.html", null));
        assertEquals(
                CatalogRouting.STORE + "?id=custom-app",
                CatalogRouting.resolveDestination("custom-app", "id", 1, "/try/evil/redirect", null));
    }

    @Test
    public void roomDeepLinksAttachAndExtractOnlyForRoomCapableApps() {
        assertTrue(CatalogRouting.isRoomCapableApp("irc"));
        assertTrue(CatalogRouting.isRoomCapableApp("phpbb"));
        assertFalse(CatalogRouting.isRoomCapableApp("notes"));

        String ircUrl = CatalogRouting.playerUrl("irc", "general_1");
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=irc&room=general_1", ircUrl);
        assertEquals("irc", CatalogRouting.extractPlayerAppId(ircUrl));
        assertEquals("general_1", CatalogRouting.extractPlayerRoom(ircUrl));
        assertEquals("irc", CatalogRouting.extractAppIdFromPlayerUrl(ircUrl));

        // Non-room-capable app ignores room parameter and rejects room extraction.
        String notesUrl = CatalogRouting.playerUrl("notes", "general_1");
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=notes", notesUrl);
        assertNull(CatalogRouting.extractPlayerRoom(CatalogRouting.ORIGIN + "/try/player/?app=notes&room=general_1"));
        assertNull(CatalogRouting.extractAppIdFromPlayerUrl(CatalogRouting.ORIGIN + "/try/player/?app=notes&room=general_1"));

        // Invalid room tokens are ignored on build and rejected on extraction.
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=irc", CatalogRouting.playerUrl("irc", "../bad"));
        assertNull(CatalogRouting.extractPlayerRoom(CatalogRouting.ORIGIN + "/try/player/?app=irc&room=../bad"));
    }

    @Test
    public void storeListingAndOfflineEligibilityEnforceStrictBounds() {
        String storeUrl = CatalogRouting.listingUrl("roc_demo");
        assertTrue(CatalogRouting.isStoreListingUrl(storeUrl));
        assertTrue(CatalogRouting.isHostedOriginUrl(storeUrl));
        assertEquals("roc_demo", CatalogRouting.extractListingId(storeUrl));
        assertEquals("roc_demo", CatalogRouting.extractListingIdFromStoreUrl(storeUrl));
        assertNull(CatalogRouting.extractListingId("https://evil.example/try/store/?id=roc_demo"));

        // Offline eligibility: installed single-shard app with no room/review and player or hash launch.
        assertTrue(CatalogRouting.isOfflineEligible(true, "notes-app", "app", 1, "/try/player/?app=notes-app", null, false));
        assertTrue(CatalogRouting.isOfflineEligible(true, "notes-app", "app", 1, "/try/#notes-app", null, false));
        // Canonical Super is hosted-only (/try/super/ is never offline-eligible).
        assertFalse(CatalogRouting.isOfflineEligible(true, "super", "app", 1, "/try/super/", null, false));
        // Underscores fail OFFLINE_ID_PATTERN; review or room disqualifies offline launch.
        assertFalse(CatalogRouting.isOfflineEligible(true, "notes_app", "app", 1, "/try/player/?app=notes_app", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "irc", "app", 1, "/try/player/?app=irc", "lobby", false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "notes-app", "app", 1, "/try/player/?app=notes-app", null, true));
    }

    @Test
    public void safeLaunchPathRejectsTraversalDoubleSlashBackslashAndControls() {
        assertTrue(CatalogRouting.isSafeLaunchPath("/try/super/"));
        assertTrue(CatalogRouting.isSafeLaunchPath("/try/player/?app=irc&room=lobby"));
        assertFalse(CatalogRouting.isSafeLaunchPath(null));
        assertFalse(CatalogRouting.isSafeLaunchPath("https://id-launchpad.developing-today.workers.dev/try/"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/../etc/passwd"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try//double"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/back\\slash"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/with space"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/ctrl\nline"));
    }
}
