package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

/** Pure Java 8 offline JVM oracles for canonical Super routing and spoof/shard guards. */
public class CatalogSuperRouteTest {
    private static final String SUPER_URL = CatalogRouting.ORIGIN + "/try/super/";
    private static final String SUPER_STORE = CatalogRouting.STORE + "?id=super";

    @Test public void oracle_canonicalSuperRouteMatchesExactBuiltInPairing() {
        assertTrue(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, "/try/super/"));
        assertEquals(SUPER_URL, CatalogRouting.resolveDestination("super", "id", 1, "/try/super/", null));
        // Room parameters never attach to Super (hosted room routing is only irc/phpbb player paths).
        assertEquals(SUPER_URL, CatalogRouting.resolveDestination("super", "id", 1, "/try/super/", "lobby"));
    }

    @Test public void oracle_superRouteIsAlwaysHostedOnlyNeverOfflineEligible() {
        assertFalse(CatalogRouting.isOfflineEligible(true, "super", "app", 1, "/try/super/", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "super", "app", 1, "/try/super/", "lobby", false));
        assertFalse(CatalogRouting.isOfflineEligible(false, "super", "app", 1, "/try/super/", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "super", "platform", 1, "/try/super/", null, false));
        // Contrast: standard packaged player route stays offline-eligible when installed and single-shard.
        assertTrue(CatalogRouting.isOfflineEligible(true, "chess", "app", 1, "/try/player/?app=chess", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "chess", "app", 0, "/try/player/?app=chess", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "chess", "app", -1, "/try/player/?app=chess", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "chess", "app", 2, "/try/player/?app=chess", null, false));
    }

    @Test public void oracle_rejectsNonSingleShardSuperAndOtherListings() {
        for (int badShards : new int[]{Integer.MIN_VALUE, -1, 0, 2, 3, Integer.MAX_VALUE}) {
            assertFalse("shards=" + badShards,
                    CatalogRouting.isCanonicalSuperRoute("super", "id", badShards, "/try/super/"));
            assertEquals("shards=" + badShards, SUPER_STORE,
                    CatalogRouting.resolveDestination("super", "id", badShards, "/try/super/", null));
            assertEquals("chess shards=" + badShards, CatalogRouting.listingUrl("chess"),
                    CatalogRouting.resolveDestination("chess", "id", badShards, "/try/player/?app=chess", null));
        }
    }

    @Test public void oracle_rejectsSpoofedIdsAndNamespaces() {
        String[] badIds = {"super-clone", "super2", "super_alt", "chess", "SUPER", " super", "super "};
        for (String badId : badIds) {
            assertFalse("id=" + badId,
                    CatalogRouting.isCanonicalSuperRoute(badId, "id", 1, "/try/super/"));
            if (CatalogRouting.validId(badId)) {
                assertEquals("id=" + badId, CatalogRouting.listingUrl(badId),
                        CatalogRouting.resolveDestination(badId, "id", 1, "/try/super/", null));
            } else {
                assertThrows("id=" + badId, IllegalArgumentException.class,
                        () -> CatalogRouting.resolveDestination(badId, "id", 1, "/try/super/", null));
            }
        }
        String[] badNamespaces = {"community", "evil", "g-studio", "ID", " id", "id ", ""};
        for (String badNs : badNamespaces) {
            assertFalse("namespace=" + badNs,
                    CatalogRouting.isCanonicalSuperRoute("super", badNs, 1, "/try/super/"));
            assertEquals("namespace=" + badNs, SUPER_STORE,
                    CatalogRouting.resolveDestination("super", badNs, 1, "/try/super/", null));
        }
    }

    @Test public void oracle_rejectsSpoofedOrNonCanonicalLaunchPaths() {
        String[] badPaths = {
                "/try/super",
                "/try/super/evil",
                "/try/super/index.html",
                "/try/super/?redirect=https://evil.example/",
                "/try/super/?room=lobby",
                "/try/super/#place",
                "/try/super/ ",
                " /try/super/",
                "/try//super/",
                "/try/../super/",
                "/try/%73uper/",
                "https://evil.example/try/super/",
                CatalogRouting.ORIGIN + "/try/super/",
                "//evil.example/try/super/",
                "javascript:alert(1)",
                ""
        };
        for (String badPath : badPaths) {
            assertFalse("path=" + badPath,
                    CatalogRouting.isCanonicalSuperRoute("super", "id", 1, badPath));
            assertEquals("path=" + badPath, SUPER_STORE,
                    CatalogRouting.resolveDestination("super", "id", 1, badPath, null));
        }
    }

    @Test public void oracle_nullInputsFailClosedWithoutNpe() {
        assertFalse(CatalogRouting.isCanonicalSuperRoute(null, "id", 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", null, 1, "/try/super/"));
        assertFalse(CatalogRouting.isCanonicalSuperRoute("super", "id", 1, null));
        assertFalse(CatalogRouting.isCanonicalSuperRoute(null, null, 1, null));

        assertEquals(SUPER_STORE, CatalogRouting.resolveDestination("super", null, 1, "/try/super/", null));
        assertEquals(SUPER_STORE, CatalogRouting.resolveDestination("super", "id", 1, null, null));
        assertEquals(SUPER_STORE, CatalogRouting.resolveDestination("super", null, 1, null, null));
        assertThrows(IllegalArgumentException.class,
                () -> CatalogRouting.resolveDestination(null, "id", 1, "/try/super/", null));

        assertFalse(CatalogRouting.isOfflineEligible(true, null, "app", 1, "/try/player/?app=a", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "a", null, 1, "/try/player/?app=a", null, false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "a", "app", 1, null, null, false));
    }

    @Test public void oracle_preservesRoomAndStandardFirstPartyRoutes() {
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=irc&room=general",
                CatalogRouting.resolveDestination("irc", "id", 1, "/try/player/?app=irc", "general"));
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=phpbb&room=dev-1",
                CatalogRouting.resolveDestination("phpbb", "id", 1, "/try/player/?app=phpbb", "dev-1"));
        assertEquals(CatalogRouting.ORIGIN + "/try/player/?app=chess",
                CatalogRouting.resolveDestination("chess", "id", 1, "/try/player/?app=chess", "ignored"));
        assertEquals(CatalogRouting.ORIGIN + "/try/services/atlas-notes/",
                CatalogRouting.resolveDestination("atlas-notes", "id", 1, "/try/services/atlas-notes/", null));
        assertEquals(CatalogRouting.ORIGIN + "/try/reach/",
                CatalogRouting.resolveDestination("aurora-reach", "id", 1, "/try/reach/", null));
    }

    @Test public void oracle_supportsRoomAndFlagshipAndLengthBoundaries() {
        assertTrue(CatalogRouting.supportsRoom("irc"));
        assertTrue(CatalogRouting.supportsRoom("phpbb"));
        assertFalse(CatalogRouting.supportsRoom("super"));
        assertFalse(CatalogRouting.supportsRoom("chess"));
        assertFalse(CatalogRouting.supportsRoom(null));

        assertTrue(CatalogRouting.isFlagshipLaunch("aurora", "/try/reach/aurora/"));
        assertTrue(CatalogRouting.isFlagshipLaunch("aurora", "/try/realms/aurora.html"));
        assertTrue(CatalogRouting.isFlagshipLaunch("any", "/try/live/"));
        assertFalse(CatalogRouting.isFlagshipLaunch("aurora", "/try/super/"));
        assertFalse(CatalogRouting.isFlagshipLaunch(null, "/try/live/"));
        assertFalse(CatalogRouting.isFlagshipLaunch("aurora", null));

        StringBuilder maxId = new StringBuilder();
        for (int i = 0; i < 256; i++) maxId.append('a');
        assertTrue(CatalogRouting.validId(maxId.toString()));
        assertFalse(CatalogRouting.validId(maxId.toString() + "a"));
        assertFalse(CatalogRouting.validId("-leading"));
        assertFalse(CatalogRouting.validId("_leading"));

        StringBuilder maxRoom = new StringBuilder();
        for (int i = 0; i < 48; i++) maxRoom.append('r');
        assertTrue(CatalogRouting.validRoom(maxRoom.toString()));
        assertFalse(CatalogRouting.validRoom(maxRoom.toString() + "r"));
        assertFalse(CatalogRouting.validRoom("-room"));

        assertFalse(CatalogRouting.isOfflineEligible(true, "chess", "app", 1, "/try/player/?app=chess", "lobby", false));
        assertFalse(CatalogRouting.isOfflineEligible(true, "chess", "app", 1, "/try/player/?app=chess", null, true));
    }
}
