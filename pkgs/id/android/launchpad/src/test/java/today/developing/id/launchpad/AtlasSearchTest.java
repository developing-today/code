package today.developing.id.launchpad;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public class AtlasSearchTest {
    private static final String USER = "u-" + "a".repeat(64);
    private static final String OTHER = "u-" + "b".repeat(64);

    private static JSONObject doorAnswer(String launchpadUser, String atlasStatus) throws Exception {
        JSONObject group = new JSONObject()
                .put("source", "atlas-live")
                .put("label", "Atlas (live)")
                .put("status", atlasStatus)
                .put("note", atlasStatus.equals("ok") ? JSONObject.NULL : "search failed: boom")
                .put("results", new JSONArray()
                        .put(new JSONObject()
                                .put("title", "session-1")
                                .put("snippet", "a public comment")
                                .put("text", "the full chunk text"))
                        .put(new JSONObject()
                                .put("title", "session-2")
                                .put("snippet", "my own note")
                                .put("text", "my own words")));
        JSONObject other = new JSONObject()
                .put("source", "github")
                .put("status", "not_in_scope")
                .put("results", new JSONArray());
        JSONObject body = new JSONObject()
                .put("query", "atlas")
                .put("groups", new JSONArray().put(group).put(other));
        if (launchpadUser != null) body.put("launchpadUser", launchpadUser);
        return body;
    }

    @Test public void requestBodyStatesQueryUserAndDepth() throws Exception {
        // Oracle: the door contract (#30921) — query, the
        // signed-in user's graph identity, and the page depth.
        JSONObject body = new JSONObject(AtlasSearch.buildRequestJson("atlas", USER));
        assertEquals("atlas", body.getString("query"));
        assertEquals(USER, body.getString("launchpad_user"));
        assertEquals(AtlasSearch.PER_SOURCE, body.getInt("perSource"));
    }

    @Test public void okAnswerServesOnlyTheAtlasGroup() throws Exception {
        AtlasSearch.Outcome outcome =
                AtlasSearch.parseResponse(doorAnswer(USER, "ok").toString(), USER);
        assertTrue(outcome.isOk());
        assertEquals(2, outcome.results.size());
        assertEquals("session-1", outcome.results.get(0).title);
        assertEquals("the full chunk text", outcome.results.get(0).text);
    }

    @Test public void answerForAnotherUserIsRefused() throws Exception {
        // Oracle: an answer computed for a different scope must
        // never be served as this user's — the echo is the check.
        AtlasSearch.Outcome outcome =
                AtlasSearch.parseResponse(doorAnswer(OTHER, "ok").toString(), USER);
        assertFalse(outcome.isOk());
    }

    @Test public void answerWithoutTheEchoIsRefused() throws Exception {
        AtlasSearch.Outcome outcome =
                AtlasSearch.parseResponse(doorAnswer(null, "ok").toString(), USER);
        assertFalse(outcome.isOk());
    }

    @Test public void failedAtlasGroupIsRefused() throws Exception {
        AtlasSearch.Outcome outcome =
                AtlasSearch.parseResponse(doorAnswer(USER, "error").toString(), USER);
        assertFalse(outcome.isOk());
        assertTrue(outcome.error.contains("boom"));
    }

    @Test public void searchRefusesAnyoneButASignedInIdentity() {
        // Oracle: the client states exactly one identity — a
        // validated signed-in graph id. Guests and malformed ids
        // never reach the door. (Unconfigured builds also refuse
        // here, before any call; both refusals are Outcome.fail.)
        assertFalse(AtlasSearch.search("atlas", null).isOk());
        assertFalse(AtlasSearch.search("atlas", "not-an-id").isOk());
        assertFalse(AtlasSearch.search("atlas", OTHER + "x").isOk());
        assertFalse(AtlasSearch.search("  ", USER).isOk());
    }
}
