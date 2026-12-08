plugins {
    id("com.android.library") version "9.3.3"
    `maven-publish`
}

group = "io.cloudwalkerlabs.reactive"
version = "0.1.0"

android {
    namespace = "io.cloudwalkerlabs.reactive"
    compileSdk = 36

    defaultConfig {
        minSdk = 26
        consumerProguardFiles("consumer-rules.pro")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    publishing {
        singleVariant("release") {
            withSourcesJar()
        }
    }
}

dependencies {
    api("androidx.activity:activity:1.10.1")
    // `List` is a RecyclerView; apps get it through this library.
    api("androidx.recyclerview:recyclerview:1.4.0")
}

// `./gradlew publishToMavenLocal` publishes io.cloudwalkerlabs.reactive:android-lib:0.1.0.
publishing {
    publications {
        register<MavenPublication>("release") {
            artifactId = "android-lib"
            afterEvaluate { from(components["release"]) }
            pom {
                name.set("Reactive Android support library")
                description.set("Java support classes (ReactiveActivity, ReactiveLayout, NativeCallback) for the reactive Rust UI framework's Android backend.")
                packaging = "aar"
            }
        }
    }
}
