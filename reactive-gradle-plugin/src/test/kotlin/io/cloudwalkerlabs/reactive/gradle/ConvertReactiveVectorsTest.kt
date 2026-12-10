package io.cloudwalkerlabs.reactive.gradle

import org.gradle.api.GradleException
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertThrows
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import java.io.File

class ConvertReactiveVectorsTest {

    private val validSvg = """
        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24">
            <path fill="#000000" d="M12 2L15 9H22L16 14L18 21L12 17L6 21L8 14L2 9H9Z"/>
        </svg>
    """.trimIndent()

    @Test
    fun `converts default and night nested SVGs to VectorDrawable XML`(@TempDir tmp: File) {
        val res = File(tmp, "res")
        val out = File(tmp, "out")
        File(res, "default/icons").mkdirs()
        File(res, "night/icons").mkdirs()
        File(res, "default/icons/arrow-left.svg").writeText(validSvg)
        File(res, "night/icons/arrow-left.svg").writeText(validSvg)

        convertVectorResources(res, out)

        val lightXml = File(out, "drawable/reactive_icons_arrow_left.xml")
        val darkXml = File(out, "drawable-night/reactive_icons_arrow_left.xml")
        assertTrue(lightXml.isFile, "Expected light VectorDrawable XML")
        assertTrue(darkXml.isFile, "Expected dark VectorDrawable XML")
        assertTrue(lightXml.readText().contains("<vector"))
        assertTrue(darkXml.readText().contains("<vector"))
    }

    @Test
    fun `rejects density qualified SVGs`(@TempDir tmp: File) {
        val res = File(tmp, "res")
        val out = File(tmp, "out")
        File(res, "xhdpi/icons").mkdirs()
        File(res, "xhdpi/icons/star.svg").writeText(validSvg)

        val ex = assertThrows(GradleException::class.java) {
            convertVectorResources(res, out)
        }
        assertTrue(ex.message!!.contains("xhdpi"))
    }

    @Test
    fun `rejects canonical name collisions`(@TempDir tmp: File) {
        val res = File(tmp, "res")
        val out = File(tmp, "out")
        File(res, "default/icons").mkdirs()
        File(res, "default/icons/star-filled.svg").writeText(validSvg)
        File(res, "default/icons/star_filled.svg").writeText(validSvg)

        val ex = assertThrows(GradleException::class.java) {
            convertVectorResources(res, out)
        }
        assertTrue(ex.message!!.contains("reactive_icons_star_filled"))
    }

    @Test
    fun `fails cleanly on broken SVG`(@TempDir tmp: File) {
        val res = File(tmp, "res")
        val out = File(tmp, "out")
        File(res, "default/icons").mkdirs()
        File(res, "default/icons/broken.svg").writeText("<not-valid-xml")

        val ex = assertThrows(GradleException::class.java) {
            convertVectorResources(res, out)
        }
        assertTrue(ex.message!!.contains("broken.svg"))
    }

    @Test
    fun `canonical name matches Rust naming rules`() {
        assertEquals("reactive_icons_arrow_left", canonicalVectorName("icons/arrow-left.svg"))
        assertEquals("reactive_star", canonicalVectorName("Star.SVG"))
    }
}
