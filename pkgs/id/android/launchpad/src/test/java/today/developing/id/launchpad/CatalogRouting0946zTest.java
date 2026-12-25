package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public final class CatalogRouting0946zTest {

    @Test
    public void validatesIdsRoomsAndRoomCapableApps() {
        assertTrue(CatalogRouting.validId("super"));
        assertTrue(CatalogRouting.validId("app_1-beta"));
        assertFalse(CatalogRouting.validId(null));
        assertFalse(CatalogRouting.validId(""));
        assertFalse(CatalogRouting.validId("-leading-dash"));
        assertFalse(CatalogRouting.validId("UpperCase"));

        assertTrue(CatalogRouting.validRoom("lobby-1"));
        assertFalse(CatalogRouting.validRoom(null));
        assertFalse(CatalogRouting.validRoom(""));
        assertFalse(CatalogRouting.validRoom("_bad"));

        assertTrue(CatalogRouting.supportsRoom("irc"));
        assertTrue(CatalogRouting.supportsRoom("phpbb"));
        assertTrue(CatalogRouting.isRoomCapableApp("irc"));
        assertFalse(CatalogRouting.supportsRoom("super"));
        assertFalse(CatalogRouting.supportsRoom("chess"));
    }

    @Test
    public void canonicalSuperRouteAndFlagshipAllowlistEnforceStrictPairing() {
        assertTrue(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "community", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 2, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/player/?app=super"));
        assertTrue(CatalogRouting.isSuperUrl(CatalogRouting.SUPER_URL));
        assertFalse(CatalogRouting.isSuperUrl(CatalogRouting.STORE));

        assertTrue(CatalogRouting.isCourse("summit-circuit"));
        assertTrue(CatalogRouting.isCourse("windward"));
        assertFalse(CatalogRouting.isCourse("chess"));

        assertTrue(CatalogRouting.isFlagshipLaunch("summit-circuit", "/try/live/races/?game=summit-circuit"));
        assertFalse(CatalogRouting.isFlagshipLaunch("chess", "/try/live/races/?game=chess"));
        assertTrue(CatalogRouting.isFlagshipLaunch("haven", "/try/haven/"));
        assertTrue(CatalogRouting.isFlagshipLaunch("custom", "/try/reach/custom/"));
        assertFalse(CatalogRouting.isFlagshipLaunch(null, "/try/live/"));
    }

    @Test
    public void resolveDestinationRoutesSuperFlagshipRoomsAndStoreFallback() {
        assertEquals(
                CatalogRouting.SUPER_URL,
                CatalogRouting.resolveDestination("super", "id", 1, "/try/super/", null));
        assertEquals(
                CatalogRouting.listingUrl("super"),
                CatalogRouting.resolveDestination("super", "thirdparty", 1, "/try/super/", null));
        assertEquals(
                CatalogRouting.listingUrl("chess"),
                CatalogRouting.resolveDestination("chess", "id", 2, "/try/player/?app=chess", null));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/player/?app=irc&room=general",
                CatalogRouting.resolveDestination("irc", "id", 1, "/try/player/?app=irc", "general"));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/player/?app=chess",
                CatalogRouting.resolveDestination("chess", "id", 1, "/try/player/?app=chess", "general"));
        assertEquals(
                CatalogRouting.listingUrl("chess"),
                CatalogRouting.resolveDestination("chess", "id", 1, "/try/untrusted/", null));
    }

    @Test
    public void urlExtractorsAndOfflineEligibilityRejectSpoofs() {
        String storeUrl = CatalogRouting.listingUrl("chess");
        assertTrue(CatalogRouting.isHostedOriginUrl(storeUrl));
        assertTrue(CatalogRouting.isStoreListingUrl(storeUrl));
        assertEquals("chess", CatalogRouting.extractListingId(storeUrl));
        assertEquals("chess", CatalogRouting.extractListingIdFromStoreUrl(storeUrl));
        assertNull(CatalogRouting.extractListingId("https://evil.example/try/store/?id=chess"));

        String ircUrl = CatalogRouting.playerUrl("irc", "dev-room");
        assertEquals("irc", CatalogRouting.extractPlayerAppId(ircUrl));
        assertEquals("dev-room", CatalogRouting.extractPlayerRoom(ircUrl));
        assertEquals("irc", CatalogRouting.extractAppIdFromPlayerUrl(ircUrl));

        String nonRoomWithExtra = CatalogRouting.ORIGIN + "/try/player/?app=chess&room=general";
        assertNull(CatalogRouting.extractPlayerRoom(nonRoomWithExtra));
        assertNull(CatalogRouting.extractAppIdFromPlayerUrl(nonRoomWithExtra));

        assertTrue(CatalogRouting.isOfflineEligible(true, "chess", "app", 1, "/try/player/?app=chess", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "super", "app", 1, "/try/super/", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "chess", "app", 1, "/try/player/?app=chess", "r1", false));
        assertFalse(CatalogRouting.isOfflineEligible(false, "chess", "app", 1, "/try/player/?app=chess", null, false));
    }

    @Test
    public void isSafeLaunchPathRejectsTraversalAndControlChars() {
        assertTrue(CatalogRouting.isSafeLaunchPath("/try/player/?app=chess"));
        assertFalse(CatalogRouting.isSafeLaunchPath(null));
        assertFalse(CatalogRouting.isSafeLaunchPath("/other/path"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/../etc/passwd"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try//double"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/bad\\slash"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/space path"));
    }
}
