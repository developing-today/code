package today.developing.id.launchpad;

import android.app.Activity;
import android.app.AlertDialog;
import android.os.CancellationSignal;
import android.webkit.CookieManager;
import android.widget.Button;
import android.widget.Toast;

import androidx.credentials.Credential;
import androidx.credentials.CredentialManager;
import androidx.credentials.CredentialManagerCallback;
import androidx.credentials.GetCredentialRequest;
import androidx.credentials.GetCredentialResponse;
import androidx.credentials.exceptions.GetCredentialCancellationException;
import androidx.credentials.exceptions.GetCredentialException;

import com.google.android.libraries.identity.googleid.GetGoogleIdOption;
import com.google.android.libraries.identity.googleid.GetSignInWithGoogleOption;
import com.google.android.libraries.identity.googleid.GoogleIdTokenCredential;

import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;

/** One user-initiated request at a time. An Activity owns the picker and all return paths. */
final class GoogleSignIn {
    private final Activity activity;
    private final Runnable connected, browser;
    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private CancellationSignal pending;
    private AlertDialog progress;
    private String before;
    private volatile boolean closed;

    GoogleSignIn(Activity activity, Runnable connected, Runnable browser) {
        this.activity = activity;
        this.connected = connected;
        this.browser = browser;
    }

    static String session() {
        return GoogleExchange.session(CookieManager.getInstance().getCookie(Catalog.STORE));
    }

    static final String DEFAULT_FAILURE_REASON = "Google sign-in failed.";

    static String normalizeFailureReason(String reason, String fallback) {
        if (reason != null) {
            String trimmed = reason.trim();
            if (!trimmed.isEmpty()) return trimmed;
        }
        if (fallback != null) {
            String trimmedFallback = fallback.trim();
            if (!trimmedFallback.isEmpty()) return trimmedFallback;
        }
        return DEFAULT_FAILURE_REASON;
    }

    static boolean isSessionUnchanged(String before, String current) {
        String safeBefore = before == null ? "" : before;
        String safeCurrent = current == null ? "" : current;
        return safeBefore.equals(safeCurrent);
    }

    static String formatFailureDialogMessage(String reason, String fallback) {
        String safeReason = normalizeFailureReason(reason, fallback);
        return safeReason + "\n\nYour device ID and saves are still here.";
        return fallback != null ? fallback : "Google sign-in failed.";
    }

    boolean isPending() { return pending != null; }

    boolean isClosed() { return closed; }

    void start() { start(false); }

    // Only a tap on Sign in launches the returning-account sheet. The
    // provider owns names and photos. Neither enters a Launchpad profile.
    void offerReturning() { start(true); }

    private void start(boolean returning) {
        if (closed || activity == null || pending != null || activity.isFinishing() || activity.isDestroyed()) return;
        before = session();
        if (returning && !before.isEmpty()) return;
        CancellationSignal attempt = new CancellationSignal();
        pending = attempt;
        if (!returning) progress = new AlertDialog.Builder(activity).setTitle("Sign in with Google")
                .setMessage("Opening the Android account picker…")
                .setNegativeButton("Cancel", (d, w) -> cancel())
                .setOnCancelListener(d -> cancel()).show();
        try {
            io.execute(() -> {
                try {
                    GoogleExchange.Challenge challenge = GoogleExchange.start();
                    activity.runOnUiThread(() -> choose(attempt, challenge, returning));
                } catch (GoogleExchange.Rejected error) {
                    if (error.needsPairing) { pairInstead(attempt, returning); return; }
                    unavailable(attempt, returning, normalizeFailureReason(
                            error.getMessage(),
                            "Google sign-in was rejected. Try again or use Google in your browser."));
                } catch (Exception unavailable) {
                    unavailable(attempt, returning, "Couldn’t reach Google sign-in on Launchpad. Check your connection and try again.");
                }
            });
        } catch (RejectedExecutionException shuttingDown) {
            cancel();
        }
    }

    private boolean active(CancellationSignal signal) {
        return !closed && activity != null && pending == signal && !signal.isCanceled()
                && !activity.isDestroyed() && !activity.isFinishing();
    }

    // A client mismatch cannot be fixed by retrying the same picker.
    // A returning-account suggestion must never start pairing on its own.
    private void pairInstead(CancellationSignal signal, boolean returning) {
        activity.runOnUiThread(() -> {
            if (!active(signal)) return;
            boolean proceed = !returning && before.equals(session());
            cancel();
            if (proceed && browser != null) browser.run();
        });
    }

    private void unavailable(CancellationSignal attempt, boolean returning, String reason) {
        if (!returning) {
            failed(attempt, reason);
            return;
        }
        // No authorized accounts, no provider or a dismissed sheet is a
        // normal path. Keep the account modal and its explicit choices.
        activity.runOnUiThread(() -> { if (active(attempt)) cancel(); });
    }

    private void choose(CancellationSignal signal, GoogleExchange.Challenge challenge, boolean returning) {
        if (!active(signal)) return;
        if (!isSessionUnchanged(before, session())) { cancel(); return; }
        try {
            GetCredentialRequest.Builder requestBuilder = new GetCredentialRequest.Builder();
            if (returning) {
                requestBuilder.addCredentialOption(new GetGoogleIdOption.Builder()
                        .setServerClientId(GoogleExchange.WEB_CLIENT_ID)
                        .setFilterByAuthorizedAccounts(true)
                        .setAutoSelectEnabled(true)
                        .setNonce(challenge.nonce).build());
            } else {
                requestBuilder.addCredentialOption(new GetSignInWithGoogleOption.Builder(GoogleExchange.WEB_CLIENT_ID)
                        .setNonce(challenge.nonce).build());
            }
            GetCredentialRequest request = requestBuilder.build();
            CredentialManager.create(activity).getCredentialAsync(activity, request, signal,
                    activity::runOnUiThread, new CredentialManagerCallback<GetCredentialResponse, GetCredentialException>() {
                        @Override public void onResult(GetCredentialResponse result) {
                            if (!active(signal)) return;
                            if (progress != null) progress.setMessage("Verifying your Google account…");
                            Credential credential = result.getCredential();
                            try {
                                io.execute(() -> {
                                    try {
                                        if (!GoogleIdTokenCredential.TYPE_GOOGLE_ID_TOKEN_CREDENTIAL.equals(credential.getType())) {
                                            throw new IllegalArgumentException();
                                        }
                                        String token = GoogleIdTokenCredential.createFrom(credential.getData()).getIdToken();
                                        GoogleExchange.Login login = GoogleExchange.finish(challenge, token);
                                        activity.runOnUiThread(() -> install(signal, login));
                                    } catch (GoogleExchange.Rejected error) {
                                        if (error.needsPairing) { pairInstead(signal, returning); return; }
                                        failed(signal, normalizeFailureReason(
                                                error.getMessage(),
                                                "Launchpad couldn’t verify this Google sign-in. Try a fresh sign-in or use Google in your browser."));
                                    } catch (Exception error) {
                                        failed(signal, "Launchpad couldn’t verify this Google sign-in. Try a fresh sign-in or use Google in your browser.");
                                    }
                                });
                            } catch (RejectedExecutionException shuttingDown) {
                                cancel();
                            }
                        }

                        @Override public void onError(GetCredentialException error) {
                            if (!active(signal)) return;
                            if (returning) cancel();
                            else if (error instanceof GetCredentialCancellationException) {
                                cancel();
                                Toast.makeText(activity, "Google sign-in closed. You can still use a browser or device ID.", Toast.LENGTH_LONG).show();
                            }
                            else pairInstead(signal, false);
                        }
                    });
        } catch (RuntimeException unavailable) {
            pairInstead(signal, returning);
        }
    }

    private void install(CancellationSignal signal, GoogleExchange.Login login) {
        if (!active(signal)) return;
        if (!isSessionUnchanged(before, session())) {
            cancel();
            Toast.makeText(activity, "Your account changed. Check the active ID before signing in again.", Toast.LENGTH_LONG).show();
            return;
        }
        // Do not allow cancellation once CookieManager has accepted the update.
        if (progress != null) {
            progress.setCancelable(false);
            Button negative = progress.getButton(AlertDialog.BUTTON_NEGATIVE);
            if (negative != null) negative.setEnabled(false);
        }
        CookieManager manager = CookieManager.getInstance();
        manager.setCookie(Catalog.STORE, login.cookie, ok -> {
            if (!active(signal)) return;
            if (!Boolean.TRUE.equals(ok) || !GoogleExchange.session(login.cookie).equals(session())) {
                failed(signal, "Android couldn’t save your sign-in. Update Android System WebView and try again.");
                return;
            }
            manager.flush();
            cancel();
            if (connected != null) connected.run();
        });
    }

    private void failed(CancellationSignal signal, String reason) {
        if (closed || activity == null) return;
        String dialogMessage = formatFailureDialogMessage(reason, "Google sign-in couldn’t be completed.");
        String safeReason = normalizeFailureReason(reason, "Google sign-in couldn’t be completed.");
        activity.runOnUiThread(() -> {
            if (!active(signal)) return;
            cancel();
            new AlertDialog.Builder(activity).setTitle("Google sign-in")
                    .setMessage(dialogMessage)
                    .setMessage(safeReason + "\n\nYour device ID and saves are still here.")
                    .setPositiveButton("Use browser", (d, w) -> {
                        if (browser != null) browser.run();
                    })
                    .setNeutralButton("Retry", (d, w) -> start())
                    .setNegativeButton("Back", null).show();
        });
    }

    private void cancel() {
        CancellationSignal previous = pending;
        pending = null;
        if (previous != null) previous.cancel();
        AlertDialog dialog = progress;
        progress = null;
        if (dialog != null) {
            try {
                dialog.dismiss();
            } catch (IllegalArgumentException ignored) {
                // Activity window may already be detached during teardown.
            }
        }
    }

    void close() {
        closed = true;
        cancel();
        io.shutdownNow();
    }
}
