package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

public final class CatalogRouting1143zTest {

    @Test
    public void validIdAndValidRoomEnforcePatternAndLengthBounds() {
        StringBuilder maxId = new StringBuilder("a");
        for (int i = 0; i < 255; i++) maxId.append('0');
        assertTrue(CatalogRouting.validId(maxId.toString()));
        assertFalse(CatalogRouting.validId(maxId.toString() + "x"));
        assertFalse(CatalogRouting.validId(null));
        assertFalse(CatalogRouting.validId(""));
        assertFalse(CatalogRouting.validId("-leading"));
        assertFalse(CatalogRouting.validId("UpperCase"));

        StringBuilder maxRoom = new StringBuilder("r");
        for (int i = 0; i < 47; i++) maxRoom.append('9');
        assertTrue(CatalogRouting.validRoom(maxRoom.toString()));
        assertFalse(CatalogRouting.validRoom(maxRoom.toString() + "z"));
        assertFalse(CatalogRouting.validRoom(null));
        assertFalse(CatalogRouting.validRoom("_room"));
    }

    @Test
    public void canonicalSuperRouteAndSuperUrlPredicatesRejectSpoofs() {
        assertTrue(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "community", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 2, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/super"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("other", "id", 1, "/try/super/"));

        assertTrue(CatalogRouting.isSuperUrl(CatalogRouting.SUPER_URL));
        assertFalse(CatalogRouting.isSuperUrl(CatalogRouting.ORIGIN + "/try/super"));
        assertTrue(CatalogRouting.isHostedOriginUrl(CatalogRouting.STORE));
        assertFalse(CatalogRouting.isHostedOriginUrl("https://evil.example/try/store/"));
    }

    @Test
    public void resolveDestinationHandlesSuperFlagshipsRoomsAndStoreFallbacks() {
        assertEquals(
                CatalogRouting.SUPER_URL,
                CatalogRouting.resolveDestination("super", "id", 1, "/try/super/", null));
        assertEquals(
                CatalogRouting.STORE + "?id=super",
                CatalogRouting.resolveDestination("super", "thirdparty", 1, "/try/super/", null));
        assertEquals(
                CatalogRouting.STORE + "?id=pong",
                CatalogRouting.resolveDestination("pong", "id", 2, "/try/player/?app=pong", null));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/live/races/?game=summit-circuit",
                CatalogRouting.resolveDestination("summit-circuit", "id", 1, "/try/live/races/?game=summit-circuit", null));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/player/?app=irc&room=lobby-1",
                CatalogRouting.resolveDestination("irc", "id", 1, "/try/player/?app=irc", "lobby-1"));
        // Non-room-capable apps ignore room query parameters.
        assertEquals(
                CatalogRouting.ORIGIN + "/try/player/?app=pong",
                CatalogRouting.resolveDestination("pong", "id", 1, "/try/player/?app=pong", "lobby-1"));
        // Unlisted launch paths fall back to the store listing URL.
        assertEquals(
                CatalogRouting.STORE + "?id=pong",
                CatalogRouting.resolveDestination("pong", "id", 1, "/try/unknown/", null));
    }

    @Test
    public void playerAndStoreUrlExtractorsValidateIdsAndRooms() {
        String storeUrl = CatalogRouting.listingUrl("retro-golf");
        assertTrue(CatalogRouting.isStoreListingUrl(storeUrl));
        assertEquals("retro-golf", CatalogRouting.extractListingId(storeUrl));
        assertEquals("retro-golf", CatalogRouting.extractListingIdFromStoreUrl(storeUrl));
        assertNull(CatalogRouting.extractListingId(CatalogRouting.STORE + "?id=../bad"));

        String ircUrl = CatalogRouting.playerUrl("irc", "dev_chat");
        assertEquals("irc", CatalogRouting.extractPlayerAppId(ircUrl));
        assertEquals("dev_chat", CatalogRouting.extractPlayerRoom(ircUrl));
        assertEquals("irc", CatalogRouting.extractAppIdFromPlayerUrl(ircUrl));

        String pongUrl = CatalogRouting.playerUrl("pong", "ignored");
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=pong", pongUrl);
        assertEquals("pong", CatalogRouting.extractAppIdFromPlayerUrl(pongUrl));
        assertNull(CatalogRouting.extractPlayerRoom(pongUrl));
        assertNull(CatalogRouting.extractAppIdFromPlayerUrl(CatalogRouting.ORIGIN + "/try/player/?app=pong&room=bad"));
    }

    @Test
    public void offlineEligibilityAndSafeLaunchPathEnforceSecurityBoundaries() {
        assertTrue(CatalogRouting.isOfflineEligible(true, "pong", "app", 1, "/try/player/?app=pong", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "super", "app", 1, "/try/super/", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "irc", "app", 1, "/try/player/?app=irc", "lobby", false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "pong", "app", 1, "/try/player/?app=pong", null, true));
        assertFalse(CatalogRouting.isOfflineEligible(true, "bad_underscore", "app", 1, "/try/player/?app=bad_underscore", null, false));

        assertTrue(CatalogRouting.isSafeLaunchPath("/try/player/?app=pong"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/other/path"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/../etc/passwd"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try//double"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/back\\slash"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/space path"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/del\u007f"));
    }
}
