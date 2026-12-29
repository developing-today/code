package today.developing.id.launchpad;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import java.util.Collections;

import static org.junit.Assert.*;

/**
 * Pure JVM regression tests for {@link AtlasSearch} request construction and
 * strict scope-echo response parsing (#30921).
 */
public final class AtlasSearch0244zTest {
    private static String repeatChar(char c, int count) {
        StringBuilder sb = new StringBuilder(count);
        for (int i = 0; i < count; i++) sb.append(c);
        return sb.toString();
    }

    private static final String USER_A = "u-" + repeatChar('1', 64);
    private static final String USER_B = "u-" + repeatChar('2', 64);

    @Test
    public void buildRequestJsonMatchesDoorContract() throws Exception {
        String raw = AtlasSearch.buildRequestJson("roc platform", USER_A);
        JSONObject parsed = new JSONObject(raw);
        assertEquals("roc platform", parsed.getString("query"));
        assertEquals(USER_A, parsed.getString("launchpad_user"));
        assertEquals(AtlasSearch.PER_SOURCE, parsed.getInt("perSource"));
    }

    @Test
    public void parseResponseAcceptsEchoedScopeAndFiltersAtlasLiveGroup() throws Exception {
        JSONObject otherGroup = new JSONObject()
                .put("source", "pm-local")
                .put("status", "ok")
                .put("results", new JSONArray().put(new JSONObject().put("title", "Ignored")));

        JSONArray rows = new JSONArray()
                .put(new JSONObject()
                        .put("title", "Atlas Note")
                        .put("snippet", "Summary snippet")
                        .put("text", "Full body"))
                .put(JSONObject.NULL)
                .put(new JSONObject().put("title", "Minimal Row"));

        JSONObject atlasGroup = new JSONObject()
                .put("source", "atlas-live")
                .put("status", "ok")
                .put("results", rows);

        JSONObject body = new JSONObject()
                .put("launchpadUser", USER_A)
                .put("groups", new JSONArray().put(otherGroup).put(JSONObject.NULL).put(atlasGroup));

        AtlasSearch.Outcome outcome = AtlasSearch.parseResponse(body.toString(), USER_A);
        assertTrue(outcome.isOk());
        assertNull(outcome.error);
        assertEquals(2, outcome.results.size());
        assertEquals("Atlas Note", outcome.results.get(0).title);
        assertEquals("Summary snippet", outcome.results.get(0).snippet);
        assertEquals("Full body", outcome.results.get(0).text);
        assertEquals("Minimal Row", outcome.results.get(1).title);
        assertEquals("", outcome.results.get(1).snippet);
        assertEquals("", outcome.results.get(1).text);
    }

    @Test
    public void parseResponseAcceptsExplicitlyEmptyResultsWhenAtlasLiveIsOk() throws Exception {
        JSONObject body = new JSONObject()
                .put("launchpadUser", USER_A)
                .put("groups", new JSONArray().put(new JSONObject()
                        .put("source", "atlas-live")
                        .put("status", "ok")
                        .put("results", new JSONArray())));

        AtlasSearch.Outcome outcome = AtlasSearch.parseResponse(body.toString(), USER_A);
        assertTrue(outcome.isOk());
        assertTrue(outcome.results.isEmpty());
        assertEquals(AtlasSearchScreen.State.EMPTY, AtlasSearchScreen.afterSearch(outcome));
    }

    @Test
    public void parseResponseRefusesDroppedOrMismatchedScope() throws Exception {
        JSONObject validGroup = new JSONObject()
                .put("source", "atlas-live")
                .put("status", "ok")
                .put("results", new JSONArray());

        JSONObject wrongUser = new JSONObject()
                .put("launchpadUser", USER_B)
                .put("groups", new JSONArray().put(validGroup));
        AtlasSearch.Outcome mismatch = AtlasSearch.parseResponse(wrongUser.toString(), USER_A);
        assertFalse(mismatch.isOk());
        assertEquals("the answer does not state the scope it ran under", mismatch.error);

        JSONObject missingUser = new JSONObject()
                .put("groups", new JSONArray().put(validGroup));
        AtlasSearch.Outcome dropped = AtlasSearch.parseResponse(missingUser.toString(), USER_A);
        assertFalse(dropped.isOk());
        assertEquals("the answer does not state the scope it ran under", dropped.error);
    }

    @Test
    public void parseResponseFailsClosedOnErrorsMissingGroupsAndOversizedPayloads() throws Exception {
        assertFalse(AtlasSearch.parseResponse(null, USER_A).isOk());
        assertFalse(AtlasSearch.parseResponse("", USER_A).isOk());
        assertFalse(AtlasSearch.parseResponse("{not-json", USER_A).isOk());

        String oversized = repeatChar(' ', AtlasSearch.MAX_RESPONSE_BYTES + 1);
        AtlasSearch.Outcome tooBig = AtlasSearch.parseResponse(oversized, USER_A);
        assertFalse(tooBig.isOk());
        assertEquals("empty or oversized response", tooBig.error);

        JSONObject noGroups = new JSONObject().put("launchpadUser", USER_A);
        AtlasSearch.Outcome missingGroups = AtlasSearch.parseResponse(noGroups.toString(), USER_A);
        assertFalse(missingGroups.isOk());
        assertEquals("the answer carries no groups", missingGroups.error);

        JSONObject noAtlas = new JSONObject()
                .put("launchpadUser", USER_A)
                .put("groups", new JSONArray().put(new JSONObject().put("source", "other").put("status", "ok")));
        AtlasSearch.Outcome missingAtlas = AtlasSearch.parseResponse(noAtlas.toString(), USER_A);
        assertFalse(missingAtlas.isOk());
        assertEquals("the answer carries no atlas group", missingAtlas.error);

        JSONObject erroredAtlas = new JSONObject()
                .put("launchpadUser", USER_A)
                .put("groups", new JSONArray().put(new JSONObject()
                        .put("source", "atlas-live")
                        .put("status", "error")
                        .put("note", "upstream timeout")));
        AtlasSearch.Outcome failed = AtlasSearch.parseResponse(erroredAtlas.toString(), USER_A);
        assertFalse(failed.isOk());
        assertEquals("atlas search failed: upstream timeout", failed.error);

        AtlasSearch.Outcome okHelper = AtlasSearch.Outcome.ok(Collections.<AtlasSearch.Result>emptyList());
        assertTrue(okHelper.isOk());
        assertNotNull(okHelper.results);
    }
}
