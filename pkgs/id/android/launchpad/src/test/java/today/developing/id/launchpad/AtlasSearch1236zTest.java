package today.developing.id.launchpad;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

public final class AtlasSearch1236zTest {

    @Test
    public void constantsAndRequestJsonMatchDoorContract() throws Exception {
        assertEquals(262144, AtlasSearch.MAX_RESPONSE_BYTES);
        assertEquals(5000, AtlasSearch.CONNECT_TIMEOUT_MS);
        assertEquals(30000, AtlasSearch.READ_TIMEOUT_MS);
        assertEquals(8, AtlasSearch.PER_SOURCE);

        JSONObject parsed = new JSONObject(AtlasSearch.buildRequestJson("roc parity", "user-123"));
        assertEquals("roc parity", parsed.getString("query"));
        assertEquals("user-123", parsed.getString("launchpad_user"));
        assertEquals(AtlasSearch.PER_SOURCE, parsed.getInt("perSource"));
    }

    @Test
    public void parseResponseFailsClosedOnOversizedScopeMismatchAndErrors() throws Exception {
        assertFalse(AtlasSearch.parseResponse(null, "u1").isOk());
        assertFalse(AtlasSearch.parseResponse("", "u1").isOk());
        assertFalse(AtlasSearch.parseResponse("x".repeat(AtlasSearch.MAX_RESPONSE_BYTES + 1), "u1").isOk());
        assertFalse(AtlasSearch.parseResponse("{not-json", "u1").isOk());

        JSONObject wrongUser = new JSONObject()
                .put("launchpadUser", "other-user")
                .put("groups", new JSONArray());
        AtlasSearch.Outcome scopeFail = AtlasSearch.parseResponse(wrongUser.toString(), "u1");
        assertFalse(scopeFail.isOk());
        assertNull(scopeFail.results);

        JSONObject noGroups = new JSONObject().put("launchpadUser", "u1");
        assertFalse(AtlasSearch.parseResponse(noGroups.toString(), "u1").isOk());

        JSONObject noAtlas = new JSONObject()
                .put("launchpadUser", "u1")
                .put("groups", new JSONArray().put(new JSONObject().put("source", "other").put("status", "ok")));
        assertFalse(AtlasSearch.parseResponse(noAtlas.toString(), "u1").isOk());

        JSONObject errorAtlas = new JSONObject()
                .put("launchpadUser", "u1")
                .put("groups", new JSONArray().put(
                        new JSONObject().put("source", "atlas-live").put("status", "error").put("note", "timeout")));
        AtlasSearch.Outcome errOut = AtlasSearch.parseResponse(errorAtlas.toString(), "u1");
        assertFalse(errOut.isOk());
        assertTrue(errOut.error.contains("timeout"));
    }

    @Test
    public void parseResponseExtractsAtlasLiveResultsAndSkipsOtherGroupsAndNullRows() throws Exception {
        JSONArray rows = new JSONArray()
                .put(JSONObject.NULL)
                .put(new JSONObject().put("title", "Doc A").put("snippet", "snip").put("text", "body"))
                .put(new JSONObject().put("title", "Doc B"));

        JSONArray groups = new JSONArray()
                .put(new JSONObject().put("source", "github-cache").put("status", "error"))
                .put(new JSONObject().put("source", "atlas-live").put("status", "ok").put("results", rows));

        JSONObject payload = new JSONObject()
                .put("launchpadUser", "u1")
                .put("groups", groups);

        AtlasSearch.Outcome ok = AtlasSearch.parseResponse(payload.toString(), "u1");
        assertTrue(ok.isOk());
        assertNull(ok.error);
        assertEquals(2, ok.results.size());
        assertEquals("Doc A", ok.results.get(0).title);
        assertEquals("snip", ok.results.get(0).snippet);
        assertEquals("body", ok.results.get(0).text);
        assertEquals("Doc B", ok.results.get(1).title);
        assertEquals("", ok.results.get(1).snippet);
        assertEquals("", ok.results.get(1).text);
    }
}
