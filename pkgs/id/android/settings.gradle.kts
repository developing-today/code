pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "id-android"
include(":app", ":launchpad")

if (providers.gradleProperty("vmProbe").orNull == "true") {
    include(":vm-probe")
}
