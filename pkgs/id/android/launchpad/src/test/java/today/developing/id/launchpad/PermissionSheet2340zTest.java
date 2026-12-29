package today.developing.id.launchpad;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

/**
 * Boundary and wire-contract regression tests for PermissionSheet:
 * MAX_WIRE length limits, Unicode control/separator rejection, array caps,
 * currency path bounds, approval modes, and Ask.answer duration clamping.
 */
public class PermissionSheet2340zTest {
    private static final String ID = "11111111-2222-3333-4444-555555555555";
    private static final String APP = "super.app";
    private static final String PUB = "developing.today";
    private static final String BUILD = "f".repeat(64);
    private static final String HASH = "content/raw-blake3-256." + "a".repeat(64);
    private static final long NOW = 1_800_000_000_000L;

    private JSONObject basePacket() throws JSONException {
        JSONObject ask = new JSONObject()
                .put("key", "time.tick")
                .put("maxUses", 10)
                .put("expires", NOW + 120_000L)
                .put("reason", "Sync frame clock")
                .put("context", "Active viewport")
                .put("warning", false);
        return new JSONObject()
                .put("id", ID)
                .put("app", APP)
                .put("publisher", PUB)
                .put("buildSha256", BUILD)
                .put("allowStanding", true)
                .put("launch", new JSONArray()
                        .put(new JSONObject().put("key", "time.tick").put("limit", "60 Hz")))
                .put("later", new JSONArray())
                .put("requests", new JSONArray().put(ask));
    }

    private PermissionSheet parse(String raw) throws JSONException {
        return new PermissionSheet(raw, APP, PUB, BUILD, NOW);
    }

    private JSONObject chargePacket(String approval, JSONArray path, long currencyExpires, long askExpires)
            throws JSONException {
        JSONObject p = basePacket();
        String key = "currency.charge/gems";
        JSONObject binding = new JSONObject()
                .put("op", "currency.charge")
                .put("currency", "gems")
                .put("app", HASH)
                .put("world", HASH)
                .put("path", path)
                .put("expires", currencyExpires)
                .put("per_tx", "25")
                .put("total", "100")
                .put("approval", approval);
        p.getJSONArray("later").put(new JSONObject().put("key", key).put("payment", binding));
        p.getJSONArray("requests").getJSONObject(0)
                .put("key", key)
                .put("expires", askExpires);
        return p;
    }

    @Test
    public void wireSizeBoundaryAndLaunchLimitFormatting() throws Exception {
        assertThrows(JSONException.class, () -> parse(null));

        String compact = basePacket().toString();
        String exact = compact + " ".repeat(PermissionSheet.MAX_WIRE - compact.length());
        assertEquals(PermissionSheet.MAX_WIRE, exact.length());
        PermissionSheet sheet = parse(exact);
        assertEquals(1, sheet.launch.size());
        assertEquals("Receive clock ticks \u00b7 60 Hz", sheet.launch.get(0));

        String tooLong = exact + " ";
        assertEquals(PermissionSheet.MAX_WIRE + 1, tooLong.length());
        assertThrows(JSONException.class, () -> parse(tooLong));
    }

    @Test
    public void rejectsControlFormatAndUnicodeLineParagraphSeparators() throws Exception {
        String[] forbidden = {"bad\u0007bell", "bad\u200bzwsp", "bad\u2028ls", "bad\u2029ps"};
        for (String text : forbidden) {
            JSONObject badReason = basePacket();
            badReason.getJSONArray("requests").getJSONObject(0).put("reason", text);
            assertThrows(JSONException.class, () -> parse(badReason.toString()));

            JSONObject badContext = basePacket();
            badContext.getJSONArray("requests").getJSONObject(0).put("context", text);
            assertThrows(JSONException.class, () -> parse(badContext.toString()));

            JSONObject badLimit = basePacket();
            badLimit.getJSONArray("launch").getJSONObject(0).put("limit", text);
            assertThrows(JSONException.class, () -> parse(badLimit.toString()));
        }
    }

    @Test
    public void enforcesExactRequestAndGroupArrayCaps() throws Exception {
        JSONObject maxReqs = basePacket();
        JSONArray reqs = maxReqs.getJSONArray("requests");
        for (int i = 1; i < 32; i++) {
            reqs.put(new JSONObject()
                    .put("key", "time.tick")
                    .put("maxUses", 1)
                    .put("expires", NOW + 10_000L + i)
                    .put("reason", "r" + i)
                    .put("context", "c" + i)
                    .put("warning", false));
        }
        assertEquals(32, parse(maxReqs.toString()).asks.size());

        reqs.put(new JSONObject()
                .put("key", "time.tick")
                .put("maxUses", 1)
                .put("expires", NOW + 10_099L)
                .put("reason", "overflow")
                .put("context", "overflow")
                .put("warning", false));
        assertThrows(JSONException.class, () -> parse(maxReqs.toString()));

        JSONObject maxLaunch = basePacket();
        JSONArray launch = maxLaunch.getJSONArray("launch");
        for (int i = 1; i < 256; i++) {
            launch.put(new JSONObject().put("key", "time.tick").put("limit", ""));
        }
        assertEquals(256, parse(maxLaunch.toString()).launch.size());

        launch.put(new JSONObject().put("key", "time.tick").put("limit", ""));
        assertThrows(JSONException.class, () -> parse(maxLaunch.toString()));
    }

    @Test
    public void currencyPathBoundsAndStandingApprovalRendering() throws Exception {
        // Empty path renders root "/" and "standing" renders "No further confirmation".
        JSONObject rootStanding = chargePacket("standing", new JSONArray(), NOW + 60_000L, NOW + 60_000L);
        PermissionSheet sheet = parse(rootStanding.toString());
        PermissionSheet.Currency currency = sheet.asks.get(0).currency;
        assertNotNull(currency);
        assertTrue(currency.terms.contains("No further confirmation"));
        assertTrue(currency.terms.contains("\nPath /\n"));

        // Exact 257-char path: '/' + 128 + '/' + 127 = 257 chars (accepted).
        JSONArray path257 = new JSONArray().put("a".repeat(128)).put("b".repeat(127));
        PermissionSheet ok257 = parse(chargePacket("always", path257, NOW + 60_000L, NOW + 60_000L).toString());
        assertTrue(ok257.asks.get(0).currency.terms.contains("Confirm each charge"));

        // 258-char path: '/' + 128 + '/' + 128 = 258 chars (rejected).
        JSONArray path258 = new JSONArray().put("a".repeat(128)).put("b".repeat(128));
        assertThrows(JSONException.class,
                () -> parse(chargePacket("always", path258, NOW + 60_000L, NOW + 60_000L).toString()));

        // "." segment and non-string segment are rejected.
        assertThrows(JSONException.class,
                () -> parse(chargePacket("always", new JSONArray().put("."), NOW + 60_000L, NOW + 60_000L).toString()));
        assertThrows(JSONException.class,
                () -> parse(chargePacket("always", new JSONArray().put(42), NOW + 60_000L, NOW + 60_000L).toString()));

        // Ask expiry exceeding currency expiry is refused.
        assertThrows(JSONException.class,
                () -> parse(chargePacket("always", new JSONArray(), NOW + 60_000L, NOW + 60_001L).toString()));
    }

    @Test
    public void answerDurationClampingAndExactExpiryBoundary() throws Exception {
        PermissionSheet sheet = parse(basePacket().toString());
        PermissionSheet.Ask ask = sheet.asks.get(0);

        // At expires - 1 ms, grant succeeds; at expires, grant fails.
        JSONObject edgeGrant = ask.answer("once", "10", "", ask.expires - 1);
        assertEquals(1L, edgeGrant.getLong("maxUses"));
        assertEquals(ask.expires, edgeGrant.getLong("expires"));
        assertThrows(JSONException.class, () -> ask.answer("once", "1", "", ask.expires));

        // Duration strictly shorter than remaining window narrows expiry.
        JSONObject narrowed = ask.answer("session", "4", "30", NOW);
        assertEquals(4L, narrowed.getLong("maxUses"));
        assertEquals(NOW + 30_000L, narrowed.getLong("expires"));

        // Duration larger than remaining window keeps original expiry rather than extending it.
        JSONObject clamped = ask.answer("session", "4", "999", NOW);
        assertEquals(ask.expires, clamped.getLong("expires"));

        // Unknown action is refused.
        assertThrows(JSONException.class, () -> ask.answer("forever", "1", "", NOW));
    }
}
