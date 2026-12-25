package today.developing.id.launchpad;

import android.content.Context;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioFormat;
import android.media.AudioManager;
import android.media.AudioTrack;
import android.media.SoundPool;
import android.os.Build;
import android.os.VibrationEffect;
import android.os.Vibrator;
import android.os.VibratorManager;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.Collections;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Native Android low-latency procedural audio engine for Launchpad and web apps:
 * synthesized WAV cues via {@link SoundPool}, streaming procedural ambient/music via
 * {@link AudioTrack}, {@link AudioFocusRequest} lifecycle ducking, and tactile haptics.
 */
final class LaunchpadAudio {
    private static final int SAMPLE_RATE = 22_050;

    private record CueSpec(double freqA, double freqB, int durationMs, int wave) {}

    private static final int WAVE_SINE = 0;
    private static final int WAVE_TRI = 1;
    private static final int WAVE_SQUARE = 2;

    private static final double[] SCALE_HARBOR = {261.63, 329.63, 392.00, 493.88};
    private static final double[] SCALE_ARCADE = {293.66, 369.99, 440.00, 587.33};
    private static final double[] SCALE_CAVERN = {196.00, 233.08, 293.66, 392.00};
    private static final double[] SCALE_PARLOR = {246.94, 311.13, 392.00, 493.88};

    private static final Map<String, CueSpec> CUES;
    static {
        Map<String, CueSpec> m = new HashMap<>();
        m.put("click", new CueSpec(620, 440, 38, WAVE_TRI));
        m.put("tap", new CueSpec(540, 380, 32, WAVE_SINE));
        m.put("move", new CueSpec(460, 520, 55, WAVE_TRI));
        m.put("place", new CueSpec(392, 587, 70, WAVE_TRI));
        m.put("score", new CueSpec(587.33, 880, 140, WAVE_TRI));
        m.put("combo", new CueSpec(659.25, 987.77, 160, WAVE_TRI));
        m.put("coin", new CueSpec(987.77, 1318.51, 150, WAVE_SQUARE));
        m.put("jump", new CueSpec(330, 660, 130, WAVE_TRI));
        m.put("hit", new CueSpec(220, 110, 95, WAVE_SQUARE));
        m.put("hurt", new CueSpec(240, 96, 170, WAVE_SQUARE));
        m.put("win", new CueSpec(523.25, 1046.5, 280, WAVE_TRI));
        m.put("lose", new CueSpec(293.66, 146.83, 280, WAVE_SINE));
        m.put("open", new CueSpec(440, 659.25, 110, WAVE_SINE));
        m.put("close", new CueSpec(523.25, 349.23, 95, WAVE_SINE));
        m.put("save", new CueSpec(523.25, 783.99, 150, WAVE_SINE));
        m.put("send", new CueSpec(493.88, 739.99, 95, WAVE_SINE));
        m.put("receive", new CueSpec(659.25, 880.0, 105, WAVE_SINE));
        m.put("alert", new CueSpec(784, 587, 160, WAVE_TRI));
        m.put("alarm", new CueSpec(880, 660, 220, WAVE_SQUARE));
        m.put("tick", new CueSpec(880, 880, 24, WAVE_TRI));
        m.put("accent", new CueSpec(1174.66, 1174.66, 36, WAVE_TRI));
        m.put("undo", new CueSpec(440, 329.63, 75, WAVE_SINE));
        m.put("flip", new CueSpec(480, 640, 50, WAVE_TRI));
        m.put("shoot", new CueSpec(760, 260, 95, WAVE_SQUARE));
        m.put("clear", new CueSpec(523.25, 1046.5, 210, WAVE_TRI));
        CUES = Collections.unmodifiableMap(m);
    }

    private final Context appContext;
    private final AudioManager audioManager;
    private final ExecutorService loader = Executors.newSingleThreadExecutor();
    private final Map<String, Integer> cueIds = new ConcurrentHashMap<>();
    private final Map<Integer, Boolean> loadedReady = new ConcurrentHashMap<>();
    private final AudioFocusRequest focusRequest;
    private final AudioManager.OnAudioFocusChangeListener focusListener;

    private SoundPool pool;
    private AudioPreferences prefs;
    private volatile boolean released = false;
    private volatile boolean focusHeld = false;
    private volatile float focusDuck = 1.0f;
    private volatile long lastToneMs = 0L;

    private Thread musicThread;
    private volatile boolean musicRunning = false;
    private volatile boolean paused = false;
    private volatile String musicTheme = "harbor";
    private volatile double musicIntensity = 0.55;

    LaunchpadAudio(Context context) {
        this.appContext = context.getApplicationContext();
        this.prefs = AudioPreferences.load(appContext);
        this.audioManager = appContext.getSystemService(AudioManager.class);
        this.focusListener = change -> {
            if (change == AudioManager.AUDIOFOCUS_LOSS
                    || change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT) {
                focusHeld = false;
                focusDuck = 0f;
            } else if (change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK) {
                focusDuck = 0.3f;
            } else if (change == AudioManager.AUDIOFOCUS_GAIN) {
                focusHeld = true;
                focusDuck = 1.0f;
            }
        };
        AudioAttributes musicAttrs = new AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_GAME)
                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                .build();
        this.focusRequest = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(musicAttrs)
                .setAcceptsDelayedFocusGain(true)
                .setOnAudioFocusChangeListener(focusListener)
                .build();

        AudioAttributes sfxAttrs = new AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_GAME)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                .build();
        this.pool = new SoundPool.Builder()
                .setMaxStreams(8)
                .setAudioAttributes(sfxAttrs)
                .build();
        this.pool.setOnLoadCompleteListener((sp, sampleId, status) -> {
            if (status == 0) loadedReady.put(sampleId, Boolean.TRUE);
        });
        preloadCues();
    }

    private void preloadCues() {
        loader.execute(() -> {
            File dir = new File(appContext.getCacheDir(), "sfx");
            if (!dir.exists() && !dir.mkdirs()) return;
            for (Map.Entry<String, CueSpec> entry : CUES.entrySet()) {
                if (released) return;
                String name = entry.getKey();
                File wav = new File(dir, name + ".wav");
                try {
                    if (!wav.exists() || wav.length() < 44) {
                        byte[] data = encodeWav(synthesize(entry.getValue()));
                        try (FileOutputStream out = new FileOutputStream(wav)) {
                            out.write(data);
                        }
                    }
                    SoundPool sp = this.pool;
                    if (sp != null && !released) {
                        int id = sp.load(wav.getAbsolutePath(), 1);
                        cueIds.put(name, id);
                    }
                } catch (IOException | RuntimeException ignored) {
                    // Best-effort preload; JS fallback remains functional.
                }
            }
        });
    }

    AudioPreferences preferences() {
        return prefs;
    }

    void updatePreferences(AudioPreferences next) {
        if (next == null) return;
        this.prefs = next;
        AudioPreferences.save(appContext, next);
        if (next.effectiveMusicGain() <= 0f) {
            stopMusic();
        }
    }

    void refreshPreferences() {
        this.prefs = AudioPreferences.load(appContext);
    }

    void playCue(String name, double gain) {
        if (released || paused) return;
        float baseGain = prefs.effectiveSfxGain();
        if (baseGain <= 0f) return;
        String key = normalizeCueName(name);
        Integer sampleId = cueIds.get(key);
        if (sampleId == null) sampleId = cueIds.get("click");
        SoundPool sp = this.pool;
        if (sampleId == null || sp == null || !Boolean.TRUE.equals(loadedReady.get(sampleId))) return;
        float vol = computePlaybackVolume(baseGain, gain);
        sp.play(sampleId, vol, vol, 1, 0, 1.0f);
    }

    void playTone(double freq, double durationSec, String wave, double gain) {
        if (released || paused) return;
        float baseGain = prefs.effectiveSfxGain();
        if (baseGain <= 0f) return;
        long now = android.os.SystemClock.uptimeMillis();
        if (now - lastToneMs < 24) return;
        lastToneMs = now;
        final double clampedFreq = clampToneFrequency(freq);
        final int ms = clampToneDurationMs(durationSec);
        final int w = parseWaveType(wave);
        final float vol = computePlaybackVolume(baseGain, gain);
        loader.execute(() -> {
            if (released || paused) return;
            short[] pcm = synthesize(new CueSpec(clampedFreq, clampedFreq, ms, w));
            AudioTrack track = null;
            try {
                int byteLen = pcm.length * 2;
                track = new AudioTrack.Builder()
                        .setAudioAttributes(new AudioAttributes.Builder()
                                .setUsage(AudioAttributes.USAGE_GAME)
                                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                                .build())
                        .setAudioFormat(new AudioFormat.Builder()
                                .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                                .setSampleRate(SAMPLE_RATE)
                                .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
                                .build())
                        .setTransferMode(AudioTrack.MODE_STATIC)
                        .setBufferSizeInBytes(Math.max(byteLen, 1024))
                        .build();
                track.write(pcm, 0, pcm.length);
                track.setVolume(vol);
                track.play();
                Thread.sleep(ms + 25L);
            } catch (InterruptedException | RuntimeException ignored) {
                Thread.currentThread().interrupt();
            } finally {
                if (track != null) {
                    try { track.release(); } catch (RuntimeException ignored) {}
                }
            }
        });
    }

    synchronized void startMusic(String theme, double intensity) {
        if (released) return;
        this.musicTheme = normalizeMusicTheme(theme);
        this.musicIntensity = clampMusicIntensity(intensity);
        if (prefs.effectiveMusicGain() <= 0f) {
            stopMusic();
            return;
        }
        if (musicRunning && musicThread != null && musicThread.isAlive()) return;
        if (audioManager != null) {
            int res = audioManager.requestAudioFocus(focusRequest);
            focusHeld = (res == AudioManager.AUDIOFOCUS_REQUEST_GRANTED);
            if (!focusHeld && res == AudioManager.AUDIOFOCUS_REQUEST_FAILED) return;
        }
        musicRunning = true;
        Thread t = new Thread(this::runMusicLoop, "launchpad-music");
        t.setDaemon(true);
        musicThread = t;
        t.start();
    }

    synchronized void stopMusic() {
        musicRunning = false;
        Thread t = musicThread;
        musicThread = null;
        if (t != null) t.interrupt();
        if (audioManager != null && focusHeld) {
            audioManager.abandonAudioFocusRequest(focusRequest);
            focusHeld = false;
        }
    }

    private void runMusicLoop() {
        int minBuf = AudioTrack.getMinBufferSize(
                SAMPLE_RATE, AudioFormat.CHANNEL_OUT_MONO, AudioFormat.ENCODING_PCM_16BIT);
        int bufBytes = Math.max(minBuf, 4096);
        AudioTrack track = null;
        try {
            track = new AudioTrack.Builder()
                    .setAudioAttributes(new AudioAttributes.Builder()
                            .setUsage(AudioAttributes.USAGE_GAME)
                            .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                            .build())
                    .setAudioFormat(new AudioFormat.Builder()
                            .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                            .setSampleRate(SAMPLE_RATE)
                            .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
                            .build())
                    .setTransferMode(AudioTrack.MODE_STREAM)
                    .setBufferSizeInBytes(bufBytes)
                    .build();
            track.play();
            short[] frame = new short[1024];
            double[] phases = {0.0, 0.0, 0.0};
            long sampleIndex = 0L;

            while (musicRunning && !released && !Thread.currentThread().isInterrupted()) {
                if (paused || prefs.effectiveMusicGain() <= 0f) {
                    Thread.sleep(60);
                    continue;
                }
                float gain = prefs.effectiveMusicGain() * focusDuck * 0.25f;
                synthesizeMusicFrame(frame, sampleIndex, musicTheme, musicIntensity, gain, phases);
                sampleIndex += frame.length;
                track.write(frame, 0, frame.length);
            }
        } catch (InterruptedException | RuntimeException ignored) {
            Thread.currentThread().interrupt();
        } finally {
            if (track != null) {
                try { track.stop(); } catch (RuntimeException ignored) {}
                try { track.release(); } catch (RuntimeException ignored) {}
            }
        }
    }

    @SuppressWarnings("deprecation")
    void haptic(String style) {
        if (released || paused || !prefs.haptics || prefs.reducedMotion) return;
        Vibrator vibrator = null;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            VibratorManager vm = appContext.getSystemService(VibratorManager.class);
            if (vm != null) vibrator = vm.getDefaultVibrator();
        } else {
            vibrator = appContext.getSystemService(Vibrator.class);
        }
        if (vibrator == null || !vibrator.hasVibrator()) return;
        int ms = 14;
        int amp = 80;
        if ("heavy".equals(style) || "hurt".equals(style)) {
            ms = 34;
            amp = 190;
        } else if ("medium".equals(style) || "win".equals(style) || "score".equals(style)) {
            ms = 22;
            amp = 135;
        }
        try {
            vibrator.vibrate(VibrationEffect.createOneShot(ms, amp));
        } catch (RuntimeException ignored) {}
    }

    void pause() {
        paused = true;
    }

    void resume() {
        paused = false;
        refreshPreferences();
    }

    void release() {
        released = true;
        stopMusic();
        SoundPool sp = this.pool;
        this.pool = null;
        if (sp != null) {
            try { sp.release(); } catch (RuntimeException ignored) {}
        }
        loader.shutdownNow();
    }

    static java.util.Set<String> cueNames() {
        return CUES.keySet();
    }

    static String normalizeCueName(String name) {
        if (name == null) return "click";
        String key = name.trim().toLowerCase(Locale.ROOT);
        return CUES.containsKey(key) ? key : "click";
    }

    static double clampToneFrequency(double freq) {
        if (!Double.isFinite(freq)) return 440.0;
        return Math.max(55.0, Math.min(3520.0, freq));
    }

    static int clampToneDurationMs(double durationSec) {
        if (!Double.isFinite(durationSec)) return 120;
        return (int) Math.max(18, Math.min(450, Math.round(durationSec * 1000.0)));
    }

    static int parseWaveType(String wave) {
        if (wave == null) return WAVE_TRI;
        String normalized = wave.trim().toLowerCase(Locale.ROOT);
        if ("square".equals(normalized)) return WAVE_SQUARE;
        if ("sine".equals(normalized)) return WAVE_SINE;
        return WAVE_TRI;
    }

    static float computePlaybackVolume(float baseGain, double gain) {
        if (!Float.isFinite(baseGain) || baseGain <= 0f) return 0f;
        double safeGain = Double.isFinite(gain) ? Math.max(0.1, Math.min(1.0, gain)) : 1.0;
        return Math.max(0.05f, Math.min(1f, baseGain * (float) safeGain));
    }

    static String normalizeMusicTheme(String theme) {
        if (theme == null) return "harbor";
        return switch (theme.trim().toLowerCase(Locale.ROOT)) {
            case "arcade" -> "arcade";
            case "cavern" -> "cavern";
            case "parlor" -> "parlor";
            default -> "harbor";
        };
    }

    static double clampMusicIntensity(double intensity) {
        return Double.isFinite(intensity) ? Math.max(0.1, Math.min(1.0, intensity)) : 0.55;
    }

    static int wavByteLength(int sampleCount) {
        return 44 + Math.max(0, sampleCount) * 2;
    }

    static short[] synthesizeCue(String name) {
        return synthesize(CUES.get(normalizeCueName(name)));
    }

    static short[] synthesizeSpec(double freqA, double freqB, int durationMs, int wave) {
        return synthesize(new CueSpec(freqA, freqB, durationMs, wave));
    }

    static void synthesizeMusicFrame(
            short[] frame,
            long startSampleIndex,
            String theme,
            double intensity,
            float gain,
            double[] phases
    ) {
        if (frame == null || frame.length == 0) return;
        if (!Float.isFinite(gain) || gain <= 0f) {
            java.util.Arrays.fill(frame, (short) 0);
            return;
        }
        double[] scale = switch (normalizeMusicTheme(theme)) {
            case "arcade" -> SCALE_ARCADE;
            case "cavern" -> SCALE_CAVERN;
            case "parlor" -> SCALE_PARLOR;
            default -> SCALE_HARBOR;
        };
        double clampedIntensity = clampMusicIntensity(intensity);
        double phaseA = (phases != null && phases.length > 0) ? phases[0] : 0.0;
        double phaseB = (phases != null && phases.length > 1) ? phases[1] : 0.0;
        double phaseC = (phases != null && phases.length > 2) ? phases[2] : 0.0;
        long sampleIndex = Math.max(0L, startSampleIndex);
        for (int i = 0; i < frame.length; i++, sampleIndex++) {
            int step = (int) ((sampleIndex / (SAMPLE_RATE / 2)) % scale.length);
            double root = scale[step] * 0.5;
            double arp = scale[(step + (int) ((sampleIndex / (SAMPLE_RATE / 4)) % 2)) % scale.length];
            double fifthPad = root * 1.5;
            phaseA += (2.0 * Math.PI * root) / SAMPLE_RATE;
            phaseB += (2.0 * Math.PI * arp) / SAMPLE_RATE;
            phaseC += (2.0 * Math.PI * fifthPad) / SAMPLE_RATE;
            double env = 0.65 + 0.35 * Math.sin(sampleIndex * (2.0 * Math.PI / (SAMPLE_RATE * 2.0)));
            double sample = (
                    Math.sin(phaseA) * 0.50
                    + Math.sin(phaseB) * 0.32 * clampedIntensity
                    + Math.sin(phaseC) * 0.18
            ) * env * gain;
            frame[i] = (short) Math.max(-32_000, Math.min(32_000, sample * 28_000.0));
        }
        if (phases != null) {
            if (phases.length > 0) phases[0] = phaseA % (2.0 * Math.PI);
            if (phases.length > 1) phases[1] = phaseB % (2.0 * Math.PI);
            if (phases.length > 2) phases[2] = phaseC % (2.0 * Math.PI);
        }
    }

    private static short[] synthesize(CueSpec spec) {
        int count = Math.max(128, (SAMPLE_RATE * spec.durationMs) / 1000);
        short[] samples = new short[count];
        double phase = 0.0;
        for (int i = 0; i < count; i++) {
            double t = (double) i / (double) count;
            double freq = spec.freqA + (spec.freqB - spec.freqA) * t;
            phase += freq / SAMPLE_RATE;
            double frac = phase - Math.floor(phase);
            double wave = switch (spec.wave) {
                case WAVE_SQUARE -> frac < 0.5 ? 0.55 : -0.55;
                case WAVE_TRI -> 1.0 - 4.0 * Math.abs(frac - 0.5);
                default -> Math.sin(frac * 2.0 * Math.PI);
            };
            double attack = Math.min(1.0, i / 96.0);
            double release = Math.pow(1.0 - t, 1.35);
            double v = wave * attack * release * 0.65;
            samples[i] = (short) Math.max(-32_000, Math.min(32_000, v * 32_767.0));
        }
        return samples;
    }

    static byte[] encodeWav(short[] pcm) {
        short[] samples = pcm == null ? new short[0] : pcm;
        int dataBytes = samples.length * 2;
        byte[] wav = new byte[44 + dataBytes];
        writeAscii(wav, 0, "RIFF");
        writeIntLE(wav, 4, 36 + dataBytes);
        writeAscii(wav, 8, "WAVE");
        writeAscii(wav, 12, "fmt ");
        writeIntLE(wav, 16, 16);
        writeShortLE(wav, 20, (short) 1);
        writeShortLE(wav, 22, (short) 1);
        writeIntLE(wav, 24, SAMPLE_RATE);
        writeIntLE(wav, 28, SAMPLE_RATE * 2);
        writeShortLE(wav, 32, (short) 2);
        writeShortLE(wav, 34, (short) 16);
        writeAscii(wav, 36, "data");
        writeIntLE(wav, 40, dataBytes);
        for (int i = 0; i < samples.length; i++) {
            writeShortLE(wav, 44 + i * 2, samples[i]);
        }
        return wav;
    }

    private static void writeAscii(byte[] dst, int offset, String s) {
        byte[] b = s.getBytes(StandardCharsets.US_ASCII);
        System.arraycopy(b, 0, dst, offset, b.length);
    }

    private static void writeIntLE(byte[] dst, int offset, int v) {
        dst[offset] = (byte) (v & 0xff);
        dst[offset + 1] = (byte) ((v >>> 8) & 0xff);
        dst[offset + 2] = (byte) ((v >>> 16) & 0xff);
        dst[offset + 3] = (byte) ((v >>> 24) & 0xff);
    }

    private static void writeShortLE(byte[] dst, int offset, short v) {
        dst[offset] = (byte) (v & 0xff);
        dst[offset + 1] = (byte) ((v >>> 8) & 0xff);
    }
}
