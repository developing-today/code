package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * JVM unit tests for {@link CatalogRouting} canonical Super Roc routing,
 * store/player URL parsing, room deep-links, offline eligibility, and path safety (Refs #11820).
 */
public final class CatalogRouting20261230_0827zTest {

    @Test
    public void canonicalSuperRouteRejectsSpoofsAndResolvesHostedSuperUrl() {
        assertTrue(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "other", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 2, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/player/?app=super"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("chess", "id", 1, "/try/super/"));

        String resolved = CatalogRouting.resolveDestination("super", "id", 1, "/try/super/", null);
        assertEquals(CatalogRouting.SUPER_URL, resolved);
        assertTrue(CatalogRouting.isSuperUrl(resolved));
        assertTrue(CatalogRouting.isHostedOriginUrl(resolved));

        // Non-id namespace or multi-shard stays in the store listing.
        assertEquals(
                CatalogRouting.STORE + "?id=super",
                CatalogRouting.resolveDestination("super", "community", 1, "/try/super/", null));
        assertEquals(
                CatalogRouting.STORE + "?id=super",
                CatalogRouting.resolveDestination("super", "id", 2, "/try/super/", null));
    }

    @Test
    public void playerUrlAndExtractionHandleRoomCapableAndNonRoomApps() {
        assertTrue(CatalogRouting.isRoomCapableApp("irc"));
        assertTrue(CatalogRouting.isRoomCapableApp("phpbb"));
        assertFalse(CatalogRouting.isRoomCapableApp("chess"));

        String ircWithRoom = CatalogRouting.playerUrl("irc", "lobby-1");
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=irc&room=lobby-1", ircWithRoom);
        assertEquals("irc", CatalogRouting.extractPlayerAppId(ircWithRoom));
        assertEquals("lobby-1", CatalogRouting.extractPlayerRoom(ircWithRoom));
        assertEquals("irc", CatalogRouting.extractAppIdFromPlayerUrl(ircWithRoom));

        // Non-room app drops room parameter cleanly.
        String chessUrl = CatalogRouting.playerUrl("chess", "lobby-1");
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=chess", chessUrl);
        assertEquals("chess", CatalogRouting.extractPlayerAppId(chessUrl));
        assertNull(CatalogRouting.extractPlayerRoom(chessUrl));

        // Invalid room or spoofed origin returns null.
        assertNull(CatalogRouting.extractAppIdFromPlayerUrl(
                CatalogRouting.ORIGIN + "/try/player/?app=chess&room=lobby-1"));
        assertNull(CatalogRouting.extractAppIdFromPlayerUrl(
                CatalogRouting.ORIGIN + "/try/player/?app=irc&room=BAD ROOM"));
        assertNull(CatalogRouting.extractListingId("https://evil.example/try/store/?id=chess"));
    }

    @Test
    public void storeListingAndFlagshipResolutionEnforceAllowlist() {
        String storeUrl = CatalogRouting.listingUrl("chess");
        assertEquals(CatalogRouting.STORE + "?id=chess", storeUrl);
        assertTrue(CatalogRouting.isStoreListingUrl(storeUrl));
        assertEquals("chess", CatalogRouting.extractListingId(storeUrl));
        assertEquals("chess", CatalogRouting.extractListingIdFromStoreUrl(storeUrl));

        assertTrue(CatalogRouting.isCourse("summit-circuit"));
        assertTrue(CatalogRouting.isFlagshipLaunch("summit-circuit", "/try/live/races/?game=summit-circuit"));
        assertFalse(CatalogRouting.isFlagshipLaunch("chess", "/try/live/races/?game=chess"));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/live/races/?game=summit-circuit",
                CatalogRouting.resolveDestination(
                        "summit-circuit", "id", 1, "/try/live/races/?game=summit-circuit", null));

        // Unlisted launch path falls back to store listing.
        assertEquals(
                CatalogRouting.STORE + "?id=chess",
                CatalogRouting.resolveDestination("chess", "id", 1, "/try/evil/", null));
    }

    @Test
    public void offlineEligibilityAndSafeLaunchPathRejectUnsafeInputs() {
        assertTrue(CatalogRouting.isOfflineEligible(
                true, "chess", "app", 1, "/try/player/?app=chess", null, false));
        // Super is hosted-only (/try/super/ is not offline-eligible).
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "super", "app", 1, "/try/super/", null, false));
        // Room, review mode, multi-shard, or underscore IDs are not offline-eligible.
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "irc", "app", 1, "/try/player/?app=irc", "lobby", false));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "chess", "app", 1, "/try/player/?app=chess", null, true));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "my_app", "app", 1, "/try/player/?app=my_app", null, false));

        assertTrue(CatalogRouting.isSafeLaunchPath("/try/super/"));
        assertTrue(CatalogRouting.isSafeLaunchPath("/try/player/?app=chess"));
        assertFalse(CatalogRouting.isSafeLaunchPath(null));
        assertFalse(CatalogRouting.isSafeLaunchPath("/other/path"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/../secret"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try//double"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/bad\\slash"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/space path"));
    }
}
