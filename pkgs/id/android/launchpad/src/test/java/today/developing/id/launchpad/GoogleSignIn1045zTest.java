package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public final class GoogleSignIn1045zTest {

    @Test
    public void defaultFailureReasonIsStable() {
        assertEquals("Google sign-in failed.", GoogleSignIn.DEFAULT_FAILURE_REASON);
    }

    @Test
    public void normalizeFailureReasonTrimsReasonOrFallsBackCleanly() {
        assertEquals(
                "Token expired.",
                GoogleSignIn.normalizeFailureReason("  Token expired.  ", "Fallback message."));
        assertEquals(
                "Fallback message.",
                GoogleSignIn.normalizeFailureReason(null, "  Fallback message.  "));
        assertEquals(
                "Fallback message.",
                GoogleSignIn.normalizeFailureReason("   \t\n  ", "Fallback message."));
        assertEquals(
                GoogleSignIn.DEFAULT_FAILURE_REASON,
                GoogleSignIn.normalizeFailureReason(null, null));
        assertEquals(
                GoogleSignIn.DEFAULT_FAILURE_REASON,
                GoogleSignIn.normalizeFailureReason("", "   "));
        assertEquals(
                "Inner  spaces preserved",
                GoogleSignIn.normalizeFailureReason("  Inner  spaces preserved  ", "unused"));
    }

    @Test
    public void isSessionUnchangedTreatsNullAndEmptyAsEquivalent() {
        assertTrue(GoogleSignIn.isSessionUnchanged(null, null));
        assertTrue(GoogleSignIn.isSessionUnchanged(null, ""));
        assertTrue(GoogleSignIn.isSessionUnchanged("", null));
        assertTrue(GoogleSignIn.isSessionUnchanged("", ""));
        assertTrue(GoogleSignIn.isSessionUnchanged("sess-abc-123", "sess-abc-123"));

        assertFalse(GoogleSignIn.isSessionUnchanged(null, "sess-abc-123"));
        assertFalse(GoogleSignIn.isSessionUnchanged("sess-abc-123", null));
        assertFalse(GoogleSignIn.isSessionUnchanged("sess-abc-123", "sess-xyz-999"));
        assertFalse(GoogleSignIn.isSessionUnchanged("sess-abc", "SESS-ABC"));
        assertFalse(GoogleSignIn.isSessionUnchanged("sess-abc", " sess-abc "));
    }

    @Test
    public void formatFailureDialogMessageAppendsLocalSavesReassurance() {
        String suffix = "\n\nYour device ID and saves are still here.";
        assertEquals(
                "Network unavailable." + suffix,
                GoogleSignIn.formatFailureDialogMessage("  Network unavailable. ", "Fallback."));
        assertEquals(
                "Use browser instead." + suffix,
                GoogleSignIn.formatFailureDialogMessage("  ", "  Use browser instead. "));
        assertEquals(
                GoogleSignIn.DEFAULT_FAILURE_REASON + suffix,
                GoogleSignIn.formatFailureDialogMessage(null, ""));
    }

    @Test
    public void lifecycleGuardsNullActivityAndIdempotentClose() {
        GoogleSignIn signIn = new GoogleSignIn(null, null, null);
        assertFalse(signIn.isPending());
        assertFalse(signIn.isClosed());

        signIn.start();
        assertFalse(signIn.isPending());
        assertFalse(signIn.isClosed());

        signIn.offerReturning();
        assertFalse(signIn.isPending());
        assertFalse(signIn.isClosed());

        signIn.close();
        assertTrue(signIn.isClosed());
        assertFalse(signIn.isPending());

        // Closing twice and starting after close must remain safe no-ops.
        signIn.close();
        signIn.start();
        signIn.offerReturning();
        assertTrue(signIn.isClosed());
        assertFalse(signIn.isPending());
    }
}
