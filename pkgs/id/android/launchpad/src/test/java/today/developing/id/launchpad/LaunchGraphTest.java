package today.developing.id.launchpad;

import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import today.developing.id.launchpad.LaunchGraph.Edge;
import today.developing.id.launchpad.LaunchGraph.Node;

import static org.junit.Assert.*;

public final class LaunchGraphTest {
    private static String id(int n) {
        return "content/raw-blake3-256." + String.format(java.util.Locale.ROOT, "%064x", n);
    }

    private static JSONObject app(String id, String owner) throws Exception {
        return new JSONObject().put("id", id).put("title", "Same title").put("kind", "app")
                .put("namespace", owner).put("launch", "/try/player/?app=" + id);
    }

    private static boolean has(Node source, String relation, Node target) {
        for (Edge edge : source.links.values())
            if (edge.target == target && relation.equals(edge.label)) return true;
        return false;
    }

    @Test public void graphNodeAnnouncementsCountOnlyLoadedConnections() {
        Node target = new Node("target", "Public room", "Target");
        Edge edge = new Edge("Browse", target);
        assertEquals("Browse, Public room, Target, 0 loaded connections",
                edge.accessibilityLabel(target.title));

        target.link("First", new Node("first", "Directory", "First"));
        assertEquals("Browse, Public room, Target, 1 loaded connection",
                edge.accessibilityLabel(target.title));

        target.link("Second", new Node("second", "Directory", "Second"));
        assertEquals("Browse, Public room, Visible excerpt, 2 loaded connections",
                edge.accessibilityLabel("Visible excerpt"));
    }

    @Test public void graphLaunchUsesTheCatalogReviewBoundary() throws Exception {
        // Oracle: only destinations which the catalog can launch directly
        // receive an in-app launch action in the graph.
        JSONObject builtIn = app("chess", "id");
        LaunchGraph g = new LaunchGraph(new JSONArray().put(builtIn)
                .put(app("private", "g-team"))
                .put(app("cluster", "id").put("shards", 2))
                .put(app("outside", "id").put("launch", "https://example.com/")));
        assertSame(builtIn, g.nodes.get("listing:chess").launchable);
        for (String reviewed : new String[]{"private", "cluster", "outside"})
            assertNull(g.nodes.get("listing:" + reviewed).launchable);
    }

    @Test public void sameLabelsDoNotMergeIdsAndHostsResolveInEitherOrder() throws Exception {
        // Oracle: every listing reaches its exact namespace, room and declared capabilities.
        JSONObject host = app("roc-world", "id").put("kind", "platform");
        JSONObject game = app("chess", "id").put("platforms", new JSONArray().put("roc-world"))
                .put("required", new JSONArray().put("keyboard")).put("optional", new JSONArray().put("sound"));
        JSONObject other = app("copy", "g-studio");
        for (int i = 0; i < 3; i++) {
            JSONArray input = new JSONArray();
            JSONObject[] items = {host, game, other};
            for (int j = 0; j < 3; j++) input.put(items[(i + j) % 3]);
            LaunchGraph graph = new LaunchGraph(input);
            Node chess = graph.nodes.get("listing:chess"), platform = graph.nodes.get("listing:roc-world");
            Node copy = graph.nodes.get("listing:copy");
            assertEquals(3, graph.search("SaMe TiTlE").size());
            assertTrue(has(chess, "Supports", platform));
            assertTrue(has(platform, "Supported by", chess));
            assertTrue(has(chess, "Requires", graph.nodes.get("cap:keyboard")));
            assertTrue(has(chess, "Optional", graph.nodes.get("cap:sound")));
            assertTrue(has(copy, "Published by", graph.nodes.get("publisher:g-studio")));
            assertFalse(has(chess, "Published by", graph.nodes.get("publisher:g-studio")));
            assertTrue(has(chess, "Discuss", graph.room("chess")));
            assertTrue(has(copy, "Discuss", graph.room("app-copy")));
        }
        JSONObject webHost = app("web-wasm", "id").put("kind", "platform").put("title", "Web Runtime");
        JSONObject webApp = app("notes", "id").put("platforms", new JSONArray().put("roc-web-wasm").put("roc-ssh"));
        LaunchGraph webGraph = new LaunchGraph(new JSONArray().put(webHost).put(webApp));
        assertTrue(has(webGraph.nodes.get("listing:notes"), "Supports", webGraph.nodes.get("listing:web-wasm")));
        Node sshTarget = webGraph.nodes.get("target:roc-ssh");
        assertEquals("SSH", sshTarget.title);
        assertFalse(sshTarget.detail.isEmpty());
        assertFalse(sshTarget.detail.contains("id run"));
        assertFalse(sshTarget.detail.contains("<app>"));
        assertFalse(sshTarget.detail.contains("<host>"));
    }

    @Test public void searchIsLocalAndValidatedRoomSelectionMatchesWeb() throws Exception {
        LaunchGraph g = new LaunchGraph(new JSONArray().put(app("irc", "id")).put(app("phpbb", "id")));
        assertTrue(has(g.nodes.get("listing:irc"), "Discuss", g.room("chat")));
        assertTrue(has(g.nodes.get("listing:phpbb"), "Discuss", g.room("forum")));
        int size = g.nodes.size();
        Node result = g.search("#BoOkS").get(0).target;
        assertEquals(size, g.nodes.size());
        assertEquals("/try/graph/api?room=books", g.resolve(result).request);
        for (String bad : new String[]{"", "bad&room=chat", "x/y", "a b", "-leading", "x".repeat(49)})
            assertThrows(IllegalArgumentException.class, () -> g.room(bad));
    }

    private JSONObject post(int n) throws Exception {
        return new JSONObject().put("id", id(n)).put("actor", "u-amy").put("text", "post " + n)
                .put("object", new JSONObject().put("kind", "file"));
    }

    @Test public void pagesAreIdempotentAndRepliesPointBackToTheParent() throws Exception {
        LaunchGraph g = new LaunchGraph(new JSONArray());
        Node room = g.room("books");
        JSONObject latest = new JSONObject().put("items", new JSONArray().put(post(2).put("replyTo", id(1)))).put("next", 2);
        g.addPage(room, latest, false);
        assertEquals(2, room.cursor);
        JSONObject older = new JSONObject().put("items", new JSONArray().put(post(1)));
        g.addPage(room, older, true);
        g.addPage(room, older, true);
        assertEquals(0, room.cursor);
        assertEquals(2, room.links.size());
        Node parent = g.nodes.get("post:books:" + id(1)), child = g.nodes.get("post:books:" + id(2));
        assertTrue(has(parent, "Reply", child));
        assertTrue(has(child, "Reply to", parent));
        assertTrue(has(child, "Shared by", g.nodes.get("publisher:u-amy")));
        assertEquals("/try/player/?app=forums&room=books&thread=" + id(2).replace("/", "%2F"), child.path);
        g.addPage(room, latest, false);
        assertEquals(1, room.links.size());
    }

    @Test public void incomingGraphLinksPreserveThePublicRequestAcrossFreshGraphs() throws Exception {
        // Oracle: native Share -> fresh model returns the same object and scoped API request.
        LaunchGraph original = new LaunchGraph(new JSONArray());
        for (String room : new String[]{"chat", "forum", "project-updates", "connections"}) {
            Node source = original.room(room);
            JSONObject item = post(42);
            if ("connections".equals(room)) item.getJSONObject("object").put("kind", "pack");
            original.addPage(source, new JSONObject().put("items", new JSONArray().put(item)), false);
            Node selected = source.links.values().iterator().next().target;
            String link = Catalog.ORIGIN + selected.path;
            for (String text : new String[]{link, link.replace("%2F", "/"), link.replace("%2F", "%2f")}) {
                LaunchGraph fresh = new LaunchGraph(new JSONArray());
                Node restored = fresh.destination(LaunchGraph.shared(text));
                assertNotNull(restored);
                assertEquals(selected.key, restored.key);
                assertEquals(selected.request, restored.request);
                assertEquals(selected.path, restored.path);
                assertFalse(restored.loaded);
            }
        }
        assertEquals("room:connections", LaunchGraph.shared(Catalog.ORIGIN + "/try/graph/"));
    }

    @Test public void shareInputCannotChooseAnotherEndpointOrRequestFileData() {
        // Oracle: only complete IDs, known origins, exact routes and unambiguous fields.
        String encoded = LaunchGraph.encode(id(12));
        String link = Catalog.ORIGIN + "/try/player/?app=phpbb&room=books&thread=" + encoded;
        String pack = Catalog.ORIGIN + "/try/graph/?pack=" + encoded;
        for (String invalid : new String[]{null, "", link + "#friend", link + "&room=chat", link + "&peer=alice",
                link.replace("phpbb", "notebook"), link.replace("books", "bad%26name"),
                link.replace("https:", "http:"), link.replace("books", "connections"),
                link.replace("/try/", "/try/../try/"), link.replace("thread=", "thread=%zz"),
                link.substring(0, link.length() - 1), pack + "&full=1", pack + "&pack=" + encoded,
                pack.replace(".dev/", ".dev.example/"), pack.replace(".dev/", ".dev@other.example/"),
                pack.replace("/graph/", "/graph/api"), pack.replace("%2F", "%252F")})
            assertNull(invalid, LaunchGraph.shared(invalid));
    }

    private byte[] pack(int version, JSONObject objects, boolean full) throws Exception {
        byte[] magic = ("id.graph-pack/v" + version + "\n").getBytes(StandardCharsets.US_ASCII);
        byte[] json = new JSONObject().put("full", full).put("objects", objects).toString().getBytes(StandardCharsets.UTF_8);
        return ByteBuffer.allocate(magic.length + 4 + json.length).put(magic).putInt(json.length).put(json).array();
    }

    @Test public void referencesPreserveDirectionAndPropertiesOfLinks() throws Exception {
        // Oracle: each member of an edge is traversable, and its property selects the edge itself.
        JSONObject objects = new JSONObject();
        for (int i = 1; i <= 2; ++i)
            objects.put(id(i), new JSONObject().put("kind", "file").put("label", "File " + i));
        JSONObject edge = new JSONObject().put("kind", "link").put("from", id(1)).put("to", id(2)).put("relation", "cites");
        objects.put(id(3), edge);
        objects.put(id(4), new JSONObject().put("kind", "property").put("subject", id(3)).put("key", "confidence").put("value", 9));
        for (boolean shared : new boolean[]{false, true}) {
            if (shared) edge.put("undirected", true);
            LaunchGraph g = new LaunchGraph(new JSONArray());
            Node room = g.room("connections");
            JSONObject card = new JSONObject().put("id", id(5)).put("object", new JSONObject().put("kind", "pack"));
            g.addPage(room, new JSONObject().put("items", new JSONArray().put(card)), false);
            Node pack = g.nodes.get("pack:" + id(5));
            g.addPack(pack, LaunchGraph.readPack(pack(2, objects, false)));
            Node a = g.nodes.get(pack.key + "/" + id(1)), b = g.nodes.get(pack.key + "/" + id(2));
            assertTrue(has(a, shared ? "↔ cites" : "→ cites", b));
            assertTrue(has(b, shared ? "↔ cites" : "← cites", a));
            assertTrue(has(g.nodes.get(pack.key + "/" + id(4)), "About", g.nodes.get(pack.key + "/" + id(3))));
        }
    }

    @Test public void onlyBoundedReferenceEnvelopesAreAccepted() throws Exception {
        JSONObject file = new JSONObject().put("kind", "file").put("label", "A");
        JSONObject objects = new JSONObject().put(id(1), file);
        byte[] valid = pack(1, objects, false);
        assertEquals("A", LaunchGraph.readPack(valid).getJSONObject(id(1)).getString("label"));
        for (int i = 0; i < valid.length; ++i) {
            byte[] truncated = java.util.Arrays.copyOf(valid, i);
            assertThrows(IOException.class, () -> LaunchGraph.readPack(truncated));
        }
        assertThrows(IOException.class, () -> LaunchGraph.readPack(pack(2, objects, true)));
        assertThrows(IOException.class, () -> LaunchGraph.readPack(pack(3, objects, false)));
        objects.put(id(2), new JSONObject().put("kind", "link").put("from", id(1)).put("to", id(3)));
        assertThrows(IOException.class, () -> LaunchGraph.readPack(pack(1, objects, false)));
    }

    @Test public void pageCacheRoundTripsValidJsonAndRejectsMissing() throws Exception {
        java.io.File root = java.nio.file.Files.createTempDirectory("launchgraph-cache-").toFile();
        try {
            assertNull(LaunchGraph.loadPageCache(root, "room:connections"));
            JSONObject page = new JSONObject()
                    .put("items", new JSONArray().put(post(7)))
                    .put("next", 42L);
            LaunchGraph.savePageCache(root, "room:connections", page);
            JSONObject loaded = LaunchGraph.loadPageCache(root, "room:connections");
            assertNotNull(loaded);
            assertEquals(42L, loaded.getLong("next"));
            assertEquals(1, loaded.getJSONArray("items").length());
        } finally {
            java.io.File dir = new java.io.File(root, "graph_cache");
            java.io.File[] files = dir.listFiles();
            if (files != null) for (java.io.File f : files) f.delete();
            dir.delete();
            root.delete();
        }
    }

    @Test public void nullInputsFailSafelyWithoutNullPointerExceptions() {
        LaunchGraph empty = new LaunchGraph(null);
        assertNotNull(empty.nodes.get(LaunchGraph.ROOT));
        assertFalse(empty.search(null).isEmpty());
        assertThrows(IllegalArgumentException.class, () -> empty.room(null));
        assertThrows(IOException.class, () -> LaunchGraph.readPack(null));
        assertThrows(IllegalArgumentException.class, () -> empty.resolve(null));
        assertThrows(IllegalArgumentException.class, () -> empty.resolve(new LaunchGraph.Node("unknown:item", "App", "X")));
    }
}
