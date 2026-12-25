package today.developing.id.launchpad;

import android.content.Context;
import android.content.SharedPreferences;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.Objects;

/**
 * Shared audio, music, haptic, and caption preferences persisted in Android
 * SharedPreferences and mirrored to JS via {@code id.audio/v1} (`id.launchpad.audio.v1`).
 */
final class AudioPreferences {
    static final String STORE_NAME = "id_launchpad_audio";
    static final String KEY_JSON = "id.launchpad.audio.v1";
    static final int LIMIT = 512;
    static final int MIN_PERCENT = 0;
    static final int MAX_PERCENT = 100;

    static final AudioPreferences DEFAULT =
            new AudioPreferences(false, true, true, 72, 42, true, false, false);

    final boolean muted;
    final boolean sfx;
    final boolean music;
    final int sfxPercent;
    final int musicPercent;
    final boolean haptics;
    final boolean captions;
    final boolean reducedMotion;

    private AudioPreferences(
            boolean muted,
            boolean sfx,
            boolean music,
            int sfxPercent,
            int musicPercent,
            boolean haptics,
            boolean captions,
            boolean reducedMotion
    ) {
        this.muted = muted;
        this.sfx = sfx;
        this.music = music;
        this.sfxPercent = clampPercent(sfxPercent);
        this.musicPercent = clampPercent(musicPercent);
        this.haptics = haptics;
        this.captions = captions;
        this.reducedMotion = reducedMotion;
    }

    static AudioPreferences normalize(
            boolean muted,
            boolean sfx,
            boolean music,
            int sfxPercent,
            int musicPercent,
            boolean haptics,
            boolean captions,
            boolean reducedMotion
    ) {
        return new AudioPreferences(
                muted, sfx, music, sfxPercent, musicPercent, haptics, captions, reducedMotion);
    }

    private static int clampPercent(int value) {
        return Math.max(MIN_PERCENT, Math.min(MAX_PERCENT, value));
    }

    private static int clampPercent(long value) {
        return (int) Math.max(0L, Math.min(100L, value));
    }

    private static boolean parseBool(JSONObject obj, String key, boolean fallback) {
        if (!obj.has(key)) return fallback;
        Object raw = obj.opt(key);
        return raw instanceof Boolean b ? b : fallback;
    }

    private static int parseVolume(JSONObject obj, String pctKey, String floatKey, int fallback) {
        if (obj.has(pctKey)) {
            Object raw = obj.opt(pctKey);
            if (raw instanceof Number n && Double.isFinite(n.doubleValue())) {
                return clampPercent(Math.round(n.doubleValue()));
            }
        }
        if (obj.has(floatKey)) {
            Object raw = obj.opt(floatKey);
            if (raw instanceof Number n && Double.isFinite(n.doubleValue())) {
                return clampPercent(Math.round(n.doubleValue() * 100.0));
            }
        }
        return fallback;
    }

    static AudioPreferences decode(String raw) {
        if (raw == null) return null;
        String trimmed = raw.trim();
        if (trimmed.isEmpty() || trimmed.length() > LIMIT || "null".equals(trimmed)) return null;
        try {
            JSONObject obj = new JSONObject(trimmed);
            boolean sfx = parseBool(obj, "sfx", DEFAULT.sfx);
            boolean music = parseBool(obj, "music", DEFAULT.music);
            Object rawMuted = obj.has("muted") ? obj.opt("muted") : null;
            boolean muted = rawMuted instanceof Boolean b ? b : (!sfx && !music);
            int sfxPct = parseVolume(obj, "sfxPercent", "sfxVolume", DEFAULT.sfxPercent);
            int musicPct = parseVolume(obj, "musicPercent", "musicVolume", DEFAULT.musicPercent);
            boolean haptics = parseBool(obj, "haptics", DEFAULT.haptics);
            boolean captions = parseBool(obj, "captions", DEFAULT.captions);
            boolean reduced = parseBool(obj, "reducedMotion", DEFAULT.reducedMotion);
            return new AudioPreferences(muted, sfx, music, sfxPct, musicPct, haptics, captions, reduced);
        } catch (JSONException invalid) {
            return null;
        }
    }

    static AudioPreferences decodeOrDefault(String raw) {
        AudioPreferences parsed = decode(raw);
        return parsed != null ? parsed : DEFAULT;
    }

    String encode() {
        try {
            return new JSONObject()
                    .put("muted", muted)
                    .put("sfx", !muted && sfx)
                    .put("music", !muted && music)
                    .put("sfxPercent", sfxPercent)
                    .put("musicPercent", musicPercent)
                    .put("sfxVolume", sfxPercent / 100.0)
                    .put("musicVolume", musicPercent / 100.0)
                    .put("haptics", haptics)
                    .put("captions", captions)
                    .put("reducedMotion", reducedMotion)
                    .toString();
        } catch (JSONException impossible) {
            throw new IllegalStateException(impossible);
        }
    }

    JSONObject toWebPrefsJson() throws JSONException {
        return new JSONObject()
                .put("sfx", !muted && sfx)
                .put("music", !muted && music)
                .put("sfxVolume", sfxPercent / 100.0)
                .put("musicVolume", musicPercent / 100.0)
                .put("haptics", haptics)
                .put("captions", captions)
                .put("reducedMotion", reducedMotion);
    }

    float effectiveSfxGain() {
        if (muted || !sfx || sfxPercent <= 0) return 0f;
        return sfxPercent / 100f;
    }

    float effectiveMusicGain() {
        if (muted || !music || reducedMotion || musicPercent <= 0) return 0f;
        return musicPercent / 100f;
    }

    boolean isAudible() {
        return effectiveSfxGain() > 0f || effectiveMusicGain() > 0f;
    }

    boolean isSilent() {
        return !isAudible();
    }

    boolean isDefault() {
        return equals(DEFAULT);
    }

    boolean isMusicSuppressedByReducedMotion() {
        return !muted && music && musicPercent > 0 && reducedMotion;
    }

    AudioPreferences toggleMuted() {
        return withMuted(!muted);
    }

    AudioPreferences adjustSfxPercent(int delta) {
        long target = (long) sfxPercent + (long) delta;
        int clamped = (int) Math.max(0L, Math.min(100L, target));
        return withSfxPercent(clamped);
    }

    AudioPreferences adjustMusicPercent(int delta) {
        long target = (long) musicPercent + (long) delta;
        int clamped = (int) Math.max(0L, Math.min(100L, target));
        return withMusicPercent(clamped);
    }

    AudioPreferences withSfx(boolean enabled) {
        return new AudioPreferences(muted && !enabled, enabled, music,
                sfxPercent, musicPercent, haptics, captions, reducedMotion);
    }

    AudioPreferences withMusic(boolean enabled) {
        return new AudioPreferences(muted && !enabled, sfx, enabled,
                sfxPercent, musicPercent, haptics, captions, reducedMotion);
    }

    AudioPreferences withMuted(boolean value) {
        return new AudioPreferences(value, value ? sfx : true, value ? music : true,
                sfxPercent, musicPercent, haptics, captions, reducedMotion);
    }

    AudioPreferences toggleMuted() {
        return withMuted(!muted);
    }

    AudioPreferences withSfxPercent(int value) {
        int next = clampPercent(value);
        return new AudioPreferences(muted && next == 0, next > 0, music,
                next, musicPercent, haptics, captions, reducedMotion);
    }

    AudioPreferences withMusicPercent(int value) {
        int next = clampPercent(value);
        return new AudioPreferences(muted && next == 0, sfx, next > 0,
                sfxPercent, next, haptics, captions, reducedMotion);
    }

    AudioPreferences withVolumes(int nextSfxPercent, int nextMusicPercent) {
        int nextSfx = clampPercent(nextSfxPercent);
        int nextMusic = clampPercent(nextMusicPercent);
        boolean nextMuted = muted && nextSfx == 0 && nextMusic == 0;
        return new AudioPreferences(nextMuted, nextSfx > 0, nextMusic > 0,
                nextSfx, nextMusic, haptics, captions, reducedMotion);
    }

    AudioPreferences withHaptics(boolean value) {
        return new AudioPreferences(muted, sfx, music, sfxPercent, musicPercent, value, captions, reducedMotion);
    }

    AudioPreferences withCaptions(boolean value) {
        return new AudioPreferences(muted, sfx, music, sfxPercent, musicPercent, haptics, value, reducedMotion);
    }

    AudioPreferences withReducedMotion(boolean value) {
        return new AudioPreferences(muted, sfx, music, sfxPercent, musicPercent, haptics, captions, value);
    }

    AudioPreferences withSfxEnabled(boolean value) {
        boolean nextMuted = value ? false : (muted || !music);
        return new AudioPreferences(nextMuted, value, music, sfxPercent, musicPercent, haptics, captions, reducedMotion);
    }

    AudioPreferences withMusicEnabled(boolean value) {
        boolean nextMuted = value ? false : (muted || !sfx);
        return new AudioPreferences(nextMuted, sfx, value, sfxPercent, musicPercent, haptics, captions, reducedMotion);
    }

    boolean isAudible() {
        return effectiveSfxGain() > 0f || effectiveMusicGain() > 0f;
    }

    boolean isDefault() {
        return equals(DEFAULT);
    }

    @Override public boolean equals(Object other) {
        if (this == other) return true;
        if (!(other instanceof AudioPreferences)) return false;
        AudioPreferences that = (AudioPreferences) other;
        return muted == that.muted
                && sfx == that.sfx
                && music == that.music
                && sfxPercent == that.sfxPercent
                && musicPercent == that.musicPercent
                && haptics == that.haptics
                && captions == that.captions
                && reducedMotion == that.reducedMotion;
    }

    @Override public int hashCode() {
        return Objects.hash(muted, sfx, music, sfxPercent, musicPercent, haptics, captions, reducedMotion);
    }

    @Override public String toString() {
        return "AudioPreferences{muted=" + muted
                + ", sfx=" + sfx
                + ", music=" + music
                + ", sfxPercent=" + sfxPercent
                + ", musicPercent=" + musicPercent
                + ", haptics=" + haptics
                + ", captions=" + captions
                + ", reducedMotion=" + reducedMotion
                + "}";
    }

    static AudioPreferences load(Context context) {
        if (context == null) return DEFAULT;
        Context app = context.getApplicationContext();
        SharedPreferences sp = (app != null ? app : context)
                .getSharedPreferences(STORE_NAME, Context.MODE_PRIVATE);
        AudioPreferences parsed = decode(sp.getString(KEY_JSON, null));
        return parsed != null ? parsed : DEFAULT;
    }

    static void save(Context context, AudioPreferences prefs) {
        if (context == null || prefs == null) return;
        Context app = context.getApplicationContext();
        SharedPreferences sp = (app != null ? app : context)
                .getSharedPreferences(STORE_NAME, Context.MODE_PRIVATE);
        sp.edit().putString(KEY_JSON, prefs.encode()).apply();
    }

    @Override
    public boolean equals(Object other) {
        if (this == other) return true;
        if (!(other instanceof AudioPreferences that)) return false;
        return muted == that.muted
                && sfx == that.sfx
                && music == that.music
                && sfxPercent == that.sfxPercent
                && musicPercent == that.musicPercent
                && haptics == that.haptics
                && captions == that.captions
                && reducedMotion == that.reducedMotion;
    }

    @Override
    public int hashCode() {
        return Objects.hash(muted, sfx, music, sfxPercent, musicPercent, haptics, captions, reducedMotion);
    }
}
