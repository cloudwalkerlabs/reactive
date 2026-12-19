plugins {
    id("com.android.library") version "9.3.3"
    `maven-publish`
}

group = "io.cloudwalkerlabs.kale.packaging.fixture"
version = "0.1.0"

android {
    namespace = "io.cloudwalkerlabs.kale.packaging.fixture"
    compileSdk = 36
    defaultConfig {
        minSdk = 26
        consumerProguardFiles("consumer-rules.pro")
    }
    publishing { singleVariant("release") }
}

publishing {
    repositories { maven { url = uri("../repository") } }
    publications {
        register<MavenPublication>("release") {
            afterEvaluate { from(components["release"]) }
        }
    }
}
