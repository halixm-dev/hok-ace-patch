plugins {
    id("com.android.application")
    id("dev.flutter.flutter-gradle-plugin")
}

android {
    namespace = "dev.halixm.hokacepatcher.plugin.example"
    compileSdk = 36
    ndkVersion = "28.2.13676358"

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        applicationId = "dev.halixm.hokacepatcher.plugin.example"
        minSdk = 29
        targetSdk = 35
        versionCode = 1
        versionName = "1.0.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk {
            abiFilters += "arm64-v8a"
        }
    }

    packaging {
        jniLibs {
            excludes += listOf("lib/armeabi-v7a/**", "lib/x86/**", "lib/x86_64/**")
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

flutter {
    source = "../.."
}

// Stage libhokace_bridge.so into arm64-v8a when -PrustBridgeSo=<path> is passed (e.g. for
// RustWorkerProbeTest via :app:connectedDebugAndroidTest) without polluting tracked src/.
val rustBridgeSo = providers.gradleProperty("rustBridgeSo").orNull
if (!rustBridgeSo.isNullOrBlank()) {
    val soFile = file(rustBridgeSo)
    require(soFile.isFile) { "rustBridgeSo does not exist: $soFile" }
    val jniDir = layout.buildDirectory.dir("generated/rust-bridge-jniLibs")
    val stageRustBridge by tasks.registering(Sync::class) {
        from(soFile) {
            into("arm64-v8a")
            rename { "libhokace_bridge.so" }
        }
        into(jniDir)
    }
    android.sourceSets.getByName("main").jniLibs.setSrcDirs(listOf(jniDir.get().asFile))
    tasks.configureEach {
        if (name.startsWith("merge") && name.endsWith("JniLibFolders")) {
            dependsOn(stageRustBridge)
        }
    }
}

dependencies {
    // Match the AndroidX Test 1.3.0 train resolved on debugRuntimeClasspath via integration_test
    // so AGP consistent resolution accepts debugAndroidTestRuntimeClasspath.
    androidTestImplementation("androidx.test:runner:1.3.0")
    androidTestImplementation("androidx.test.ext:junit:1.1.2")
}
