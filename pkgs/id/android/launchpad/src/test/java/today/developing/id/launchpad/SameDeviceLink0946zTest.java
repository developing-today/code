package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.json.JSONObject;
import org.junit.Test;

public final class SameDeviceLink0946zTest {

    private static final String HEX64 =
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    private static final String ALT_HEX64 =
            "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    private static final String SRC_USER = "u-" + HEX64;
    private static final String TGT_USER = "u-" + ALT_HEX64;

    @Test
    public void validatesTicketsUsersRelationsNoncesAndFallbackStatuses() {
        assertTrue(SameDeviceLink.isValidTicket(HEX64));
        assertFalse(SameDeviceLink.isValidTicket(null));
        assertFalse(SameDeviceLink.isValidTicket(HEX64.toUpperCase()));

        assertTrue(SameDeviceLink.isValidUserId(SRC_USER));
        assertFalse(SameDeviceLink.isValidUserId(HEX64));

        assertTrue(SameDeviceLink.isValidRelation("same_person"));
        assertTrue(SameDeviceLink.isValidRelation("device"));
        assertFalse(SameDeviceLink.isValidRelation("unknown_relation"));
        assertFalse(SameDeviceLink.isValidRelation(null));

        assertTrue(SameDeviceLink.isValidNonce("nonce-123"));
        assertFalse(SameDeviceLink.isValidNonce(""));
        assertFalse(SameDeviceLink.isValidNonce("bad\nnonce"));

        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(404));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(409));
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(200));
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(500));
    }

    @Test
    public void sanitizeDisplayAndErrorParsersHandleUnsafeAndMalformedInputs() {
        assertEquals("Clean Name", SameDeviceLink.sanitizeDisplay("  Clean\u200B   Name  ", 40, "Fallback"));
        assertEquals("Fallback", SameDeviceLink.sanitizeDisplay("   ", 40, "Fallback"));
        assertEquals("abc", SameDeviceLink.sanitizeDisplay("abcdef", 3, "Fallback"));

        assertEquals("step_up_required", SameDeviceLink.parseErrorCode("{\"code\":\"step_up_required\"}"));
        assertEquals("", SameDeviceLink.parseErrorCode("{\"code\":\"INVALID CODE!\"}"));
        assertEquals("", SameDeviceLink.parseErrorCode("not-json"));

        assertEquals("Expired link", SameDeviceLink.parseErrorMessage("{\"error\":\"Expired   link\"}"));
        assertEquals("Fallback msg", SameDeviceLink.parseErrorMessage("{\"message\":\"Fallback msg\"}"));

        SameDeviceLink.HttpResult stepUp = new SameDeviceLink.HttpResult(
                409, "{\"code\":\"step_up_required\",\"error\":\"Re-auth\"}", null);
        assertTrue(stepUp.isStepUpRequired());
        assertEquals("Re-auth", stepUp.errorMessage);
    }

    @Test
    public void buildRequestsSerializeExpectedFieldsAndRejectInvalidArgs() throws Exception {
        JSONObject previewReq = new JSONObject(SameDeviceLink.buildPreviewRequest(HEX64));
        assertEquals("link-pending-preview", previewReq.getString("op"));
        assertEquals(HEX64, previewReq.getString("ticket"));

        JSONObject approveReq = new JSONObject(SameDeviceLink.buildApproveRequest(
                HEX64, SRC_USER, "nonce-abc", "device", "  Pixel 9  "));
        assertEquals("link-approve-same-machine", approveReq.getString("op"));
        assertTrue(approveReq.getBoolean("confirm"));
        assertEquals(SRC_USER, approveReq.getString("owner"));
        assertEquals("nonce-abc", approveReq.getString("approvalNonce"));
        assertEquals("device", approveReq.getString("relation"));
        assertEquals("Pixel 9", approveReq.getString("note"));
    }

    @Test(expected = IllegalArgumentException.class)
    public void buildPreviewRequestRejectsBadTicket() {
        SameDeviceLink.buildPreviewRequest("short");
    }

    @Test
    public void parsePreviewResponseAndApproveSuccessEnforceExpiryAndDistinctIds() throws Exception {
        JSONObject valid = new JSONObject()
                .put("ok", true)
                .put("sourceId", SRC_USER)
                .put("targetId", TGT_USER)
                .put("sourceAlias", "Drew")
                .put("targetAlias", "Tablet")
                .put("sourceLabel", "Launchpad")
                .put("matchBadge", "42")
                .put("approvalNonce", "nonce-xyz")
                .put("expiresAt", 20000L);

        SameDeviceLink.Preview preview = SameDeviceLink.parsePreviewResponse(valid.toString(), 10000L);
        assertNotNull(preview);
        assertEquals("89abcdef", preview.sourceTail());
        assertEquals("76543210", preview.targetTail());
        assertTrue(preview.formatMessage().contains("Link Drew (#89abcdef)"));
        assertTrue(preview.formatMessage().contains("Match badge: 42"));

        assertNull(SameDeviceLink.parsePreviewResponse(valid.toString(), 20000L));

        valid.put("targetId", SRC_USER);
        assertNull(SameDeviceLink.parsePreviewResponse(valid.toString(), 10000L));

        assertTrue(SameDeviceLink.isApproveSuccess("{\"ok\":true}"));
        assertFalse(SameDeviceLink.isApproveSuccess("{\"ok\":false}"));
        assertFalse(SameDeviceLink.isApproveSuccess("not-json"));
    }
}
