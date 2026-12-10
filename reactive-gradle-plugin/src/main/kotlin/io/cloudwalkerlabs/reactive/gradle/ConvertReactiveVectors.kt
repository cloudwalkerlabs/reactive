package io.cloudwalkerlabs.reactive.gradle

import com.android.ide.common.vectordrawable.Svg2Vector
import org.gradle.api.DefaultTask
import org.gradle.api.GradleException
import org.gradle.api.file.DirectoryProperty
import org.gradle.api.tasks.CacheableTask
import org.gradle.api.tasks.InputDirectory
import org.gradle.api.tasks.Optional
import org.gradle.api.tasks.OutputDirectory
import org.gradle.api.tasks.PathSensitive
import org.gradle.api.tasks.PathSensitivity
import org.gradle.api.tasks.TaskAction
import java.io.ByteArrayOutputStream
import java.io.File

/**
 * Converts `.svg` files under `<crateDir>/<resDir>/default/` and `night/` into
 * Android `VectorDrawable` XML resources (`drawable/` and `drawable-night/`)
 * using Google's `Svg2Vector`.
 */
@CacheableTask
abstract class ConvertReactiveVectors : DefaultTask() {

    @get:InputDirectory
    @get:Optional
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val resDir: DirectoryProperty

    @get:OutputDirectory
    abstract val outputDir: DirectoryProperty

    @TaskAction
    fun convert() {
        val outRoot = outputDir.get().asFile
        if (outRoot.exists()) {
            outRoot.deleteRecursively()
        }
        outRoot.mkdirs()

        val sourceRoot = resDir.orNull?.asFile
        if (sourceRoot == null || !sourceRoot.isDirectory) {
            return
        }

        convertVectorResources(sourceRoot, outRoot)
    }
}

internal fun canonicalVectorName(relativePath: String): String {
    val stripped = when {
        relativePath.endsWith(".svg", ignoreCase = true) ->
            relativePath.dropLast(4)
        else -> relativePath
    }
    val out = StringBuilder("reactive_")
    var prevUnderscore = true
    for (ch in stripped) {
        val lower = ch.lowercaseChar()
        if (lower in 'a'..'z' || lower in '0'..'9') {
            out.append(lower)
            prevUnderscore = false
        } else if (!prevUnderscore) {
            out.append('_')
            prevUnderscore = true
        }
    }
    if (out.endsWith('_') && out.length > "reactive_".length) {
        out.deleteCharAt(out.length - 1)
    }
    return out.toString()
}

internal fun convertVectorResources(resRoot: File, outRoot: File) {
    val lightFiles = sortedMapOf<String, File>()
    val darkFiles = sortedMapOf<String, File>()

    resRoot.listFiles()?.filter { it.isDirectory }?.sortedBy { it.name }?.forEach { qualifierDir ->
        val svgs = qualifierDir.walkTopDown()
            .filter { it.isFile && it.extension.equals("svg", ignoreCase = true) }
            .sortedBy { it.relativeTo(qualifierDir).invariantSeparatorsPath }
            .toList()
        if (svgs.isEmpty()) return@forEach

        when (qualifierDir.name) {
            "default" -> svgs.forEach { file ->
                lightFiles[file.relativeTo(qualifierDir).invariantSeparatorsPath] = file
            }
            "night" -> svgs.forEach { file ->
                darkFiles[file.relativeTo(qualifierDir).invariantSeparatorsPath] = file
            }
            else -> {
                val rel = svgs.first().relativeTo(qualifierDir).invariantSeparatorsPath
                throw GradleException(
                    "Vector asset '${qualifierDir.name}/$rel' is in qualifier directory '${qualifierDir.name}'. " +
                        "Vector assets (.svg) only support 'default/' and 'night/' directories."
                )
            }
        }
    }

    for (rel in darkFiles.keys) {
        if (!lightFiles.containsKey(rel)) {
            throw GradleException(
                "Night vector asset 'night/$rel' has no matching 'default/$rel' variant."
            )
        }
    }

    val seenNames = mutableMapOf<String, String>()
    for ((rel, lightFile) in lightFiles) {
        val canonical = canonicalVectorName(rel)
        val previous = seenNames.put(canonical, rel)
        if (previous != null) {
            throw GradleException(
                "Vector asset name collision: '$previous' and '$rel' both map to canonical name '$canonical'."
            )
        }

        val drawableDir = File(outRoot, "drawable").apply { mkdirs() }
        convertSingleSvg(lightFile, File(drawableDir, "$canonical.xml"))

        val darkFile = darkFiles[rel]
        if (darkFile != null) {
            val nightDrawableDir = File(outRoot, "drawable-night").apply { mkdirs() }
            convertSingleSvg(darkFile, File(nightDrawableDir, "$canonical.xml"))
        }
    }
}

private fun convertSingleSvg(svgFile: File, xmlFile: File) {
    val buffer = ByteArrayOutputStream()
    val error = try {
        Svg2Vector.parseSvgToXml(svgFile.toPath(), buffer)
    } catch (e: Exception) {
        throw GradleException(
            "Failed to convert SVG '${svgFile.path}' to Android VectorDrawable: ${e.message}",
            e
        )
    }
    val xml = buffer.toByteArray()
    if (error.isNotBlank() || xml.isEmpty()) {
        val detail = error.ifBlank { "Svg2Vector produced empty output" }
        throw GradleException(
            "Failed to convert SVG '${svgFile.path}' to Android VectorDrawable: $detail"
        )
    }
    xmlFile.writeBytes(xml)
}
