package io.cloudwalkerlabs.kale.gradle

import com.android.build.api.variant.AndroidComponentsExtension
import org.gradle.api.Plugin
import org.gradle.api.Project

/**
 * `io.cloudwalkerlabs.kale.android`: builds a Rust crate with cargo-ndk for each Android
 * variant, packages the resulting `.so` files, and adds the
 * `io.cloudwalkerlabs.kale:android-lib` support library.
 *
 * Apply together with `com.android.application` or `com.android.library`.
 */
class KalePlugin : Plugin<Project> {

    override fun apply(project: Project) {
        val ext = project.extensions.create("kale", KaleExtension::class.java)
        ext.abis.convention(
            project.providers.gradleProperty("kale.abis")
                .orElse(DEFAULT_ABI)
                .map(::parseAbis)
        )
        ext.resDir.convention("res")
        ext.nativeDependencies.convention(false)
        ext.nativeDependenciesHelper.convention(project.providers.environmentVariable("KALE_NATIVE_DEPENDENCIES_HELPER"))
        ext.cargoFeatures.convention(emptyList())
        ext.cargoDefaultFeatures.convention(true)

        var configured = false
        val configure = {
            if (!configured) {
                configured = true
                configureAndroid(project, ext)
            }
        }
        project.pluginManager.withPlugin("com.android.application") { configure() }
        project.pluginManager.withPlugin("com.android.library") { configure() }

        project.afterEvaluate {
            if (!configured) {
                throw org.gradle.api.GradleException(
                    "Plugin io.cloudwalkerlabs.kale.android requires com.android.application or com.android.library " +
                        "to be applied to ${project.path}."
                )
            }
        }
    }

    private fun configureAndroid(project: Project, ext: KaleExtension) {
        val androidComponents = project.extensions.getByType(AndroidComponentsExtension::class.java)

        // AGP's NDK, used as ANDROID_NDK_HOME if the environment lacks one. Resolution may fail
        // (for example no NDK installed); cargo-ndk then falls back to its own lookup.
        val ndkDir = project.provider {
            runCatching { androidComponents.sdkComponents.ndkDirectory.orNull?.asFile?.absolutePath }.getOrNull()
        }

        val featureArgs = ext.cargoFeatures.zip(ext.cargoDefaultFeatures, ::cargoFeatureArgs)
        // Variants currently share Cargo feature settings and ABIs. Resolve the
        // same input only once during project configuration.
        val companions by lazy { discoverNativeDependencies(project, ext, featureArgs.get()) }
        androidComponents.onVariants(androidComponents.selector().all()) { variant ->
            if (ext.nativeDependencies.get()) {
                for (coordinate in companions) {
                    project.dependencies.add("${variant.name}Implementation", coordinate)
                }
            }
            val name = variant.name.replaceFirstChar { it.uppercase() }
            val task = project.tasks.register("cargoNdkBuild$name", CargoNdkBuild::class.java) {
                crateDir.set(ext.crateDir)
                packageName.set(ext.packageName)
                abis.set(ext.abis)
                platform.set(variant.minSdk.apiLevel)
                debuggable.set(variant.debuggable)
                cargoProfile.set(ext.cargoProfile)
                this.featureArgs.set(featureArgs)
                this.ndkDir.set(ndkDir)
                outputDir.set(project.layout.buildDirectory.dir("kale/jniLibs/${variant.name}"))
            }
            variant.sources.jniLibs?.addGeneratedSourceDirectory(task, CargoNdkBuild::outputDir)

            val vectorTask = project.tasks.register(
                "convertKaleVectors$name",
                ConvertKaleVectors::class.java
            ) {
                val resolvedRes = ext.crateDir.zip(ext.resDir) { crate, rel -> crate.dir(rel) }
                resDir.set(
                    project.provider {
                        val candidate = resolvedRes.orNull
                        if (candidate != null && candidate.asFile.isDirectory) candidate else null
                    }
                )
                outputDir.set(project.layout.buildDirectory.dir("kale/vectorRes/${variant.name}"))
            }
            variant.sources.res?.addGeneratedSourceDirectory(vectorTask, ConvertKaleVectors::outputDir)
        }

        project.dependencies.add("implementation", "io.cloudwalkerlabs.kale:android-lib:$PLUGIN_VERSION")
    }
}
