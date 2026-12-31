val mavenMirrorUrl = (
    providers.gradleProperty("mavenMirrorUrl").orNull
        ?: System.getenv("MAVEN_MIRROR_URL")
)?.trim()?.trimEnd('/')?.takeIf { it.isNotEmpty() }

pluginManagement {
    val mirrorUrl = (
        providers.gradleProperty("mavenMirrorUrl").orNull
            ?: System.getenv("MAVEN_MIRROR_URL")
    )?.trim()?.trimEnd('/')?.takeIf { it.isNotEmpty() }

    repositories {
        if (mirrorUrl != null) {
            maven {
                name = "IdMirrorGoogle"
                url = uri("$mirrorUrl/google")
            }
            maven {
                name = "IdMirrorCentral"
                url = uri("$mirrorUrl/central")
            }
            maven {
                name = "IdMirrorGradlePlugins"
                url = uri("$mirrorUrl/gradle-plugins")
            }
        }
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        if (mavenMirrorUrl != null) {
            maven {
                name = "IdMirrorGoogle"
                url = uri("$mavenMirrorUrl/google")
            }
            maven {
                name = "IdMirrorCentral"
                url = uri("$mavenMirrorUrl/central")
            }
        }
        google()
        mavenCentral()
    }
}

rootProject.name = "id-android"
include(":app", ":launchpad")
