package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public class CatalogRouting0135zTest {

    @Test
    public void idAndRoomValidationEnforceLengthAndCharacterBounds() {
        assertTrue(CatalogRouting.validId("a"));
        assertTrue(CatalogRouting.validId("super"));
        assertTrue(CatalogRouting.validId("app_01-beta"));
        assertTrue(CatalogRouting.validId("a" + "b".repeat(255)));

        assertFalse(CatalogRouting.validId(null));
        assertFalse(CatalogRouting.validId(""));
        assertFalse(CatalogRouting.validId("-bad"));
        assertFalse(CatalogRouting.validId("_bad"));
        assertFalse(CatalogRouting.validId("Upper"));
        assertFalse(CatalogRouting.validId("a" + "b".repeat(256)));

        assertTrue(CatalogRouting.validRoom("general"));
        assertTrue(CatalogRouting.validRoom("r" + "0".repeat(47)));
        assertFalse(CatalogRouting.validRoom(null));
        assertFalse(CatalogRouting.validRoom(""));
        assertFalse(CatalogRouting.validRoom("-lobby"));
        assertFalse(CatalogRouting.validRoom("r" + "0".repeat(48)));
    }

    @Test
    public void canonicalSuperRouteIsStrictAndHostedOnly() {
        assertTrue(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "other", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 2, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/player/?app=super"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("not-super", "id", 1, "/try/super/"));

        assertFalse(CatalogRouting.isOfflineEligible(true, "super", "app", 1, "/try/super/", null, false));
        assertTrue(CatalogRouting.isOfflineEligible(true, "notebook", "app", 1, "/try/player/?app=notebook", null, false));
        assertTrue(CatalogRouting.isOfflineEligible(true, "notebook", "app", 1, "/try/#notebook", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(false, "notebook", "app", 1, "/try/player/?app=notebook", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "irc", "app", 1, "/try/player/?app=irc", "lobby", false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "notebook", "app", 1, "/try/player/?app=notebook", null, true));
        assertFalse(CatalogRouting.isOfflineEligible(true, "notebook", "service", 1, "/try/player/?app=notebook", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "bad_id", "app", 1, "/try/player/?app=bad_id", null, false));
    }

    @Test
    public void resolveDestinationHandlesSuperFlagshipsRoomsAndStoreFallbacks() {
        assertEquals(
                CatalogRouting.SUPER_URL,
                CatalogRouting.resolveDestination("super", "id", 1, "/try/super/", null));
        assertTrue(CatalogRouting.isSuperUrl(CatalogRouting.SUPER_URL));
        assertFalse(CatalogRouting.isSuperUrl(CatalogRouting.ORIGIN + "/try/super"));

        assertEquals(
                CatalogRouting.ORIGIN + "/try/live/races/?game=summit-circuit",
                CatalogRouting.resolveDestination("summit-circuit", "id", 1, "/try/live/races/?game=summit-circuit", null));
        assertEquals(
                CatalogRouting.STORE + "?id=other",
                CatalogRouting.resolveDestination("other", "id", 1, "/try/live/races/?game=other", null));

        assertEquals(
                CatalogRouting.ORIGIN + "/try/player/?app=irc&room=dev_1",
                CatalogRouting.resolveDestination("irc", "id", 1, "/try/player/?app=irc", "dev_1"));
        assertEquals(
                CatalogRouting.ORIGIN + "/try/player/?app=notebook",
                CatalogRouting.resolveDestination("notebook", "id", 1, "/try/player/?app=notebook", "dev_1"));

        assertEquals(
                CatalogRouting.STORE + "?id=notebook",
                CatalogRouting.resolveDestination("notebook", "third-party", 1, "/try/player/?app=notebook", null));
        assertEquals(
                CatalogRouting.STORE + "?id=notebook",
                CatalogRouting.resolveDestination("notebook", "id", 2, "/try/player/?app=notebook", null));
        assertEquals(
                CatalogRouting.STORE + "?id=notebook",
                CatalogRouting.resolveDestination("notebook", "id", 1, "/evil/path", null));
    }

    @Test
    public void urlBuildersAndExtractorsRoundTripAndRejectMalformedInput() {
        String storeUrl = CatalogRouting.listingUrl("calc-01");
        assertTrue(CatalogRouting.isHostedOriginUrl(storeUrl));
        assertTrue(CatalogRouting.isStoreListingUrl(storeUrl));
        assertEquals("calc-01", CatalogRouting.extractListingId(storeUrl));
        assertNull(CatalogRouting.extractListingId(CatalogRouting.STORE + "?id=Bad!"));
        assertNull(CatalogRouting.extractListingId(null));

        String ircUrl = CatalogRouting.playerUrl("irc", "general");
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=irc&room=general", ircUrl);
        assertEquals("irc", CatalogRouting.extractPlayerAppId(ircUrl));
        assertEquals("general", CatalogRouting.extractPlayerRoom(ircUrl));

        String phpbbNoRoom = CatalogRouting.playerUrl("phpbb", "-invalid");
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=phpbb", phpbbNoRoom);
        assertEquals("phpbb", CatalogRouting.extractPlayerAppId(phpbbNoRoom));
        assertNull(CatalogRouting.extractPlayerRoom(phpbbNoRoom));

        String nonRoomApp = CatalogRouting.playerUrl("notebook", "general");
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=notebook", nonRoomApp);
        assertNull(CatalogRouting.extractPlayerRoom(CatalogRouting.ORIGIN + "/try/player/?app=notebook&room=general"));

        try {
            CatalogRouting.listingUrl("Bad!");
            fail("expected IllegalArgumentException for invalid listing ID");
        } catch (IllegalArgumentException expected) {
            assertNotNull(expected.getMessage());
        }
    }
}
