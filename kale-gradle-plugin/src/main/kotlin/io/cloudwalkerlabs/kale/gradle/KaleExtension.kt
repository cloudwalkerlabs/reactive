package io.cloudwalkerlabs.kale.gradle

import org.gradle.api.file.DirectoryProperty
import org.gradle.api.provider.ListProperty
import org.gradle.api.provider.Property

/**
 * Configuration for the `io.cloudwalkerlabs.kale.android` plugin.
 *
 * ```kotlin
 * kale {
 *     crateDir.set(file("../.."))     // where cargo runs: the crate or workspace root
 *     packageName.set("my-app")       // cargo package passed as `-p`
 *     abis.set(listOf("arm64-v8a"))   // optional
 *     cargoProfile.set("release")     // optional
 * }
 * ```
 */
abstract class KaleExtension {
    /** Directory to run cargo in: the crate or its workspace root. Required. */
    abstract val crateDir: DirectoryProperty

    /** Cargo package that produces the cdylib, passed as `-p`. Required. */
    abstract val packageName: Property<String>

    /** Cargo library target name loaded by the standalone activity (without lib or .so). */
    abstract val libraryName: Property<String>

    /**
     * Android ABIs to build. Defaults to the comma-separated Gradle property
     * `kale.abis`, or `arm64-v8a` when that is unset.
     */
    abstract val abis: ListProperty<String>

    /**
     * Cargo profile for every variant. When unset, debuggable variants use the
     * dev profile and the others use `--release`. `dev`/`debug` and `release`
     * map to cargo's defaults; any other name is passed as `--profile <name>`.
     */
    abstract val cargoProfile: Property<String>

    /** Discover companion Maven artifacts from the Cargo dependencies of each variant. */
    abstract val nativeDependencies: Property<Boolean>

    /** cargo-kale executable used for discovery, resolved from PATH or Cargo's bin directory by default. */
    abstract val nativeDependenciesHelper: Property<String>

    /** Cargo features shared by native dependency discovery and the Rust build. */
    abstract val cargoFeatures: ListProperty<String>

    /** Whether to enable the app package's default Cargo features. */
    abstract val cargoDefaultFeatures: Property<Boolean>

    /**
     * Resource directory relative to [crateDir] containing `default/` and `night/`
     * `.svg` vector assets. Defaults to `"res"`.
     */
    abstract val resDir: Property<String>
}
