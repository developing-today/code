package today.developing.id.launchpad;

import org.json.JSONArray;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

/**
 * Pure-JVM contract tests for {@link LaunchGraph} URL encoding, public room
 * path routing, room name validation, and node/edge accessibility labels.
 */
public final class LaunchGraph0337zTest {

    @Test
    public void encodeUsesPercentTwentyForSpacesAndEscapesReservedCharacters() {
        assertEquals("hello%20world", LaunchGraph.encode("hello world"));
        assertEquals("a%2Fb%3Fc%3Dd", LaunchGraph.encode("a/b?c=d"));
        assertEquals("plain_slug-1", LaunchGraph.encode("plain_slug-1"));
    }

    @Test
    public void roomRoutingMapsConnectionsChatAndForumPathsAndRejectsInvalidNames() {
        LaunchGraph graph = new LaunchGraph(new JSONArray());
        assertTrue(graph.nodes.containsKey(LaunchGraph.ROOT));

        LaunchGraph.Node connections = graph.room("connections");
        assertEquals("room:connections", connections.key);
        assertEquals("/try/graph/", connections.path);

        LaunchGraph.Node chat = graph.room("chat");
        assertEquals("/try/player/?app=irc&room=chat", chat.path);

        LaunchGraph.Node forum = graph.room("general_1");
        assertEquals("/try/player/?app=forums&room=general_1", forum.path);

        for (String bad : new String[]{null, "", "Upper", "has space", "-leading-dash"}) {
            try {
                graph.room(bad);
                fail("expected IllegalArgumentException for room=" + bad);
            } catch (IllegalArgumentException expected) {
                assertTrue(expected.getMessage().contains("Invalid room"));
            }
        }
    }

    @Test
    public void nodeLinksAndEdgeAccessibilityLabelHandleSingularAndPluralCounts() {
        LaunchGraph.Node target = new LaunchGraph.Node("n:target", "App", "Target");
        LaunchGraph.Node peerA = new LaunchGraph.Node("n:a", "Room", "A");
        LaunchGraph.Node peerB = new LaunchGraph.Node("n:b", "Room", "B");

        assertFalse(target.hasLinks());
        assertEquals(0, target.linkCount());
        assertFalse(target.isLaunchable());

        LaunchGraph.Edge edge = new LaunchGraph.Edge("Contains", target);
        assertEquals("Contains, App, Target, 0 loaded connections", edge.accessibilityLabel("Target"));

        target.link("Linked", peerA);
        assertTrue(target.hasLinks());
        assertEquals(1, target.linkCount());
        assertEquals("Contains, App, Target, 1 loaded connection", edge.accessibilityLabel("Target"));

        target.link("Linked", peerB);
        assertEquals(2, target.linkCount());
        assertEquals("Contains, App, Target, 2 loaded connections", edge.accessibilityLabel("Target"));
    }
}
