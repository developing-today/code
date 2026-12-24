package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

public final class CatalogRoutingExtract0848zTest {
    @Test
    public void extractListingIdParsesCanonicalStoreUrl() {
        String url = CatalogRouting.listingUrl("chess");
        assertEquals("chess", CatalogRouting.extractListingId(url));
        assertTrue(CatalogRouting.isStoreListingUrl(url));
    }

    @Test
    public void extractListingIdRejectsForeignAndMalformedUrls() {
        assertNull(CatalogRouting.extractListingId(null));
        assertNull(CatalogRouting.extractListingId(CatalogRouting.SUPER_URL));
        assertNull(CatalogRouting.extractListingId("https://evil.example/try/store/?id=chess"));
        assertNull(CatalogRouting.extractListingId(CatalogRouting.STORE + "?id=BAD_ID"));
        assertNull(CatalogRouting.extractListingId(CatalogRouting.STORE + "?id=chess&extra=1"));
        assertFalse(CatalogRouting.isStoreListingUrl(CatalogRouting.SUPER_URL));
    }

    @Test
    public void extractPlayerAppIdAndRoomRoundTrip() {
        String plain = CatalogRouting.playerUrl("chess", null);
        assertEquals("chess", CatalogRouting.extractPlayerAppId(plain));
        assertNull(CatalogRouting.extractPlayerRoom(plain));

        String withRoom = CatalogRouting.playerUrl("irc", "lobby-1");
        assertEquals("irc", CatalogRouting.extractPlayerAppId(withRoom));
        assertEquals("lobby-1", CatalogRouting.extractPlayerRoom(withRoom));
    }

    @Test
    public void extractPlayerRoomRejectsNonRoomAppsAndInvalidRooms() {
        String nonRoom = CatalogRouting.ORIGIN + "/try/player/?app=chess&room=lobby-1";
        assertEquals("chess", CatalogRouting.extractPlayerAppId(nonRoom));
        assertNull(CatalogRouting.extractPlayerRoom(nonRoom));

        String badRoom = CatalogRouting.ORIGIN + "/try/player/?app=irc&room=BAD ROOM";
        assertEquals("irc", CatalogRouting.extractPlayerAppId(badRoom));
        assertNull(CatalogRouting.extractPlayerRoom(badRoom));
    }
}
