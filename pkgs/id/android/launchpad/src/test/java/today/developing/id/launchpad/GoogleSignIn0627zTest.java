package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public class GoogleSignIn0627zTest {
    @Test
    public void normalizeFailureReasonAppliesTrimAndFallbackTiers() {
        assertEquals("Google sign-in failed.", GoogleSignIn.DEFAULT_FAILURE_REASON);
        assertEquals("Token expired",
                GoogleSignIn.normalizeFailureReason("  Token expired\n ", "ignored fallback"));
        assertEquals("Fallback reason",
                GoogleSignIn.normalizeFailureReason(" \t\r\n ", "  Fallback reason  "));
        assertEquals("Fallback reason",
                GoogleSignIn.normalizeFailureReason(null, "Fallback reason"));
        assertEquals(GoogleSignIn.DEFAULT_FAILURE_REASON,
                GoogleSignIn.normalizeFailureReason("", "   "));
        assertEquals(GoogleSignIn.DEFAULT_FAILURE_REASON,
                GoogleSignIn.normalizeFailureReason(null, null));
    }

    @Test
    public void isSessionUnchangedTreatsNullAndEmptyEquivalentlyAndDetectsChanges() {
        assertTrue(GoogleSignIn.isSessionUnchanged(null, null));
        assertTrue(GoogleSignIn.isSessionUnchanged(null, ""));
        assertTrue(GoogleSignIn.isSessionUnchanged("", null));
        assertTrue(GoogleSignIn.isSessionUnchanged("", ""));
        assertTrue(GoogleSignIn.isSessionUnchanged("abc123", "abc123"));
        assertFalse(GoogleSignIn.isSessionUnchanged("abc123", "ABC123"));
        assertFalse(GoogleSignIn.isSessionUnchanged("abc123", ""));
        assertFalse(GoogleSignIn.isSessionUnchanged(null, "abc123"));
    }

    @Test
    public void formatFailureDialogMessagePreservesReassuranceFooter() {
        String primary = GoogleSignIn.formatFailureDialogMessage("  Offline ", "Fallback");
        assertEquals("Offline\n\nYour device ID and saves are still here.", primary);

        String fallback = GoogleSignIn.formatFailureDialogMessage("   ", "  Try browser  ");
        assertEquals("Try browser\n\nYour device ID and saves are still here.", fallback);

        String defaulted = GoogleSignIn.formatFailureDialogMessage(null, null);
        assertEquals(GoogleSignIn.DEFAULT_FAILURE_REASON + "\n\nYour device ID and saves are still here.",
                defaulted);
    }

    @Test
    public void nullActivityLifecycleIsSafeAndIdempotent() {
        GoogleSignIn signIn = new GoogleSignIn(null, null, null);
        assertFalse(signIn.isPending());
        assertFalse(signIn.isClosed());

        signIn.start();
        signIn.offerReturning();
        assertFalse(signIn.isPending());
        assertFalse(signIn.isClosed());

        signIn.close();
        assertTrue(signIn.isClosed());
        assertFalse(signIn.isPending());

        // Calling start/offerReturning/close again after close must remain a safe no-op.
        signIn.start();
        signIn.offerReturning();
        signIn.close();
        assertTrue(signIn.isClosed());
        assertFalse(signIn.isPending());
    }
}
