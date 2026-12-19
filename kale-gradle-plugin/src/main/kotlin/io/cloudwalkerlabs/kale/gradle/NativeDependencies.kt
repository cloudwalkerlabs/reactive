package io.cloudwalkerlabs.kale.gradle

import groovy.json.JsonSlurper
import org.gradle.api.GradleException
import org.gradle.api.Project
import java.io.File

internal fun discoverNativeDependencies(
    project: Project,
    extension: KaleExtension,
    featureArgs: List<String>,
): List<String> {
    val crateDir = extension.crateDir.orNull?.asFile
        ?: throw GradleException("Set kale.crateDir before enabling native dependency discovery.")
    val packageName = extension.packageName.orNull
        ?: throw GradleException("Set kale.packageName before enabling native dependency discovery.")
    val toolchain = CargoToolchain(System.getenv(), File(System.getProperty("user.home")))
    val cargo = toolchain.findCargo()
        ?: throw GradleException("Could not find cargo. Install Rust or set the CARGO environment variable.")
    val helper = extension.nativeDependenciesHelper.orNull
        ?: toolchain.findCargoKale()?.absolutePath
        ?: throw GradleException(
            "Native dependency discovery requires cargo-kale. Install it or set kale.nativeDependenciesHelper."
        )
    val abis = extension.abis.get()
    validateAbis(abis)

    val dependencies = abis.distinct().flatMap { abi ->
        val target = SUPPORTED_ABIS.getValue(abi)
        val command = listOf(
            helper, "kale", "native-dependencies", "--package", packageName, "--target", target,
            "--manifest-path", crateDir.resolve("Cargo.toml").absolutePath,
        ) + featureArgs
        val output = project.providers.exec {
            workingDir(crateDir)
            commandLine(command)
            environment("CARGO", cargo.absolutePath)
            isIgnoreExitValue = true
        }
        if (output.result.get().exitValue != 0) {
            throw GradleException(
                "Kale could not discover native dependencies for $packageName ($abi):\n" +
                    output.standardError.asText.get().trim()
            )
        }
        parseNativeDependencies(output.standardOutput.asText.get(), abi)
    }
    return mergeNativeDependencies(dependencies)
}

internal data class NativeDependency(val coordinate: String, val packages: List<String>, val abi: String)

internal fun parseNativeDependencies(output: String, abi: String): List<NativeDependency> {
    fun invalid(): Nothing = throw GradleException("Invalid cargo-kale native dependency output for $abi (expected schema 1).")
    val result = try {
        JsonSlurper().parseText(output) as? Map<*, *>
    } catch (_: groovy.json.JsonException) {
        invalid()
    } ?: invalid()
    if (result["schema"] != 1) invalid()
    val entries = result["android_maven"] as? List<*> ?: invalid()
    return entries.map { entry ->
        val item = entry as? Map<*, *> ?: invalid()
        val coordinate = item["coordinate"] as? String ?: invalid()
        if (coordinate.split(':').let { it.size != 3 || it.any(String::isBlank) }) invalid()
        val packages = (item["packages"] as? List<*>)?.map { it as? String ?: invalid() } ?: invalid()
        NativeDependency(coordinate, packages, abi)
    }
}

internal fun mergeNativeDependencies(dependencies: List<NativeDependency>): List<String> =
    dependencies.groupBy { it.coordinate.substringBeforeLast(':') }.toSortedMap().map { (module, entries) ->
        val coordinates = entries.map { it.coordinate }.distinct()
        if (coordinates.size != 1) {
            val requirements = entries.joinToString("\n") { "  ${it.abi}: ${it.coordinate} (${it.packages.joinToString()})" }
            throw GradleException("Conflicting Maven versions for $module across Android ABIs:\n$requirements")
        }
        coordinates.single()
    }
