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
