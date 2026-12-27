package today.developing.id.launchpad;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.widget.Toast;

/** Release-only App Links entry. Never forward caller extras, flags, grants or sign-in actions. */
public final class AppLinkActivity extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        Intent intent = getIntent();
        String url = Intent.ACTION_VIEW.equals(intent.getAction())
                ? HostedLinks.incoming(intent.getDataString()) : null;
        if (url == null) {
            Toast.makeText(this, "This link can’t open in Launchpad.", Toast.LENGTH_SHORT).show();
        } else {
            HostedActivity.open(this, url);
        }
        finish();
    }
}
