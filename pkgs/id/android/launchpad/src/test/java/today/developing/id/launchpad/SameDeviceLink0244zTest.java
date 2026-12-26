package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

/**
 * Pure JVM regression tests for {@link SameDeviceLink} protocol validation,
 * display sanitization, and preview/approval JSON contracts.
 */
public final class SameDeviceLink0244zTest {
    private static String repeatChar(char c, int count) {
        StringBuilder sb = new StringBuilder(count);
        for (int i = 0; i < count; i++) sb.append(c);
        return sb.toString();
    }

    private static final String TICKET = repeatChar('a', 64);
    private static final String SRC_ID = "u-" + repeatChar('1', 56) + "deadbeef";
    private static final String TGT_ID = "u-" + repeatChar('2', 56) + "cafebabe";
    private static final String NONCE = "nonce-2026-12-26-0244z";

    @Test
    public void validatorsEnforceExactTicketUserRelationNonceAndStatusRules() {
        assertEquals("/try/store/auth", SameDeviceLink.AUTH_PATH);
        assertTrue(SameDeviceLink.isValidTicket(TICKET));
        assertFalse(SameDeviceLink.isValidTicket(null));
        assertFalse(SameDeviceLink.isValidTicket(TICKET.toUpperCase()));
        assertFalse(SameDeviceLink.isValidTicket(repeatChar('a', 63)));

        assertTrue(SameDeviceLink.isValidUserId(SRC_ID));
        assertFalse(SameDeviceLink.isValidUserId(null));
        assertFalse(SameDeviceLink.isValidUserId("x-" + repeatChar('1', 64)));

        assertTrue(SameDeviceLink.isValidRelation("same_person"));
        assertTrue(SameDeviceLink.isValidRelation("device"));
        assertTrue(SameDeviceLink.isValidRelation("superseded_by"));
        assertFalse(SameDeviceLink.isValidRelation("admin"));
        assertFalse(SameDeviceLink.isValidRelation(null));

        assertTrue(SameDeviceLink.isValidNonce(NONCE));
        assertFalse(SameDeviceLink.isValidNonce(null));
        assertFalse(SameDeviceLink.isValidNonce(""));
        assertFalse(SameDeviceLink.isValidNonce(repeatChar('n', 257)));
        assertFalse(SameDeviceLink.isValidNonce("bad\u202Enonce"));
        assertFalse(SameDeviceLink.isValidNonce("bad\nnonce"));

        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(400));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(404));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(409));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(410));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(422));
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(200));
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(401));
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(500));
    }

    @Test
    public void sanitizeDisplayStripsBidiControlsCollapsesSpacesAndCapsCodePoints() {
        String dirty = "  Alice\u202E\u200B\t\n  Smith\uFEFF  ";
        assertEquals("Alice Smith", SameDeviceLink.sanitizeDisplay(dirty, 80, "Account"));
        assertEquals("Account", SameDeviceLink.sanitizeDisplay("\u200B\u202E   ", 80, "Account"));
        assertEquals("Account", SameDeviceLink.sanitizeDisplay(null, 80, "Account"));
        assertEquals("Account", SameDeviceLink.sanitizeDisplay("Alice", 0, "Account"));
        assertEquals("Hello", SameDeviceLink.sanitizeDisplay("Hello World", 5, "Fallback"));
    }

    @Test
    public void errorParsingAndStepUpDetection() {
        String stepUpJson = "{\"code\":\"step_up_required\",\"error\":\"Re-auth\u202E needed\"}";
        SameDeviceLink.HttpResult result = new SameDeviceLink.HttpResult(409, stepUpJson, null);
        assertEquals("step_up_required", result.errorCode);
        assertEquals("Re-auth needed", result.errorMessage);
        assertTrue(result.isStepUpRequired());

        SameDeviceLink.HttpResult wrongStatus = new SameDeviceLink.HttpResult(400, stepUpJson, null);
        assertFalse(wrongStatus.isStepUpRequired());

        assertEquals("", SameDeviceLink.parseErrorCode("{\"code\":\"BAD CODE!\"}"));
        assertEquals("fallback msg", SameDeviceLink.parseErrorMessage("{\"message\":\"  fallback   msg \"}"));
        assertEquals("", SameDeviceLink.parseErrorCode("not-json"));
        assertEquals("", SameDeviceLink.parseErrorMessage("not-json"));
    }

    @Test
    public void requestBuildersValidateInputsAndFilterOptionalFields() throws Exception {
        JSONObject previewReq = new JSONObject(SameDeviceLink.buildPreviewRequest(TICKET));
        assertEquals("link-pending-preview", previewReq.getString("op"));
        assertEquals(TICKET, previewReq.getString("ticket"));

        JSONObject approveReq = new JSONObject(SameDeviceLink.buildApproveRequest(
                TICKET, SRC_ID, NONCE, "device", "  Phone\u202E handoff  "));
        assertEquals("link-approve-same-machine", approveReq.getString("op"));
        assertEquals(TICKET, approveReq.getString("ticket"));
        assertTrue(approveReq.getBoolean("confirm"));
        assertEquals(SRC_ID, approveReq.getString("owner"));
        assertEquals(NONCE, approveReq.getString("approvalNonce"));
        assertEquals("device", approveReq.getString("relation"));
        assertEquals("Phone handoff", approveReq.getString("note"));

        JSONObject filteredReq = new JSONObject(SameDeviceLink.buildApproveRequest(
                TICKET, SRC_ID, NONCE, "bogus_relation", "   \u200B  "));
        assertFalse(filteredReq.has("relation"));
        assertFalse(filteredReq.has("note"));

        try {
            SameDeviceLink.buildPreviewRequest("bad");
            fail("Expected IllegalArgumentException for bad ticket");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("ticket"));
        }
        try {
            SameDeviceLink.buildApproveRequest(TICKET, "bad-owner", NONCE, null, null);
            fail("Expected IllegalArgumentException for bad owner");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("owner"));
        }
        try {
            SameDeviceLink.buildApproveRequest(TICKET, SRC_ID, "bad\nnonce", null, null);
            fail("Expected IllegalArgumentException for bad nonce");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("nonce"));
        }
    }

    @Test
    public void parsePreviewResponseEnforcesExpiryDistinctIdsAndFormatsMessage() throws Exception {
        long now = 1_700_000_000_000L;
        JSONObject valid = new JSONObject()
                .put("ok", true)
                .put("sourceId", SRC_ID)
                .put("targetId", TGT_ID)
                .put("sourceAlias", "Pixel\u202E")
                .put("targetAlias", "Desktop")
                .put("sourceLabel", "Launchpad")
                .put("matchBadge", "exact")
                .put("approvalNonce", NONCE)
                .put("expiresAt", now + 60_000L);

        SameDeviceLink.Preview preview = SameDeviceLink.parsePreviewResponse(valid.toString(), now);
        assertNotNull(preview);
        assertEquals("deadbeef", preview.sourceTail());
        assertEquals("cafebabe", preview.targetTail());
        assertEquals("Pixel", preview.sourceAlias);
        String msg = preview.formatMessage();
        assertTrue(msg.contains("Link Pixel (#deadbeef)"));
        assertTrue(msg.contains("with Desktop (#cafebabe)"));
        assertTrue(msg.contains("From: Launchpad"));
        assertTrue(msg.contains("Match badge: exact"));

        // Expired preview fails closed.
        JSONObject expired = new JSONObject(valid.toString()).put("expiresAt", now);
        assertNull(SameDeviceLink.parsePreviewResponse(expired.toString(), now));

        // Self-link fails closed.
        JSONObject selfLink = new JSONObject(valid.toString()).put("targetId", SRC_ID);
        assertNull(SameDeviceLink.parsePreviewResponse(selfLink.toString(), now));

        // Non-boolean ok fails closed.
        JSONObject stringOk = new JSONObject(valid.toString()).put("ok", "true");
        assertNull(SameDeviceLink.parsePreviewResponse(stringOk.toString(), now));

        assertTrue(SameDeviceLink.isApproveSuccess("{\"ok\":true}"));
        assertFalse(SameDeviceLink.isApproveSuccess("{\"ok\":\"true\"}"));
        assertFalse(SameDeviceLink.isApproveSuccess("{\"ok\":false}"));
        assertFalse(SameDeviceLink.isApproveSuccess(""));
    }
}
