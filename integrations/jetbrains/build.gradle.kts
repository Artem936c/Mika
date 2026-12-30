plugins {
    kotlin("jvm") version "2.0.21"
    id("org.jetbrains.intellij.platform") version "2.2.1"
}

group = "mika.editor"
version = "0.1.0"
kotlin { jvmToolchain(21) }

repositories {
    mavenCentral()
    intellijPlatform { defaultRepositories() }
}

dependencies {
    intellijPlatform {
        val localIde = providers.environmentVariable("MIKA_IDE_HOME").orNull
        if (localIde == null) intellijIdeaCommunity("2024.3.7.1") else local(localIde)
    }
    // The 243 platform provides Kotlin and Gson. Do not ship duplicate classes.
    compileOnly("com.google.code.gson:gson:2.11.0")
    testImplementation("com.google.code.gson:gson:2.11.0")
    testImplementation(kotlin("stdlib"))
}

intellijPlatform {
    pluginConfiguration {
        ideaVersion {
            sinceBuild = "243.28141"
            untilBuild = "243.*"
        }
    }
}

val testAdapter by tasks.registering(JavaExec::class) {
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass = "mika.editor.BridgeTestKt"
}
tasks.check { dependsOn(testAdapter) }
tasks.processResources { from("../../LICENSE") { rename { "LICENSE.txt" } } }
