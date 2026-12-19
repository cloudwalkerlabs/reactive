package io.cloudwalkerlabs.kale.gradle

import org.gradle.api.GradleException
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.assertThrows

class NativeDependenciesTest {
    @Test
    fun `decodes coordinates with Cargo provenance`() {
        val result = parseNativeDependencies(
            """{"schema":1,"android_maven":[{"coordinate":"example:maps:2","packages":["map 1.0"]}]}""",
            "arm64-v8a",
        )
        assertEquals(listOf(NativeDependency("example:maps:2", listOf("map 1.0"), "arm64-v8a")), result)
    }

    @Test
    fun `deduplicates shared coordinates and includes ABI specific companions`() {
        assertEquals(
            listOf("example:maps:2", "example:tiles:1"),
            mergeNativeDependencies(listOf(
                NativeDependency("example:tiles:1", listOf("tiles 1.0"), "arm64-v8a"),
                NativeDependency("example:maps:2", listOf("maps 1.0"), "arm64-v8a"),
                NativeDependency("example:maps:2", listOf("maps 1.0"), "x86_64"),
            )),
        )
    }

    @Test
    fun `diagnoses conflicting coordinates across ABIs`() {
        val error = assertThrows<GradleException> {
            mergeNativeDependencies(listOf(
                NativeDependency("example:maps:1", listOf("old-maps 1.0"), "arm64-v8a"),
                NativeDependency("example:maps:2", listOf("new-maps 2.0"), "x86_64"),
            ))
        }
        assertTrue(error.message.orEmpty().contains("arm64-v8a: example:maps:1 (old-maps 1.0)"))
        assertTrue(error.message.orEmpty().contains("x86_64: example:maps:2 (new-maps 2.0)"))
    }

    @Test
    fun `rejects unsupported helper schemas`() {
        assertThrows<GradleException> {
            parseNativeDependencies("""{"schema":2,"android_maven":[]}""", "arm64-v8a")
        }
    }
}
