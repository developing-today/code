package today.developing.id.launchpad;

import android.content.Context;
import android.content.res.AssetManager;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RectF;
import android.graphics.Typeface;
import android.os.Handler;
import android.os.Looper;
import android.util.LruCache;
import android.widget.ImageView;

import com.caverock.androidsvg.SVG;

import org.json.JSONObject;

import java.io.IOException;
import java.io.InputStream;
import java.lang.ref.WeakReference;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.regex.Pattern;

/**
 * Resolves, caches, and renders compact SVG cabinet icons bundled under
 * {@code assets/try/store/cabinet-icons/} using the existing AndroidSVG dependency.
 * Falls back cleanly from app SVG -> genre SVG -> category SVG -> default SVG -> monogram tile.
 */
final class CatalogIcons {
    static final String ASSET_PREFIX = "try/store/cabinet-icons/";
    static final String URL_PREFIX = "/" + ASSET_PREFIX;
    static final String DEFAULT_ICON = ASSET_PREFIX + "genres/default.svg";
    private static final int MAX_CACHE_BYTES = 4 * 1024 * 1024;
    private static final Pattern SAFE_SVG_NAME = Pattern.compile("[a-z0-9][a-z0-9_-]{0,79}\\.svg");

    // Lazily initialized so pure-JVM unit tests can call path/monogram/tint helpers without Android Looper/LruCache.
    private static final class RuntimeHolder {
        static final Handler MAIN = new Handler(Looper.getMainLooper());
        static final ExecutorService LOADER = Executors.newFixedThreadPool(2);
        static final LruCache<String, Bitmap> CACHE = new LruCache<String, Bitmap>(MAX_CACHE_BYTES) {
            @Override protected int sizeOf(String key, Bitmap value) {
                return value == null ? 0 : value.getByteCount();
            }
        };
    }

    private static final int[] GENRE_TINTS = {
            0xff2563eb, 0xff0d9488, 0xff7c3aed, 0xffd97706,
            0xffdb2777, 0xff059669, 0xff4f46e5, 0xffdc2626
    };

    private CatalogIcons() {}

    /**
     * Validates and normalizes a catalog {@code cabinetIcon} URL path into a safe APK asset path,
     * rejecting control chars, whitespace, traversal, absolute URLs, queries, fragments, backslashes, and non-SVG files.
     */
    static String normalizeAssetPath(String cabinetIcon) {
        if (cabinetIcon == null || cabinetIcon.isEmpty()) return null;
        for (int i = 0; i < cabinetIcon.length(); i++) {
            char c = cabinetIcon.charAt(i);
            if (c <= 0x20 || c == 0x7f) return null;
        }
        if (!cabinetIcon.startsWith(URL_PREFIX)) return null;
        String rel = cabinetIcon.substring(URL_PREFIX.length());
        if (rel.contains("..") || rel.contains("\\") || rel.contains("?") || rel.contains("#")
                || rel.contains("//")) {
            return null;
        }
        if (rel.startsWith("genres/")) {
            String name = rel.substring("genres/".length());
            return SAFE_SVG_NAME.matcher(name).matches() ? ASSET_PREFIX + "genres/" + name : null;
        }
        return SAFE_SVG_NAME.matcher(rel).matches() ? ASSET_PREFIX + rel : null;
    }

    /** Returns the preferred per-app SVG asset path, or {@code null} if invalid/unavailable. */
    static String appIconPath(JSONObject item) {
        if (item == null) return null;
        String explicit = normalizeAssetPath(item.optString("cabinetIcon", null));
        if (explicit != null) return explicit;
        String id = item.optString("id", "").trim().toLowerCase(Locale.ROOT);
        String candidate = URL_PREFIX + id + ".svg";
        return normalizeAssetPath(candidate);
    }

    /** Returns the genre fallback SVG asset path derived from {@code primaryGenre} or {@code category}. */
    static String genreIconPath(JSONObject item) {
        if (item == null) return DEFAULT_ICON;
        String genre = Catalog.primaryGenre(item);
        if (!genre.isEmpty()) {
            String path = normalizeAssetPath(URL_PREFIX + "genres/" + genre + ".svg");
            if (path != null) return path;
        }
        String category = Catalog.category(item);
        if (!category.isEmpty()) {
            String path = normalizeAssetPath(URL_PREFIX + "genres/" + category + ".svg");
            if (path != null) return path;
        }
        return DEFAULT_ICON;
    }

    /** Returns a compact 1–2 code-point uppercase monogram for last-resort tile fallback. */
    static String monogram(JSONObject item) {
        if (item == null) return "?";
        String source = item.optString("title", "").trim();
        if (source.isEmpty()) source = item.optString("id", "").trim();
        if (source.isEmpty()) return "?";
        StringBuilder out = new StringBuilder(4);
        int count = 0;
        String[] parts = source.split("[\\s\\-_]+");
        for (String part : parts) {
            if (part.isEmpty()) continue;
            int cp = part.codePointAt(0);
            if (Character.isLetterOrDigit(cp)) {
                out.appendCodePoint(Character.toUpperCase(cp));
                count++;
                if (count == 2) break;
            }
        }
        if (count == 0) {
            int end = source.offsetByCodePoints(0, 1);
            int cp = source.substring(0, end).codePointAt(0);
            out.appendCodePoint(Character.toUpperCase(cp));
        }
        return out.toString();
    }

    /** Deterministic muted accent tint for monogram fallback badges. */
    static int badgeColor(JSONObject item) {
        if (item == null) return GENRE_TINTS[0];
        String key = Catalog.primaryGenre(item);
        if (key.isEmpty()) key = Catalog.category(item);
        if (key.isEmpty()) key = item.optString("id", "id");
        int hash = 0;
        for (int i = 0; i < key.length(); i++) {
            hash = 31 * hash + key.charAt(i);
        }
        return GENRE_TINTS[(hash & 0x7fffffff) % GENRE_TINTS.length];
    }

    /** Clears the in-memory decoded icon cache (e.g., on low memory trim). */
    static void clearCache() {
        RuntimeHolder.CACHE.evictAll();
    }

    /** Binds an icon for {@code item} asynchronously into {@code target}, guarding against recycling. */
    static void bind(Context context, ImageView target, JSONObject item, int sizePx) {
        if (context == null || target == null || sizePx <= 0) return;
        String appPath = appIconPath(item);
        String genrePath = genreIconPath(item);
        String categoryPath = item == null ? DEFAULT_ICON
                : normalizeAssetPath(URL_PREFIX + "genres/" + Catalog.category(item) + ".svg");
        String label = monogram(item);
        int tint = badgeColor(item);
        String key = (appPath != null ? appPath : genrePath) + "@" + sizePx + "#" + label;
        target.setTag(key);

        Bitmap cached = RuntimeHolder.CACHE.get(key);
        if (cached != null && !cached.isRecycled()) {
            target.setImageBitmap(cached);
            return;
        }
        // Render lightweight monogram immediately while SVG decodes off the UI thread.
        target.setImageBitmap(monogramBitmap(label, tint, sizePx));

        final AssetManager assets = context.getApplicationContext().getAssets();
        final WeakReference<ImageView> targetRef = new WeakReference<>(target);
        RuntimeHolder.LOADER.execute(() -> {
            Bitmap rendered = renderFirstAvailable(assets, sizePx, appPath, genrePath, categoryPath, DEFAULT_ICON);
            if (rendered == null) {
                rendered = monogramBitmap(label, tint, sizePx);
            }
            RuntimeHolder.CACHE.put(key, rendered);
            final Bitmap result = rendered;
            RuntimeHolder.MAIN.post(() -> {
                ImageView view = targetRef.get();
                if (view != null && key.equals(view.getTag())) {
                    view.setImageBitmap(result);
                }
            });
        });
    }

    /** Binds a specific bundled SVG path asynchronously (used by the Super Arcade hero card). */
    static void bindPath(Context context, ImageView target, String assetPath, String fallbackLabel, int tint, int sizePx) {
        if (context == null || target == null || sizePx <= 0) return;
        String normalized = assetPath == null ? null
                : normalizeAssetPath(assetPath.startsWith("/") ? assetPath : "/" + assetPath);
        String key = (normalized != null ? normalized : DEFAULT_ICON) + "@" + sizePx + "#" + fallbackLabel;
        target.setTag(key);
        Bitmap cached = RuntimeHolder.CACHE.get(key);
        if (cached != null && !cached.isRecycled()) {
            target.setImageBitmap(cached);
            return;
        }
        target.setImageBitmap(monogramBitmap(fallbackLabel, tint, sizePx));
        final AssetManager assets = context.getApplicationContext().getAssets();
        final WeakReference<ImageView> targetRef = new WeakReference<>(target);
        RuntimeHolder.LOADER.execute(() -> {
            Bitmap rendered = renderFirstAvailable(assets, sizePx, normalized, DEFAULT_ICON);
            if (rendered == null) rendered = monogramBitmap(fallbackLabel, tint, sizePx);
            RuntimeHolder.CACHE.put(key, rendered);
            final Bitmap result = rendered;
            RuntimeHolder.MAIN.post(() -> {
                ImageView view = targetRef.get();
                if (view != null && key.equals(view.getTag())) {
                    view.setImageBitmap(result);
                }
            });
        });
    }

    private static Bitmap renderFirstAvailable(AssetManager assets, int sizePx, String... paths) {
        for (String path : paths) {
            if (path == null) continue;
            Bitmap bitmap = renderSvgAsset(assets, path, sizePx);
            if (bitmap != null) return bitmap;
        }
        return null;
    }

    private static Bitmap renderSvgAsset(AssetManager assets, String assetPath, int sizePx) {
        try (InputStream stream = assets.open(assetPath)) {
            SVG svg = SVG.getFromInputStream(stream);
            if (svg == null) return null;
            svg.setDocumentWidth((float) sizePx);
            svg.setDocumentHeight((float) sizePx);
            Bitmap bitmap = Bitmap.createBitmap(sizePx, sizePx, Bitmap.Config.ARGB_8888);
            Canvas canvas = new Canvas(bitmap);
            svg.renderToCanvas(canvas);
            return bitmap;
        } catch (IOException missing) {
            return null;
        } catch (Exception invalidSvg) {
            return null;
        }
    }

    private static Bitmap monogramBitmap(String text, int tint, int sizePx) {
        Bitmap bitmap = Bitmap.createBitmap(sizePx, sizePx, Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(bitmap);
        float radius = sizePx * 0.22f;
        Paint bg = new Paint(Paint.ANTI_ALIAS_FLAG);
        bg.setColor(tint);
        canvas.drawRoundRect(new RectF(0, 0, sizePx, sizePx), radius, radius, bg);
        Paint fg = new Paint(Paint.ANTI_ALIAS_FLAG);
        fg.setColor(0xffffffff);
        fg.setTextAlign(Paint.Align.CENTER);
        fg.setTypeface(Typeface.DEFAULT_BOLD);
        int glyphs = text.codePointCount(0, text.length());
        fg.setTextSize(sizePx * (glyphs > 1 ? 0.38f : 0.46f));
        Paint.FontMetrics fm = fg.getFontMetrics();
        float y = (sizePx - fm.ascent - fm.descent) * 0.5f;
        canvas.drawText(text, sizePx * 0.5f, y, fg);
        return bitmap;
    }
}
