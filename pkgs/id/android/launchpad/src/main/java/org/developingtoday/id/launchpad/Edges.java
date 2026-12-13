package org.developingtoday.id.launchpad;

import android.graphics.Insets;
import android.os.Build;
import android.view.View;
import android.view.WindowInsets;

final class Edges {
    private Edges() {}

    static void apply(View root) {
        if (Build.VERSION.SDK_INT < 35) return;
        int left = root.getPaddingLeft(), top = root.getPaddingTop();
        int right = root.getPaddingRight(), bottom = root.getPaddingBottom();
        root.setOnApplyWindowInsetsListener((v, window) -> {
            Insets bars = window.getInsets(WindowInsets.Type.systemBars()
                    | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
            v.setPadding(left + bars.left, top + bars.top, right + bars.right, bottom + bars.bottom);
            return window;
        });
        root.requestApplyInsets();
    }
}
