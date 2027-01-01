package today.developing.id.launchpad;

import org.junit.Test;
import org.w3c.dom.Document;
import org.w3c.dom.Element;
import org.w3c.dom.NodeList;

import javax.xml.parsers.DocumentBuilderFactory;
import java.io.File;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

import static org.junit.Assert.*;

public class LauncherIconTest {
    private static final String ANDROID_NS = "http://schemas.android.com/apk/res/android";
    private static final String MANIFEST_REL =
            "pkgs/id/android/launchpad/src/main/AndroidManifest.xml";
    private static final String PACKAGE = "today.developing.id.launchpad";

    @Test public void everyColorwayMapsToExactlyOneLauncherComponentAndIcon() {
        // Oracle (mapping): each of the eight colorways maps to exactly
        // one launcher component class and one adaptive-icon resource,
        // and no two colorways share either.
        List<String> expected = List.of(
                PACKAGE + ".LaunchpadIconGreen",
                PACKAGE + ".LaunchpadIconCyan",
                PACKAGE + ".LaunchpadIconOrange",
                PACKAGE + ".LaunchpadIconPurple",
                PACKAGE + ".LaunchpadIconRed",
                PACKAGE + ".LaunchpadIconYellow",
                PACKAGE + ".LaunchpadIconPink",
                PACKAGE + ".LaunchpadIconWhite");
        assertEquals(expected, LauncherIcon.allComponents());
        Set<String> components = new HashSet<>();
        Set<Integer> icons = new HashSet<>();
        for (String key : MarkColor.ALL) {
            MarkColor mark = MarkColor.of(key);
            assertNotNull(mark);
            String component = LauncherIcon.componentClassName(mark);
            assertNotNull(component);
            assertTrue(components.add(component));
            assertTrue(icons.add(mark.iconResource()));
        }
        assertEquals(8, components.size());
        assertEquals(8, icons.size());
        assertNull(LauncherIcon.componentClassName("chartreuse"));
        assertNull(LauncherIcon.componentClassName((MarkColor) null));
    }

    @Test public void applyPlanLeavesExactlyTheSelectedComponentEnabled() {
        // Oracle (apply): for each of the eight choices, the plan the
        // apply step executes enables exactly the selected colorway's
        // component and disables the other seven — exactly one launcher
        // entry enabled at all times.
        for (String key : MarkColor.ALL) {
            MarkColor chosen = MarkColor.of(key);
            assertNotNull(chosen);
            Map<String, Boolean> plan = LauncherIcon.desiredStates(chosen);
            assertEquals(8, plan.size());
            assertEquals(LauncherIcon.allComponents(), List.copyOf(plan.keySet()));
            long enabled = plan.values().stream().filter(Boolean::booleanValue).count();
            assertEquals("exactly one enabled for " + key, 1, enabled);
            assertEquals(Boolean.TRUE, plan.get(LauncherIcon.componentClassName(chosen)));
        }
    }

    @Test public void noStoredPreferenceEnablesTheGreenComponent() {
        // Oracle (default): no stored preference resolves through the
        // MarkColor default (green), and the plan for that default — or
        // for a null selection — enables only the green component.
        String green = LauncherIcon.componentClassName(MarkColor.GREEN);
        for (MarkColor selection : new MarkColor[] {
                MarkColor.decodeOrDefault(null), MarkColor.DEFAULT, null}) {
            Map<String, Boolean> plan = LauncherIcon.desiredStates(selection);
            assertEquals(Boolean.TRUE, plan.get(green));
            assertEquals(1, plan.values().stream().filter(Boolean::booleanValue).count());
        }
    }

    @Test public void manifestDefaultsMatchTheGreenPlan() {
        // Oracle (first install): the manifest-declared defaults are
        // exactly the green plan, so a fresh install has no drift for
        // the launch heal to correct.
        Map<String, Boolean> plan = LauncherIcon.desiredStates(MarkColor.DEFAULT);
        for (String component : LauncherIcon.allComponents()) {
            assertEquals(
                    "manifest default for " + component,
                    plan.get(component),
                    LauncherIcon.manifestDefaultEnabled(component));
        }
    }

    @Test public void manifestDeclaresOneAliasPerColorwayWithGreenEnabled() throws Exception {
        // Oracle (manifest contract): the shipped manifest declares
        // exactly the eight aliases the code maps to, each targeting
        // .LaunchpadActivity with its own colorway's icon and a
        // MAIN/LAUNCHER filter; only the green alias starts enabled,
        // and .LaunchpadActivity itself carries no LAUNCHER filter
        // (it keeps its SEND filter).
        Document doc = parseManifest();
        Element application = (Element) doc.getElementsByTagName("application").item(0);
        assertNotNull(application);
        assertEquals("@mipmap/launchpad_icon_green", attr(application, "icon"));

        NodeList aliases = application.getElementsByTagName("activity-alias");
        assertEquals(8, aliases.getLength());
        Set<String> seen = new HashSet<>();
        for (int i = 0; i < aliases.getLength(); i++) {
            Element alias = (Element) aliases.item(i);
            String name = attr(alias, "name");
            assertTrue(name, name.startsWith(".LaunchpadIcon"));
            String color = name.substring(".LaunchpadIcon".length()).toLowerCase(java.util.Locale.ROOT);
            assertTrue("alias color is a colorway: " + color, MarkColor.isValid(color));
            assertEquals(PACKAGE + name, LauncherIcon.componentClassName(color));
            assertTrue(seen.add(name));
            assertEquals(".LaunchpadActivity", attr(alias, "targetActivity"));
            assertEquals("true", attr(alias, "exported"));
            assertEquals("@mipmap/launchpad_icon_" + color, attr(alias, "icon"));
            assertEquals("@mipmap/launchpad_icon_" + color + "_round", attr(alias, "roundIcon"));
            assertEquals(
                    "enabled default for " + name,
                    MarkColor.GREEN.equals(color) ? "true" : "false",
                    attr(alias, "enabled"));
            assertTrue("alias has MAIN/LAUNCHER filter: " + name, hasMainLauncherFilter(alias));
        }
        assertEquals(8, seen.size());

        Element activity = null;
        NodeList activities = application.getElementsByTagName("activity");
        for (int i = 0; i < activities.getLength(); i++) {
            Element candidate = (Element) activities.item(i);
            if (".LaunchpadActivity".equals(attr(candidate, "name"))) activity = candidate;
        }
        assertNotNull(activity);
        assertFalse("LaunchpadActivity must not carry a LAUNCHER filter",
                hasMainLauncherFilter(activity));
        boolean keepsSend = false;
        NodeList filters = activity.getElementsByTagName("intent-filter");
        for (int i = 0; i < filters.getLength(); i++) {
            NodeList actions = ((Element) filters.item(i)).getElementsByTagName("action");
            for (int j = 0; j < actions.getLength(); j++) {
                if ("android.intent.action.SEND".equals(attr((Element) actions.item(j), "name"))) {
                    keepsSend = true;
                }
            }
        }
        assertTrue("LaunchpadActivity keeps its SEND filter", keepsSend);
    }

    private static boolean hasMainLauncherFilter(Element component) {
        NodeList filters = component.getElementsByTagName("intent-filter");
        for (int i = 0; i < filters.getLength(); i++) {
            Element filter = (Element) filters.item(i);
            boolean main = false;
            boolean launcher = false;
            NodeList actions = filter.getElementsByTagName("action");
            for (int j = 0; j < actions.getLength(); j++) {
                if ("android.intent.action.MAIN".equals(attr((Element) actions.item(j), "name"))) {
                    main = true;
                }
            }
            NodeList categories = filter.getElementsByTagName("category");
            for (int j = 0; j < categories.getLength(); j++) {
                if ("android.intent.category.LAUNCHER".equals(
                        attr((Element) categories.item(j), "name"))) {
                    launcher = true;
                }
            }
            if (main && launcher) return true;
        }
        return false;
    }

    private static String attr(Element element, String localName) {
        String value = element.getAttributeNS(ANDROID_NS, localName);
        return value != null && !value.isEmpty()
                ? value
                : element.getAttribute("android:" + localName);
    }

    private static Document parseManifest() throws Exception {
        DocumentBuilderFactory factory = DocumentBuilderFactory.newInstance();
        factory.setNamespaceAware(true);
        return factory.newDocumentBuilder().parse(resolveFile(MANIFEST_REL));
    }

    private static File resolveFile(String repoRelativePath) {
        String userDir = System.getProperty("user.dir", ".");
        File dir = new File(userDir).getAbsoluteFile();
        while (dir != null) {
            File candidate = new File(dir, repoRelativePath);
            if (candidate.isFile()) return candidate;
            if (repoRelativePath.startsWith("pkgs/id/android/launchpad/")) {
                String subRel = repoRelativePath.substring("pkgs/id/android/launchpad/".length());
                File subCandidate = new File(dir, subRel);
                if (subCandidate.isFile()) return subCandidate;
            }
            dir = dir.getParentFile();
        }
        throw new AssertionError(
                "Could not locate " + repoRelativePath + " walking up from user.dir=" + userDir);
    }
}
