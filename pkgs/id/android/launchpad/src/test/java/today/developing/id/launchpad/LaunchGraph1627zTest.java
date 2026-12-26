package today.developing.id.launchpad;

import org.junit.Test;

import java.util.List;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

public final class LaunchGraph1627zTest {
    private static final String VALID_ID =
            "content/raw-blake3-256.0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    @Test
    public void validationAndKeyHelpersEnforceCanonicalFormats() {
        assertTrue(LaunchGraph.isValidRoomName("chat"));
        assertTrue(LaunchGraph.isValidRoomName("roc_dev-1"));
        assertFalse(LaunchGraph.isValidRoomName(null));
        assertFalse(LaunchGraph.isValidRoomName(""));
        assertFalse(LaunchGraph.isValidRoomName("UPPER"));
        assertFalse(LaunchGraph.isValidRoomName("-leading-dash"));

        assertTrue(LaunchGraph.isValidContentId(VALID_ID));
        assertFalse(LaunchGraph.isValidContentId(null));
        assertFalse(LaunchGraph.isValidContentId("content/raw-blake3-256.short"));

        assertEquals("89abcdef", LaunchGraph.shortContentId(VALID_ID));
        assertEquals("", LaunchGraph.shortContentId("invalid"));

        assertTrue(LaunchGraph.isSupportedPackHeader("id.graph-pack/v1\n"));
        assertTrue(LaunchGraph.isSupportedPackHeader("id.graph-pack/v2\n"));
        assertFalse(LaunchGraph.isSupportedPackHeader("id.graph-pack/v3\n"));
        assertFalse(LaunchGraph.isSupportedPackHeader(null));

        assertEquals("room:chat", LaunchGraph.roomKey("chat"));
        assertEquals("pack:" + VALID_ID, LaunchGraph.packKey(VALID_ID));
        assertEquals("post:forum:" + VALID_ID, LaunchGraph.postKey("forum", VALID_ID));
        assertEquals(250, LaunchGraph.MAX_PACK_OBJECTS);
        assertEquals(2 << 20, LaunchGraph.MAX_PAGE_CACHE_BYTES);
    }

    @Test
    public void emptyListingsInitializeCoreGraphAndResolveDestinations() {
        LaunchGraph graph = new LaunchGraph(null);
        assertNotNull(graph.nodes.get(LaunchGraph.ROOT));
        assertNotNull(graph.nodes.get("room:chat"));
        assertNotNull(graph.nodes.get("room:forum"));
        assertNotNull(graph.nodes.get("room:connections"));

        List<LaunchGraph.Edge> hits = graph.search("#newroom");
        assertFalse(hits.isEmpty());
        assertEquals("room:newroom", hits.get(0).target.key);
        assertNull(graph.nodes.get("room:newroom"));

        LaunchGraph.Node resolved = graph.resolve(hits.get(0).target);
        assertEquals("room:newroom", resolved.key);
        assertNotNull(graph.nodes.get("room:newroom"));

        LaunchGraph.Node pack = graph.destination(LaunchGraph.packKey(VALID_ID));
        assertNotNull(pack);
        assertTrue(pack.title.endsWith("89abcdef"));
        assertNull(graph.destination("post:connections:" + VALID_ID));
    }
}
