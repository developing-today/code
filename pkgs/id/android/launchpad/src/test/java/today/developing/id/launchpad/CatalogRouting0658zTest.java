package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

public final class CatalogRouting0658zTest {

    @Test
    public void validIdEnforcesCharsetAndLengthBounds() {
        assertTrue(CatalogRouting.validId("a"));
        assertTrue(CatalogRouting.validId("super"));
        assertTrue(CatalogRouting.validId("app_1-2"));

        StringBuilder maxId = new StringBuilder();
        for (int i = 0; i < 256; i++) maxId.append('a');
        assertTrue(CatalogRouting.validId(maxId.toString()));
        assertFalse(CatalogRouting.validId(maxId.append('a').toString()));

        assertFalse(CatalogRouting.validId(null));
        assertFalse(CatalogRouting.validId(""));
        assertFalse(CatalogRouting.validId("-leading-dash"));
        assertFalse(CatalogRouting.validId("_leading_underscore"));
        assertFalse(CatalogRouting.validId("UpperCase"));
        assertFalse(CatalogRouting.validId("a/b"));
    }

    @Test
    public void validRoomEnforcesCharsetAndLengthBounds() {
        assertTrue(CatalogRouting.validRoom("a"));
        assertTrue(CatalogRouting.validRoom("lobby_1-2"));

        StringBuilder maxRoom = new StringBuilder();
        for (int i = 0; i < 48; i++) maxRoom.append('z');
        assertTrue(CatalogRouting.validRoom(maxRoom.toString()));
        assertFalse(CatalogRouting.validRoom(maxRoom.append('z').toString()));

        assertFalse(CatalogRouting.validRoom(null));
        assertFalse(CatalogRouting.validRoom(""));
        assertFalse(CatalogRouting.validRoom("-room"));
        assertFalse(CatalogRouting.validRoom("Room"));
        assertFalse(CatalogRouting.validRoom("room with space"));
    }

    @Test
    public void supportsRoomAndIsRoomCapableAppMatchOnlyIrcAndPhpbb() {
        assertTrue(CatalogRouting.supportsRoom("irc"));
        assertTrue(CatalogRouting.supportsRoom("phpbb"));
        assertTrue(CatalogRouting.isRoomCapableApp("irc"));
        assertTrue(CatalogRouting.isRoomCapableApp("phpbb"));

        assertFalse(CatalogRouting.supportsRoom("super"));
        assertFalse(CatalogRouting.supportsRoom("notebook"));
        assertFalse(CatalogRouting.supportsRoom(null));
        assertFalse(CatalogRouting.isRoomCapableApp(""));
    }

    @Test
    public void listingUrlFormatsValidIdAndRejectsInvalidId() {
        assertEquals(CatalogRouting.STORE + "?id=demo-app", CatalogRouting.listingUrl("demo-app"));
        for (String bad : new String[]{null, "", "../etc", "BadId"}) {
            try {
                CatalogRouting.listingUrl(bad);
                fail("Expected IllegalArgumentException for: " + bad);
            } catch (IllegalArgumentException expected) {
                // expected
            }
        }
    }

    @Test
    public void canonicalSuperRouteAndCoursePredicatesAreStrict() {
        assertTrue(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super2", "id", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "other", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 2, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/player/?app=super"));

        assertTrue(CatalogRouting.isCourse("summit-circuit"));
        assertTrue(CatalogRouting.isCourse("windward"));
        assertTrue(CatalogRouting.isCourse("powder-gates"));
        assertTrue(CatalogRouting.isCourse("skyline-roll"));
        assertFalse(CatalogRouting.isCourse("super"));
        assertFalse(CatalogRouting.isCourse(null));
    }

    @Test
    public void flagshipLaunchAllowlistCoversCoursesAndFirstPartyRoutes() {
        assertTrue(CatalogRouting.isFlagshipLaunch("windward", "/try/live/races/?game=windward"));
        assertFalse(CatalogRouting.isFlagshipLaunch("demo", "/try/live/races/?game=demo"));
        assertTrue(CatalogRouting.isFlagshipLaunch("demo", "/try/live/"));
        assertTrue(CatalogRouting.isFlagshipLaunch("demo", "/try/reach/demo/"));
        assertTrue(CatalogRouting.isFlagshipLaunch("demo", "/try/realms/demo.html"));
        assertTrue(CatalogRouting.isFlagshipLaunch("demo", "/try/realms/hollow.html"));
        assertTrue(CatalogRouting.isFlagshipLaunch("demo", "/try/realms/expedition.html"));
        assertTrue(CatalogRouting.isFlagshipLaunch("demo", "/try/community/"));
        assertFalse(CatalogRouting.isFlagshipLaunch("demo", "/try/unknown/"));
        assertFalse(CatalogRouting.isFlagshipLaunch(null, "/try/live/"));
        assertFalse(CatalogRouting.isFlagshipLaunch("demo", null));
    }

    @Test
    public void resolveDestinationHandlesNamespaceShardsSuperAndRooms() {
        assertEquals(
                CatalogRouting.SUPER_URL,
                CatalogRouting.resolveDestination("super", "id", 1, "/try/super/", null));
        assertEquals(
                CatalogRouting.STORE + "?id=super",
                CatalogRouting.resolveDestination("super", "thirdparty", 1, "/try/super/", null));
        assertEquals(
                CatalogRouting.STORE + "?id=super",
                CatalogRouting.resolveDestination("super", "id", 2, "/try/super/", null));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/player/?app=irc&room=general",
                CatalogRouting.resolveDestination("irc", "id", 1, "/try/player/?app=irc", "general"));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/player/?app=irc",
                CatalogRouting.resolveDestination("irc", "id", 1, "/try/player/?app=irc", "BAD ROOM"));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/player/?app=notebook",
                CatalogRouting.resolveDestination("notebook", "id", 1, "/try/player/?app=notebook", "general"));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/platforms/flight/flock-view/live.html",
                CatalogRouting.resolveDestination(
                        "flock", "id", 1, "/try/platforms/flight/flock-view/live.html", null));
        assertEquals(
                CatalogRouting.STORE + "?id=demo",
                CatalogRouting.resolveDestination("demo", "id", 1, "/evil/path", null));
    }

    @Test
    public void urlPredicatesAndExtractorsValidateCanonicalUrls() {
        assertTrue(CatalogRouting.isHostedOriginUrl(CatalogRouting.ORIGIN + "/try/"));
        assertFalse(CatalogRouting.isHostedOriginUrl(CatalogRouting.ORIGIN));
        assertFalse(CatalogRouting.isHostedOriginUrl("https://evil.example/try/"));
        assertFalse(CatalogRouting.isHostedOriginUrl(null));

        assertTrue(CatalogRouting.isSuperUrl(CatalogRouting.SUPER_URL));
        assertFalse(CatalogRouting.isSuperUrl(CatalogRouting.SUPER_URL + "?x=1"));

        String ircUrl = CatalogRouting.playerUrl("irc", "dev_1");
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=irc&room=dev_1", ircUrl);
        assertEquals("irc", CatalogRouting.extractPlayerAppId(ircUrl));
        assertEquals("dev_1", CatalogRouting.extractPlayerRoom(ircUrl));
        assertEquals("irc", CatalogRouting.extractAppIdFromPlayerUrl(ircUrl));

        String plainUrl = CatalogRouting.playerUrl("notebook", "ignored");
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=notebook", plainUrl);
        assertEquals("notebook", CatalogRouting.extractPlayerAppId(plainUrl));
        assertNull(CatalogRouting.extractPlayerRoom(plainUrl));
        assertEquals("notebook", CatalogRouting.extractAppIdFromPlayerUrl(plainUrl));

        assertNull(CatalogRouting.extractAppIdFromPlayerUrl(
                CatalogRouting.ORIGIN + "/try/player/?app=notebook&room=general"));
        assertNull(CatalogRouting.extractAppIdFromPlayerUrl(
                CatalogRouting.ORIGIN + "/try/player/?app=irc&other=1"));

        String storeUrl = CatalogRouting.listingUrl("windward");
        assertTrue(CatalogRouting.isStoreListingUrl(storeUrl));
        assertEquals("windward", CatalogRouting.extractListingId(storeUrl));
        assertEquals("windward", CatalogRouting.extractListingIdFromStoreUrl(storeUrl));
        assertFalse(CatalogRouting.isStoreListingUrl(CatalogRouting.STORE + "?id=BAD"));
        assertNull(CatalogRouting.extractListingIdFromStoreUrl(null));
    }

    @Test
    public void offlineEligibilityAndSafeLaunchPathEnforceSecurityBoundaries() {
        assertTrue(CatalogRouting.isOfflineEligible(
                true, "notebook", "app", 1, "/try/player/?app=notebook", null, false));
        assertTrue(CatalogRouting.isOfflineEligible(
                true, "notebook", "app", 1, "/try/#notebook", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(
                false, "notebook", "app", 1, "/try/player/?app=notebook", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "irc", "app", 1, "/try/player/?app=irc", "general", false));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "notebook", "app", 1, "/try/player/?app=notebook", null, true));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "notebook", "service", 1, "/try/player/?app=notebook", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "my_app", "app", 1, "/try/player/?app=my_app", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(
                true, "super", "app", 1, "/try/super/", null, false));

        assertTrue(CatalogRouting.isSafeLaunchPath("/try/"));
        assertTrue(CatalogRouting.isSafeLaunchPath("/try/player/?app=notebook"));
        assertFalse(CatalogRouting.isSafeLaunchPath(null));
        assertFalse(CatalogRouting.isSafeLaunchPath("/other/"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/../secret"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try//double"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/back\\slash"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/has space"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/ctrl\nchar"));
        assertFalse(CatalogRouting.isSafeLaunchPath("/try/del\177char"));
    }
}
