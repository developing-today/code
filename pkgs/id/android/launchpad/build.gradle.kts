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
    from(rootProject.file("../../id-explorer/community/target.mjs")) {
        into("try/community")
    }
    // Compile once in the web job and pass the verified tree to the
    // Android job. A catalog-only build remains possible without Roc.
    from(rootProject.file("../../id-explorer/built/try/player")) {
        into("try/player")
        include("*.html", "*.json", "*.css", "*.mjs", "club/*.mjs", "club/*.css", "apps/*-web.wasm")
    }
    into(layout.buildDirectory.dir("generated/catalogAssets"))
}

android {
    namespace = "org.developingtoday.id.launchpad"
    compileSdk = 35
    // The original base package shipped as a debug preview. Reserve one
    // release package so preview installs and their device IDs can survive.
    buildTypes.getByName("release") {
        applicationIdSuffix = ".app"
    }
    // A slot isolates debug data without changing the launcher label.
    val slot = providers.gradleProperty("launchpadDebugSlot").orNull
    if (slot != null) {
        require(slot.matches(Regex("[a-z][a-z0-9]{0,15}"))) {
            "launchpadDebugSlot must be 1-16 lowercase letters or digits and start with a letter"
        }
        buildTypes.getByName("debug") {
            applicationIdSuffix = ".slot.$slot"
        }
    }
    defaultConfig {
        applicationId = "org.developingtoday.id.launchpad"
        minSdk = 26
        targetSdk = 35
        versionCode = 4
        versionName = "0.4.0"
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    sourceSets.getByName("main").assets.srcDir(seedCatalog)
}

tasks.named("preBuild").configure { dependsOn(seedCatalog) }

tasks.withType<Test>().configureEach {
    dependsOn(seedCatalog)
    val assets = layout.buildDirectory.dir("generated/catalogAssets")
    inputs.dir(assets)
    systemProperty("launchpad.assets", assets.get().asFile.absolutePath)
}

dependencies {
    implementation("androidx.credentials:credentials:1.5.0")
    implementation("androidx.credentials:credentials-play-services-auth:1.5.0")
    implementation("com.google.android.libraries.identity.googleid:googleid:1.1.1")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20240303")
}
