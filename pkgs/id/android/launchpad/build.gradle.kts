import java.util.zip.ZipFile
import java.util.Properties
import java.nio.file.Files
import java.nio.file.StandardCopyOption

plugins {
    id("com.android.application")
}

// Keep an install-time inventory even before the first successful public refresh.
// The web host and Android read the same generated catalog.
val seedCatalog by tasks.registering(Sync::class) {
    from(rootProject.file("../../id-explorer/src/packaged.json"))
    // Both the player and its gallery statically import this shared policy.
    // A Fleet handoff may contain only built/try/player, so take the exact
    // source file from this checkout, just as build-starter.sh does.
    from(rootProject.file("../../id-explorer/community")) {
        include("target.mjs", "appearance.mjs", "appearance.css", "portraits.mjs", "audio.mjs")
        into("try/community")
    }
    // Compile once in the web job and pass the verified tree to the
    // Android job. A catalog-only build remains possible without Roc.
    from(rootProject.file("../../id-explorer/built/try/player")) {
        into("try/player")
        include("*.html", "*.json", "*.css", "*.mjs", "club/*.mjs", "club/*.css", "touch/*.mjs")
    }
    // Only add player dependencies for an actual shell. Keep catalog-only
    // builds free of an incomplete player tree. The handoff contains just
    // built/try/player, so take the support modules from this checkout.
    if (rootProject.file("../../id-explorer/built/try/player/index.html").isFile) {
        from(rootProject.file("../../id-explorer")) {
            include("community/presence.mjs", "store/icon.svg",
                "platforms/diagnostics-panel.mjs", "platforms/notices-panel.mjs",
                "platforms/first-load-notice.mjs", "platforms/system-registry.mjs",
                "player/graph-stream.mjs", "graph/android-ordered.mjs", "graph/ordered-reads.mjs",
                "graph/ordered-cache.mjs",
                "graph/batch.mjs", "graph/bundle-manifest.mjs", "graph/cache-summary.mjs", "graph/chunks.mjs",
                "graph/read-pull.mjs", "graph/pack.mjs", "graph/blake3.mjs")
            into("try")
        }
    }
    // Bundle compact SVG cabinet icons and genre fallbacks for native Launchpad rows.
    // PRIVATE_MODULES remains true; no *-web.wasm files are ever copied here.
    from(rootProject.file("../../id-explorer/store/cabinet-icons")) {
        include("*.svg", "genres/*.svg")
        into("try/store/cabinet-icons")
    }
    into(layout.buildDirectory.dir("generated/catalogAssets"))
}

// Offline modules live only in the app-private store. The packaged catalog
// remains the allowlist, and each module is downloaded before offline playback.
// Atlas search door (#30921): the pm-search door URL and its
// launchpad-scoped caller token, supplied at build time. Empty
// (the default) leaves the feature unconfigured in the build —
// the client reports not-configured and never calls out. The
// token is a low-value app token, the same credential class as
// the PM app's; it is never a source literal.
val atlasDoorUrl = providers.gradleProperty("launchpadAtlasDoorUrl").orNull ?: ""
val atlasDoorToken = providers.gradleProperty("launchpadAtlasDoorToken").orNull ?: ""

val requestedSlot = providers.gradleProperty("launchpadDebugSlot").orNull
val slot = requestedSlot
if (slot != null) {
    require(slot.matches(Regex("[a-z][a-z0-9]{0,15}"))) {
        "launchpadDebugSlot must be 1-16 lowercase letters or digits and start with a letter"
    }
}
val debugSuffix = ".debug" + (slot?.let { ".slot.$it" } ?: "")
val transportOnly = providers.gradleProperty("launchpadUnsignedInputs").orNull == "true"

// Read the same release identity as the Worker and APK publishers.
val releaseIdentity = Properties().apply {
    file("release.properties").inputStream().use { load(it) }
}

android {
    namespace = "today.developing.id.launchpad"
    compileSdk = 35
    buildFeatures { buildConfig = true }
    // AGP must never use its generated debug keystore. Both variants go
    // through the same certificate-pinned signer after packaging.
    buildTypes.getByName("release") {
        signingConfig = null
    }
    buildTypes.getByName("debug") {
        applicationIdSuffix = debugSuffix
        signingConfig = null
    }
    defaultConfig {
        applicationId = "today.developing.id.launchpad"
        minSdk = 26
        buildConfigField("boolean", "PRIVATE_MODULES", "true")
        buildConfigField("String", "ATLAS_DOOR_URL", "\"$atlasDoorUrl\"")
        buildConfigField("String", "ATLAS_DOOR_TOKEN", "\"$atlasDoorToken\"")
        targetSdk = 35
        versionCode = releaseIdentity.getProperty("versionCode").toInt()
        versionName = releaseIdentity.getProperty("versionName")
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    sourceSets.getByName("main").assets.srcDir(seedCatalog)
}

tasks.named("preBuild").configure { dependsOn(seedCatalog) }

val verifyPrivateOfflineModules by tasks.registering {
    group = "verification"
    description = "Builds debug and release APKs and verifies they contain no offline WASM module copies."
    dependsOn("assembleDebug", "assembleRelease")
    doLast {
        val apks = listOf(
            layout.buildDirectory.file("outputs/apk/debug/launchpad-debug-unsigned.apk").get().asFile,
            layout.buildDirectory.file("outputs/apk/release/launchpad-release-unsigned.apk").get().asFile,
        )
        for (apk in apks) {
            check(apk.isFile) { "Missing unsigned Launchpad APK: ${apk.path}" }
            ZipFile(apk).use { zip ->
                val entries = zip.entries()
                while (entries.hasMoreElements()) {
                    val name = entries.nextElement().name
                    check(!(name.startsWith("assets/try/player/apps/") && name.endsWith("-web.wasm"))) {
                        "Offline module was duplicated in ${apk.name}: $name"
                    }
                }
            }
        }
        logger.lifecycle("Verified debug and release APKs contain no bundled offline WASM modules.")
    }
}

// A Fleet job may export unsigned inputs only. Ordinary assemble tasks
// require the vault and stop on failure. No secret enters Gradle settings,
// task arguments, configuration cache or an unrelated :app build.
if (!transportOnly) {
    for (variant in listOf("debug", "release")) {
        val tag = if (variant == "release") variant else "debug" + (slot?.let { ".slot.$it" } ?: "")
        val input = layout.buildDirectory.file("outputs/apk/$variant/launchpad-$variant-unsigned.apk")
        val output = layout.buildDirectory.file("outputs/signed/ID-Launchpad-$tag.apk")
        val signer = layout.projectDirectory.file("sign-apk.sh")
        val sdk = androidComponents.sdkComponents.sdkDirectory
        val buildTools = android.buildToolsVersion
        val assemble = "assemble" + variant.replaceFirstChar { it.uppercaseChar() }
        tasks.matching { it.name == assemble }.configureEach {
            doLast {
                val destination = output.get().asFile
                destination.parentFile.mkdirs()
                val ready = temporaryDir.resolve("verified.apk")
                if (ready.exists()) check(ready.delete())
                project.exec {
                    environment("ANDROID_BUILD_TOOLS", sdk.get().dir("build-tools/$buildTools").asFile.absolutePath)
                    commandLine("bash", signer.asFile, tag, input.get().asFile, ready)
                }
                Files.move(
                    ready.toPath(), destination.toPath(),
                    StandardCopyOption.REPLACE_EXISTING
                )
            }
        }
    }
}

tasks.withType<Test>().configureEach {
    dependsOn(seedCatalog)
    // Unit-test resources use the same packaged catalog and shell assets.
    val assets = layout.buildDirectory.dir("generated/catalogAssets")
    inputs.dir(assets)
    systemProperty("launchpad.assets", assets.get().asFile.absolutePath)
}

dependencies {
    implementation("com.caverock:androidsvg-aar:1.4")
    implementation("androidx.core:core:1.15.0")
    implementation("androidx.credentials:credentials:1.5.0")
    implementation("androidx.credentials:credentials-play-services-auth:1.5.0")
    implementation("com.google.android.libraries.identity.googleid:googleid:1.1.1")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20240303")
}
