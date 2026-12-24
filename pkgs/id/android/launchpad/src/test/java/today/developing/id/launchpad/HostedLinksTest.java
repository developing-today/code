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

    @Test public void runKeysAreAnExactSameOriginResourceOnly() {
        String path = "/.well-known/id-run-keys.json";
        assertTrue(HostedLinks.resource(Catalog.ORIGIN + path));
        assertFalse(HostedLinks.page(Catalog.ORIGIN + path));
        for (String other : Arrays.asList(Catalog.ORIGIN + path + "/", Catalog.ORIGIN + path + ".js",
                "https://example.org" + path, Catalog.ORIGIN + "/.well-known/keys.json")) {
            assertFalse(other, HostedLinks.resource(other));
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
        String exact = "id:x" + repeat(":", 4092);
        String large = HostedLinks.incoming(exact);
        assertTrue(HostedLinks.page(large));
        assertEquals(large, HostedLinks.share(large));
        assertNull(HostedLinks.incoming(exact + "a"));
        assertNull(HostedLinks.incoming("id:x" + repeat("é", 2047)));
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
                jpeg.substring(0, jpeg.length() - 2) + repeat("A", 200002), null)) {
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
                "https://aps1-1.relay.n0.iroh.link/ping",
                "https://relay.security.cab/ping"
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

    @Test public void previewLinkClassifiesInLaunchpadCompactAndAppLinks() {
        // Oracle: valid id: and Launchpad links resolve to IN_LAUNCHPAD with explicit confirm required
        // and never expose raw query parameters or fragments in the card summary.
        HostedLinks.LinkPreview compact = HostedLinks.previewLinkString("id:app/checkers?ns=team#local");
        assertEquals(HostedLinks.LinkKind.IN_LAUNCHPAD, compact.kind);
        assertEquals(Catalog.ORIGIN, compact.origin);
        assertEquals("checkers", compact.targetApp);
        assertEquals(HostedLinks.incoming("id:app/checkers?ns=team#local"), compact.canonicalUrl);
        assertTrue(compact.requiresExplicitConfirm);
        assertTrue(compact.canOpen());
        assertFalse(compact.summary.contains("ns=team"));
        assertFalse(compact.summary.contains("local"));

        HostedLinks.LinkPreview player = HostedLinks.previewLinkString(ROOT + "player/?app=pacifism&token=secret");
        assertEquals(HostedLinks.LinkKind.IN_LAUNCHPAD, player.kind);
        assertEquals(ROOT + "player/?app=pacifism", player.canonicalUrl);
        assertEquals("pacifism", player.targetApp);
        assertEquals(Catalog.ORIGIN, player.origin);
        assertTrue(player.requiresExplicitConfirm);
        assertTrue(player.canOpen());
        assertEquals("App: pacifism", player.summary);

        HostedLinks.LinkPreview store = HostedLinks.previewLinkString(Catalog.ORIGIN + "/try/store?id=chess");
        assertEquals(HostedLinks.LinkKind.IN_LAUNCHPAD, store.kind);
        assertEquals(Catalog.STORE + "?id=chess", store.canonicalUrl);
        assertEquals("chess", store.targetApp);
        assertTrue(store.requiresExplicitConfirm);

        HostedLinks.LinkPreview hashApp = HostedLinks.previewLinkString(ROOT + "#bill-split");
        assertEquals(HostedLinks.LinkKind.IN_LAUNCHPAD, hashApp.kind);
        assertEquals("bill-split", hashApp.targetApp);
        assertTrue(hashApp.requiresExplicitConfirm);
    }

    @Test public void previewLinkFlagsNonGetAndCrossOriginRedirectsForConfirmation() {
        // Oracle: non-GET markers and cross-origin redirects never auto-execute and are stripped from canonicalUrl.
        for (String methodLink : Arrays.asList(
                ROOT + "player/?app=checkers&method=POST",
                ROOT + "player/?app=checkers&method=DELETE")) {
            HostedLinks.LinkPreview preview = HostedLinks.previewLinkString(methodLink);
            assertEquals(methodLink, HostedLinks.LinkKind.IN_LAUNCHPAD, preview.kind);
            assertTrue(methodLink, preview.requiresExplicitConfirm);
            assertTrue(methodLink, preview.summary.contains("non-GET"));
            assertFalse(methodLink, preview.canonicalUrl.contains("method="));
        }

        // Duplicate or empty query parameters fail closed as INVALID so they can never open.
        for (String ambiguousLink : Arrays.asList(
                ROOT + "player/?app=checkers&method=POST&method=GET",
                ROOT + "store/?id=chess&method=")) {
            HostedLinks.LinkPreview preview = HostedLinks.previewLinkString(ambiguousLink);
            assertEquals(ambiguousLink, HostedLinks.LinkKind.INVALID, preview.kind);
            assertTrue(ambiguousLink, preview.requiresExplicitConfirm);
            assertFalse(ambiguousLink, preview.canOpen());
            assertNull(ambiguousLink, preview.canonicalUrl);
        }

        HostedLinks.LinkPreview compactNonGet = HostedLinks.previewLinkString("id:app/checkers?method=POST");
        assertEquals(HostedLinks.LinkKind.IN_LAUNCHPAD, compactNonGet.kind);
        assertTrue(compactNonGet.requiresExplicitConfirm);
        assertTrue(compactNonGet.summary.contains("non-GET"));

        for (String redirectLink : Arrays.asList(
                ROOT + "store/?id=chess&redirect=https%3A%2F%2Fevil.example%2Fphish",
                ROOT + "store/?id=chess&next=%2F%2Fevil.example%2Fsteal",
                ROOT + "store/?id=chess&url=javascript%3Aalert(1)",
                ROOT + "store/?id=chess&return_to=https://evil.example/")) {
            HostedLinks.LinkPreview preview = HostedLinks.previewLinkString(redirectLink);
            assertEquals(redirectLink, HostedLinks.LinkKind.IN_LAUNCHPAD, preview.kind);
            assertTrue(redirectLink, preview.requiresExplicitConfirm);
            assertTrue(redirectLink, preview.summary.contains("redirect"));
            assertFalse(redirectLink, preview.canonicalUrl.contains("evil.example"));
        }

        // Same-origin relative redirect is not flagged as cross-origin.
        HostedLinks.LinkPreview sameOrigin = HostedLinks.previewLinkString(ROOT + "store/?id=chess&next=/try/graph/");
        assertEquals(HostedLinks.LinkKind.IN_LAUNCHPAD, sameOrigin.kind);
        assertFalse(sameOrigin.summary.contains("redirect"));
    }

    @Test public void previewLinkClassifiesHandoffAndExternalAndRejectsInvalidSchemes() {
        // Oracle: HANDOFF hides tickets and requires confirm; EXTERNAL strips query/fragment;
        // INVALID can never open.
        String pairingUrl = Catalog.STORE + "?android=" + DIGEST;
        HostedLinks.LinkPreview pairing = HostedLinks.previewLinkString(pairingUrl);
        assertEquals(HostedLinks.LinkKind.HANDOFF, pairing.kind);
        assertEquals(Catalog.ORIGIN, pairing.origin);
        assertEquals("pairing", pairing.targetApp);
        assertTrue(pairing.requiresExplicitConfirm);
        assertFalse(pairing.summary.contains(DIGEST));

        for (String actionUrl : Arrays.asList(Catalog.STORE + "?pair=1",
                ROOT + "store?pair=1", Catalog.STORE + "?native-google=1")) {
            HostedLinks.LinkPreview preview = HostedLinks.previewLinkString(actionUrl);
            assertEquals(actionUrl, HostedLinks.LinkKind.HANDOFF, preview.kind);
            assertEquals(actionUrl, Catalog.STORE, preview.canonicalUrl);
            assertTrue(actionUrl, preview.requiresExplicitConfirm);
        }

        HostedLinks.LinkPreview ext = HostedLinks.previewLinkString("https://example.org/docs/guide?token=secret#top");
        assertEquals(HostedLinks.LinkKind.EXTERNAL, ext.kind);
        assertEquals("https://example.org", ext.origin);
        assertEquals("https://example.org/docs/guide", ext.canonicalUrl);
        assertNull(ext.targetApp);
        assertTrue(ext.requiresExplicitConfirm);
        assertTrue(ext.canOpen());
        assertFalse(ext.summary.contains("secret"));
        assertFalse(ext.summary.contains("top"));

        HostedLinks.LinkPreview extMethod = HostedLinks.previewLinkString("https://example.org/submit?method=POST");
        assertEquals(HostedLinks.LinkKind.EXTERNAL, extMethod.kind);
        assertTrue(extMethod.requiresExplicitConfirm);
        assertTrue(extMethod.summary.contains("non-GET"));

        for (String bad : Arrays.asList(null, "", "   ", "javascript:alert(1)", "file:///etc/passwd",
                "data:text/html,<script>", "content://provider/doc", "intent://example.org/",
                "http://id-launchpad.developing-today.workers.dev/try/",
                Catalog.ORIGIN + "@evil.example/try/", Catalog.ORIGIN + ":8443/try/store/",
                Catalog.STORE + "?android=short", Catalog.STORE + "?android=" + DIGEST + "&room=chat",
                "https://user:pass@example.org/", "https://example.org/\n", "id:", "id://evil", "id:x?token=secret",
                ROOT + "pages/?id=bad", ROOT + "store/google.mjs")) {
            HostedLinks.LinkPreview preview = HostedLinks.previewLinkString(bad);
            assertEquals(String.valueOf(bad), HostedLinks.LinkKind.INVALID, preview.kind);
            assertTrue(String.valueOf(bad), preview.requiresExplicitConfirm);
            assertFalse(String.valueOf(bad), preview.canOpen());
            assertNull(String.valueOf(bad), preview.canonicalUrl);
        }

        HostedLinks.LinkPreview nullUri = HostedLinks.previewLink(null);
        assertEquals(HostedLinks.LinkKind.INVALID, nullUri.kind);
        assertFalse(nullUri.canOpen());
        assertTrue(nullUri.requiresExplicitConfirm);
    }

    @Test public void classifyHandoffReturnCoversAllOutcomesAndRejectsUnsafeRetryUrls() {
        // Oracle: expired/cancelled/failed returns carry typed messages and only same-origin retry URLs;
        // success/none carry no retry action; error markers override connected=1.
        String account = Catalog.STORE + "?account=1";
        String pairing = Catalog.STORE + "?android=" + DIGEST;

        HostedLinks.HandoffNotice none = HostedLinks.classifyHandoffReturnString(account, pairing);
        assertEquals(HostedLinks.HandoffOutcome.NONE, none.outcome);
        assertFalse(none.canRetry);
        assertNull(none.retryUrl);

        assertEquals(HostedLinks.HandoffOutcome.NONE, HostedLinks.classifyHandoffReturn(null, pairing).outcome);
        assertEquals(HostedLinks.HandoffOutcome.NONE, HostedLinks.classifyHandoffReturnString("", pairing).outcome);

        for (String okUrl : Arrays.asList(account + "&connected=1", account + "&handoff=approved",
                account + "&status=ok", account + "&result=completed")) {
            HostedLinks.HandoffNotice ok = HostedLinks.classifyHandoffReturnString(okUrl, pairing);
            assertEquals(okUrl, HostedLinks.HandoffOutcome.SUCCESS, ok.outcome);
            assertFalse(okUrl, ok.canRetry);
            assertNull(okUrl, ok.retryUrl);
        }

        for (String expiredUrl : Arrays.asList(account + "&handoff=expired", account + "&error=expired",
                account + "&status=timeout", account + "&expired", account + "&connected=1&error=expired")) {
            HostedLinks.HandoffNotice expired = HostedLinks.classifyHandoffReturnString(expiredUrl, pairing);
            assertEquals(expiredUrl, HostedLinks.HandoffOutcome.EXPIRED, expired.outcome);
            assertTrue(expiredUrl, expired.canRetry);
            assertEquals(expiredUrl, pairing, expired.retryUrl);
            assertFalse(expiredUrl, expired.message.isEmpty());
        }

        for (String cancelledUrl : Arrays.asList(account + "&handoff=cancelled", account + "&status=canceled",
                account + "&error=access_denied", account + "&reason=declined", account + "&cancelled")) {
            HostedLinks.HandoffNotice cancelled = HostedLinks.classifyHandoffReturnString(cancelledUrl, pairing);
            assertEquals(cancelledUrl, HostedLinks.HandoffOutcome.CANCELLED, cancelled.outcome);
            assertTrue(cancelledUrl, cancelled.canRetry);
            assertEquals(cancelledUrl, pairing, cancelled.retryUrl);
            assertTrue(cancelledUrl, cancelled.message.toLowerCase(java.util.Locale.ROOT).contains("cancelled"));
        }

        for (String failedUrl : Arrays.asList(account + "&handoff=failed", account + "&error=invalid_ticket",
                account + "&status=server_error", account + "&error=unexpected_failure",
                account + "&handoff=expired&retry=https://evil.example/")) {
            HostedLinks.HandoffNotice failed = HostedLinks.classifyHandoffReturnString(failedUrl, pairing);
            assertNotEquals(failedUrl, HostedLinks.HandoffOutcome.SUCCESS, failed.outcome);
            assertNotEquals(failedUrl, HostedLinks.HandoffOutcome.NONE, failed.outcome);
            assertTrue(failedUrl, failed.canRetry);
            assertEquals(failedUrl, pairing, failed.retryUrl);
        }

        // Cross-origin return with an active handoff must never report SUCCESS.
        HostedLinks.HandoffNotice crossReturn = HostedLinks.classifyHandoffReturnString(
                "https://evil.example/callback?connected=1", pairing);
        assertEquals(HostedLinks.HandoffOutcome.FAILED, crossReturn.outcome);
        assertTrue(crossReturn.canRetry);
        assertEquals(pairing, crossReturn.retryUrl);

        // Cross-origin return without an active handoff is NONE.
        assertEquals(HostedLinks.HandoffOutcome.NONE,
                HostedLinks.classifyHandoffReturnString("https://evil.example/callback", null).outcome);

        // Unsafe or cross-origin retry URLs are always rejected.
        for (String badRetry : Arrays.asList(null, "", "https://evil.example/?android=" + DIGEST,
                "javascript:alert(1)", "http://id-launchpad.developing-today.workers.dev/try/store/?account=1",
                Catalog.ORIGIN + "@evil.example/try/store/",
                Catalog.STORE + "?account=1&redirect=https://evil.example/",
                Catalog.STORE + "?account=1&method=POST")) {
            assertNull(String.valueOf(badRetry), HostedLinks.safeHandoffRetryUrl(badRetry));
            HostedLinks.HandoffNotice notice = HostedLinks.classifyHandoffReturnString(
                    account + "&handoff=failed", badRetry);
            assertEquals(HostedLinks.HandoffOutcome.FAILED, notice.outcome);
            assertNull(String.valueOf(badRetry), notice.retryUrl);
            assertFalse(String.valueOf(badRetry), notice.canRetry);
        }

        // Canonical Launchpad account page is permitted as a retry URL.
        String canonicalRetry = HostedLinks.safeHandoffRetryUrl(Catalog.ORIGIN + "/try/store/index.html?account=1");
        assertEquals(account, canonicalRetry);
    }

    @Test public void relayHostAllowlistSameOriginAndNoticePredicatesMatchContract() {
        // Four public n0 relays plus the ID relay that hosts browser games (commit 9e09215ad7).
        assertEquals(5, HostedLinks.irohRelayPingHosts().size());
        assertTrue(HostedLinks.isIrohRelayHost("use1-1.relay.n0.iroh.link"));
        assertTrue(HostedLinks.isIrohRelayHost("relay.security.cab"));
        assertFalse(HostedLinks.isIrohRelayHost("evil.relay.security.cab"));
        assertTrue(HostedLinks.isIrohRelayHost("aps1-1.relay.n0.iroh.link"));
        assertFalse(HostedLinks.isIrohRelayHost(null));
        assertFalse(HostedLinks.isIrohRelayHost("USE1-1.relay.n0.iroh.link"));
        assertFalse(HostedLinks.isIrohRelayHost("evil.relay.n0.iroh.link"));

        assertTrue(HostedLinks.isSameOrigin(Catalog.STORE));
        assertFalse(HostedLinks.isSameOrigin(Catalog.ORIGIN + ":8080/try/"));
        assertFalse(HostedLinks.isSameOrigin("https://example.org/try/"));
        assertFalse(HostedLinks.isSameOrigin(null));

        HostedLinks.LinkPreview ext = HostedLinks.previewLinkString("https://example.org/docs");
        assertTrue(ext.isExternal());
        assertFalse(ext.isHandoff());

        HostedLinks.LinkPreview pair = HostedLinks.previewLinkString(Catalog.STORE + "?android=" + DIGEST);
        assertTrue(pair.isHandoff());
        assertFalse(pair.isExternal());

        HostedLinks.HandoffNotice ok = HostedLinks.classifyHandoffReturnString(
                Catalog.STORE + "?account=1&connected=1", Catalog.STORE + "?android=" + DIGEST);
        assertTrue(ok.isSuccess());
        assertFalse(ok.isFailure());

        HostedLinks.HandoffNotice expired = HostedLinks.classifyHandoffReturnString(
                Catalog.STORE + "?account=1&expired=1", Catalog.STORE + "?android=" + DIGEST);
        assertFalse(expired.isSuccess());
        assertTrue(expired.isFailure());
    }

    private static String repeat(String value, int count) {
        StringBuilder out = new StringBuilder(value.length() * count);
        for (int i = 0; i < count; i++) out.append(value);
        return out.toString();
    }
}
