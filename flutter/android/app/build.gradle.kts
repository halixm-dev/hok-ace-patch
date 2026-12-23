import java.security.MessageDigest

plugins {
    id("com.android.application")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

val engineAssets = layout.buildDirectory.dir("generated/engine-assets")
val stageEngineAssets by tasks.registering(Sync::class) {
    val repoRoot = file("../../..").canonicalFile
    val producerInputs = files(
        fileTree("src/main") { exclude("jniLibs/**") },
        fileTree("../../packages/hokace_android/android/src/main"),
        "build.gradle.kts",
        "../build.gradle.kts",
        "../settings.gradle.kts",
    )
    inputs.files(producerInputs)
    into(engineAssets)
    // AAPT otherwise decompresses .gz assets and strips their suffix, changing consumed bytes.
    // Python runtime (resources/runtime) and Python scripts (tools/*.py, app/apk_tools.py) are
    // intentionally omitted so the Flutter APK carries zero Python/Chaquopy payloads.
    from("../../../resources/catalog") { into("engine/catalog"); rename { "$it.payload" } }
    // Indonesian borrows every texture payload it does not re-draw from catalog/ beside it.
    from("../../../resources/catalog_id") { into("engine/catalog_id"); rename { "$it.payload" } }
    // This repo's sprite art for the regioned atlases, read from beside the catalogs.
    from("../../../resources/sprites") { into("engine/sprites"); rename { "$it.payload" } }
    // The strings data updates added after the catalog was built (catalog_supplement).
    from("../../../resources/catalog_supplement") { into("engine/catalog_supplement"); rename { "$it.payload" } }
    from("../../../resources/key") {
        into("engine/key")
        include("key.pk8", "cert.der")
        rename { "$it.payload" }
    }
    doLast {
        val root = engineAssets.get().asFile.resolve("engine")
        root.mkdirs()
        val hashes = sortedMapOf<String, String>()
        root.walkTopDown().filter { it.isFile && it.name != "manifest.json" }.forEach { file ->
            val hash = MessageDigest.getInstance("SHA-256")
            file.inputStream().use { stream ->
                val bytes = ByteArray(1024 * 1024)
                while (true) {
                    val count = stream.read(bytes)
                    if (count < 0) break
                    hash.update(bytes, 0, count)
                }
            }
            hashes[file.relativeTo(root).invariantSeparatorsPath.removeSuffix(".payload")] =
                hash.digest().joinToString("") { "%02x".format(it) }
        }
        val producerHashes = sortedMapOf<String, String>()
        producerInputs.files.filter { it.isFile }.forEach { source ->
            val hash = MessageDigest.getInstance("SHA-256")
            source.inputStream().use { stream ->
                val bytes = ByteArray(1024 * 1024)
                while (true) {
                    val count = stream.read(bytes)
                    if (count < 0) break
                    hash.update(bytes, 0, count)
                }
            }
            val canonical = source.canonicalFile
            val key = if (canonical.startsWith(repoRoot)) {
                canonical.relativeTo(repoRoot).invariantSeparatorsPath
            } else {
                source.name
            }
            producerHashes[key] = hash.digest().joinToString("") { "%02x".format(it) }
        }
        root.resolve("manifest.json").writeText(
            groovy.json.JsonOutput.toJson(
                mapOf(
                    "schema" to 1,
                    "files" to hashes,
                    "producer_inputs" to producerHashes,
                    "producer_scope" to "installed-apks-and-verified-engine",
                ),
            ),
        )
    }
}

val noticeAssets = layout.buildDirectory.dir("generated/notice-assets")
val stageNoticeAssets by tasks.registering(Sync::class) {
    into(noticeAssets)
    from("../../../resources/notices") {
        into("notices")
        include(
            "GPL-3.0.txt",
            "THIRD_PARTY.md",
            "Shizuku-API-MIT.txt",
            "Apache-2.0.txt",
            "Wireless-debugging-NOTICES.txt",
        )
    }
    from("../../../rust/hokace/oodle/NOTICE.md") { into("notices/oodle") }
    from("../../../rust/hokace/astcenc/NOTICE") { into("notices/astcenc") }
    from("../../../rust/hokace/codecs/src/astc/LICENSE-MIT") { into("notices/astc") }
    from("../../../rust/hokace/codecs/src/bc7/rustbcx") {
        into("notices/rustbcx")
        include("LICENSE", "NOTICE", "LICENSE-bc7enc_rdo.txt")
    }
}

android {
    namespace = "dev.halixm.hokacepatcher"
    compileSdk = 35
    ndkVersion = "28.2.13676358"

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        applicationId = "dev.halixm.hokacepatcher"
        // Fixed at 29 (must never fall below 28 for v3-only lineage signing, trap T4).
        minSdk = 29
        targetSdk = 35
        versionCode = flutter.versionCode
        versionName = flutter.versionName
        ndk {
            abiFilters += "arm64-v8a"
        }
    }

    packaging {
        jniLibs {
            excludes += listOf("lib/armeabi-v7a/**", "lib/x86/**", "lib/x86_64/**")
        }
    }

    val releaseStore = providers.environmentVariable("ANDROID_RELEASE_KEYSTORE").orNull
    if (releaseStore != null) {
        signingConfigs.create("privateRelease") {
            storeFile = file(releaseStore)
            storePassword = providers.environmentVariable("ANDROID_RELEASE_STORE_PASSWORD").get()
            keyAlias = providers.environmentVariable("ANDROID_RELEASE_KEY_ALIAS").get()
            keyPassword = providers.environmentVariable("ANDROID_RELEASE_KEY_PASSWORD").get()
        }
    }

    buildTypes {
        getByName("debug") {
            if (releaseStore != null) {
                signingConfig = signingConfigs.getByName("privateRelease")
            }
        }
        getByName("release") {
            isMinifyEnabled = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
            signingConfig = if (releaseStore != null) {
                signingConfigs.getByName("privateRelease")
            } else {
                signingConfigs.getByName("debug")
            }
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

// AGP 8 rejects Provider<Directory> in legacy sourceSets.assets.srcDir; task deps below guarantee staging.
android.sourceSets.getByName("main").assets.srcDir(engineAssets.get().asFile)
android.sourceSets.getByName("main").assets.srcDir(noticeAssets.get().asFile)
tasks.configureEach {
    if (name == "preBuild" || (name.startsWith("merge") && name.endsWith("Assets"))) {
        dependsOn(stageEngineAssets, stageNoticeAssets)
    }
}
