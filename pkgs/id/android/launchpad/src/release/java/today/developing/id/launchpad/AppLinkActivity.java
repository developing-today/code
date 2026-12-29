package today.developing.id.launchpad;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.net.Uri;
import android.os.Bundle;
import android.widget.Toast;

import java.net.URI;

/** Release-only App Links entry. Never forward caller extras, flags, grants or sign-in actions. */
public final class AppLinkActivity extends Activity {
    private AlertDialog prompt;

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        Intent intent = getIntent();
        HostedLinks.LinkPreview preview = intent != null && Intent.ACTION_VIEW.equals(intent.getAction())
                ? HostedLinks.previewLink(intent.getData()) : null;
        if (preview == null || preview.kind == HostedLinks.LinkKind.INVALID) {
            Toast.makeText(this, "This link can\u2019t open in Launchpad.", Toast.LENGTH_SHORT).show();
            finish();
            return;
        }
        if (isFinishing() || isDestroyed()) return;

        String kindLabel;
        switch (preview.kind) {
            case HANDOFF: kindLabel = "Sign-in / pairing handoff"; break;
            case EXTERNAL: kindLabel = "External website"; break;
            case IN_LAUNCHPAD: kindLabel = "In Launchpad"; break;
            default: kindLabel = "Unsupported link"; break;
        }
        StringBuilder message = new StringBuilder();
        message.append(preview.summary);
        if (preview.targetApp != null && !preview.targetApp.isEmpty()) {
            message.append("\nTarget app: ").append(preview.targetApp);
        }
        message.append("\nType: ").append(kindLabel);
        if (preview.origin != null && !preview.origin.isEmpty()) {
            message.append("\nOrigin: ").append(preview.origin);
        }

        // Only an explicit tap can navigate. The source intent is never
        // forwarded, and rendering this preview card performs no I/O.
        AlertDialog.Builder builder = new AlertDialog.Builder(this)
                .setTitle(preview.kind == HostedLinks.LinkKind.EXTERNAL ? "Open external link?"
                        : preview.kind == HostedLinks.LinkKind.HANDOFF ? "Account handoff"
                        : "Open in Launchpad?")
                .setMessage(message.toString())
                .setNegativeButton(android.R.string.cancel, (dialog, which) -> {})
                .setOnDismissListener(dialog -> {
                    if (dialog == prompt) prompt = null;
                    if (!isFinishing() && !isDestroyed()) finish();
                });

        if (preview.kind == HostedLinks.LinkKind.IN_LAUNCHPAD && preview.canOpen()) {
            builder.setPositiveButton("Open", (dialog, which) ->
                    HostedActivity.open(this, preview.canonicalUrl));
        } else if (preview.kind == HostedLinks.LinkKind.HANDOFF) {
            // Never forward or auto-execute an external caller's pairing ticket.
            builder.setPositiveButton("Open account", (dialog, which) ->
                    HostedActivity.open(this, HostedActivity.ACCOUNT));
        } else if (preview.kind == HostedLinks.LinkKind.EXTERNAL && preview.canOpen()) {
            builder.setPositiveButton("Open in browser", (dialog, which) ->
                    openExternalBrowser(preview.canonicalUrl));
        }

        prompt = builder.show();
    }

    private void openExternalBrowser(String url) {
        URI uri = HostedLinks.https(url);
        if (uri == null || Catalog.ORIGIN.equals("https://" + uri.getRawAuthority())) return;
        Intent view = new Intent(Intent.ACTION_VIEW, Uri.parse(uri.toASCIIString()))
                .addCategory(Intent.CATEGORY_BROWSABLE);
        try {
            PackageManager pm = getPackageManager();
            ResolveInfo preferred = pm.resolveActivity(view, PackageManager.MATCH_DEFAULT_ONLY);
            if (preferred != null && preferred.activityInfo != null
                    && !getPackageName().equals(preferred.activityInfo.packageName)
                    && !"android".equals(preferred.activityInfo.packageName)) {
                view.setPackage(preferred.activityInfo.packageName);
                startActivity(view);
                return;
            }
            startActivity(Intent.createChooser(view, "Open in browser"));
        } catch (ActivityNotFoundException | SecurityException unavailable) {
            Toast.makeText(this, "No browser could open this link.", Toast.LENGTH_SHORT).show();
        }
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
