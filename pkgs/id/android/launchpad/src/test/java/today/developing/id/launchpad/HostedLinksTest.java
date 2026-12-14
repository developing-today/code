package today.developing.id.launchpad;

import org.junit.Test;
import java.util.Arrays;
import static org.junit.Assert.*;

public class HostedLinksTest {
    private static final String ROOT = Catalog.ORIGIN + "/try/";
    private static final String DIGEST = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    private static final String NODE = "content%2Fraw-blake3-256." + DIGEST;

    @Test public void publicDestinationsStayInThePlayer() {
        // Oracle: every first-party entry shape can open without leaving the app.
        for (String route : Arrays.asList("#bill-split", "store/?account=1", "store/?publisher=g-studio",
                "player/?app=phpbb&room=books&thread=" + NODE, "graph/?pack=" + NODE, "realms/expedition.html",
                "services/atlas-notes/", "platforms/flight/flock-view/live.html", "reach/", "haven/", "peers/")) {
            assertTrue(route, HostedLinks.page(ROOT + route));
        }
        for (String api : Arrays.asList("store/auth", "store/api?upload=123", "player/apps/chess-web.wasm",
                "community/panel.mjs", "graph/api?room=chat")) {
            assertTrue(api, HostedLinks.resource(ROOT + api));
            assertFalse(api, HostedLinks.page(ROOT + api));
        }
    }

    @Test public void onlyTheExactOriginCanLoadResources() {
        // Oracle: a lookalike or encoded traversal cannot load code, a frame or a document.
        for (String url : Arrays.asList(ROOT + "../", ROOT + "%2e%2e/", ROOT + "/example.org/",
                Catalog.ORIGIN + "@example.org/try/", Catalog.ORIGIN + ".example.org/try/",
                Catalog.ORIGIN + ":8080/try/", ROOT + "store/google.mjs", "https://accounts.google.com/gsi/client",
                "javascript:alert(1)", "file:///tmp/index.html", "content://app/doc", "intent://app/", null)) {
            assertFalse(url, HostedLinks.resource(url));
            assertFalse(url, HostedLinks.page(url));
        }
    }

    @Test public void onlyExactBrowserHandoffsQualifyAndTheTicketIsNeverShared() {
        String url = Catalog.STORE + "?android=" + DIGEST;
        assertTrue(HostedLinks.handoff(url));
        assertEquals(Catalog.STORE, HostedLinks.share(url));
        for (String invalid : Arrays.asList(url + "1", url + "&room=general", url + "#x", url.toUpperCase(),
                url.substring(0, url.length() - 1), "https://example.org/?android=" + DIGEST)) {
            assertFalse(HostedLinks.handoff(invalid));
        }
    }

    @Test public void appLinksOpenTheSamePublicDestinationsThatWeShare() {
        assertEquals(Catalog.STORE, HostedLinks.incoming(Catalog.ORIGIN));
        assertEquals(Catalog.STORE, HostedLinks.incoming(Catalog.ORIGIN + "/"));
        assertEquals(ROOT, HostedLinks.incoming(Catalog.ORIGIN + "/try"));
        for (String url : Arrays.asList(HostedLinks.PAGES, HostedLinks.PROFILE, HostedLinks.APPEARANCE,
                ROOT + "pages/?id=" + DIGEST.substring(0, 32), ROOT + "community/?id=u-" + DIGEST,
                ROOT + "player/?app=pacifism&seed=18446744073709551615&walls=safe",
                ROOT + "player/?app=irc&room=chat", ROOT + "graph/?pack=" + NODE)) {
            String dirty = url + (url.contains("?") ? "&" : "?") + "invite=secret&token=secret#private";
            assertEquals(url, HostedLinks.incoming(dirty));
            assertEquals(url, HostedLinks.share(dirty));
            assertEquals(url, HostedLinks.incoming(HostedLinks.share(url)));
        }
    }

    @Test public void exportedLinksCannotInitiateAccountActionsOrReachOtherOrigins() {
        // The manifest filters ordinary browser clicks. Explicit intents bypass those filters.
        for (String invalid : Arrays.asList(null, "intent://example.org/try/",
                Catalog.ORIGIN.replace("https:", "http:") + "/try/",
                Catalog.ORIGIN + "@evil.example/try/", Catalog.ORIGIN + ".evil.example/try/",
                Catalog.ORIGIN + ":444/try/", Catalog.ORIGIN + "/version", ROOT + "%2e%2e/",
                ROOT + "store/auth", ROOT + "player/profile", ROOT + "store/?native-google=1",
                ROOT + "store/?pair=1", ROOT + "store/?android=" + DIGEST,
                ROOT + "store/?android=" + DIGEST + "&id=chess", ROOT + "pages/?id=foo",
                ROOT + "pages/?id=" + DIGEST, ROOT + "community/?id=" + DIGEST,
                ROOT + "community/?id=u-" + DIGEST + "&id=u-" + DIGEST)) {
            assertNull(invalid, HostedLinks.incoming(invalid));
        }
        assertEquals(Catalog.STORE, HostedLinks.incoming(Catalog.STORE + "?account=1&connected=1"));
        assertFalse(HostedLinks.accountPage(HostedLinks.PROFILE));
        assertFalse(HostedLinks.accountPage(Catalog.STORE + "?android=" + DIGEST));
        assertTrue(HostedLinks.accountPage(Catalog.STORE + "?account=1"));
    }

    @Test public void veryDeepOrOversizeIntentsStayBounded() {
        StringBuilder route = new StringBuilder(ROOT);
        for (int i = 0; i < 3000; ++i) route.append("x/");
        assertNull(HostedLinks.incoming(route + "profile"));
        route.append(route.toString());
        assertNull(HostedLinks.incoming(route.toString()));
    }

    @Test public void onlySharePacifismSettingsAsACompleteValidPair() {
        String arena = ROOT + "player/?app=pacifism";
        for (String partial : Arrays.asList("&walls=safe", "&seed=7", "&seed=-1&walls=safe",
                "&seed=18446744073709551616&walls=safe", "&seed=1&walls=other")) {
            assertEquals(arena, HostedLinks.incoming(arena + partial));
        }
        String deal = arena + "&seed=0&walls=classic";
        assertEquals(deal, HostedLinks.incoming(deal));
    }

    @Test public void sharingRebuildsPublicCoordinatesOnly() {
        // Oracle: the invitation, device route and session parameters never appear in shared text.
        for (String route : Arrays.asList("store/?id=chess", "store/?publisher=g-studio", "graph/?pack=" + NODE,
                "player/?app=irc&room=books", "player/?app=phpbb&room=books&thread=" + NODE,
                "platforms/?id=roc-world")) {
            assertEquals(ROOT + route, HostedLinks.share(ROOT + route + "&account=1&invite=secret&dns=x#local"));
        }
        assertEquals(ROOT + "#unit-price", HostedLinks.share(ROOT + "?account=1#unit-price"));
        assertEquals(Catalog.STORE, HostedLinks.share(Catalog.STORE + "?id=one&id=two"));
        assertNull(HostedLinks.share("https://example.org/try/store/?id=chess"));
    }
}
