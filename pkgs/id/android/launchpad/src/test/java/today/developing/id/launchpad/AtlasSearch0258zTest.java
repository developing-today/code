package today.developing.id.launchpad;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

/**
 * Scope-echo, payload contract, and response-bound hardening tests for AtlasSearch (#20785).
 */
public class AtlasSearch0258zTest {
    private static final String USER_ID =
            "u-0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    private static final String OTHER_USER =
            "u-fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

    @Test
    public void buildRequestJsonProducesExactDoorContract() throws Exception {
        String raw = AtlasSearch.buildRequestJson("roc parity", USER_ID);
        JSONObject parsed = new JSONObject(raw);
        assertEquals("roc parity", parsed.getString("query"));
        assertEquals(USER_ID, parsed.getString("launchpad_user"));
        assertEquals(AtlasSearch.PER_SOURCE, parsed.getInt("perSource"));
    }

    @Test
    public void parseResponseEnforcesUserScopeEchoAndGroupStatus() throws Exception {
        JSONObject valid = new JSONObject()
                .put("launchpadUser", USER_ID)
                .put("groups", new JSONArray()
                        .put(new JSONObject().put("source", "other-source").put("status", "error"))
                        .put(new JSONObject()
                                .put("source", "atlas-live")
                                .put("status", "ok")
                                .put("results", new JSONArray()
                                        .put(new JSONObject()
                                                .put("title", "Doc One")
                                                .put("snippet", "Summary")
                                                .put("text", "Full body"))
                                        .put(JSONObject.NULL)
                                        .put(new JSONObject()
                                                .put("title", "Doc Two")))));

        AtlasSearch.Outcome ok = AtlasSearch.parseResponse(valid.toString(), USER_ID);
        assertTrue(ok.isOk());
        assertNull(ok.error);
        assertEquals(2, ok.results.size());
        assertEquals("Doc One", ok.results.get(0).title);
        assertEquals("Summary", ok.results.get(0).snippet);
        assertEquals("Full body", ok.results.get(0).text);
        assertEquals("Doc Two", ok.results.get(1).title);
        assertEquals("", ok.results.get(1).snippet);

        // Mismatched scope echo must fail closed.
        AtlasSearch.Outcome wrongScope = AtlasSearch.parseResponse(valid.toString(), OTHER_USER);
        assertFalse(wrongScope.isOk());
        assertTrue(wrongScope.error.contains("scope"));

        // atlas-live group with non-ok status propagates note.
        JSONObject errored = new JSONObject()
                .put("launchpadUser", USER_ID)
                .put("groups", new JSONArray().put(new JSONObject()
                        .put("source", "atlas-live")
                        .put("status", "timeout")
                        .put("note", "upstream deadline")));
        AtlasSearch.Outcome failedGroup = AtlasSearch.parseResponse(errored.toString(), USER_ID);
        assertFalse(failedGroup.isOk());
        assertTrue(failedGroup.error.contains("upstream deadline"));

        // Missing atlas-live group fails closed.
        JSONObject noAtlas = new JSONObject()
                .put("launchpadUser", USER_ID)
                .put("groups", new JSONArray().put(new JSONObject().put("source", "github").put("status", "ok")));
        assertFalse(AtlasSearch.parseResponse(noAtlas.toString(), USER_ID).isOk());
    }

    @Test
    public void parseResponseRejectsNullEmptyOversizedAndMalformedPayloads() {
        assertFalse(AtlasSearch.parseResponse(null, USER_ID).isOk());
        assertFalse(AtlasSearch.parseResponse("", USER_ID).isOk());
        assertFalse(AtlasSearch.parseResponse("{not-json", USER_ID).isOk());
        assertFalse(AtlasSearch.parseResponse("{\"launchpadUser\":\"" + USER_ID + "\"}", USER_ID).isOk());

        StringBuilder tooLarge = new StringBuilder(AtlasSearch.MAX_RESPONSE_BYTES + 16);
        for (int i = 0; i <= AtlasSearch.MAX_RESPONSE_BYTES; i++) {
            tooLarge.append('a');
        }
        AtlasSearch.Outcome oversized = AtlasSearch.parseResponse(tooLarge.toString(), USER_ID);
        assertFalse(oversized.isOk());
        assertTrue(oversized.error.contains("oversized"));
    }

    @Test
    public void searchFailsClosedBeforeNetworkOnInvalidIdentityOrBlankQuery() {
        if (!AtlasSearch.isConfigured()) {
            AtlasSearch.Outcome unconfigured = AtlasSearch.search("test", USER_ID);
            assertFalse(unconfigured.isOk());
            assertTrue(unconfigured.error.contains("not configured"));
        } else {
            assertFalse(AtlasSearch.search("test", "not-a-user").isOk());
            assertFalse(AtlasSearch.search("   ", USER_ID).isOk());
        }
    }
}
