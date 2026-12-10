plugins {
    `kotlin-dsl`
    `maven-publish`
    id("com.gradle.plugin-publish") version "2.2.1"
}

group = "io.cloudwalkerlabs.reactive"
version = providers.gradleProperty("reactiveVersion").orElse("0.1.0").get()

repositories {
    google()
    mavenCentral()
}

dependencies {
    // Only the public variant API is needed; the consumer supplies AGP at runtime.
    compileOnly("com.android.tools.build:gradle-api:9.3.3")
    implementation("com.android.tools:sdk-common:32.3.3")

    testImplementation("com.android.tools.build:gradle-api:9.3.3")
    testImplementation(gradleTestKit())
    testImplementation("org.junit.jupiter:junit-jupiter:5.11.4")
    testRuntimeOnly("org.junit.platform:junit-platform-launcher")
}

// AGP 9 runs on JDK 17+, so target 17 bytecode.
java {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
}

kotlin {
    compilerOptions.jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
}

gradlePlugin {
    website.set("https://github.com/cloudwalkerlabs/reactive")
    vcsUrl.set("https://github.com/cloudwalkerlabs/reactive.git")

    plugins {
        create("reactiveAndroidApplication") {
            id = "io.cloudwalkerlabs.reactive.android.application"
            displayName = "Reactive Android application"
            description = "Configures the standard Reactive Android application host."
            tags.set(listOf("rust", "android", "cargo-ndk", "reactive"))
            implementationClass = "io.cloudwalkerlabs.reactive.gradle.ReactiveApplicationPlugin"
        }
        create("reactiveAndroid") {
            id = "io.cloudwalkerlabs.reactive.android"
            displayName = "Reactive Android"
            description = "Builds a Rust crate with cargo-ndk and packages it with the io.cloudwalkerlabs.reactive Android support library."
            tags.set(listOf("rust", "android", "cargo-ndk", "reactive"))
            implementationClass = "io.cloudwalkerlabs.reactive.gradle.ReactivePlugin"
        }
    }
}

// Expose the plugin version at runtime so it can add the matching android-lib dependency.
val generateVersionSource = tasks.register("generateVersionSource") {
    val outDir = layout.buildDirectory.dir("generated/reactiveVersion")
    val pluginVersion = project.version.toString()
    inputs.property("version", pluginVersion)
    outputs.dir(outDir)
    doLast {
        val file = outDir.get().file("io/cloudwalkerlabs/reactive/gradle/PluginVersion.kt").asFile
        file.parentFile.mkdirs()
        file.writeText(
            """
            |package io.cloudwalkerlabs.reactive.gradle
            |
            |internal const val PLUGIN_VERSION = "$pluginVersion"
            |""".trimMargin()
        )
    }
}

kotlin.sourceSets.named("main") {
    kotlin.srcDir(generateVersionSource)
}

tasks.test {
    useJUnitPlatform()
}
