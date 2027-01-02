import org.gradle.api.credentials.HttpHeaderCredentials
import org.gradle.authentication.http.HttpHeaderAuthentication

// Optional Cloudflare Workers + R2 read-through Maven & Gradle mirror
// (see infra/maven-mirror/worker/README.md).
// Configure via -PmavenMirrorUrl=... / -PmavenMirrorToken=... or environment
// variables MAVEN_MIRROR_URL / MAVEN_MIRROR_TOKEN. When set, mirror
// repositories are placed ahead of upstream google(), mavenCentral(), and
// gradlePluginPortal(); when unset (or on miss/fallback), Gradle resolves
// directly from upstream repositories.
val mavenMirrorUrl = (
    providers.gradleProperty("mavenMirrorUrl").orNull
        ?: System.getenv("MAVEN_MIRROR_URL")
)?.trim()?.trimEnd('/')?.takeIf { it.isNotEmpty() }

val mavenMirrorToken = (
    providers.gradleProperty("mavenMirrorToken").orNull
        ?: System.getenv("MAVEN_MIRROR_TOKEN")
)?.trim()?.takeIf { it.isNotEmpty() }

pluginManagement {
    val mirrorUrl = (
        providers.gradleProperty("mavenMirrorUrl").orNull
            ?: System.getenv("MAVEN_MIRROR_URL")
    )?.trim()?.trimEnd('/')?.takeIf { it.isNotEmpty() }
    val mirrorToken = (
        providers.gradleProperty("mavenMirrorToken").orNull
            ?: System.getenv("MAVEN_MIRROR_TOKEN")
    )?.trim()?.takeIf { it.isNotEmpty() }

    repositories {
        if (mirrorUrl != null) {
            for ((repoName, path) in listOf(
                "IdMirrorGoogle" to "google",
                "IdMirrorCentral" to "central",
                "IdMirrorGradlePlugins" to "gradle-plugins",
            )) {
                maven {
                    name = repoName
                    url = uri("$mirrorUrl/$path")
                    if (mirrorToken != null) {
                        credentials(HttpHeaderCredentials::class.java) {
                            name = "Authorization"
                            value = "Bearer $mirrorToken"
                        }
                        authentication {
                            create("header", HttpHeaderAuthentication::class.java)
                        }
                    }
                }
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
            for ((repoName, path) in listOf(
                "IdMirrorGoogle" to "google",
                "IdMirrorCentral" to "central",
            )) {
                maven {
                    name = repoName
                    url = uri("$mavenMirrorUrl/$path")
                    if (mavenMirrorToken != null) {
                        credentials(HttpHeaderCredentials::class.java) {
                            name = "Authorization"
                            value = "Bearer $mavenMirrorToken"
                        }
                        authentication {
                            create("header", HttpHeaderAuthentication::class.java)
                        }
                    }
                }
            }
        }
        google()
        mavenCentral()
    }
}

rootProject.name = "id-android"
include(":app", ":launchpad")

if (providers.gradleProperty("vmProbe").orNull == "true") {
    include(":vm-probe")
}
