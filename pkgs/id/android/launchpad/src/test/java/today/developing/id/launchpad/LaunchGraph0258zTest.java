package today.developing.id.launchpad;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.List;

import static org.junit.Assert.*;

/**
 * Contract and edge-case tests for LaunchGraph directory indexing, search non-mutation,
 * shared/destination routing, binary graph-pack parsing, and atomic page caching (#20785).
 */
public class LaunchGraph0258zTest {
    private static final String ID_A =
            "content/raw-blake3-256.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    private static final String ID_B =
            "content/raw-blake3-256.bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    private static final String ID_LINK =
            "content/raw-blake3-256.cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
    private static final String ID_PROP =
            "content/raw-blake3-256.dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

    private static byte[] encodePack(String header, JSONObject body) throws IOException {
        byte[] json = body.toString().getBytes(StandardCharsets.UTF_8);
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.write(header.getBytes(StandardCharsets.US_ASCII));
        out.write(ByteBuffer.allocate(4).putInt(json.length).array());
        out.write(json);
        return out.toByteArray();
    }

    @Test
    public void searchDoesNotMutateGraphNodesAndResolveMaterializesRoom() throws Exception {
        JSONArray listings = new JSONArray();
        listings.put(new JSONObject()
                .put("id", "chess")
                .put("title", "Chess")
                .put("namespace", "g-games")
                .put("description", "Classic board game")
                .put("required", new JSONArray().put("canvas"))
                .put("optional", new JSONArray().put("audio")));
        listings.put(new JSONObject()
                .put("id", "hidden-app")
                .put("hidden", true)
                .put("title", "Hidden"));

        LaunchGraph graph = new LaunchGraph(listings);
        assertNull(graph.nodes.get("listing:hidden-app"));
        assertNotNull(graph.nodes.get("listing:chess"));

        int beforeCount = graph.nodes.size();
        List<LaunchGraph.Edge> hits = graph.search("#new-room");
        assertEquals(beforeCount, graph.nodes.size());
        assertFalse(hits.isEmpty());
        assertEquals("Visit", hits.get(0).label);
        assertEquals("room:new-room", hits.get(0).target.key);

        LaunchGraph.Node resolved = graph.resolve(hits.get(0).target);
        assertSame(resolved, graph.nodes.get("room:new-room"));
        assertEquals(beforeCount + 1, graph.nodes.size());
        assertTrue(hits.get(0).accessibilityLabel("#new-room").contains("loaded connections"));
    }

    @Test
    public void sharedAndDestinationReconstructPublicGraphRoutesAndRejectInvalidKeys() {
        assertEquals("room:connections", LaunchGraph.shared(Catalog.ORIGIN + "/try/graph/"));
        assertEquals("pack:" + ID_A, LaunchGraph.shared(Catalog.ORIGIN + "/try/graph/?pack=" + LaunchGraph.encode(ID_A)));
        assertEquals("post:books:" + ID_A, LaunchGraph.shared(
                Catalog.ORIGIN + "/try/player/?app=phpbb&room=books&thread=" + LaunchGraph.encode(ID_A)));

        // Extra params, connections as player room, or malformed IDs are rejected.
        assertNull(LaunchGraph.shared(Catalog.ORIGIN + "/try/graph/?pack=" + LaunchGraph.encode(ID_A) + "&extra=1"));
        assertNull(LaunchGraph.shared(Catalog.ORIGIN + "/try/player/?app=irc&room=connections&thread=" + LaunchGraph.encode(ID_A)));
        assertNull(LaunchGraph.shared(Catalog.ORIGIN + "/try/player/?app=other&room=books&thread=" + LaunchGraph.encode(ID_A)));

        LaunchGraph graph = new LaunchGraph(null);
        LaunchGraph.Node pack = graph.destination("pack:" + ID_A);
        assertNotNull(pack);
        assertEquals("Collection", pack.kind);
        assertTrue(pack.request.contains("full=0"));

        LaunchGraph.Node post = graph.destination("post:books:" + ID_B);
        assertNotNull(post);
        assertEquals("Public post", post.kind);

        assertNull(graph.destination("post:connections:" + ID_B));
        assertNull(graph.destination("unknown:foo"));
        assertNull(graph.destination(null));
    }

    @Test
    public void readPackAndAddPackValidateHeadersReferencesAndWireEdges() throws Exception {
        JSONObject objects = new JSONObject();
        objects.put(ID_A, new JSONObject().put("kind", "file").put("label", "Alpha").put("format", "md").put("size", 42));
        objects.put(ID_B, new JSONObject().put("kind", "file").put("label", "Beta").put("format", "png").put("size", 99));
        objects.put(ID_LINK, new JSONObject()
                .put("kind", "link")
                .put("from", ID_A)
                .put("to", ID_B)
                .put("relation", "cites")
                .put("undirected", false)
                .put("note", "primary"));
        objects.put(ID_PROP, new JSONObject()
                .put("kind", "property")
                .put("subject", ID_A)
                .put("key", "license")
                .put("value", "MIT"));

        JSONObject body = new JSONObject().put("full", false).put("objects", objects);
        JSONObject parsedV1 = LaunchGraph.readPack(encodePack("id.graph-pack/v1\n", body));
        assertEquals(4, parsedV1.length());
        JSONObject parsedV2 = LaunchGraph.readPack(encodePack("id.graph-pack/v2\n", body));
        assertEquals(4, parsedV2.length());

        LaunchGraph graph = new LaunchGraph(null);
        LaunchGraph.Node packNode = graph.destination("pack:" + ID_A);
        graph.addPack(packNode, parsedV2);
        assertTrue(packNode.loaded);
        assertNotNull(graph.nodes.get(packNode.key + "/" + ID_A));
        assertNotNull(graph.nodes.get(packNode.key + "/" + ID_LINK));
        assertNotNull(graph.nodes.get(packNode.key + "/" + ID_PROP));

        // Full packs, bad headers, and dangling link endpoints fail closed.
        try {
            LaunchGraph.readPack(encodePack("id.graph-pack/v1\n", new JSONObject().put("full", true).put("objects", objects)));
            fail("Expected IOException for full=true pack");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("references"));
        }

        JSONObject brokenObjects = new JSONObject();
        brokenObjects.put(ID_LINK, new JSONObject().put("kind", "link").put("from", ID_A).put("to", ID_B));
        try {
            LaunchGraph.readPack(encodePack("id.graph-pack/v1\n", new JSONObject().put("full", false).put("objects", brokenObjects)));
            fail("Expected IOException for missing link endpoint");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("endpoint"));
        }
    }

    @Test
    public void pageCacheRoundTripsAtomicallyAndIgnoresCorruptFiles() throws Exception {
        File root = Files.createTempDirectory("launch-graph-cache-0258z").toFile();
        try {
            JSONObject page = new JSONObject()
                    .put("next", 12345L)
                    .put("items", new JSONArray());
            LaunchGraph.savePageCache(root, "room:chat", page);

            JSONObject loaded = LaunchGraph.loadPageCache(root, "room:chat");
            assertNotNull(loaded);
            assertEquals(12345L, loaded.getLong("next"));
            assertNull(LaunchGraph.loadPageCache(root, "room:missing"));
            assertNull(LaunchGraph.loadPageCache(null, "room:chat"));
            assertNull(LaunchGraph.loadPageCache(root, ""));

            // Corrupt the cached file and confirm loadPageCache fails closed with null.
            File cacheDir = new File(root, "graph_cache");
            File[] files = cacheDir.listFiles();
            assertNotNull(files);
            assertEquals(1, files.length);
            Files.write(files[0].toPath(), "{corrupt".getBytes(StandardCharsets.UTF_8));
            assertNull(LaunchGraph.loadPageCache(root, "room:chat"));
        } finally {
            File cacheDir = new File(root, "graph_cache");
            File[] files = cacheDir.listFiles();
            if (files != null) {
                for (File f : files) f.delete();
            }
            cacheDir.delete();
            root.delete();
        }
    }
}
