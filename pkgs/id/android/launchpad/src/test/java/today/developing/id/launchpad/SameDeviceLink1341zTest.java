package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/** Pure-JVM JUnit 4 tests for {@link SameDeviceLink} protocol validation and sanitization. */
public final class SameDeviceLink1341zTest {

    private static String hex64(char c) {
        StringBuilder sb = new StringBuilder(64);
        for (int i = 0; i < 64; i++) sb.append(c);
        return sb.toString();
    }

    @Test
    public void validatorsAndDisplaySanitizationStripUnsafeUnicodeControls() {
        String ticket = hex64('a');
        String user = "u-" + hex64('b');
        assertTrue(SameDeviceLink.isValidTicket(ticket));
        assertFalse(SameDeviceLink.isValidTicket(ticket.toUpperCase()));
        assertFalse(SameDeviceLink.isValidTicket("short"));

        assertTrue(SameDeviceLink.isValidUserId(user));
        assertFalse(SameDeviceLink.isValidUserId("x-" + hex64('b')));
        assertTrue(SameDeviceLink.isValidRelation("same_person"));
        assertTrue(SameDeviceLink.isValidRelation("device"));
        assertFalse(SameDeviceLink.isValidRelation("unknown_rel"));

        assertTrue(SameDeviceLink.isValidNonce("nonce-123_ok"));
        assertFalse(SameDeviceLink.isValidNonce(""));
        assertFalse(SameDeviceLink.isValidNonce("bad\u202Ebidi"));
        assertFalse(SameDeviceLink.isValidNonce("bad\u0007ctrl"));

        String cleaned = SameDeviceLink.sanitizeDisplay("  Alice\u200B  \t  Bob\u202E  ", 80, "Fallback");
        assertEquals("Alice Bob", cleaned);
        assertEquals("Fallback", SameDeviceLink.sanitizeDisplay("\u200B\uFEFF   ", 80, "Fallback"));
        assertEquals("Hello", SameDeviceLink.sanitizeDisplay("Hello World", 5, "Fallback"));
    }

    @Test
    public void buildRequestsAndParsePreviewEnforceExpiryAndDistinctAccounts() throws Exception {
        String ticket = hex64('1');
        String src = "u-" + hex64('2');
        String dst = "u-" + hex64('3');

        JSONObject previewReq = new JSONObject(SameDeviceLink.buildPreviewRequest(ticket));
        assertEquals("link-pending-preview", previewReq.getString("op"));
        assertEquals(ticket, previewReq.getString("ticket"));

        JSONObject approveReq = new JSONObject(
                SameDeviceLink.buildApproveRequest(ticket, src, "nonce-42", "device", "  Phone\u200B link  "));
        assertEquals("link-approve-same-machine", approveReq.getString("op"));
        assertTrue(approveReq.getBoolean("confirm"));
        assertEquals("device", approveReq.getString("relation"));
        assertEquals("Phone link", approveReq.getString("note"));

        long now = 1_700_000_000_000L;
        String validJson = new JSONObject()
                .put("ok", true)
                .put("sourceId", src)
                .put("targetId", dst)
                .put("sourceAlias", "Pixel")
                .put("targetAlias", "Desktop")
                .put("sourceLabel", "Android Launchpad")
                .put("matchBadge", "VERIFIED")
                .put("approvalNonce", "nonce-42")
                .put("expiresAt", now + 60_000L)
                .toString();

        SameDeviceLink.Preview preview = SameDeviceLink.parsePreviewResponse(validJson, now);
        assertNotNull(preview);
        assertEquals("22222222", preview.sourceTail());
        assertEquals("33333333", preview.targetTail());
        assertTrue(preview.formatMessage().contains("Link Pixel (#22222222)"));
        assertTrue(preview.formatMessage().contains("Match badge: VERIFIED"));

        // Expired preview is rejected.
        assertNull(SameDeviceLink.parsePreviewResponse(validJson, now + 60_000L));

        // Self-link (sourceId == targetId) is rejected.
        String selfJson = new JSONObject(validJson).put("targetId", src).toString();
        assertNull(SameDeviceLink.parsePreviewResponse(selfJson, now));
    }

    @Test
    public void httpResultAndErrorParsersRecognizeStepUpAndFallbackStatuses() {
        String stepUpBody = "{\"ok\":false,\"code\":\"step_up_required\",\"error\":\"Re-authenticate\u200B now\"}";
        SameDeviceLink.HttpResult res = new SameDeviceLink.HttpResult(409, stepUpBody, null);
        assertTrue(res.isStepUpRequired());
        assertEquals("step_up_required", res.errorCode);
        assertEquals("Re-authenticate now", res.errorMessage);
        assertFalse(SameDeviceLink.isApproveSuccess(stepUpBody));
        assertTrue(SameDeviceLink.isApproveSuccess("{\"ok\":true}"));

        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(400));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(409));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(410));
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(200));
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(500));

        // Missing cookie fails fast locally without network I/O.
        SameDeviceLink.HttpResult noCookie = SameDeviceLink.postAuth("{}", "");
        assertEquals(401, noCookie.status);
    }
}
