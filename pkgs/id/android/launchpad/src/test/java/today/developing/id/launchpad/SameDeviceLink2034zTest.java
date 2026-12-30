package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public class SameDeviceLink2034zTest {
    private static final String VALID_TICKET = "a".repeat(64);
    private static final String SOURCE_ID = "u-" + "1".repeat(56) + "abcd1234";
    private static final String TARGET_ID = "u-" + "2".repeat(56) + "ef567890";

    @Test public void validatorsEnforceExactFormatsAndAllowlists() {
        assertTrue(SameDeviceLink.isValidTicket(VALID_TICKET));
        assertFalse(SameDeviceLink.isValidTicket(null));
        assertFalse(SameDeviceLink.isValidTicket("A".repeat(64)));
        assertFalse(SameDeviceLink.isValidTicket("a".repeat(63)));

        assertTrue(SameDeviceLink.isValidUserId(SOURCE_ID));
        assertFalse(SameDeviceLink.isValidUserId(null));
        assertFalse(SameDeviceLink.isValidUserId("d-" + "1".repeat(64)));

        for (String rel : new String[]{"same_person", "device", "alt", "backup",
                "supersedes", "superseded_by", "bot", "org", "related"}) {
            assertTrue(SameDeviceLink.isValidRelation(rel));
        }
        assertFalse(SameDeviceLink.isValidRelation(null));
        assertFalse(SameDeviceLink.isValidRelation("unknown"));

        assertTrue(SameDeviceLink.isValidNonce("nonce-123"));
        assertFalse(SameDeviceLink.isValidNonce(null));
        assertFalse(SameDeviceLink.isValidNonce(""));
        assertFalse(SameDeviceLink.isValidNonce("n".repeat(257)));
        assertFalse(SameDeviceLink.isValidNonce("bad\u202Enonce"));
        assertFalse(SameDeviceLink.isValidNonce("bad\nnonce"));

        for (int status : new int[]{400, 404, 409, 410, 422}) {
            assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(status));
        }
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(200));
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(401));
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(500));
    }

    @Test public void sanitizeDisplayStripsUnsafeCharsNormalizesAndTruncates() {
        assertEquals("fallback", SameDeviceLink.sanitizeDisplay(null, 20, "fallback"));
        assertEquals("fallback", SameDeviceLink.sanitizeDisplay("  \u200B\u202E\t  ", 20, "fallback"));
        assertEquals("fallback", SameDeviceLink.sanitizeDisplay("hello", 0, "fallback"));
        assertEquals("Cafe", SameDeviceLink.sanitizeDisplay("  Ca\u200Bfe  ", 20, "fallback"));
        // Combining acute accent normalizes to NFC single codepoint.
        String nfd = "Cafe\u0301";
        assertEquals("Caf\u00E9", SameDeviceLink.sanitizeDisplay(nfd, 10, "fallback"));
        assertEquals("hello", SameDeviceLink.sanitizeDisplay("hello world", 5, "fallback"));
    }

    @Test public void errorParsingAndStepUpDetection() {
        String stepUpJson = "{\"code\":\"step_up_required\",\"error\":\"Re-verify\u200B first\"}";
        assertEquals("step_up_required", SameDeviceLink.parseErrorCode(stepUpJson));
        assertEquals("Re-verify first", SameDeviceLink.parseErrorMessage(stepUpJson));
        SameDeviceLink.HttpResult stepUp = new SameDeviceLink.HttpResult(409, stepUpJson, null);
        assertTrue(stepUp.isStepUpRequired());

        SameDeviceLink.HttpResult other409 = new SameDeviceLink.HttpResult(409, "{\"code\":\"conflict\"}", null);
        assertFalse(other409.isStepUpRequired());
        assertEquals("", SameDeviceLink.parseErrorCode("{\"code\":\"INVALID CODE!\"}"));
        assertEquals("Fallback message", SameDeviceLink.parseErrorMessage("{\"message\":\"Fallback   message\"}"));
        assertEquals("", SameDeviceLink.parseErrorMessage("not json"));
    }

    @Test public void requestBuildersAndMissingCookieFastPath() throws Exception {
        JSONObject previewReq = new JSONObject(SameDeviceLink.buildPreviewRequest(VALID_TICKET));
        assertEquals("link-pending-preview", previewReq.getString("op"));
        assertEquals(VALID_TICKET, previewReq.getString("ticket"));

        JSONObject approveReq = new JSONObject(SameDeviceLink.buildApproveRequest(
                VALID_TICKET, SOURCE_ID, "nonce-ok", "device", "  My\u200B Phone  "));
        assertEquals("link-approve-same-machine", approveReq.getString("op"));
        assertTrue(approveReq.getBoolean("confirm"));
        assertEquals(SOURCE_ID, approveReq.getString("owner"));
        assertEquals("nonce-ok", approveReq.getString("approvalNonce"));
        assertEquals("device", approveReq.getString("relation"));
        assertEquals("My Phone", approveReq.getString("note"));

        JSONObject approveMinimal = new JSONObject(SameDeviceLink.buildApproveRequest(
                VALID_TICKET, SOURCE_ID, "nonce-ok", "not-valid", "   "));
        assertFalse(approveMinimal.has("relation"));
        assertFalse(approveMinimal.has("note"));

        SameDeviceLink.HttpResult unauth = SameDeviceLink.postAuth("{}", "");
        assertEquals(401, unauth.status);
        assertNotNull(unauth.error);
        assertFalse(unauth.error.isEmpty());
    }

    @Test public void parsePreviewResponseAndApproveSuccessContract() throws Exception {
        long now = 1_700_000_000_000L;
        String validJson = new JSONObject()
                .put("ok", true)
                .put("sourceId", SOURCE_ID)
                .put("targetId", TARGET_ID)
                .put("sourceAlias", "Phone")
                .put("targetAlias", "Tablet")
                .put("sourceLabel", "Pixel 9")
                .put("matchBadge", "B42")
                .put("approvalNonce", "nonce-xyz")
                .put("expiresAt", now + 60_000L)
                .toString();

        SameDeviceLink.Preview preview = SameDeviceLink.parsePreviewResponse(validJson, now);
        assertNotNull(preview);
        assertEquals("abcd1234", preview.sourceTail());
        assertEquals("ef567890", preview.targetTail());
        String msg = preview.formatMessage();
        assertTrue(msg.contains("Link Phone (#abcd1234)"));
        assertTrue(msg.contains("with Tablet (#ef567890)"));
        assertTrue(msg.contains("From: Pixel 9"));
        assertTrue(msg.contains("Match badge: B42"));

        // Expired preview rejected.
        assertNull(SameDeviceLink.parsePreviewResponse(validJson, now + 60_000L));

        // Self-link rejected.
        String selfLink = new JSONObject()
                .put("ok", true)
                .put("sourceId", SOURCE_ID)
                .put("targetId", SOURCE_ID)
                .put("approvalNonce", "nonce-xyz")
                .put("expiresAt", now + 60_000L)
                .toString();
        assertNull(SameDeviceLink.parsePreviewResponse(selfLink, now));

        assertTrue(SameDeviceLink.isApproveSuccess("{\"ok\":true}"));
        assertFalse(SameDeviceLink.isApproveSuccess("{\"ok\":false}"));
        assertFalse(SameDeviceLink.isApproveSuccess(null));
        assertFalse(SameDeviceLink.isApproveSuccess("{bad"));
    }
}
