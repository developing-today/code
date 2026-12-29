package today.developing.id.launchpad;

import org.junit.Test;
import org.w3c.dom.Document;
import org.w3c.dom.Element;
import org.w3c.dom.NodeList;

import javax.xml.parsers.DocumentBuilder;
import javax.xml.parsers.DocumentBuilderFactory;
import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertTrue;

/** Pure Java 8 offline JVM oracles for Launchpad predictive-back manifest and activity contracts (#25995). */
public class PredictiveBackContractTest {
    private static final String ANDROID_NS = "http://schemas.android.com/apk/res/android";
    private static final String LAUNCHPAD_SRC =
            "pkgs/id/android/launchpad/src/main/java/today/developing/id/launchpad";
    private static final String MANIFEST_REL =
            "pkgs/id/android/launchpad/src/main/AndroidManifest.xml";

    private static final String[] CALLBACK_ACTIVITIES = {
            "HostedActivity.java",
            "PlayerActivity.java",
            "GraphActivity.java"
    };

    private static final Pattern SUPPRESSED_ON_BACK_PRESSED = Pattern.compile(
            "@SuppressWarnings\\s*\\(\\s*\"deprecation\"\\s*\\)\\s*"
                    + "@Override\\s+public\\s+void\\s+onBackPressed\\s*\\(\\s*\\)");

    private static final Pattern ON_BACK_PRESSED_DECL = Pattern.compile(
            "void\\s+onBackPressed\\s*\\(");

    private static final Pattern SDK_33_GUARD = Pattern.compile(
            "Build\\.VERSION\\.SDK_INT\\s*>=\\s*(?:33|Build\\.VERSION_CODES\\.TIRAMISU)");

    private static File resolveLaunchpadFile(String repoRelativePath) {
        String userDir = System.getProperty("user.dir", ".");
        File dir = new File(userDir).getAbsoluteFile();
        while (dir != null) {
            File candidate = new File(dir, repoRelativePath);
            if (candidate.isFile()) {
                return candidate;
            }
            // Handle Gradle subproject dir fallback if nested differently.
            if (repoRelativePath.startsWith("pkgs/id/android/launchpad/")) {
                String subRel = repoRelativePath.substring("pkgs/id/android/launchpad/".length());
                File subCandidate = new File(dir, subRel);
                if (subCandidate.isFile()) {
                    return subCandidate;
                }
            }
            dir = dir.getParentFile();
        }
        throw new AssertionError(
                "Could not locate " + repoRelativePath + " walking up from user.dir=" + userDir);
    }

    private static String readUtf8(File file) throws IOException {
        return new String(Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8);
    }

    /** Strips Java line/block comments and string/char literal bodies so assertions check live code only. */
    private static String stripCommentsAndStrings(String source) {
        StringBuilder out = new StringBuilder(source.length());
        int n = source.length();
        int i = 0;
        while (i < n) {
            char c = source.charAt(i);
            char next = (i + 1 < n) ? source.charAt(i + 1) : '\0';
            if (c == '/' && next == '/') {
                i += 2;
                while (i < n && source.charAt(i) != '\n') {
                    i++;
                }
            } else if (c == '/' && next == '*') {
                i += 2;
                while (i + 1 < n && !(source.charAt(i) == '*' && source.charAt(i + 1) == '/')) {
                    i++;
                }
                i = (i + 1 < n) ? i + 2 : n;
                out.append(' ');
            } else if (c == '"') {
                out.append("\"\"");
                i++;
                while (i < n) {
                    char ch = source.charAt(i);
                    if (ch == '\\') {
                        i += 2;
                    } else if (ch == '"') {
                        i++;
                        break;
                    } else {
                        i++;
                    }
                }
            } else if (c == '\'') {
                out.append("''");
                i++;
                while (i < n) {
                    char ch = source.charAt(i);
                    if (ch == '\\') {
                        i += 2;
                    } else if (ch == '\'') {
                        i++;
                        break;
                    } else {
                        i++;
                    }
                }
            } else {
                out.append(c);
                i++;
            }
        }
        return out.toString();
    }

    /** Keeps string literals while stripping comments, so annotation literals like "deprecation" remain visible. */
    private static String stripCommentsOnly(String source) {
        StringBuilder out = new StringBuilder(source.length());
        int n = source.length();
        int i = 0;
        while (i < n) {
            char c = source.charAt(i);
            char next = (i + 1 < n) ? source.charAt(i + 1) : '\0';
            if (c == '/' && next == '/') {
                i += 2;
                while (i < n && source.charAt(i) != '\n') {
                    i++;
                }
            } else if (c == '/' && next == '*') {
                i += 2;
                while (i + 1 < n && !(source.charAt(i) == '*' && source.charAt(i + 1) == '/')) {
                    i++;
                }
                i = (i + 1 < n) ? i + 2 : n;
                out.append(' ');
            } else if (c == '"' || c == '\'') {
                char quote = c;
                out.append(quote);
                i++;
                while (i < n) {
                    char ch = source.charAt(i);
                    out.append(ch);
                    if (ch == '\\' && i + 1 < n) {
                        i++;
                        out.append(source.charAt(i));
                        i++;
                    } else if (ch == quote) {
                        i++;
                        break;
                    } else {
                        i++;
                    }
                }
            } else {
                out.append(c);
                i++;
            }
        }
        return out.toString();
    }

    private static int countOccurrences(String haystack, String needle) {
        int count = 0;
        int index = 0;
        while ((index = haystack.indexOf(needle, index)) >= 0) {
            count++;
            index += needle.length();
        }
        return count;
    }

    @Test public void oracle_manifestEnablesPredictiveBackAndPreservesSecurityFlags() throws Exception {
        File manifestFile = resolveLaunchpadFile(MANIFEST_REL);
        DocumentBuilderFactory factory = DocumentBuilderFactory.newInstance();
        factory.setNamespaceAware(true);
        factory.setFeature("http://apache.org/xml/features/disallow-doctype-decl", true);
        factory.setFeature("http://xml.org/sax/features/external-general-entities", false);
        factory.setFeature("http://xml.org/sax/features/external-parameter-entities", false);
        DocumentBuilder builder = factory.newDocumentBuilder();
        Document doc = builder.parse(manifestFile);

        NodeList applications = doc.getElementsByTagName("application");
        assertEquals("Expected exactly one <application> element", 1, applications.getLength());
        Element application = (Element) applications.item(0);
        assertNotNull(application);

        assertEquals("Manifest must opt in to predictive back",
                "true", application.getAttributeNS(ANDROID_NS, "enableOnBackInvokedCallback"));
        assertEquals("Manifest must preserve allowBackup=false",
                "false", application.getAttributeNS(ANDROID_NS, "allowBackup"));
        assertEquals("Manifest must preserve usesCleartextTraffic=false",
                "false", application.getAttributeNS(ANDROID_NS, "usesCleartextTraffic"));
    }

    @Test public void oracle_secondaryActivitiesPairBackCallbackLifecycleAndKeepApi26Fallback() throws IOException {
        for (String name : CALLBACK_ACTIVITIES) {
            File file = resolveLaunchpadFile(LAUNCHPAD_SRC + "/" + name);
            String raw = readUtf8(file);
            String code = stripCommentsAndStrings(raw);
            String codeWithLiterals = stripCommentsOnly(raw);

            assertEquals(name + " must register back callback exactly once",
                    1, countOccurrences(code, "ViewerControls.registerBackCallback("));
            assertEquals(name + " must unregister back callback exactly once",
                    1, countOccurrences(code, "ViewerControls.unregisterBackCallback("));

            int onDestroyIdx = code.indexOf("void onDestroy()");
            int unregisterIdx = code.indexOf("ViewerControls.unregisterBackCallback(");
            assertTrue(name + " must define onDestroy()", onDestroyIdx >= 0);
            assertTrue(name + " must unregister back callback inside onDestroy()",
                    unregisterIdx > onDestroyIdx);

            Matcher fallbackMatcher = SUPPRESSED_ON_BACK_PRESSED.matcher(codeWithLiterals);
            assertTrue(name + " must keep @SuppressWarnings(\"deprecation\") onBackPressed() API 26-32 fallback",
                    fallbackMatcher.find());
        }
    }

    @Test public void oracle_launchpadActivityLeavesBackToSystemPredictiveAnimation() throws IOException {
        File file = resolveLaunchpadFile(LAUNCHPAD_SRC + "/LaunchpadActivity.java");
        String code = stripCommentsAndStrings(readUtf8(file));

        assertFalse("LaunchpadActivity must not override onBackPressed()",
                ON_BACK_PRESSED_DECL.matcher(code).find());
        assertEquals("LaunchpadActivity must not register an OnBackInvokedCallback",
                0, countOccurrences(code, "registerBackCallback("));
    }

    @Test public void oracle_viewerControlsGuardsOnBackInvokedDispatcherWithApi33Check() throws IOException {
        File file = resolveLaunchpadFile(LAUNCHPAD_SRC + "/ViewerControls.java");
        String code = stripCommentsAndStrings(readUtf8(file));

        assertEquals("registerBackCallback must be defined once",
                1, countOccurrences(code, "static Object registerBackCallback("));
        assertEquals("unregisterBackCallback must be defined once",
                1, countOccurrences(code, "static void unregisterBackCallback("));

        int regStart = code.indexOf("static Object registerBackCallback(");
        int unregStart = code.indexOf("static void unregisterBackCallback(");
        int compatStart = code.indexOf("private static final class BackCompat");
        assertTrue("Expected register -> unregister -> BackCompat ordering",
                regStart >= 0 && unregStart > regStart && compatStart > unregStart);

        String registerBody = code.substring(regStart, unregStart);
        String unregisterBody = code.substring(unregStart, compatStart);
        String beforeCompat = code.substring(0, compatStart);

        assertTrue("registerBackCallback must guard with Build.VERSION.SDK_INT >= 33",
                SDK_33_GUARD.matcher(registerBody).find());
        assertTrue("unregisterBackCallback must guard with Build.VERSION.SDK_INT >= 33",
                SDK_33_GUARD.matcher(unregisterBody).find());
        assertFalse("getOnBackInvokedDispatcher() must not be referenced outside BackCompat",
                beforeCompat.contains("getOnBackInvokedDispatcher"));

        int compatDispatcherCalls = countOccurrences(
                code.substring(compatStart), "getOnBackInvokedDispatcher()");
        assertEquals("BackCompat must call getOnBackInvokedDispatcher() for register and unregister",
                2, compatDispatcherCalls);
    }
}
