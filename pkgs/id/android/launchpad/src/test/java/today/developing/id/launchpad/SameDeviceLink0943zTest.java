package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM unit tests for {@link SameDeviceLink} token/user/relation/nonce
 * validation, status classification, display sanitization, and Preview message
 * formatting.
 */
public final class SameDeviceLink0943zTest {

    private static String repeatHex(char c, int count) {
        char[] chars = new char[count];
        java.util.Arrays.fill(chars, c);
        return new String(chars);
    }

    @Test
    public void ticketUserIdRelationAndNonceValidatorsEnforceStrictFormats() {
        String hex64 = repeatHex('a', 64);
        assertTrue(SameDeviceLink.isValidTicket(hex64));
        assertFalse(SameDeviceLink.isValidTicket(null));
        assertFalse(SameDeviceLink.isValidTicket(repeatHex('A', 64)));
        assertFalse(SameDeviceLink.isValidTicket(repeatHex('a', 63)));

        assertTrue(SameDeviceLink.isValidUserId("u-" + hex64));
        assertFalse(SameDeviceLink.isValidUserId(null));
        assertFalse(SameDeviceLink.isValidUserId(hex64));
        assertFalse(SameDeviceLink.isValidUserId("x-" + hex64));

        assertTrue(SameDeviceLink.isValidRelation("same_person"));
        assertTrue(SameDeviceLink.isValidRelation("device"));
        assertTrue(SameDeviceLink.isValidRelation("backup"));
        assertFalse(SameDeviceLink.isValidRelation("admin"));
        assertFalse(SameDeviceLink.isValidRelation(null));

        assertTrue(SameDeviceLink.isValidNonce("nonce-0943z"));
        assertFalse(SameDeviceLink.isValidNonce(""));
        assertFalse(SameDeviceLink.isValidNonce(null));
        assertFalse(SameDeviceLink.isValidNonce("bad\nnewline"));
        assertFalse(SameDeviceLink.isValidNonce("bad\u202Ebidi"));
    }

    @Test
    public void statusClassificationAndStepUpDetectionMatchProtocol() {
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(400));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(404));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(409));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(410));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(422));
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(200));
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(500));

        SameDeviceLink.HttpResult stepUp = new SameDeviceLink.HttpResult(
                409, "{}", null, "step_up_required", "Please re-authenticate");
        assertTrue(stepUp.isStepUpRequired());

        SameDeviceLink.HttpResult other409 = new SameDeviceLink.HttpResult(
                409, "{}", null, "already_linked", "Already linked");
        assertFalse(other409.isStepUpRequired());
    }

    @Test
    public void sanitizeDisplayStripsUnsafeCharsCollapsesWhitespaceAndBoundsLength() {
        assertEquals("Fallback", SameDeviceLink.sanitizeDisplay(null, 20, "Fallback"));
        assertEquals("Fallback", SameDeviceLink.sanitizeDisplay("   \u200B\t  ", 20, "Fallback"));
        assertEquals("Alice Smith", SameDeviceLink.sanitizeDisplay("  Alice\t\n  Smith\u202E ", 40, "Fallback"));
        assertEquals("abcde", SameDeviceLink.sanitizeDisplay("abcdefghij", 5, "Fallback"));
    }

    @Test
    public void previewFormatMessageIncludesTailsLabelAndBadge() {
        String src = "u-" + repeatHex('1', 56) + "abcdef12";
        String tgt = "u-" + repeatHex('2', 56) + "98765432";
        SameDeviceLink.Preview preview = new SameDeviceLink.Preview(
                src, tgt, "Primary", "Tablet", "Pixel 9", "VERIFIED", "nonce-1", 999_999L);

        assertEquals("abcdef12", preview.sourceTail());
        assertEquals("98765432", preview.targetTail());
        String msg = preview.formatMessage();
        assertTrue(msg.contains("Primary (#abcdef12)"));
        assertTrue(msg.contains("Tablet (#98765432)"));
        assertTrue(msg.contains("From: Pixel 9"));
        assertTrue(msg.contains("Match badge: VERIFIED"));
    }
}
