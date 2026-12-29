package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

/**
 * Pure JVM unit tests for SameDeviceLink protocol validation, display sanitization,
 * request builders, preview response parsing, and step-up status checks.
 */
public final class SameDeviceLink1841zTest {
    private static final String HEX_A =
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    private static final String HEX_B =
            "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    private static final String SRC_ID = "u-" + HEX_A;
    private static final String TGT_ID = "u-" + HEX_B;

    @Test
    public void ticketUserIdRelationAndNonceValidatorsEnforceStrictFormats() {
        assertTrue(SameDeviceLink.isValidTicket(HEX_A));
        assertFalse(SameDeviceLink.isValidTicket(null));
        assertFalse(SameDeviceLink.isValidTicket(HEX_A.toUpperCase()));
        assertFalse(SameDeviceLink.isValidTicket("short"));

        assertTrue(SameDeviceLink.isValidUserId(SRC_ID));
        assertFalse(SameDeviceLink.isValidUserId(HEX_A));
        assertFalse(SameDeviceLink.isValidUserId("u-short"));

        assertTrue(SameDeviceLink.isValidRelation("same_person"));
        assertTrue(SameDeviceLink.isValidRelation("device"));
        assertTrue(SameDeviceLink.isValidRelation("superseded_by"));
        assertFalse(SameDeviceLink.isValidRelation(null));
        assertFalse(SameDeviceLink.isValidRelation("owner"));

        assertTrue(SameDeviceLink.isValidNonce("nonce-123_abc"));
        assertFalse(SameDeviceLink.isValidNonce(null));
        assertFalse(SameDeviceLink.isValidNonce(""));
        assertFalse(SameDeviceLink.isValidNonce("bad\u202enonce"));
        assertFalse(SameDeviceLink.isValidNonce("bad\nnonce"));
    }

    @Test
    public void fallbackStatusesAndHttpResultStepUpDetectionMatchProtocol() {
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(400));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(404));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(409));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(410));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(422));
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(200));
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(401));
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(500));

        SameDeviceLink.HttpResult stepUp = new SameDeviceLink.HttpResult(
                409,
                "{\"code\":\"step_up_required\",\"error\":\"Re-authenticate first\"}",
                null);
        assertTrue(stepUp.isStepUpRequired());
        assertEquals("step_up_required", stepUp.errorCode);
        assertEquals("Re-authenticate first", stepUp.errorMessage);

        SameDeviceLink.HttpResult otherConflict = new SameDeviceLink.HttpResult(
                409,
                "{\"code\":\"already_linked\",\"message\":\"Already linked\"}",
                null);
        assertFalse(otherConflict.isStepUpRequired());
        assertEquals("already_linked", otherConflict.errorCode);
        assertEquals("Already linked", otherConflict.errorMessage);
    }

    @Test
    public void sanitizeDisplayStripsUnsafeControlsCollapsesWhitespaceAndTruncates() {
        assertEquals("Fallback", SameDeviceLink.sanitizeDisplay(null, 20, "Fallback"));
        assertEquals("Fallback", SameDeviceLink.sanitizeDisplay("   \u200B\u202E  ", 20, "Fallback"));
        assertEquals("Fallback", SameDeviceLink.sanitizeDisplay("Valid", 0, "Fallback"));
        assertEquals("Alice Bob", SameDeviceLink.sanitizeDisplay("  Alice\u200B   Bob\t ", 40, "Fallback"));
        assertEquals("Hello", SameDeviceLink.sanitizeDisplay("Hello World", 5, "Fallback"));
    }

    @Test
    public void requestBuildersEmitExpectedJsonAndRejectInvalidInputs() throws Exception {
        JSONObject previewReq = new JSONObject(SameDeviceLink.buildPreviewRequest(HEX_A));
        assertEquals("link-pending-preview", previewReq.getString("op"));
        assertEquals(HEX_A, previewReq.getString("ticket"));

        JSONObject approveReq = new JSONObject(SameDeviceLink.buildApproveRequest(
                HEX_A, TGT_ID, "nonce-42", "device", "  Phone  to   tablet "));
        assertEquals("link-approve-same-machine", approveReq.getString("op"));
        assertEquals(HEX_A, approveReq.getString("ticket"));
        assertTrue(approveReq.getBoolean("confirm"));
        assertEquals(TGT_ID, approveReq.getString("owner"));
        assertEquals("nonce-42", approveReq.getString("approvalNonce"));
        assertEquals("device", approveReq.getString("relation"));
        assertEquals("Phone to tablet", approveReq.getString("note"));

        JSONObject minimalApprove = new JSONObject(SameDeviceLink.buildApproveRequest(
                HEX_A, TGT_ID, "nonce-42", "invalid_rel", "   "));
        assertFalse(minimalApprove.has("relation"));
        assertFalse(minimalApprove.has("note"));

        try {
            SameDeviceLink.buildPreviewRequest("not-hex");
            fail("Expected IllegalArgumentException for invalid ticket");
        } catch (IllegalArgumentException expected) {
            // expected
        }
    }

    @Test
    public void parsePreviewResponseValidatesExpiryDistinctIdsAndFormatsMessage() throws Exception {
        long nowMs = 1_700_000_000_000L;
        String validJson = new JSONObject()
                .put("ok", true)
                .put("sourceId", SRC_ID)
                .put("targetId", TGT_ID)
                .put("sourceAlias", "Pixel")
                .put("targetAlias", "Workstation")
                .put("sourceLabel", "Launchpad Android")
                .put("matchBadge", "Same Wi-Fi")
                .put("approvalNonce", "nonce-xyz")
                .put("expiresAt", nowMs + 60_000L)
                .toString();

        SameDeviceLink.Preview preview = SameDeviceLink.parsePreviewResponse(validJson, nowMs);
        assertNotNull(preview);
        assertEquals("89abcdef", preview.sourceTail());
        assertEquals("76543210", preview.targetTail());
        String msg = preview.formatMessage();
        assertTrue(msg.contains("Link Pixel (#89abcdef)"));
        assertTrue(msg.contains("with Workstation (#76543210)"));
        assertTrue(msg.contains("From: Launchpad Android"));
        assertTrue(msg.contains("Match badge: Same Wi-Fi"));

        // Expired preview is rejected
        assertNull(SameDeviceLink.parsePreviewResponse(validJson, nowMs + 60_000L));

        // Self-link (sourceId == targetId) is rejected
        String selfLink = new JSONObject(validJson).put("targetId", SRC_ID).toString();
        assertNull(SameDeviceLink.parsePreviewResponse(selfLink, nowMs));

        // Approve success predicate
        assertTrue(SameDeviceLink.isApproveSuccess("{\"ok\":true}"));
        assertFalse(SameDeviceLink.isApproveSuccess("{\"ok\":false}"));
        assertFalse(SameDeviceLink.isApproveSuccess("not-json"));
    }
}
