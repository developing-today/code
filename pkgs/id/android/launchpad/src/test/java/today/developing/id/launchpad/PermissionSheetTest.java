package today.developing.id.launchpad;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public class PermissionSheetTest {
    private static final String BUILD = "a".repeat(64);
    private static final String ID = "fb5bfac1-6ba1-4196-97fa-e4e85d7b605c";
    private static final long NOW = 1800000000000L;
    private static final String KEY = "content/raw-blake3-256." + "b".repeat(64);

    private JSONObject packet() throws JSONException {
        JSONObject ask = new JSONObject().put("key", KEY).put("maxUses", 6)
                .put("expires", NOW + 60000).put("reason", "<b>story</b>")
                .put("context", "Read one page").put("warning", true);
        return new JSONObject().put("id", ID).put("app", "counter").put("publisher", "example")
                .put("buildSha256", BUILD).put("allowStanding", false)
                .put("launch", new JSONArray().put(new JSONObject().put("key", "time.tick").put("limit", "")))
                .put("later", new JSONArray()).put("requests", new JSONArray().put(ask));
    }

    private PermissionSheet read(JSONObject value) throws JSONException {
        return new PermissionSheet(value.toString(), "counter", "example", BUILD, NOW);
    }

    @Test public void identityAndControlsAreIndependentOfGuestText() throws Exception {
        PermissionSheet sheet = read(packet());
        assertEquals(ID, sheet.id);
        assertEquals("Receive clock ticks", sheet.launch.get(0));
        assertTrue(sheet.later.isEmpty());
        PermissionSheet.Ask ask = sheet.asks.get(0);
        assertTrue(ask.warning);
        assertEquals("Read graph object " + KEY, ask.title);
        assertEquals("<b>story</b>", ask.reason);
        assertEquals("Read one page", ask.context);
        for (String field : new String[]{"app", "publisher", "buildSha256", "id"}) {
            assertThrows(JSONException.class, () -> read(packet().put(field, "other")));
        }
    }

    @Test public void choicesCanOnlyNarrowTheRequest() throws Exception {
        PermissionSheet.Ask ask = read(packet()).asks.get(0);
        assertEquals(1, ask.answer("once", "6", "", NOW).getLong("maxUses"));
        JSONObject grant = ask.answer("session", "2", "10", NOW);
        assertEquals(2, grant.getLong("maxUses"));
        assertEquals(NOW + 10000, grant.getLong("expires"));
        assertEquals(NOW + 60000, ask.answer("session", "6", "300", NOW).getLong("expires"));
        assertThrows(JSONException.class, () -> ask.answer("standing", "3", "", NOW));
        assertThrows(JSONException.class, () -> ask.answer("session", "7", "", NOW));
        assertThrows(JSONException.class, () -> ask.answer("session", "0", "", NOW));
        assertThrows(JSONException.class, () -> ask.answer("once", "1", "", NOW + 60000));
        assertEquals("never", ask.answer("never", "", "", NOW).getString("action"));
        assertEquals("deny", ask.answer("deny", "", "", NOW).getString("action"));
        PermissionSheet allowed = read(packet().put("allowStanding", true));
        assertEquals(3, allowed.asks.get(0).answer("standing", "3", "", NOW).getLong("maxUses"));
    }

    @Test public void invalidInputsDoNotBecomePrompts() throws Exception {
        for (Object[] entry : new Object[][]{{"key", "graph.any"}, {"reason", "a\nb"},
                {"context", "a\u202eb"}, {"maxUses", "1"}, {"expires", NOW}, {"warning", "false"}}) {
            JSONObject raw = packet();
            raw.getJSONArray("requests").getJSONObject(0).put((String) entry[0], entry[1]);
            assertThrows(JSONException.class, () -> read(raw));
        }
        assertThrows(JSONException.class, () -> read(packet().put("requests", new JSONArray())));
    }
}
