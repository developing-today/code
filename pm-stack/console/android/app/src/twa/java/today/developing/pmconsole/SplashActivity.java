package today.developing.pmconsole;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.widget.ImageView;

/** Full-page boot splash: the shipped mark/effects filling the page in
 * the chosen colorway, then the TWA launcher. Launcher aliases target
 * this; deep links still go straight to PmLauncherActivity. */
public class SplashActivity extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        ImageView splash = new ImageView(this);
        splash.setImageResource(splashResource(MarkColor.stored(this)));
        splash.setScaleType(ImageView.ScaleType.CENTER_CROP);
        splash.setContentDescription("PM Console");
        setContentView(splash);
        new Handler(Looper.getMainLooper()).postDelayed(() -> {
            Intent next = new Intent(this, PmLauncherActivity.class);
            if (getIntent() != null && getIntent().getExtras() != null) {
                next.putExtras(getIntent().getExtras());
            }
            startActivity(next);
            overridePendingTransition(android.R.anim.fade_in, android.R.anim.fade_out);
            finish();
        }, 1000);
    }

    static int splashResource(String color) {
        switch (color) {
            case "green": return R.drawable.splash_green;
            case "cyan": return R.drawable.splash_cyan;
            case "purple": return R.drawable.splash_purple;
            case "red": return R.drawable.splash_red;
            case "yellow": return R.drawable.splash_yellow;
            case "pink": return R.drawable.splash_pink;
            case "white": return R.drawable.splash_white;
            default: return R.drawable.splash_orange;
        }
    }
}
