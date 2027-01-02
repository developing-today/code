package today.developing.id.launchpad;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;

import java.util.List;

import static org.junit.Assert.*;

/** JVM oracles cover guest discovery, trusted routes, share round trips and room compatibility. */
public class CatalogTest {
    private JSONObject listing(String id) throws JSONException {
        return new JSONObject().put("id", id).put("name", id).put("title", "Game " + id)
                .put("namespace", "id").put("kind", "app").put("version", "1.0")
                .put("launch", "/try/player/?app=" + id);
    }

    @Test public void publicSnapshotRetainsNoAccountEnvelope() throws JSONException {
        JSONObject source = new JSONObject().put("actor", new JSONObject()).put("library", new JSONArray())
                .put("groups", new JSONArray()).put("listings", new JSONArray().put(listing("test")))
                .put("aliases", new JSONObject().put("editor", "test"));
        JSONObject cached = Catalog.publicSnapshot(source, 123L);
        assertEquals(3, cached.length());
        assertEquals(123L, cached.getLong("updated"));
        assertEquals("test", cached.getJSONObject("aliases").getString("editor"));
        assertEquals("test", cached.getJSONArray("listings").getJSONObject(0).getString("id"));
        source.getJSONArray("listings").put(listing("test"));
        assertThrows(JSONException.class, () -> Catalog.publicSnapshot(source, 0L));
        assertThrows(JSONException.class, () -> Catalog.bundled(new JSONArray()));
    }

    @Test public void packagedSeedResolvesServicesAndModules() throws JSONException {
        JSONObject seed = Catalog.bundled(new JSONArray().put(listing("chess"))
                .put(listing("atlas-notes").put("service", true)));
        JSONArray list = seed.getJSONArray("listings");
        assertEquals(Catalog.ORIGIN + "/try/player/?app=chess", Catalog.destination(list.getJSONObject(0), null));
        assertEquals(Catalog.ORIGIN + "/try/services/atlas-notes/", Catalog.destination(list.getJSONObject(1), null));
    }

    @Test public void packagedAliasesKeepOriginalListingIds() throws JSONException {
        JSONObject seed = Catalog.bundled(new JSONArray().put(listing("irc"))
                .put(listing("phpbb")).put(listing("obsidian")));
        assertEquals("irc", Catalog.shared(seed, Catalog.STORE + "?alias=chat").id);
        assertEquals("phpbb", Catalog.shared(seed, Catalog.STORE + "?alias=forums").id);
        assertEquals("obsidian", Catalog.shared(seed, Catalog.STORE + "?alias=vault").id);
        assertEquals("obsidian", Catalog.shared(seed, Catalog.STORE + "?alias=obsidian").id);
        assertEquals("Forums", seed.getJSONArray("listings").getJSONObject(1).getString("title"));
    }

    @Test public void searchCombinesTokensAcrossFieldsAndRespectsFilters() throws JSONException {
        JSONObject chess = listing("chess").put("platforms", new JSONArray().put("Roc HTML"))
                .put("optional", new JSONArray().put("players")).put("featured", true);
        assertTrue(Catalog.matches(chess, "CHESS  hTmL Players", "Featured"));
        assertFalse(Catalog.matches(chess, "chess", "Community"));
        assertFalse(Catalog.matches(chess, "html", "Platforms"));
        assertFalse(Catalog.matches(chess, "chess two", "Apps"));
    }

    @Test public void platformDisplayNamesAndLabelsDeduplicateAndStaySearchable() throws JSONException {
        assertEquals("Web Runtime", Catalog.platformDisplayName("web-wasm"));
        assertEquals("Web", Catalog.platformDisplayName("roc-web-wasm"));
        assertEquals("Plaza World", Catalog.platformDisplayName("roc-world"));
        assertEquals("Pure World", Catalog.platformDisplayName("roc-world-pure"));
        assertEquals("Terminal", Catalog.platformDisplayName("roc-stdio"));
        assertEquals("HTML", Catalog.platformDisplayName("roc-html"));
        assertEquals("Gopher", Catalog.platformDisplayName("roc-gopher"));
        assertEquals("Gemini", Catalog.platformDisplayName("roc-gemini"));
        assertEquals("Telnet", Catalog.platformDisplayName("roc-telnet"));
        assertEquals("SSH", Catalog.platformDisplayName("roc-ssh"));
        JSONObject item = listing("chess").put("platforms",
                new JSONArray().put("Web").put("roc-web-wasm").put("roc-world").put("roc-ssh"));
        assertEquals("Web · Plaza World · SSH", Catalog.platformLabels(item));
        assertTrue(Catalog.matches(item, "plaza world", "All"));
        assertTrue(Catalog.matches(item, "roc-world", "All"));
        JSONObject stale = new JSONObject().put("actor", new JSONObject())
                .put("listings", new JSONArray()
                        .put(listing("roc-world").put("title", "Roc World").put("kind", "platform"))
                        .put(listing("web-wasm").put("title", "Roc Web Platform").put("kind", "platform")));
        JSONObject snap = Catalog.publicSnapshot(stale, 1L);
        assertEquals("Plaza World", snap.getJSONArray("listings").getJSONObject(0).getString("title"));
        assertEquals("Web Runtime", snap.getJSONArray("listings").getJSONObject(1).getString("title"));
    }

    @Test public void viewStateRoundTripsFilterAndScrollForEveryCatalogShape() throws JSONException {
        // Oracle for #25999: a save/restore round trip preserves the search
        // text, the tab filter and the scroll position for empty, filtered
        // and unfiltered catalogs.
        JSONObject chess = listing("chess").put("featured", true);
        // Chat is now a Featured pick. Keep one ordinary listing in this fixture.
        JSONObject ordinary = listing("notes-example");
        List<JSONObject> all = List.of(chess, ordinary);
        // Empty catalog: nothing to scroll to, whatever was saved.
        assertEquals(-1, new Catalog.ViewState("chess", "Apps", 3, -12).restorePosition(0));
        // Unfiltered: the exact position and pixel offset survive.
        Catalog.ViewState plain = new Catalog.ViewState("", "All", 1, -12);
        assertEquals(2, countVisible(all, plain));
        assertEquals(1, plain.restorePosition(countVisible(all, plain)));
        assertEquals(-12, plain.offset);
        // Filtered: the restored filter reproduces the shorter visible list
        // and an out-of-range saved position clamps to its last row.
        Catalog.ViewState filtered = new Catalog.ViewState("", "Featured", 9, 0);
        assertEquals(1, countVisible(all, filtered));
        assertEquals(0, filtered.restorePosition(countVisible(all, filtered)));
        // Search text is part of the round trip, not just the tab.
        Catalog.ViewState searched = new Catalog.ViewState("chess", "All", 0, 0);
        assertEquals(1, countVisible(all, searched));
        // Defaults: missing filter means All; positions and offsets normalize.
        Catalog.ViewState defaults = new Catalog.ViewState(null, null, -3, 8);
        assertEquals("", defaults.query);
        assertEquals("All", defaults.filter);
        assertEquals(0, defaults.position);
        assertEquals(0, defaults.offset);
    }

    private int countVisible(List<JSONObject> entries, Catalog.ViewState state) {
        int count = 0;
        for (JSONObject item : entries) if (Catalog.matches(item, state.query, state.filter)) count++;
        return count;
    }

    @Test public void publisherAndOtherDestinationsMustPassThroughTheListing() throws JSONException {
        JSONObject chess = listing("chess");
        String review = Catalog.listingUrl("chess");
        for (String input : new String[]{"//example.org/", "/try/player/?app=chess&room=x",
                "/try/player/?app=other", "/try/../admin", "intent://other", "https://example.org",
                "/try/player/?app=chess#target", "/try/%2Fother/", "javascript:alert(1)", ""}) {
            assertEquals(review, Catalog.destination(chess.put("launch", input), null));
        }
        assertEquals(review, Catalog.destination(listing("chess").put("namespace", "g-studio"), null));
        assertEquals(review, Catalog.destination(listing("chess").put("shards", 3), null));
        assertEquals(Catalog.ORIGIN + "/try/platforms/?id=roc-html",
                Catalog.destination(listing("roc-html").put("launch", "/try/platforms/?id=roc-html"), null));
        assertEquals(Catalog.ORIGIN + "/try/#bill-split",
                Catalog.destination(listing("bill-split").put("launch", "/try/#bill-split"), null));
    }

    @Test public void superUsesItsCanonicalHostedRouteAndNeverOffersOffline() throws JSONException {
        JSONObject superApp = listing("super").put("launch", "/try/super/").put("shards", 1);
        Catalog.LaunchOptions options = new Catalog.LaunchOptions(superApp, null, true);
        assertEquals(Catalog.ORIGIN + "/try/super/", options.primaryUrl);
        assertEquals("Launch", options.primaryLabel);
        assertNull(options.offlineId);
        assertEquals(Catalog.listingUrl("super"), Catalog.destination(superApp.put("shards", 2), null));
        assertEquals(Catalog.listingUrl("super"),
                Catalog.destination(superApp.put("shards", 1).put("namespace", "g-studio"), null));
        assertEquals(Catalog.listingUrl("chess"), Catalog.destination(listing("chess").put("launch", "/try/super/"), null));
    }

    @Test public void rejectsAmbiguousAndForeignShares() throws JSONException {
        JSONObject seed = Catalog.bundled(new JSONArray().put(listing("irc")).put(listing("chess")));
        String host = Catalog.ORIGIN;
        for (String link : new String[]{
                "http" + host.substring(5) + "/try/store/?id=irc",
                host + ".example.org/try/store/?id=irc",
                host + "@example.org/try/store/?id=irc",
                host + "/try/store/?id=irc&iroh_id=x", host + "/try/store/?id=irc&alias=other",
                host + "/try/store/?id=irc&room=one&room=two", host + "/try/store/?id=irc&room=",
                host + "/try/store/?id=chess&room=chat", host + "/try/store/?id=irc&room=%26x",
                host + "/try/store/?id=unknown", host + "/try/store/?id=irc#other", "irc"}) {
            assertNull(link, Catalog.shared(seed, link));
        }
    }

    @Test public void publicRoomAndPublisherLinksResolveToTheSameListing() throws JSONException {
        JSONObject publicApp = listing("1234").put("namespace", "g-a").put("name", "Café & chat");
        JSONObject data = new JSONObject().put("listings", new JSONArray().put(listing("irc"))
                .put(listing("phpbb")).put(publicApp)).put("aliases", new JSONObject().put("chat", "irc"));
        assertEquals("1234", Catalog.shared(data, Catalog.STORE + "?name=Cafe%CC%81+%26+chat&namespace=g-a").id);
        assertEquals("irc", Catalog.shared(data, Catalog.STORE + "?alias=chat").id);
        assertEquals("app-1234", Catalog.discussion(publicApp));
        assertEquals("forum", Catalog.discussion(listing("phpbb")));
        assertEquals("chat", Catalog.discussion(listing("irc")));
        assertEquals("chess", Catalog.discussion(listing("chess")));
        assertEquals("app-graph", Catalog.discussion(listing("graph").put("launch", "/try/graph/")));
        for (String id : new String[]{"irc", "phpbb"}) {
            for (int n = 1; n <= 48; n++) {
                String room = "a".repeat(n);
                String link = new Catalog.Target(id, room).url();
                assertEquals(link, Catalog.shared(data, link).url());
                String dest = Catalog.destination(listing(id), room);
                assertEquals(link, Catalog.shared(data, dest).url());
            }
        }
        assertFalse(Catalog.validRoom("a".repeat(49)));
    }

    @Test public void installationAddsOfflineWithoutReplacingTheHostedTarget() throws JSONException {
        // Oracle: the same hosted URL is primary for every allowed catalog ID.
        for (int n = 1; n <= 80; n++) {
            String id = "a".repeat(n);
            for (String path : new String[]{"/try/player/?app=" + id, "/try/#" + id}) {
                JSONObject item = listing(id).put("launch", path);
                Catalog.LaunchOptions available = new Catalog.LaunchOptions(item, null, true);
                Catalog.LaunchOptions onlineOnly = new Catalog.LaunchOptions(item, null, false);
                assertEquals(Catalog.ORIGIN + path, available.primaryUrl);
                assertEquals(onlineOnly.primaryUrl, available.primaryUrl);
                assertEquals("Live", available.primaryLabel);
                assertEquals(id, available.offlineId);
                assertNull(onlineOnly.offlineId);
            }
        }
    }

    @Test public void offlineRequiresAnInstalledSingleShardFirstPartyModule() throws JSONException {
        // Oracle: publisher IDs, sharded apps and custom routes cannot select local code.
        for (JSONObject item : new JSONObject[]{
                listing("chess").put("namespace", "g-cafe"), listing("chess").put("shards", 2),
                listing("chess").put("launch", "https://other.org"),
                listing("chess").put("launch", "/try/player/?app=irc"), listing("chess").put("launch", "")}) {
            Catalog.LaunchOptions options = new Catalog.LaunchOptions(item, null, true);
            assertNull(options.offlineId);
            assertEquals(Catalog.listingUrl("chess"), options.primaryUrl);
            assertEquals("View in store", options.primaryLabel);
        }
        assertNull(new Catalog.LaunchOptions(listing("chess").put("kind", "platform"), null, true).offlineId);
        assertNull(new Catalog.LaunchOptions(listing("chess").put("launch", "/try/services/chess/"), null, true).offlineId);
    }

    @Test public void sharedRoomsAlwaysStayLiveEvenWithAnInstalledPlayer() throws JSONException {
        for (String id : new String[]{"irc", "phpbb"}) {
            JSONObject item = listing(id);
            assertEquals(id, new Catalog.LaunchOptions(item, null, true).offlineId);
            Catalog.LaunchOptions room = new Catalog.LaunchOptions(item, "books", true);
            assertNull(room.offlineId);
            assertEquals("Join room", room.primaryLabel);
            assertEquals(Catalog.ORIGIN + "/try/player/?app=" + id + "&room=books", room.primaryUrl);
        }
    }

    @Test public void flagshipDestinationRoutesAndGamesFilterMatchWebLaunchpad() throws JSONException {
        for (String[] pair : new String[][]{
                {"aurora-reach", "/try/reach/"},
                {"hollow", "/try/realms/hollow.html"},
                {"haven", "/try/haven/"},
                {"table-workshop", "/try/tables/"},
                {"signal-loom", "/try/signal/"},
                {"crew-calls", "/try/crew/"}
        }) {
            JSONObject item = listing(pair[0]).put("launch", pair[1]);
            assertEquals(Catalog.ORIGIN + pair[1], Catalog.destination(item, null));
        }

        JSONObject chess = listing("chess");
        JSONObject burrowFixture = listing("burrow");
        JSONObject hiddenChess = listing("chess").put("hidden", true);
        JSONObject thirdParty = listing("chess").put("namespace", "g-studio");
        assertTrue(Catalog.matches(chess, "", "Games"));
        assertFalse(Catalog.matches(burrowFixture, "", "Games"));
        assertFalse(Catalog.matches(hiddenChess, "", "Games"));
        assertFalse(Catalog.matches(thirdParty, "", "Games"));
    }

    @Test public void nullInputsFailClosedAcrossCatalogHelpers() throws JSONException {
        JSONObject chess = listing("chess");
        assertFalse(Catalog.matches(null, "chess", "All"));
        assertTrue(Catalog.matches(chess, null, null));
        assertTrue(Catalog.matches(chess, "chess", null));
        assertEquals("", Catalog.values(null, "platforms"));
        assertEquals("", Catalog.values(chess, null));
        assertNull(Catalog.discussion(null));
        assertNull(Catalog.shared(null, Catalog.STORE + "?id=chess"));
        assertThrows(JSONException.class, () -> Catalog.publicSnapshot(null, 0L));
        assertThrows(JSONException.class, () -> Catalog.bundled(null));
    }

    @Test public void publicLinkAndParametersFailClosedOnMalformedInputs() throws Exception {
        assertNull(Catalog.publicLink(null));
        assertNull(Catalog.publicLink("not a valid uri [bad]"));
        assertNull(Catalog.publicLink("https://id.developing.today/try/store/?id=%zz"));
        assertNull(Catalog.publicLink("https://id.developing.today/try/store/?id=chess#frag"));
        assertNotNull(Catalog.publicLink("  " + Catalog.STORE + "?id=chess  "));
        assertNull(Catalog.parameters(null));
    }

    @Test public void launchOptionsViewStateAndTargetExposeValueSemanticsAndQueries() throws JSONException {
        Catalog.LaunchOptions local = new Catalog.LaunchOptions(listing("chess"), null, true);
        assertTrue(local.hasOfflineOption());
        assertFalse(local.requiresStoreReview());
        assertFalse(local.isRoomLaunch());

        Catalog.LaunchOptions review = new Catalog.LaunchOptions(listing("chess").put("namespace", "g-studio"), null, true);
        assertFalse(review.hasOfflineOption());
        assertTrue(review.requiresStoreReview());
        assertFalse(review.isRoomLaunch());

        Catalog.LaunchOptions room = new Catalog.LaunchOptions(listing("irc"), "books", true);
        assertFalse(room.hasOfflineOption());
        assertFalse(room.requiresStoreReview());
        assertTrue(room.isRoomLaunch());

        Catalog.ViewState def1 = new Catalog.ViewState(null, "", -1, 5);
        Catalog.ViewState def2 = new Catalog.ViewState("", "All", 0, 0);
        assertTrue(def1.isDefault());
        assertFalse(def1.hasActiveQuery());
        assertFalse(def1.hasActiveFilter());
        assertEquals(def1, def2);
        assertEquals(def1.hashCode(), def2.hashCode());

        Catalog.ViewState filtered = new Catalog.ViewState(" chess ", "Games", 2, -8);
        assertFalse(filtered.isDefault());
        assertTrue(filtered.hasActiveQuery());
        assertTrue(filtered.hasActiveFilter());
        assertNotEquals(def1, filtered);

        Catalog.Target plain = new Catalog.Target("chess", null);
        Catalog.Target withRoom = new Catalog.Target("irc", "books");
        assertFalse(plain.hasRoom());
        assertTrue(withRoom.hasRoom());
        assertEquals(new Catalog.Target("irc", "books"), withRoom);
        assertEquals(new Catalog.Target("irc", "books").hashCode(), withRoom.hashCode());
        assertNotEquals(plain, withRoom);
    }
    @Test public void racingRoutesRoundTripThroughAndroidWithoutPrivateState() throws JSONException {
        String path = "/try/live/races/?game=";
        for (String id : new String[]{"summit-circuit","powder-gates","windward","skyline-roll"}) {
            JSONObject item = listing(id).put("launch", path + id);
            for (String filter : new String[]{"Racing", "Featured", "Games"}) {
                assertTrue(Catalog.matches(item, "", filter));
            }
            String url = Catalog.ORIGIN + path + id;
            assertEquals(url, Catalog.destination(item, null));
            assertEquals(url, HostedLinks.incoming(url + "&token=redacted#private"));
            assertEquals(url, HostedLinks.share(url + "&cabinet=1"));
            assertEquals(Catalog.listingUrl(id), Catalog.destination(item.put("launch", path + "unknown"), null));
            item.put("namespace", "publisher").put("launch", path + id);
            assertEquals(Catalog.listingUrl(id), Catalog.destination(item, null));
            assertFalse(Catalog.matches(item, "", "Featured"));
            assertFalse(Catalog.matches(item, "", "Racing"));
        }
    }

    @Test public void editorialPicksRankAboveUnknownsAndGenreQueriesUseTags() throws JSONException {
        JSONObject unknown = listing("other");
        JSONObject sailing = listing("windward").put("tags", new JSONArray().put("sailing"));
        assertTrue(Catalog.priority(sailing) < Catalog.priority(unknown));
        assertTrue(Catalog.featured(listing("irc")));
        assertTrue(Catalog.featured(listing("phpbb")));
        assertTrue(Catalog.matches(sailing, "sailing", "Games"));
        assertFalse(Catalog.matches(sailing.put("playable", false), "", "Featured"));
    }

    @Test public void nonWebPlatformInstructionsSubstituteAppIdWithNoPlaceholdersOrRocLabels() throws JSONException {
        String[] allPlatforms = {
                "web-wasm", "roc-web-wasm", "roc-world", "roc-world-pure", "roc-stdio",
                "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh",
                "roc-egui", "roc-iced", "roc-slint", "bevy", "roc-bevy",
                "id-bevy-presenter", "desktop", "roc-desktop", "id-native-shell", "android-launchpad"
        };
        for (String raw : allPlatforms) {
            String display = Catalog.platformDisplayName(raw);
            assertFalse("Display name must not be empty for " + raw, display.isEmpty());
            assertFalse("User-facing display name must not mention Roc: " + display,
                    display.toLowerCase(java.util.Locale.ROOT).contains("roc"));
        }

        String[] nonWeb = {
                "roc-stdio", "roc-ssh", "roc-telnet", "roc-gemini", "roc-gopher",
                "bevy", "roc-bevy", "id-bevy-presenter", "desktop", "roc-desktop",
                "id-native-shell", "roc-egui", "roc-iced", "roc-slint"
        };
        for (String raw : nonWeb) {
            assertTrue("Expected non-web platform: " + raw, Catalog.isNonWebPlatform(raw));
            String note = Catalog.platformAccessInstructions(raw, "pacifism");
            assertFalse("Expected non-empty instructions for " + raw, note.isEmpty());
            assertTrue("Expected real appId substitution in: " + note, note.contains("pacifism"));
            assertFalse("Must not contain hallucinated 'id run': " + note, note.contains("id run"));
            assertFalse("Must not contain '<app>' placeholder: " + note, note.contains("<app>"));
            assertFalse("Must not contain '<host>' placeholder: " + note, note.contains("<host>"));
            assertFalse("Must not contain 'Roc' display label: " + note,
                    note.contains("Roc ") || note.contains(" Roc"));
            String oneArg = Catalog.platformAccessInstructions(raw);
            assertFalse("1-arg overload must not contain '<app>': " + oneArg, oneArg.contains("<app>"));
            assertFalse("1-arg overload must not contain '<host>': " + oneArg, oneArg.contains("<host>"));
            assertFalse("1-arg overload must not contain 'id run': " + oneArg, oneArg.contains("id run"));
        }

        JSONObject item = listing("pacifism").put("platforms", new JSONArray()
                .put("roc-web-wasm").put("roc-stdio").put("roc-ssh")
                .put("roc-gemini").put("roc-gopher").put("bevy").put("roc-bevy"));
        List<Catalog.PlatformAccess> links = Catalog.nonWebPlatformLinks(item);
        assertEquals("Duplicate Bevy entries should deduplicate by label", 5, links.size());
        for (Catalog.PlatformAccess access : links) {
            assertFalse(access.label.isEmpty());
            assertTrue("Summary must reference pacifism: " + access.summary, access.summary.contains("pacifism"));
            assertTrue("URL must be HTTPS on Launchpad origin: " + access.url,
                    access.url.startsWith(Catalog.ORIGIN + "/try/platforms/?id="));
            assertTrue("URL must be an allowed Launchpad page: " + access.url, HostedLinks.page(access.url));
        }

        JSONObject webOnly = listing("web-only").put("platforms", new JSONArray().put("roc-web-wasm").put("roc-html"));
        assertTrue(Catalog.nonWebPlatformLinks(webOnly).isEmpty());
        assertEquals("", Catalog.nonWebPlatformSummary(webOnly));
        assertTrue(Catalog.nonWebPlatformLinks(null).isEmpty());
    }
}
