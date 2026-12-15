plugins {
    id("com.android.application")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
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
