import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// Read the same release identity as the release workflow and publisher.
val releaseIdentity = Properties().apply {
    rootProject.file("release.properties").inputStream().use { load(it) }
}

// Backend coordinates arrive from the build environment, never as
// literals in source. The app token is the low-value caller token for
// the pm-search-door Worker (sha256-gated there); every fleet
// credential stays in the Worker. See ../worker and #30595.
val backendUrl = providers.environmentVariable("PM_SEARCH_BACKEND_URL")
    .orElse("https://pm-search-door.developing-today.workers.dev").get()
val appToken = providers.environmentVariable("PM_SEARCH_APP_TOKEN")
    .orElse("dev-unconfigured-token").get()

android {
    namespace = "today.developing.pm"
    compileSdk = 35
    buildFeatures { buildConfig = true }
    // AGP must never use its generated debug keystore. Both variants
    // are signed externally after packaging (the Launchpad pattern).
    buildTypes.getByName("release") {
        signingConfig = null
    }
    buildTypes.getByName("debug") {
        signingConfig = null
    }
    defaultConfig {
        applicationId = "today.developing.pm"
        minSdk = 26
        targetSdk = 35
        versionCode = releaseIdentity.getProperty("versionCode").toInt()
        versionName = releaseIdentity.getProperty("versionName")
        buildConfigField("String", "BACKEND_URL", "\"$backendUrl\"")
        buildConfigField("String", "APP_TOKEN", "\"$appToken\"")
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
}
