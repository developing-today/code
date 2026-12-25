package today.developing.id.launchpad;

import android.content.Context;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.net.Uri;
import android.os.Build;

import androidx.core.content.FileProvider;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.function.IntConsumer;

/** Only accepted, single-signer release APKs ever enter the FileProvider directory. */
@SuppressWarnings("deprecation")
final class UpdateArchive {
    static final String CACHE_DIR_NAME = "launchpad-updates";
    private static final java.util.regex.Pattern SHA256_HEX = java.util.regex.Pattern.compile("[0-9a-f]{64}");
    private final Context context;
    private final PackageManager packages;
    private final File directory;
    private final String signer;
    final long installed;
    final String version;

    UpdateArchive(Context context) throws PackageManager.NameNotFoundException {
        this.context = context.getApplicationContext();
        packages = context.getPackageManager();
        PackageInfo current = packages.getPackageInfo(context.getPackageName(), flags());
        signer = certificate(current);
        installed = code(current);
        version = current.versionName;
        directory = new File(context.getCacheDir(), CACHE_DIR_NAME);
    }

    private static int flags() {
        return Build.VERSION.SDK_INT >= 28 ? PackageManager.GET_SIGNING_CERTIFICATES
                : PackageManager.GET_SIGNATURES;
    }

    private static String certificate(PackageInfo info) {
        Signature[] signatures;
        if (Build.VERSION.SDK_INT >= 28) {
            if (info.signingInfo == null) return null;
            signatures = info.signingInfo.getApkContentsSigners();
        } else signatures = info.signatures;
        if (signatures == null || signatures.length != 1) return null;
        return UpdateRelease.hex(UpdateRelease.sha256().digest(signatures[0].toByteArray()));
    }

    private static long code(PackageInfo info) {
        return Build.VERSION.SDK_INT >= 28 ? info.getLongVersionCode() : info.versionCode;
    }

    static boolean isValidSha256Hex(String hash) {
        if (hash == null || hash.length() != 64) return false;
        for (int i = 0; i < 64; i++) {
            char c = hash.charAt(i);
            boolean digit = c >= '0' && c <= '9';
            boolean lowerHex = c >= 'a' && c <= 'f';
            if (!digit && !lowerHex) return false;
        }
        return true;
    }

    static File apkFile(File directory, String hash) throws IOException {
        if (directory == null || !isValidSha256Hex(hash)) throw new IOException("Invalid release hash");
        return new File(directory, hash + ".apk");
    }

    static boolean isCachedFile(File file, long expectedSize) {
        return file != null && expectedSize > 0 && file.isFile() && file.length() == expectedSize;
    }

    static void moveIntoPlace(File temp, File target) throws IOException {
        try {
            Files.move(temp.toPath(), target.toPath(),
                    StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
        } catch (AtomicMoveNotSupportedException fallback) {
            Files.move(temp.toPath(), target.toPath(), StandardCopyOption.REPLACE_EXISTING);
        }
    }

    private File apk(UpdateRelease release) throws IOException {
        if (release == null) throw new IOException("Missing release");
        return apkFile(directory, release.hash);
    }

    static boolean isCachedFile(File file, long expectedSize) {
        return file != null && expectedSize > 0 && file.isFile() && file.length() == expectedSize;
    }

    static void moveIntoPlace(Path source, Path target) throws IOException {
        try {
            Files.move(source, target, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
        } catch (AtomicMoveNotSupportedException fallback) {
            Files.move(source, target, StandardCopyOption.REPLACE_EXISTING);
        }
    }

    boolean cached(UpdateRelease release) {
        if (release == null || !isValidSha256Hex(release.hash)) return false;
        return isCachedFile(new File(directory, release.hash + ".apk"), release.size);
    }

    void prune() {
        pruneDirectory(directory);
        return release != null && isCachedFile(apk(release), release.size);
    }

    void prune() {
        File[] files = directory.listFiles();
        if (files != null) {
            for (File file : files) {
                if (file.isFile() && file.getName().endsWith(".apk")) file.delete();
            }
        }
    }

    private void check(UpdateRelease release, File file) throws IOException {
        PackageInfo apk = packages.getPackageArchiveInfo(file.getAbsolutePath(), flags());
        if (!UpdateRelease.PACKAGE.equals(context.getPackageName()) || apk == null || apk.applicationInfo == null
                || !release.accepts(installed, signer, apk.packageName, code(apk), apk.versionName,
                        (apk.applicationInfo.flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0, certificate(apk)))
            throw new IOException("Untrusted APK");
    }

    void download(UpdateRelease release, IntConsumer progress) throws IOException {
        if (release == null) throw new IOException("Missing release");
        File temp = File.createTempFile("launchpad-", ".apk", context.getCacheDir());
        try {
            try (FileOutputStream out = new FileOutputStream(temp)) {
                release.download(out, progress);
            }
            check(release, temp);
            if (!directory.isDirectory() && !directory.mkdirs()) throw new IOException("No update cache");
            prune();
            moveIntoPlace(temp, apk(release));
            if (!directory.isDirectory() && !directory.mkdirs() && !directory.isDirectory()) {
                throw new IOException("No update cache");
            }
            prune();
            moveIntoPlace(temp.toPath(), apk(release).toPath());
        } finally {
            temp.delete();
        }
    }

    Intent installer(UpdateRelease release) throws IOException {
        if (release == null) throw new IOException("Missing release");
        File file = apk(release);
        try {
            try (FileInputStream in = new FileInputStream(file)) { release.verify(in, null, null); }
            check(release, file);
        } catch (IOException | RuntimeException untrusted) {
            file.delete();
            throw untrusted;
        }
        Uri uri = FileProvider.getUriForFile(context, providerAuthority(), file);
        return new Intent(Intent.ACTION_INSTALL_PACKAGE, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
    }
}
