plugins {
    id("com.android.library")
    `maven-publish`
}

group = rootProject.group
version = rootProject.version

android {
    namespace = "io.cloudwalkerlabs.reactive.standalone"
    compileSdk = 36
    defaultConfig { minSdk = 26 }
    publishing { singleVariant("release") }
}

publishing {
    publications {
        register<MavenPublication>("release") {
            afterEvaluate { from(components["release"]) }
        }
    }
}
