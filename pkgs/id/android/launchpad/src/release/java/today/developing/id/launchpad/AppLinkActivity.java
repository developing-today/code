package today.developing.id.launchpad;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.os.Bundle;
import android.widget.Toast;

/** Release-only App Links entry. Never forward caller extras, flags, grants or sign-in actions. */
public final class AppLinkActivity extends Activity {
    private AlertDialog prompt;

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        Intent intent = getIntent();
        HostedLinks.LinkPreview preview = intent != null && Intent.ACTION_VIEW.equals(intent.getAction())
                ? HostedLinks.previewIncoming(intent.getDataString()) : null;
        if (preview == null) {
            Toast.makeText(this, "This link can’t open in Launchpad.", Toast.LENGTH_SHORT).show();
            finish();
            return;
        }
        if (isFinishing() || isDestroyed()) return;

        // Only a tap can open the rebuilt public destination. The source
        // intent is never forwarded, and rendering this prompt does no I/O.
        prompt = new AlertDialog.Builder(this)
                .setTitle("Open in Launchpad?")
                .setMessage(preview.targetLabel() + "\n\nFrom " + preview.origin())
                .setNegativeButton(android.R.string.cancel, (dialog, which) -> {})
                .setPositiveButton("Open", (dialog, which) -> HostedActivity.open(this, preview.url()))
                .setOnDismissListener(dialog -> {
                    if (dialog == prompt) prompt = null;
                    if (!isFinishing() && !isDestroyed()) finish();
                })
                .show();
    }

    @Override protected void onDestroy() {
        if (prompt != null && prompt.isShowing()) {
            try {
                prompt.dismiss();
            } catch (IllegalArgumentException detached) {
                // Window already detached during teardown.
            }
        }
        prompt = null;
        super.onDestroy();
    }
}
