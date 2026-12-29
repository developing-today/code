package today.developing.id.launchpad;

import java.math.BigInteger;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

public final class PermissionSheet1348zTest {
    private static final String VALID_ID = "12345678-1234-1234-1234-123456789abc";
    private static final String HASH_A = "content/raw-blake3-256." + "a".repeat(64);
    private static final String HASH_B = "content/raw-blake3-256." + "b".repeat(64);
    private static final String BUILD_SHA = "c".repeat(64);
    private static final long NOW_MS = 1_700_000_000_000L;
    private static final long EXPIRES_MS = NOW_MS + 600_000L;

    private static JSONObject chargeScope(String approval, boolean withPurpose, boolean withRate)
            throws JSONException {
        JSONObject scope = new JSONObject()
                .put("op", "currency.charge")
                .put("currency", "usd_minor")
                .put("app", HASH_A)
                .put("world", HASH_B)
                .put("path", new JSONArray().put("arcade").put("tokens"))
                .put("expires", EXPIRES_MS)
                .put("per_tx", "500")
                .put("total", "2000")
                .put("approval", approval);
        if (withPurpose) {
            scope.put("purpose", "arcade.play");
        }
        if (withRate) {
            scope.put("rateLimit", 5);
            scope.put("rateWindowMs", 60_000L);
        }
        return scope;
    }

    private static JSONObject balanceScope() throws JSONException {
        return new JSONObject()
                .put("op", "currency.balance.read")
                .put("currency", "usd_minor")
                .put("app", HASH_A)
                .put("world", HASH_B)
                .put("path", new JSONArray())
                .put("expires", EXPIRES_MS);
    }

    private static JSONObject baseModel(boolean allowStanding, JSONArray launch, JSONArray later,
                                        JSONArray requests) throws JSONException {
        return new JSONObject()
                .put("id", VALID_ID)
                .put("app", "demo.app")
                .put("publisher", "developing.today")
                .put("buildSha256", BUILD_SHA)
                .put("allowStanding", allowStanding)
                .put("launch", launch)
                .put("later", later)
                .put("requests", requests);
    }

    private static void expectJsonException(ThrowingRunnable runnable) {
        try {
            runnable.run();
            fail("Expected JSONException");
        } catch (JSONException expected) {
            // Expected validation failure.
        }
    }

    @FunctionalInterface
    private interface ThrowingRunnable {
        void run() throws JSONException;
    }

    @Test
    public void labelFormatsKnownKeysAndRejectsInvalidOrControlChars() throws Exception {
        assertEquals("Receive clock ticks",
                PermissionSheet.label(new JSONObject().put("key", "time.tick")));
        assertEquals("Read graph object " + HASH_A,
                PermissionSheet.label(new JSONObject().put("key", HASH_A)));

        expectJsonException(() -> PermissionSheet.label(new JSONObject().put("key", "unknown.key")));
        expectJsonException(() -> PermissionSheet.label(
                new JSONObject().put("key", "content/raw-blake3-256." + "A".repeat(64))));
        expectJsonException(() -> PermissionSheet.label(
                new JSONObject().put("key", "time.tick\n")));
    }

    @Test
    public void currencyChargeParsesOptionalFieldsAndNarrowsWithinBounds() throws Exception {
        String key = "currency.charge/usd_minor";
        PermissionSheet.Currency currency = new PermissionSheet.Currency(
                key, chargeScope("250", true, true));

        assertEquals("Allow charges in usd_minor", currency.title);
        assertEquals(new BigInteger("500"), currency.per);
        assertEquals(new BigInteger("2000"), currency.total);
        assertEquals(EXPIRES_MS, currency.expires);
        assertTrue(currency.terms.contains("Confirm above 250"));
        assertTrue(currency.terms.contains("Only for arcade.play"));
        assertTrue(currency.terms.contains("Charge limit 5 per fixed 60000 ms window from Unix epoch"));
        assertTrue(currency.terms.contains("Path /arcade/tokens"));

        JSONObject narrowed = currency.narrow("300", "1500");
        assertEquals("300", narrowed.getString("per_tx"));
        assertEquals("1500", narrowed.getString("total"));

        expectJsonException(() -> currency.narrow("501", "1500"));
        expectJsonException(() -> currency.narrow("300", "2001"));
        expectJsonException(() -> currency.narrow("400", "300"));
        expectJsonException(() -> currency.narrow("0", "100"));
    }

    @Test
    public void currencyRejectsDotSegmentsExtraFieldsAndInvalidApprovalThreshold() throws Exception {
        String key = "currency.charge/usd_minor";

        JSONObject badPath = chargeScope("always", false, false);
        badPath.put("path", new JSONArray().put("arcade").put(".."));
        expectJsonException(() -> new PermissionSheet.Currency(key, badPath));

        JSONObject dotPath = chargeScope("always", false, false);
        dotPath.put("path", new JSONArray().put("."));
        expectJsonException(() -> new PermissionSheet.Currency(key, dotPath));

        JSONObject extraField = chargeScope("standing", false, false);
        extraField.put("unexpected", "value");
        expectJsonException(() -> new PermissionSheet.Currency(key, extraField));

        JSONObject equalThreshold = chargeScope("500", false, false);
        expectJsonException(() -> new PermissionSheet.Currency(key, equalThreshold));

        JSONObject invertedCaps = chargeScope("always", false, false);
        invertedCaps.put("per_tx", "2500").put("total", "2000");
        expectJsonException(() -> new PermissionSheet.Currency(key, invertedCaps));

        expectJsonException(() -> new PermissionSheet.Currency(
                "currency.charge/other_unit", chargeScope("always", false, false)));
    }

    @Test
    public void currencyBalanceReadDisallowsSpendingAndFormatsRootPath() throws Exception {
        String key = "currency.balance.read/usd_minor";
        PermissionSheet.Currency balance = new PermissionSheet.Currency(key, balanceScope());

        assertEquals("Read your balance in usd_minor", balance.title);
        assertNull(balance.per);
        assertNull(balance.total);
        assertTrue(balance.terms.contains("Balance only. Cannot spend."));
        assertTrue(balance.terms.contains("Path /"));

        JSONObject withPurpose = balanceScope().put("purpose", "ignored");
        expectJsonException(() -> new PermissionSheet.Currency(key, withPurpose));
    }

    @Test
    public void permissionSheetParsesGroupsAndValidatesAskAnswers() throws Exception {
        String chargeKey = "currency.charge/usd_minor";
        JSONArray launch = new JSONArray()
                .put(new JSONObject().put("key", "time.tick").put("limit", "60 Hz"))
                .put(new JSONObject().put("key", chargeKey).put("payment", chargeScope("always", false, false)));
        JSONArray later = new JSONArray()
                .put(new JSONObject().put("key", HASH_A).put("limit", ""));
        JSONArray requests = new JSONArray()
                .put(new JSONObject()
                        .put("key", "time.tick")
                        .put("reason", "Animate timer")
                        .put("context", "HUD")
                        .put("warning", false)
                        .put("maxUses", 10)
                        .put("expires", EXPIRES_MS))
                .put(new JSONObject()
                        .put("key", chargeKey)
                        .put("reason", "Buy coins")
                        .put("context", "Store")
                        .put("warning", true)
                        .put("maxUses", 3)
                        .put("expires", EXPIRES_MS));

        PermissionSheet sheet = new PermissionSheet(
                baseModel(true, launch, later, requests).toString(),
                "demo.app", "developing.today", BUILD_SHA, NOW_MS);

        assertEquals(VALID_ID, sheet.id);
        assertTrue(sheet.standing);
        assertEquals(2, sheet.launch.size());
        assertEquals("Receive clock ticks · 60 Hz", sheet.launch.get(0));
        assertTrue(sheet.launch.get(1).startsWith("Allow charges in usd_minor · "));
        assertEquals(1, sheet.later.size());
        assertEquals("Read graph object " + HASH_A, sheet.later.get(0));
        assertEquals(2, sheet.asks.size());

        PermissionSheet.Ask tickAsk = sheet.asks.get(0);
        assertFalse(tickAsk.warning);
        assertEquals("deny", tickAsk.answer("deny", "", "", NOW_MS).getString("action"));
        assertEquals("never", tickAsk.answer("never", "", "", NOW_MS).getString("action"));

        JSONObject once = tickAsk.answer("once", "", "120", NOW_MS);
        assertEquals("once", once.getString("action"));
        assertEquals(1L, once.getLong("maxUses"));
        assertEquals(NOW_MS + 120_000L, once.getLong("expires"));

        JSONObject sessionClamped = tickAsk.answer("session", "4", "9999", NOW_MS);
        assertEquals(4L, sessionClamped.getLong("maxUses"));
        assertEquals(EXPIRES_MS, sessionClamped.getLong("expires"));

        expectJsonException(() -> tickAsk.answer("session", "11", "", NOW_MS));
        expectJsonException(() -> tickAsk.answer("once", "", "", NOW_MS, "10", "20"));

        PermissionSheet.Ask chargeAsk = sheet.asks.get(1);
        assertTrue(chargeAsk.warning);
        JSONObject standingAnswer = chargeAsk.answer("standing", "2", "60", NOW_MS, "250", "1000");
        assertEquals("standing", standingAnswer.getString("action"));
        assertEquals("250", standingAnswer.getJSONObject("caps").getString("per_tx"));
        assertEquals("1000", standingAnswer.getJSONObject("caps").getString("total"));
        assertEquals(NOW_MS + 60_000L, standingAnswer.getLong("expires"));
    }

    @Test
    public void permissionSheetRejectsIdentityMismatchStandingDisallowedAndExpiredAsk() throws Exception {
        JSONArray empty = new JSONArray();
        JSONArray requests = new JSONArray().put(new JSONObject()
                .put("key", "time.tick")
                .put("reason", "Timer")
                .put("context", "HUD")
                .put("warning", false)
                .put("maxUses", 2)
                .put("expires", EXPIRES_MS));

        String raw = baseModel(false, empty, empty, requests).toString();
        expectJsonException(() -> new PermissionSheet(raw, "other.app", "developing.today", BUILD_SHA, NOW_MS));
        expectJsonException(() -> new PermissionSheet(raw, "demo.app", "other.pub", BUILD_SHA, NOW_MS));
        expectJsonException(() -> new PermissionSheet(raw, "demo.app", "developing.today", "d".repeat(64), NOW_MS));
        expectJsonException(() -> new PermissionSheet(raw, "demo.app", "developing.today", BUILD_SHA, EXPIRES_MS));

        PermissionSheet sheet = new PermissionSheet(raw, "demo.app", "developing.today", BUILD_SHA, NOW_MS);
        assertFalse(sheet.standing);
        expectJsonException(() -> sheet.asks.get(0).answer("standing", "1", "", NOW_MS));
        expectJsonException(() -> sheet.asks.get(0).answer("once", "", "", EXPIRES_MS));
    }
}
