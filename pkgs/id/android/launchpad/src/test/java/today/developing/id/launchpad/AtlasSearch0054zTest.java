package today.developing.id.launchpad;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public class AtlasSearch0054zTest {
    private static final String USER = "u-" + "1".repeat(64);
    private static final String OTHER = "u-" + "2".repeat(64);

    @Test
    public void constantsMatchDoorContract() {
        assertEquals(262144, AtlasSearch.MAX_RESPONSE_BYTES);
        assertEquals(5000, AtlasSearch.CONNECT_TIMEOUT_MS);
        assertEquals(30000, AtlasSearch.READ_TIMEOUT_MS);
        assertEquals(8, AtlasSearch.PER_SOURCE);
        assertTrue(AtlasSearch.READ_TIMEOUT_MS > 25000);
    }

    @Test
    public void buildRequestJsonPreservesUnicodeAndQuotes() throws Exception {
        String query = "caf\u00e9 \"roc\" & id";
        String json = AtlasSearch.buildRequestJson(query, USER);
        JSONObject parsed = new JSONObject(json);
        assertEquals(query, parsed.getString("query"));
        assertEquals(USER, parsed.getString("launchpad_user"));
        assertEquals(AtlasSearch.PER_SOURCE, parsed.getInt("perSource"));
    }

    @Test
    public void parseResponseRejectsNullEmptyAndOversized() {
        AtlasSearch.Outcome nullOut = AtlasSearch.parseResponse(null, USER);
        assertFalse(nullOut.isOk());
        assertNull(nullOut.results);
        assertEquals("empty or oversized response", nullOut.error);

        AtlasSearch.Outcome emptyOut = AtlasSearch.parseResponse("", USER);
        assertFalse(emptyOut.isOk());
        assertEquals("empty or oversized response", emptyOut.error);

        String oversized = " ".repeat(AtlasSearch.MAX_RESPONSE_BYTES + 1);
        AtlasSearch.Outcome overOut = AtlasSearch.parseResponse(oversized, USER);
        assertFalse(overOut.isOk());
        assertEquals("empty or oversized response", overOut.error);
    }

    @Test
    public void parseResponseAcceptsExactMaxResponseBytesBoundary() throws Exception {
        JSONObject base = new JSONObject()
                .put("launchpadUser", USER)
                .put("groups", new JSONArray().put(new JSONObject()
                        .put("source", "atlas-live")
                        .put("status", "ok")
                        .put("results", new JSONArray().put(new JSONObject()
                                .put("title", "t1")
                                .put("snippet", "s1")
                                .put("text", "body1")))));
        String raw = base.toString();
        assertTrue(raw.length() < AtlasSearch.MAX_RESPONSE_BYTES);
        String padded = raw + " ".repeat(AtlasSearch.MAX_RESPONSE_BYTES - raw.length());
        assertEquals(AtlasSearch.MAX_RESPONSE_BYTES, padded.length());

        AtlasSearch.Outcome out = AtlasSearch.parseResponse(padded, USER);
        assertTrue(out.isOk());
        assertEquals(1, out.results.size());
        assertEquals("t1", out.results.get(0).title);
        assertEquals("s1", out.results.get(0).snippet);
        assertEquals("body1", out.results.get(0).text);
    }

    @Test
    public void parseResponseSkipsNullGroupsAndNullRowsAndDefaultsMissingFields() throws Exception {
        JSONArray rows = new JSONArray()
                .put(JSONObject.NULL)
                .put(new JSONObject())
                .put(new JSONObject().put("title", "only-title"));
        JSONArray groups = new JSONArray()
                .put(JSONObject.NULL)
                .put(new JSONObject().put("source", "github").put("status", "ok"))
                .put(new JSONObject()
                        .put("source", "atlas-live")
                        .put("status", "ok")
                        .put("results", rows));
        JSONObject body = new JSONObject()
                .put("launchpadUser", USER)
                .put("groups", groups);

        AtlasSearch.Outcome out = AtlasSearch.parseResponse(body.toString(), USER);
        assertTrue(out.isOk());
        assertEquals(2, out.results.size());
        assertEquals("", out.results.get(0).title);
        assertEquals("", out.results.get(0).snippet);
        assertEquals("", out.results.get(0).text);
        assertEquals("only-title", out.results.get(1).title);
        assertEquals("", out.results.get(1).snippet);
    }

    @Test
    public void parseResponseRefusesMissingOrMalformedResults() throws Exception {
        JSONObject body = new JSONObject()
                .put("launchpadUser", USER)
                .put("groups", new JSONArray().put(new JSONObject()
                        .put("source", "atlas-live")
                        .put("status", "ok")));

        AtlasSearch.Outcome out = AtlasSearch.parseResponse(body.toString(), USER);
        assertFalse(out.isOk());
        assertNull(out.results);
        assertEquals(AtlasSearchScreen.State.FAILED, AtlasSearchScreen.afterSearch(out));
        JSONObject group = body.getJSONArray("groups").getJSONObject(0);
        for (Object invalid : new Object[]{JSONObject.NULL, "[]", new JSONObject()}) {
            group.put("results", invalid);
            AtlasSearch.Outcome bad = AtlasSearch.parseResponse(body.toString(), USER);
            assertFalse(bad.isOk());
            assertNull(bad.results);
        }
    }

    @Test
    public void parseResponseRejectsScopeMismatchMissingGroupsAndErrors() throws Exception {
        JSONObject wrongScope = new JSONObject()
                .put("launchpadUser", OTHER)
                .put("groups", new JSONArray());
        AtlasSearch.Outcome scopeOut = AtlasSearch.parseResponse(wrongScope.toString(), USER);
        assertFalse(scopeOut.isOk());
        assertEquals("the answer does not state the scope it ran under", scopeOut.error);

        JSONObject noGroups = new JSONObject().put("launchpadUser", USER);
        AtlasSearch.Outcome noGroupsOut = AtlasSearch.parseResponse(noGroups.toString(), USER);
        assertFalse(noGroupsOut.isOk());
        assertEquals("the answer carries no groups", noGroupsOut.error);

        JSONObject noAtlas = new JSONObject()
                .put("launchpadUser", USER)
                .put("groups", new JSONArray().put(new JSONObject().put("source", "github").put("status", "ok")));
        AtlasSearch.Outcome noAtlasOut = AtlasSearch.parseResponse(noAtlas.toString(), USER);
        assertFalse(noAtlasOut.isOk());
        assertEquals("the answer carries no atlas group", noAtlasOut.error);

        JSONObject failedDefault = new JSONObject()
                .put("launchpadUser", USER)
                .put("groups", new JSONArray().put(new JSONObject()
                        .put("source", "atlas-live")
                        .put("status", "error")));
        AtlasSearch.Outcome failDefaultOut = AtlasSearch.parseResponse(failedDefault.toString(), USER);
        assertFalse(failDefaultOut.isOk());
        assertEquals("atlas search failed: unknown", failDefaultOut.error);

        JSONObject failedNote = new JSONObject()
                .put("launchpadUser", USER)
                .put("groups", new JSONArray().put(new JSONObject()
                        .put("source", "atlas-live")
                        .put("status", "error")
                        .put("note", "rate limited")));
        AtlasSearch.Outcome failNoteOut = AtlasSearch.parseResponse(failedNote.toString(), USER);
        assertFalse(failNoteOut.isOk());
        assertEquals("atlas search failed: rate limited", failNoteOut.error);

        AtlasSearch.Outcome malformedOut = AtlasSearch.parseResponse("{not-json", USER);
        assertFalse(malformedOut.isOk());
        assertEquals("unparseable response", malformedOut.error);
    }
}
