package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public class GoogleSignInTest {
    @Test public void normalizeFailureReasonTrimsOrFallsBack() {
        assertEquals("Server rejected token",
                GoogleSignIn.normalizeFailureReason("  Server rejected token  ", "fallback"));
        assertEquals("fallback",
                GoogleSignIn.normalizeFailureReason(null, "fallback"));
        assertEquals("fallback",
                GoogleSignIn.normalizeFailureReason("   \t\n ", "fallback"));
        assertEquals("Google sign-in failed.",
                GoogleSignIn.normalizeFailureReason(null, null));
        assertEquals("Google sign-in failed.",
                GoogleSignIn.normalizeFailureReason("  ", "   \t "));
        assertEquals("trimmed fallback",
                GoogleSignIn.normalizeFailureReason(null, "  trimmed fallback  "));
    }

    @Test public void sessionUnchangedAndDialogMessageHelpersHandleNulls() {
        assertTrue(GoogleSignIn.isSessionUnchanged(null, null));
        assertTrue(GoogleSignIn.isSessionUnchanged(null, ""));
        assertTrue(GoogleSignIn.isSessionUnchanged("tok-1", "tok-1"));
        assertFalse(GoogleSignIn.isSessionUnchanged("tok-1", "tok-2"));
        assertFalse(GoogleSignIn.isSessionUnchanged("", "tok-1"));

        assertEquals("Network down\n\nYour device ID and saves are still here.",
                GoogleSignIn.formatFailureDialogMessage("  Network down ", "fallback"));
        assertEquals("Google sign-in failed.\n\nYour device ID and saves are still here.",
                GoogleSignIn.formatFailureDialogMessage(" ", " "));
    }

    @Test public void nullActivityAndCloseLifecycleAreSafeNoOps() {
        GoogleSignIn signIn = new GoogleSignIn(null, null, null);
        assertFalse(signIn.isPending());
        assertFalse(signIn.isClosed());
        signIn.start();
        signIn.offerReturning();
        assertFalse(signIn.isPending());
        signIn.close();
        assertTrue(signIn.isClosed());
        signIn.start();
        signIn.close();
        assertFalse(signIn.isPending());
    }
}
