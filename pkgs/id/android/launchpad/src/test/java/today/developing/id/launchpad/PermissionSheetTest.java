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

    private JSONObject currency(String op, String unit) throws JSONException {
        JSONObject row = packet();
        JSONObject binding = new JSONObject().put("currency", unit).put("op", op)
                .put("app", KEY).put("world", KEY).put("expires", NOW + 60000)
                .put("path", new JSONArray().put("shop").put("tools"));
        if (op.equals("currency.charge"))
            binding.put("per_tx", "9").put("total", "50").put("approval", "2");
        String key = op + "/" + unit;
        row.getJSONArray("later").put(new JSONObject().put("key", key).put("payment", binding));
        row.getJSONArray("requests").getJSONObject(0).put("key", key).put("warning", false);
        return row;
    }

    private JSONObject terms(JSONObject row) throws JSONException {
        return row.getJSONArray("later").getJSONObject(0).getJSONObject("payment");
    }

    @Test public void exactChargeCapsAreOptInAndOnlyNarrow() throws Exception {
        String unit = "A".repeat(128);
        PermissionSheet sheet = read(currency("currency.charge", unit));
        PermissionSheet.Ask ask = sheet.asks.get(0);
        assertEquals("Allow charges in " + unit, ask.title);
        assertTrue(sheet.later.get(0).contains("Confirm above 2"));
        assertTrue(ask.currency.terms.contains("9 per charge"));
        assertTrue(ask.currency.terms.contains("50 in total"));
        assertTrue(ask.currency.terms.contains("Path /shop/tools"));
        assertTrue(ask.currency.terms.contains("World " + KEY));
        JSONObject choice = ask.answer("once", "6", "10", NOW, "3", "4");
        assertEquals(1, choice.getLong("maxUses"));
        assertEquals(NOW + 10000, choice.getLong("expires"));
        assertEquals("3", choice.getJSONObject("caps").get("per_tx"));
        assertEquals("4", choice.getJSONObject("caps").get("total"));
        for (String[] caps : new String[][]{{"10","30"}, {"1","51"}, {"5","4"}, {"0","1"}, {"01","2"}, {"",""}})
            assertThrows(JSONException.class, () -> ask.answer("session", "3", "", NOW, caps[0], caps[1]));
        assertThrows(JSONException.class, () -> ask.answer("session", "3", "", NOW));
        assertThrows(JSONException.class, () -> ask.answer("standing", "3", "", NOW, "3", "4"));
        for (String action : new String[]{"deny", "never"})
            assertEquals(1, ask.answer(action, "", "", NOW, "bad", "bad").length());
    }

    @Test public void ratesNeedBothFieldsAndApplyOnlyToCharges() throws Exception {
        JSONObject row = currency("currency.charge", "coins");
        terms(row).put("purpose", "tools").put("rateLimit", 2);
        assertThrows(JSONException.class, () -> read(row));
        terms(row).put("rateWindowMs", 60000);
        PermissionSheet sheet = read(row);
        assertTrue(sheet.asks.get(0).currency.terms.contains("Charge limit 2 per fixed 60000 ms window"));
        assertTrue(sheet.later.get(0).contains("Charge limit 2 per fixed 60000 ms window"));
        for (Object value : new Object[]{0, -1, "2", 2.5, 9007199254740992L, JSONObject.NULL}) {
            terms(row).put("rateLimit", value);
            assertThrows(JSONException.class, () -> read(row));
        }
        JSONObject balance = currency("currency.balance.read", "coins");
        terms(balance).put("rateLimit", 2).put("rateWindowMs", 60000);
        assertThrows(JSONException.class, () -> read(balance));
    }

    @Test public void exactPurposeComesOnlyFromTheChargeBinding() throws Exception {
        JSONObject row = currency("currency.charge", "coins");
        terms(row).put("purpose", "tool:pickaxe");
        PermissionSheet sheet = read(row);
        assertTrue(sheet.asks.get(0).currency.terms.contains("Only for tool:pickaxe"));
        assertTrue(sheet.later.get(0).contains("Only for tool:pickaxe"));
        for (Object value : new Object[]{"", "any thing", "x".repeat(129), 7, JSONObject.NULL}) {
            terms(row).put("purpose", value);
            assertThrows(JSONException.class, () -> read(row));
        }
        JSONObject balance = currency("currency.balance.read", "coins");
        terms(balance).put("purpose", "tool:pickaxe");
        assertThrows(JSONException.class, () -> read(balance));
    }

    @Test public void canonicalUnsignedAmountsKeepAllDigits() throws Exception {
        String max = "340282366920938463463374607431768211455";
        JSONObject raw = currency("currency.charge", "coins");
        terms(raw).put("per_tx", max).put("total", max).put("approval", "always");
        PermissionSheet.Ask ask = read(raw).asks.get(0);
        assertTrue(ask.currency.terms.contains("Confirm each charge"));
        assertEquals(max, ask.answer("session", "3", "", NOW, max, max).getJSONObject("caps").get("total"));
        String tooLarge = "340282366920938463463374607431768211456";
        assertThrows(JSONException.class, () -> ask.answer("once", "1", "", NOW, max, tooLarge));
        terms(raw).put("total", tooLarge);
        assertThrows(JSONException.class, () -> read(raw));
    }

    @Test public void aBalanceReadNeverGrantsChargesAndMixedScopesStayDistinct() throws Exception {
        JSONObject raw = currency("currency.balance.read", "platform");
        raw.getJSONArray("requests").put(packet().getJSONArray("requests").get(0));
        PermissionSheet sheet = read(raw);
        assertEquals("Read your balance in platform", sheet.asks.get(0).title);
        assertTrue(sheet.later.get(0).contains("Cannot spend"));
        assertNull(sheet.asks.get(0).currency.per);
        assertNull(sheet.asks.get(1).currency);
        assertFalse(sheet.asks.get(0).answer("once", "1", "", NOW).has("caps"));
        assertThrows(JSONException.class, () -> sheet.asks.get(0).answer("once", "1", "", NOW, "3", "4"));
        terms(raw).put("per_tx", "1");
        assertThrows(JSONException.class, () -> read(raw));
    }

    @Test public void invalidBindingsAndConflictingDeclarationsAreRefused() throws Exception {
        for (Object[] pair : new Object[][]{{"currency","different"}, {"app","spoof"}, {"world","spoof"},
                {"path",new JSONArray().put("..")}, {"expires",NOW + 9000}, {"per_tx",9},
                {"per_tx","51"}, {"total","09"}, {"approval","9"}, {"extra","ignore"}}) {
            JSONObject raw = currency("currency.charge", "coins");
            terms(raw).put((String) pair[0], pair[1]);
            assertThrows(JSONException.class, () -> read(raw));
        }
        JSONObject raw = currency("currency.charge", "coins");
        raw.getJSONArray("launch").put(raw.getJSONArray("later").get(0));
        assertThrows(JSONException.class, () -> read(raw));
        JSONObject unknown = packet();
        unknown.getJSONArray("requests").getJSONObject(0).put("key", "currency.charge/coins");
        assertThrows(JSONException.class, () -> read(unknown));
    }
}
