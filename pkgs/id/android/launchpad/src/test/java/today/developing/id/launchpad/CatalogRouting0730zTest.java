package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

/** Unit tests for CatalogRouting canonical Super route, room deep-links, and offline eligibility. */
public final class CatalogRouting0730zTest {
    @Test public void canonicalSuperRouteRejectsSpoofsAndNonSingleShardVariants() {
        assertTrue(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/super/"));
        assertTrue(CatalogRouting.isSuperUrl(CatalogRouting.SUPER_URL));

        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "other", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 2, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/super"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("superhero", "id", 1, "/try/super/"));

        assertEquals(CatalogRouting.SUPER_URL,
                CatalogRouting.resolveDestination("super", "id", 1, "/try/super/", null));
        assertEquals(CatalogRouting.listingUrl("super"),
                CatalogRouting.resolveDestination("super", "community", 1, "/try/super/", null));
        assertEquals(CatalogRouting.listingUrl("super"),
                CatalogRouting.resolveDestination("super", "id", 2, "/try/super/", null));
    }

    @Test public void playerUrlAndExtractorsOnlyAllowRoomParamsOnRoomCapableApps() {
        assertTrue(CatalogRouting.isRoomCapableApp("irc"));
        assertTrue(CatalogRouting.isRoomCapableApp("phpbb"));
        assertFalse(CatalogRouting.isRoomCapableApp("super"));

        String ircUrl = CatalogRouting.playerUrl("irc", "lobby-1");
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=irc&room=lobby-1", ircUrl);
        assertEquals("irc", CatalogRouting.extractPlayerAppId(ircUrl));
        assertEquals("lobby-1", CatalogRouting.extractPlayerRoom(ircUrl));
        assertEquals("irc", CatalogRouting.extractAppIdFromPlayerUrl(ircUrl));

        // Non-room-capable app drops room parameter when building URL and rejects spoofed room on parse.
        String superPlayer = CatalogRouting.playerUrl("super", "lobby-1");
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=super", superPlayer);
        assertNull(CatalogRouting.extractAppIdFromPlayerUrl(
                CatalogRouting.ORIGIN + "/try/player/?app=super&room=lobby-1"));
        assertNull(CatalogRouting.extractPlayerRoom(
                CatalogRouting.ORIGIN + "/try/player/?app=super&room=lobby-1"));
    }

    @Test public void offlineEligibilityAndSafeLaunchPathEnforceStrictBoundaries() {
        assertTrue(CatalogRouting.isOfflineEligible(
                true, "notes-app", "app", 1, "/try/player/?app=notes-app", null, false));
        assertTrue(CatalogRouting.isOfflineEligible(
                true, "notes-app", "app", 1, "/try/#notes-app", null, false));

        // Canonical Super is hosted-only (/try/super/) and must never be offline-eligible.
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "super", "app", 1, "/try/super/", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(
                false, "notes-app", "app", 1, "/try/player/?app=notes-app", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "notes-app", "app", 1, "/try/player/?app=notes-app", "room-1", false));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "notes-app", "app", 1, "/try/player/?app=notes-app", null, true));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "notes_app", "app", 1, "/try/player/?app=notes_app", null, false));

        assertTrue(CatalogRouting.isSafeLaunchPath("/try/super/"));
        assertTrue(CatalogRouting.isSafeLaunchPath("/try/player/?app=irc&room=main"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/../etc/passwd"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try//double"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/back\\slash"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/has space"));
        assertFalse(CatalogRouting.isSafeLaunchPath("https://evil.example/try/super/"));
    }

    @Test public void storeListingExtractorsValidateOriginAndId() {
        String storeUrl = CatalogRouting.listingUrl("abyss-ledger");
        assertTrue(CatalogRouting.isStoreListingUrl(storeUrl));
        assertEquals("abyss-ledger", CatalogRouting.extractListingId(storeUrl));
        assertEquals("abyss-ledger", CatalogRouting.extractListingIdFromStoreUrl(storeUrl));

        assertFalse(CatalogRouting.isStoreListingUrl("https://evil.example/try/store/?id=abyss-ledger"));
        assertNull(CatalogRouting.extractListingIdFromStoreUrl(CatalogRouting.STORE + "?id=../bad"));
    }
}
