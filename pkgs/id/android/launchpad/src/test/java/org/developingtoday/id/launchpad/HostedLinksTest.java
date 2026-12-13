package org.developingtoday.id.launchpad;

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
