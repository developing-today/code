plugins {
    id("com.android.application")
}

// Opt-in test-only package. No Launchpad signing, data, or build dependencies.
android {
    namespace = "today.developing.id.vmprobe"
    compileSdk = 35
    defaultConfig {
        applicationId = "today.developing.id.vmprobe"
        minSdk = 26
        targetSdk = 35
    }
    buildTypes.getByName("release") { signingConfig = null }
    sourceSets.getByName("main").assets.srcDir(layout.buildDirectory.dir("probe"))
}
tasks.named("preBuild").configure {
    doFirst {
        check(layout.buildDirectory.file("probe/index.html").get().asFile.isFile) {
            "Generate the pinned workload with device/measure.mjs prepare first"
        }
    }
}
