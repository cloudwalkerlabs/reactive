package io.cloudwalkerlabs.reactive.gradle

import com.android.build.api.dsl.ApplicationExtension
import com.android.build.api.variant.ApplicationAndroidComponentsExtension
import org.gradle.api.JavaVersion
import org.gradle.api.Plugin
import org.gradle.api.Project

class ReactiveApplicationPlugin : Plugin<Project> {
    override fun apply(project: Project) {
        project.pluginManager.apply("com.android.application")
        project.pluginManager.apply("io.cloudwalkerlabs.reactive.android")

        val android = project.extensions.getByType(ApplicationExtension::class.java)
        android.compileSdk = 36
        android.defaultConfig.minSdk = 26
        android.defaultConfig.targetSdk = 36
        android.compileOptions.sourceCompatibility = JavaVersion.VERSION_17
        android.compileOptions.targetCompatibility = JavaVersion.VERSION_17

        val reactive = project.extensions.getByType(ReactiveExtension::class.java)
        reactive.libraryName.convention(reactive.packageName.map { it.replace('-', '_') })
        val components = project.extensions.getByType(ApplicationAndroidComponentsExtension::class.java)
        components.onVariants { variant ->
            variant.manifestPlaceholders.put("reactiveLibName", reactive.libraryName)
        }
        project.dependencies.add("implementation", "io.cloudwalkerlabs.reactive:standalone-host:$PLUGIN_VERSION")
    }
}
