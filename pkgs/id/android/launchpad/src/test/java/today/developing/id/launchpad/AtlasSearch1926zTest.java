package today.developing.id.launchpad;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure JVM unit tests for AtlasSearch request JSON construction and
 * scoped response validation (#30921).
 */
public final class AtlasSearch1926zTest {
    private static final String USER_ID =
            "u-0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    @Test
    public void buildRequestJsonEmitsExactDoorContractFields() throws Exception {
        JSONObject req = new JSONObject(AtlasSearch.buildRequestJson("roc parity", USER_ID));
        assertEquals("roc parity", req.getString("query"));
        assertEquals(USER_ID, req.getString("launchpad_user"));
        assertEquals(AtlasSearch.PER_SOURCE, req.getInt("perSource"));
    }

    @Test
    public void parseResponseAcceptsMatchingScopeAndExtractsAtlasLiveResults() throws Exception {
        JSONArray rows = new JSONArray()
                .put(new JSONObject().put("title", "Doc A").put("snippet", "Snip A").put("text", "Body A"))
                .put(JSONObject.NULL)
                .put(new JSONObject().put("title", "Doc B"));
        JSONArray groups = new JSONArray()
                .put(new JSONObject().put("source", "other").put("status", "error"))
                .put(new JSONObject().put("source", "atlas-live").put("status", "ok").put("results", rows));
        String raw = new JSONObject()
                .put("launchpadUser", USER_ID)
                .put("groups", groups)
                .toString();

        AtlasSearch.Outcome outcome = AtlasSearch.parseResponse(raw, USER_ID);
        assertTrue(outcome.isOk());
        assertNull(outcome.error);
        assertNotNull(outcome.results);
        assertEquals(2, outcome.results.size());
        assertEquals("Doc A", outcome.results.get(0).title);
        assertEquals("Snip A", outcome.results.get(0).snippet);
        assertEquals("Body A", outcome.results.get(0).text);
        assertEquals("Doc B", outcome.results.get(1).title);
        assertEquals("", outcome.results.get(1).snippet);
    }

    @Test
    public void parseResponseRefusesScopeMismatchMissingGroupErrorsAndOversizedInput() throws Exception {
        assertFalse(AtlasSearch.parseResponse(null, USER_ID).isOk());
        assertFalse(AtlasSearch.parseResponse("", USER_ID).isOk());
        assertFalse(AtlasSearch.parseResponse("{bad", USER_ID).isOk());

        String wrongUser = new JSONObject()
                .put("launchpadUser", "u-ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff")
                .put("groups", new JSONArray())
                .toString();
        AtlasSearch.Outcome scopeFail = AtlasSearch.parseResponse(wrongUser, USER_ID);
        assertFalse(scopeFail.isOk());
        assertTrue(scopeFail.error.contains("scope"));

        String noGroups = new JSONObject().put("launchpadUser", USER_ID).toString();
        assertFalse(AtlasSearch.parseResponse(noGroups, USER_ID).isOk());

        String noAtlasGroup = new JSONObject()
                .put("launchpadUser", USER_ID)
                .put("groups", new JSONArray().put(new JSONObject().put("source", "github").put("status", "ok")))
                .toString();
        assertFalse(AtlasSearch.parseResponse(noAtlasGroup, USER_ID).isOk());

        String atlasErr = new JSONObject()
                .put("launchpadUser", USER_ID)
                .put("groups", new JSONArray().put(new JSONObject()
                        .put("source", "atlas-live")
                        .put("status", "error")
                        .put("note", "timeout")))
                .toString();
        AtlasSearch.Outcome errOutcome = AtlasSearch.parseResponse(atlasErr, USER_ID);
        assertFalse(errOutcome.isOk());
        assertTrue(errOutcome.error.contains("timeout"));

        StringBuilder huge = new StringBuilder(AtlasSearch.MAX_RESPONSE_BYTES + 16);
        for (int i = 0; i < AtlasSearch.MAX_RESPONSE_BYTES + 1; i++) {
            huge.append('x');
        }
        assertFalse(AtlasSearch.parseResponse(huge.toString(), USER_ID).isOk());
    }
}
