plugins {
    id("com.android.library")
    id("com.vanniktech.maven.publish")
}

group = rootProject.group
version = rootProject.version

android {
    namespace = "io.cloudwalkerlabs.reactive.standalone"
    compileSdk = 36
    defaultConfig { minSdk = 26 }
}

dependencies {
    implementation("com.google.android.material:material:1.12.0")
}

mavenPublishing {
    publishToMavenCentral()
    if (project.hasProperty("signingInMemoryKey") ||
        project.hasProperty("signing.keyId") ||
        project.hasProperty("signing.gnupg.keyName")
    ) {
        signAllPublications()
    }

    coordinates(group.toString(), "standalone-host", version.toString())

    pom {
        name.set("Reactive Android Standalone Host")
        description.set("Standard Android manifest and Activity host for standalone Reactive apps.")
        inceptionYear.set("2026")
        url.set("https://github.com/cloudwalkerlabs/reactive")
        licenses {
            license {
                name.set("MIT License")
                url.set("https://opensource.org/licenses/MIT")
                distribution.set("repo")
            }
        }
        developers {
            developer {
                id.set("cloudwalkerlabs")
                name.set("Cloudwalker Labs")
                url.set("https://github.com/cloudwalkerlabs")
            }
        }
        scm {
            url.set("https://github.com/cloudwalkerlabs/reactive")
            connection.set("scm:git:git://github.com/cloudwalkerlabs/reactive.git")
            developerConnection.set("scm:git:ssh://git@github.com/cloudwalkerlabs/reactive.git")
        }
    }
}
