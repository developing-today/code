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

    @Test public void incomingPreviewDescribesPublicTargetsWithoutRawQueryOrFragment() {
        String player = ROOT + "player/?app=checkers";
        HostedLinks.LinkPreview ready = HostedLinks.previewIncoming(player + "&token=secret#private");
        assertNotNull(ready);
        assertEquals(player, ready.url());
        assertEquals(Catalog.ORIGIN, ready.origin());
        assertEquals("App: checkers", ready.targetLabel());

        HostedLinks.LinkPreview compact = HostedLinks.previewIncoming("id:app/checkers?ns=team");
        assertNotNull(compact);
        assertEquals(HostedLinks.incoming("id:app/checkers?ns=team"), compact.url());
        assertEquals(Catalog.ORIGIN, compact.origin());
        assertFalse(compact.targetLabel().contains("ns=team"));

        HostedLinks.LinkPreview directory = HostedLinks.previewIncoming(ROOT + "graph/?pack=" + NODE);
        assertNotNull(directory);
        assertEquals("Launchpad page: /try/graph/", directory.targetLabel());
    }

    @Test public void incomingPreviewDoesNotTurnAnExternalOrAccountLinkIntoAnAction() {
        for (String blocked : Arrays.asList("https://example.test/try/store/",
                Catalog.STORE + "?android=" + DIGEST, Catalog.STORE + "?pair=1",
                Catalog.STORE + "?native-google=1", "id:x?token=secret")) {
            assertNull(blocked, HostedLinks.previewIncoming(blocked));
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
        assertFalse(HostedLinks.accountPage(null));
        assertFalse(HostedLinks.player(null));
        assertNull(HostedLinks.canonical(null));
        assertNull(HostedLinks.canonical("https:opaque-without-authority"));
        assertEquals(Catalog.STORE, HostedLinks.canonical(Catalog.ORIGIN + "/try/store/index.html"));
    }

    @Test public void compactLinksGoOnlyToTheStoreConfirmationFragment() throws Exception {
        String prefix = Catalog.STORE + "#open=";
        for (String id : Arrays.asList("id:checkers", "id:app/checkers", "id:app:checkers", "id:user/u-" + DIGEST,
                "id:u/Check", "id:page/" + DIGEST.substring(0, 32), "id:u/Two%20Words?ns=team&prefix=abc",
                "id:app/checkers?ns=team#part-2")) {
            String url = HostedLinks.incoming(id);
            assertNotNull(id, url);
            assertTrue(url.startsWith(prefix));
            assertNull(java.net.URI.create(url).getRawQuery());
            assertEquals(id, java.net.URLDecoder.decode(url.substring(prefix.length()), "UTF-8"));
            assertEquals(url, HostedLinks.incoming(url));
            assertEquals(url, HostedLinks.share(url));
            assertFalse(HostedLinks.handoff(url));
            assertFalse(HostedLinks.page(id));
            assertFalse(HostedLinks.resource(id));
        }
        assertEquals(prefix + "id%3Au%2FTwo%2520Words%3Fns%3Dteam%26prefix%3Dabc",
                HostedLinks.incoming("id:u/Two%20Words?ns=team&prefix=abc"));
        String exact = "id:x" + ":".repeat(4092);
        String large = HostedLinks.incoming(exact);
        assertTrue(HostedLinks.page(large));
        assertEquals(large, HostedLinks.share(large));
        assertNull(HostedLinks.incoming(exact + "a"));
        assertNull(HostedLinks.incoming("id:x" + "é".repeat(2047)));
    }

    @Test public void compactLinksRejectLegacyAuthoritiesOtherSchemesAndSensitiveData() {
        for (String bad : Arrays.asList("id:", "id://user/test", "id:/store", "id:app//checkers", "id:a%2F%2Fb",
                "id:a%5Cb", "id:x\n", "id:x%0D", "id:x#%00", "id:x%ff", "id:x%ZZ", "id:x@y", "id:x?token=123",
                "id:x?%70air=1", "id:x?android=" + DIGEST, "id:x#secret=hidden", "id:x?native-google=1",
                "other:checkers", "intent:app/checkers", "javascript:void(0)", "data:text/plain,hello",
                Catalog.STORE + "#open=id%3A%2F%2Fhost", Catalog.STORE + "#open=id%3Ax%3Fauth%3Da",
                Catalog.STORE + "#open=javascript%3Aalert%281%29")) {
            assertNull(bad, HostedLinks.incoming(bad));
        }
        assertEquals(Catalog.STORE, HostedLinks.share(Catalog.STORE + "?account=1#open=id%3Acheckers"));
        assertEquals(Catalog.STORE, HostedLinks.share(Catalog.STORE + "#private"));
    }

    @Test public void directoryAliasesRetainPublicCoordinatesButNotPrivateState() {
        for (String path : Arrays.asList("pages", "community", "store", "graph", "player", "platforms")) {
            String query = path.equals("pages") ? "?id=" + DIGEST.substring(0, 32)
                    : path.equals("community") ? "?id=u-" + DIGEST
                    : path.equals("graph") ? "?pack=" + NODE
                    : path.equals("player") ? "?app=irc&room=books" : "?id=chess";
            for (String alias : Arrays.asList(ROOT + path, ROOT + path + "/index.html")) {
                String link = alias + query + "&token=private#local";
                String expected = ROOT + path + "/" + query;
                assertEquals(link, expected, HostedLinks.incoming(link));
                assertEquals(link, expected, HostedLinks.share(link));
            }
        }
        assertEquals(Catalog.STORE + "?id=chess", HostedLinks.incoming(Catalog.ORIGIN + "/?id=chess"));
        assertEquals(ROOT + "#chess", HostedLinks.incoming(ROOT + "index.html#chess"));
        assertTrue(HostedLinks.pages(ROOT + "pages/index.html?id=" + DIGEST.substring(0, 32)));
        assertFalse(HostedLinks.pages(ROOT + "pages/api"));
        assertEquals(ROOT + "realms/hollow", HostedLinks.incoming(ROOT + "realms/hollow"));
        for (String link : Arrays.asList(ROOT + "pages?id=bad", ROOT + "community/index.html?id=bad",
                ROOT + "store?android=" + DIGEST, ROOT + "store/index.html?native-google=1",
                ROOT + "pages/api", ROOT + "pages%2findex.html", ROOT + "pages/../store",
                ROOT + "pages//index.html", ROOT + "unknown", "https://example.org/try/pages")) {
            assertNull(link, HostedLinks.incoming(link));
        }
    }

    @Test public void onlyPagesCanLoadBoundedInlineRasterSubresources() {
        String png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
        String jpeg = "data:image/jpeg;base64,/9j/4AAQSkZJRgABAQAAAQABAAD/2Q==";
        for (String image : Arrays.asList(png, jpeg)) {
            assertTrue(HostedLinks.embeddedImage(HostedLinks.PAGES + "?id=" + DIGEST.substring(0, 32), image, false));
            assertFalse(HostedLinks.embeddedImage(HostedLinks.PAGES, image, true));
            assertFalse(HostedLinks.embeddedImage(Catalog.STORE, image, false));
            assertFalse(HostedLinks.resource(image));
            assertNull(HostedLinks.incoming(image));
        }
        for (String image : Arrays.asList("data:text/html;base64,PHNjcmlwdD4=", "data:image/svg+xml,<svg/>",
                png.replace("png", "jpeg"), png.replace("AAAA", "AA!!"), png + "a",
                jpeg.substring(0, jpeg.length() - 2) + "A".repeat(200002), null)) {
            assertFalse(HostedLinks.embeddedImage(HostedLinks.PAGES, image, false));
        }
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

    @Test public void irohRelayPingAllowsOnlyKnownRelaysFromHostedPages() {
        String hosted = Catalog.ORIGIN + "/try/player/?app=irc";
        for (String relay : new String[]{
                "https://use1-1.relay.n0.iroh.link/ping",
                "https://usw1-1.relay.n0.iroh.link/ping",
                "https://euc1-1.relay.n0.iroh.link/ping",
                "https://aps1-1.relay.n0.iroh.link/ping"
        }) {
            assertTrue(relay, HostedLinks.irohRelayPing(hosted, relay));
            assertFalse(relay, HostedLinks.irohRelayPing("https://example.org/", relay));
            assertFalse(relay, HostedLinks.irohRelayPing(Catalog.STORE + "?android=" + DIGEST, relay));
        }
        assertFalse(HostedLinks.irohRelayPing(hosted, "http://use1-1.relay.n0.iroh.link/ping"));
        assertFalse(HostedLinks.irohRelayPing(hosted, "https://use1-1.relay.n0.iroh.link/other"));
        assertFalse(HostedLinks.irohRelayPing(hosted, "https://evil.example/ping"));
        assertFalse(HostedLinks.irohRelayPing(hosted, "https://user@use1-1.relay.n0.iroh.link/ping"));
        assertFalse(HostedLinks.irohRelayPing(hosted, "https://use1-1.relay.n0.iroh.link:8443/ping"));
        assertFalse(HostedLinks.irohRelayPing(hosted, "https://use1-1.relay.n0.iroh.link/ping?leak=1"));
        assertFalse(HostedLinks.irohRelayPing(hosted, "https://use1-1.relay.n0.iroh.link/ping?token=secret"));
        assertFalse(HostedLinks.irohRelayPing(hosted, "https://use1-1.relay.n0.iroh.link/ping#frag"));
        assertFalse(HostedLinks.irohRelayPing(hosted, null));
    }

    @Test public void superDirectoryAliasCanonicalizesAndPortZeroIsRejected() {
        assertEquals(ROOT + "super/", HostedLinks.canonical(ROOT + "super"));
        assertEquals(ROOT + "super/", HostedLinks.incoming(ROOT + "super?token=secret#local"));
        assertEquals(ROOT + "super/", HostedLinks.share(ROOT + "super/index.html?invite=1"));
        assertNotNull(HostedLinks.https(Catalog.ORIGIN + ":443/try/"));
        assertNull(HostedLinks.https(Catalog.ORIGIN + ":0/try/"));
        assertNull(HostedLinks.https("https://example.org:0/try/"));
    }
}
