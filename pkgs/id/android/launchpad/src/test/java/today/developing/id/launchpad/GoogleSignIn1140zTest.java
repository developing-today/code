package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public final class GoogleSignIn1140zTest {

    private static final String REASSURANCE_SUFFIX = "\n\nYour device ID and saves are still here.";

    @Test
    public void normalizeFailureReasonPreservesInnerLinesAndPunctuation() {
        assertEquals(
                "Line one\nLine two.",
                GoogleSignIn.normalizeFailureReason("  Line one\nLine two.  ", "Fallback"));
        assertEquals(
                "Fallback\nwith details",
                GoogleSignIn.normalizeFailureReason("   \t  ", "\nFallback\nwith details\r\n"));
        assertEquals(
                GoogleSignIn.DEFAULT_FAILURE_REASON,
                GoogleSignIn.normalizeFailureReason("\t\r\n", ""));
    }

    @Test
    public void isSessionUnchangedIsSymmetricAndWhitespaceSensitive() {
        assertTrue(GoogleSignIn.isSessionUnchanged(null, ""));
        assertTrue(GoogleSignIn.isSessionUnchanged("", null));
        assertTrue(GoogleSignIn.isSessionUnchanged("sess-token-1", "sess-token-1"));

        assertFalse(GoogleSignIn.isSessionUnchanged("sess-token-1", "sess-token-1 "));
        assertFalse(GoogleSignIn.isSessionUnchanged(" sess-token-1", "sess-token-1"));
        assertFalse(GoogleSignIn.isSessionUnchanged("sess-token-1", "sess-token-2"));
        assertFalse(GoogleSignIn.isSessionUnchanged("", "sess-token-1"));
        assertFalse(GoogleSignIn.isSessionUnchanged("sess-token-1", null));
    }

    @Test
    public void formatFailureDialogMessageAlwaysAppendsReassuranceFooter() {
        String withPrimary = GoogleSignIn.formatFailureDialogMessage("Network timeout.", "Unused");
        assertEquals("Network timeout." + REASSURANCE_SUFFIX, withPrimary);

        String withFallback = GoogleSignIn.formatFailureDialogMessage("", "  Try again later. ");
        assertEquals("Try again later." + REASSURANCE_SUFFIX, withFallback);

        String withDefault = GoogleSignIn.formatFailureDialogMessage("   ", "   ");
        assertEquals(GoogleSignIn.DEFAULT_FAILURE_REASON + REASSURANCE_SUFFIX, withDefault);
    }

    @Test
    public void closeIsIdempotentAndBlocksSubsequentStartsOnNullActivity() {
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

        signIn.close();
        signIn.start();
        signIn.offerReturning();
        assertTrue(signIn.isClosed());
        assertFalse(signIn.isPending());
    }
}
