package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/** Pure-JVM JUnit 4 tests for {@link CatalogRouting} canonical Super, player, and store routing. */
public final class CatalogRouting1849zTest {

    @Test
    public void canonicalSuperRouteAndSuperUrlEnforceExactPairing() {
        assertTrue(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "other", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 2, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/player/?app=super"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("other", "id", 1, "/try/super/"));

        assertTrue(CatalogRouting.isSuperUrl(CatalogRouting.SUPER_URL));
        assertFalse(CatalogRouting.isSuperUrl(CatalogRouting.STORE));
        assertFalse(CatalogRouting.isSuperUrl(null));

        assertEquals(CatalogRouting.SUPER_URL,
                CatalogRouting.resolveDestination("super", "id", 1, "/try/super/", null));
        assertEquals(CatalogRouting.listingUrl("super"),
                CatalogRouting.resolveDestination("super", "publisher", 1, "/try/super/", null));
        assertEquals(CatalogRouting.listingUrl("super"),
                CatalogRouting.resolveDestination("super", "id", 2, "/try/super/", null));
    }

    @Test
    public void resolveDestinationAndPlayerUrlHandleRoomsAndFlagships() {
        assertTrue(CatalogRouting.supportsRoom("irc"));
        assertTrue(CatalogRouting.supportsRoom("phpbb"));
        assertFalse(CatalogRouting.supportsRoom("super"));
        assertTrue(CatalogRouting.isRoomCapableApp("irc"));

        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=irc&room=lobby",
                CatalogRouting.resolveDestination("irc", "id", 1, "/try/player/?app=irc", "lobby"));
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=irc",
                CatalogRouting.resolveDestination("irc", "id", 1, "/try/player/?app=irc", "../bad"));
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=chess",
                CatalogRouting.resolveDestination("chess", "id", 1, "/try/player/?app=chess", "lobby"));

        assertEquals(CatalogRouting.ORIGIN + "/try/live/races/?game=windward",
                CatalogRouting.resolveDestination("windward", "id", 1, "/try/live/races/?game=windward", null));
        assertEquals(CatalogRouting.listingUrl("chess"),
                CatalogRouting.resolveDestination("chess", "id", 1, "/try/evil/path", null));

        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=phpbb&room=dev-1",
                CatalogRouting.playerUrl("phpbb", "dev-1"));
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=chess",
                CatalogRouting.playerUrl("chess", "dev-1"));
    }

    @Test
    public void urlExtractorsValidateStoreAndPlayerUrlsStrictly() {
        String storeUrl = CatalogRouting.listingUrl("alpha-1");
        assertTrue(CatalogRouting.isStoreListingUrl(storeUrl));
        assertEquals("alpha-1", CatalogRouting.extractListingId(storeUrl));
        assertEquals("alpha-1", CatalogRouting.extractListingIdFromStoreUrl(storeUrl));
        assertNull(CatalogRouting.extractListingId("https://evil.example/try/store/?id=alpha-1"));
        assertNull(CatalogRouting.extractListingId(CatalogRouting.STORE + "?id=BAD/ID"));

        String ircUrl = CatalogRouting.playerUrl("irc", "general");
        assertEquals("irc", CatalogRouting.extractPlayerAppId(ircUrl));
        assertEquals("general", CatalogRouting.extractPlayerRoom(ircUrl));
        assertEquals("irc", CatalogRouting.extractAppIdFromPlayerUrl(ircUrl));

        assertNull(CatalogRouting.extractPlayerRoom(CatalogRouting.ORIGIN + "/try/player/?app=chess&room=general"));
        assertNull(CatalogRouting.extractAppIdFromPlayerUrl(CatalogRouting.ORIGIN + "/try/player/?app=chess&room=general"));
        assertNull(CatalogRouting.extractAppIdFromPlayerUrl(CatalogRouting.ORIGIN + "/try/player/?app=irc&foo=bar"));
    }

    @Test
    public void offlineEligibilityAndSafeLaunchPathGuards() {
        assertTrue(CatalogRouting.isOfflineEligible(
                true, "chess-1", "app", 1, "/try/player/?app=chess-1", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "super", "app", 1, "/try/super/", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "irc", "app", 1, "/try/player/?app=irc", "lobby", false));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "chess-1", "app", 1, "/try/player/?app=chess-1", null, true));
        assertFalse(CatalogRouting.isOfflineEligible(
                false, "chess-1", "app", 1, "/try/player/?app=chess-1", null, false));

        assertTrue(CatalogRouting.isSafeLaunchPath("/try/super/"));
        assertTrue(CatalogRouting.isSafeLaunchPath("/try/player/?app=chess"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/other/path"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/../etc/passwd"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try//double"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/bad\\slash"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/with space"));
        assertFalse(CatalogRouting.isSafeLaunchPath(null));
    }
}
