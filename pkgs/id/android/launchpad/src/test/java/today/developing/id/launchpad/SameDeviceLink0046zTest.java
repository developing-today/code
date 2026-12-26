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
 * Pure-JVM regression suite for {@link SameDeviceLink} covering strict ticket/user/nonce/relation
 * validation, display sanitization, preview/approve request builders, preview response parsing,
 * and HTTP error-code/step-up classification.
 */
public final class SameDeviceLink0046zTest {

    private static String repeatHex(char c, int count) {
        char[] chars = new char[count];
        java.util.Arrays.fill(chars, c);
        return new String(chars);
    }

    @Test
    public void validatorsEnforceStrictFormats() {
        String ticket = repeatHex('a', 64);
        String userA = "u-" + repeatHex('1', 64);

        assertTrue(SameDeviceLink.isValidTicket(ticket));
        assertFalse(SameDeviceLink.isValidTicket(null));
        assertFalse(SameDeviceLink.isValidTicket(repeatHex('A', 64)));
        assertFalse(SameDeviceLink.isValidTicket(repeatHex('a', 63)));

        assertTrue(SameDeviceLink.isValidUserId(userA));
        assertFalse(SameDeviceLink.isValidUserId(null));
        assertFalse(SameDeviceLink.isValidUserId(repeatHex('1', 64)));

        assertTrue(SameDeviceLink.isValidRelation("same_person"));
        assertTrue(SameDeviceLink.isValidRelation("device"));
        assertFalse(SameDeviceLink.isValidRelation("unknown_rel"));
        assertFalse(SameDeviceLink.isValidRelation(null));

        assertTrue(SameDeviceLink.isValidNonce("nonce-123"));
        assertFalse(SameDeviceLink.isValidNonce(null));
        assertFalse(SameDeviceLink.isValidNonce(""));
        assertFalse(SameDeviceLink.isValidNonce("bad\nnonce"));
        assertFalse(SameDeviceLink.isValidNonce(repeatHex('b', 257)));
    }

    @Test
    public void sanitizeDisplayStripsUnsafeCharsAndTruncatesAtCodePointBoundary() {
        assertEquals("fallback", SameDeviceLink.sanitizeDisplay(null, 20, "fallback"));
        assertEquals("fallback", SameDeviceLink.sanitizeDisplay("  \u200B\u202E  ", 20, "fallback"));
        // Control characters, tab and newline included, are removed, not spaced (as SameDeviceLinkTest pins).
        assertEquals("AliceSmith", SameDeviceLink.sanitizeDisplay("  Alice\t\nSmith  ", 20, "fallback"));
        assertEquals("Hello", SameDeviceLink.sanitizeDisplay("Hello World", 5, "fallback"));
        assertEquals("fallback", SameDeviceLink.sanitizeDisplay("Hello", 0, "fallback"));
    }

    @Test
    public void buildRequestsProduceExpectedJsonAndRejectInvalidArguments() throws Exception {
        String ticket = repeatHex('f', 64);
        String owner = "u-" + repeatHex('2', 64);

        JSONObject previewReq = new JSONObject(SameDeviceLink.buildPreviewRequest(ticket));
        assertEquals("link-pending-preview", previewReq.getString("op"));
        assertEquals(ticket, previewReq.getString("ticket"));

        JSONObject approveReq = new JSONObject(
                SameDeviceLink.buildApproveRequest(ticket, owner, "n-1", "device", "  My Phone\t"));
        assertEquals("link-approve-same-machine", approveReq.getString("op"));
        assertEquals(ticket, approveReq.getString("ticket"));
        assertTrue(approveReq.getBoolean("confirm"));
        assertEquals(owner, approveReq.getString("owner"));
        assertEquals("n-1", approveReq.getString("approvalNonce"));
        assertEquals("device", approveReq.getString("relation"));
        assertEquals("My Phone", approveReq.getString("note"));

        JSONObject approveMinimal = new JSONObject(
                SameDeviceLink.buildApproveRequest(ticket, owner, "n-2", "invalid_rel", "   "));
        assertFalse(approveMinimal.has("relation"));
        assertFalse(approveMinimal.has("note"));

        try {
            SameDeviceLink.buildPreviewRequest("bad");
            fail("Expected IllegalArgumentException for invalid ticket");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("ticket"));
        }
        try {
            SameDeviceLink.buildApproveRequest(ticket, "bad-owner", "n-1", null, null);
            fail("Expected IllegalArgumentException for invalid owner");
        } catch (IllegalArgumentException expected) {
            assertTrue(expected.getMessage().contains("owner"));
        }
    }

    @Test
    public void parsePreviewResponseValidatesExpiryDistinctUsersAndFormatsMessage() throws Exception {
        String src = "u-" + repeatHex('a', 56) + "11223344";
        String tgt = "u-" + repeatHex('b', 56) + "55667788";
        long now = 1_700_000_000_000L;

        String validJson = new JSONObject()
                .put("ok", true)
                .put("sourceId", src)
                .put("targetId", tgt)
                .put("sourceAlias", "Phone")
                .put("targetAlias", "Desktop")
                .put("sourceLabel", "Pixel 9")
                .put("matchBadge", "ABCD-1234")
                .put("approvalNonce", "nonce-ok")
                .put("expiresAt", now + 60_000L)
                .toString();

        SameDeviceLink.Preview preview = SameDeviceLink.parsePreviewResponse(validJson, now);
        assertNotNull(preview);
        assertEquals("11223344", preview.sourceTail());
        assertEquals("55667788", preview.targetTail());
        String formatted = preview.formatMessage();
        assertTrue(formatted.contains("Link Phone (#11223344)"));
        assertTrue(formatted.contains("with Desktop (#55667788)"));
        assertTrue(formatted.contains("From: Pixel 9"));
        assertTrue(formatted.contains("Match badge: ABCD-1234"));

        // Expired preview must be rejected.
        assertNull(SameDeviceLink.parsePreviewResponse(validJson, now + 60_000L));

        // Self-link (sourceId == targetId) must be rejected.
        String selfJson = new JSONObject()
                .put("ok", true)
                .put("sourceId", src)
                .put("targetId", src)
                .put("approvalNonce", "nonce-ok")
                .put("expiresAt", now + 60_000L)
                .toString();
        assertNull(SameDeviceLink.parsePreviewResponse(selfJson, now));
    }

    @Test
    public void errorParsingStepUpAndFallbackStatusesMatchProtocol() {
        String stepUpBody = "{\"code\":\"step_up_required\",\"error\":\"Re-authenticate first.\"}";
        SameDeviceLink.HttpResult stepUp = new SameDeviceLink.HttpResult(409, stepUpBody, null);
        assertTrue(stepUp.isStepUpRequired());
        assertEquals("step_up_required", stepUp.errorCode);
        assertEquals("Re-authenticate first.", stepUp.errorMessage);

        SameDeviceLink.HttpResult wrongStatus = new SameDeviceLink.HttpResult(400, stepUpBody, null);
        assertFalse(wrongStatus.isStepUpRequired());

        assertTrue(SameDeviceLink.isApproveSuccess("{\"ok\":true}"));
        assertFalse(SameDeviceLink.isApproveSuccess("{\"ok\":false}"));
        assertFalse(SameDeviceLink.isApproveSuccess("{bad"));

        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(400));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(404));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(409));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(410));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(422));
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(200));
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(500));
    }
}
