package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public class CatalogRoutingHelpersTest {
    @Test public void roomCapableAppsMatchIrcAndPhpbbOnly() {
        assertTrue(CatalogRouting.isRoomCapableApp("irc"));
        assertTrue(CatalogRouting.isRoomCapableApp("phpbb"));
        assertFalse(CatalogRouting.isRoomCapableApp("super"));
        assertFalse(CatalogRouting.isRoomCapableApp(null));
    }

    @Test public void originAndSuperUrlPredicatesFailClosed() {
        assertTrue(CatalogRouting.isHostedOriginUrl(CatalogRouting.SUPER_URL));
        assertTrue(CatalogRouting.isSuperUrl(CatalogRouting.SUPER_URL));
        assertFalse(CatalogRouting.isHostedOriginUrl(CatalogRouting.ORIGIN + ".evil.example/try/super/"));
        assertFalse(CatalogRouting.isHostedOriginUrl(null));
        assertFalse(CatalogRouting.isSuperUrl(CatalogRouting.SUPER_URL + "?spoof=1"));
    }

    @Test public void playerUrlAppendsRoomOnlyForRoomCapableValidRooms() {
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=irc&room=lobby-1",
                CatalogRouting.playerUrl("irc", "lobby-1"));
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=irc",
                CatalogRouting.playerUrl("irc", "INVALID ROOM"));
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=chess",
                CatalogRouting.playerUrl("chess", "lobby-1"));
    }
}
