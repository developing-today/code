package today.developing.id.launchpad;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import java.io.File;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

import static org.junit.Assert.*;

/** Edge-case tests for LaunchGraph identity helpers, pack parsing, graph queries, and page cache. */
public final class LaunchGraph0952zTest {
    private static final String HASH_A = "content/raw-blake3-256." + "a".repeat(64);
    private static final String HASH_B = "content/raw-blake3-256." + "b".repeat(64);
    private static final String HASH_L = "content/raw-blake3-256." + "c".repeat(64);
    private static final String HASH_P = "content/raw-blake3-256." + "d".repeat(64);

    private static byte[] buildPack(String header, String jsonBody) {
        byte[] headerBytes = header.getBytes(StandardCharsets.US_ASCII);
        byte[] payload = jsonBody.getBytes(StandardCharsets.UTF_8);
        ByteBuffer buf = ByteBuffer.allocate(headerBytes.length + 4 + payload.length);
        buf.put(headerBytes);
        buf.putInt(payload.length);
        buf.put(payload);
        return buf.array();
    }

    @Test
    public void identityAndKeyHelpersValidateCanonicalFormats() {
        assertTrue(LaunchGraph.isValidRoomName("chat"));
        assertTrue(LaunchGraph.isValidRoomName("room_01-alpha"));
        assertFalse(LaunchGraph.isValidRoomName(null));
        assertFalse(LaunchGraph.isValidRoomName(""));
        assertFalse(LaunchGraph.isValidRoomName("-leading-dash"));
        assertFalse(LaunchGraph.isValidRoomName("UPPER"));
        assertFalse(LaunchGraph.isValidRoomName("a".repeat(49)));

        assertTrue(LaunchGraph.isValidContentId(HASH_A));
        assertTrue(LaunchGraph.isValidGraphId(HASH_A));
        assertFalse(LaunchGraph.isValidContentId(null));
        assertFalse(LaunchGraph.isValidGraphId("content/raw-blake3-256.short"));
        assertEquals("aaaaaaaa", LaunchGraph.shortContentId(HASH_A));
        assertEquals("", LaunchGraph.shortContentId("invalid"));

        assertEquals("room:chat", LaunchGraph.roomKey("chat"));
        assertEquals("pack:" + HASH_A, LaunchGraph.packKey(HASH_A));
        assertEquals("post:forum:" + HASH_A, LaunchGraph.postKey("forum", HASH_A));
        assertEquals("hello%20world", LaunchGraph.encode("hello world"));

        assertTrue(LaunchGraph.isSupportedPackHeader("id.graph-pack/v1\n"));
        assertTrue(LaunchGraph.isSupportedPackHeader("id.graph-pack/v2\n"));
        assertFalse(LaunchGraph.isSupportedPackHeader("id.graph-pack/v3\n"));
        assertFalse(LaunchGraph.isSupportedPackHeader(null));
    }

    @Test
    public void searchResolveAndDestinationDoNotMutateGraphUntilResolved() {
        LaunchGraph graph = new LaunchGraph(new JSONArray());
        int initialCount = graph.nodeCount();
        assertTrue(graph.hasNode(LaunchGraph.ROOT));
        assertTrue(graph.containsNode("room:chat"));
        assertFalse(graph.hasNode(null));
        assertEquals(0, graph.loadedCount());
        assertEquals(5, graph.nodesByKind("Directory").size());
        assertTrue(graph.nodesByKind(null).isEmpty());

        List<LaunchGraph.Edge> hits = graph.search("#freshroom");
        assertFalse(hits.isEmpty());
        assertEquals("Visit", hits.get(0).label);
        assertEquals("room:freshroom", hits.get(0).target.key);
        assertEquals(initialCount, graph.nodeCount());

        LaunchGraph.Node resolved = graph.resolve(hits.get(0).target);
        assertEquals("room:freshroom", resolved.key);
        assertTrue(graph.containsNode("room:freshroom"));
        assertEquals(initialCount + 1, graph.nodeCount());

        LaunchGraph.Node packDest = graph.destination("pack:" + HASH_A);
        assertNotNull(packDest);
        assertEquals("Collection", packDest.kind);
        assertTrue(packDest.hasLinks());

        LaunchGraph.Node postDest = graph.destination("post:forum:" + HASH_B);
        assertNotNull(postDest);
        assertEquals("Public post", postDest.kind);
        assertNull(graph.destination("post:connections:" + HASH_B));
        assertNull(graph.destination("unknown:thing"));

        assertThrows(IllegalArgumentException.class, () -> graph.resolve(null));
        assertThrows(IllegalArgumentException.class,
                () -> graph.resolve(new LaunchGraph.Node("listing:missing", "App", "Missing")));
    }

    @Test
    public void readPackAndAddPackValidateReferencesAndWireEdges() throws Exception {
        JSONObject objects = new JSONObject()
                .put(HASH_A, new JSONObject().put("kind", "file").put("label", "a.txt").put("format", "text/plain").put("size", 12))
                .put(HASH_B, new JSONObject().put("kind", "file").put("label", "b.txt").put("format", "text/plain").put("size", 24))
                .put(HASH_L, new JSONObject().put("kind", "link").put("from", HASH_A).put("to", HASH_B)
                        .put("relation", "cites").put("note", "direct").put("undirected", false))
                .put(HASH_P, new JSONObject().put("kind", "property").put("subject", HASH_A)
                        .put("key", "author").put("value", "drew"));
        JSONObject body = new JSONObject().put("full", false).put("objects", objects);

        JSONObject parsedV1 = LaunchGraph.readPack(buildPack("id.graph-pack/v1\n", body.toString()));
        assertEquals(4, parsedV1.length());
        JSONObject parsedV2 = LaunchGraph.readPack(buildPack("id.graph-pack/v2\n", body.toString()));
        assertEquals(4, parsedV2.length());

        LaunchGraph graph = new LaunchGraph(new JSONArray());
        LaunchGraph.Node pack = graph.destination("pack:" + HASH_A);
        assertNotNull(pack);
        graph.addPack(pack, parsedV2);
        assertTrue(pack.loaded);
        assertEquals(1, graph.loadedCount());
        assertTrue(pack.linkCount() >= 5);

        JSONObject fullBody = new JSONObject().put("full", true).put("objects", objects);
        assertThrows(IOException.class,
                () -> LaunchGraph.readPack(buildPack("id.graph-pack/v1\n", fullBody.toString())));
        assertThrows(IOException.class, () -> LaunchGraph.readPack(null));
        assertThrows(IOException.class, () -> LaunchGraph.readPack("short".getBytes(StandardCharsets.US_ASCII)));
    }

    @Test
    public void pageCacheRoundTripAndClearWorkInTempDirectory() throws Exception {
        Path dir = Files.createTempDirectory("launch-graph-0952z-");
        File root = dir.toFile();
        try {
            assertNull(LaunchGraph.loadPageCache(root, "room:chat"));
            assertFalse(LaunchGraph.clearPageCache(root, "room:chat"));

            JSONObject page = new JSONObject().put("items", new JSONArray()).put("next", 42);
            LaunchGraph.savePageCache(root, "room:chat", page);

            JSONObject loaded = LaunchGraph.loadPageCache(root, "room:chat");
            assertNotNull(loaded);
            assertEquals(42, loaded.getLong("next"));

            assertTrue(LaunchGraph.clearPageCache(root, "room:chat"));
            assertNull(LaunchGraph.loadPageCache(root, "room:chat"));
            assertNull(LaunchGraph.loadPageCache(null, "room:chat"));
        } finally {
            File cacheDir = new File(root, "graph_cache");
            File[] children = cacheDir.listFiles();
            if (children != null) {
                for (File child : children) {
                    child.delete();
                }
            }
            cacheDir.delete();
            root.delete();
        }
    }
}
