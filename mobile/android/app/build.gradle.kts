plugins {
    id("com.android.application")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

// Release signing comes from the environment, like the Tauri app's
// (docs/android.md). Without it, release builds use the debug key: fine for
// testing, not for a store.
val keystorePath: String? = System.getenv("KERNTEX_KEYSTORE_PATH")?.takeIf { it.isNotBlank() }

android {
    namespace = "io.github.nicolasasauer.kerntex_mobile"
    compileSdk = flutter.compileSdkVersion
    ndkVersion = flutter.ndkVersion

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        // Its own id while the shell is experimental: it installs next to the
        // released app (io.github.nicolasasauer.kerntex) and never replaces it.
        applicationId = "io.github.nicolasasauer.kerntex.flutter"
        // Android 7, as the Tauri app and the bundled Tectonic and Git.
        minSdk = 24
        targetSdk = flutter.targetSdkVersion
        versionCode = flutter.versionCode
        versionName = flutter.versionName
    }

    signingConfigs {
        if (keystorePath != null) {
            create("release") {
                storeFile = file(keystorePath)
                storePassword = System.getenv("KERNTEX_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("KERNTEX_KEY_ALIAS")
                keyPassword = System.getenv("KERNTEX_KEY_PASSWORD") ?: System.getenv("KERNTEX_KEYSTORE_PASSWORD")
            }
        }
    }

    // Tectonic and Git ship as executables named lib*.so; Android can only run
    // them when they are unpacked to the native library folder. The core also
    // finds that folder through its own unpacked library (src-tauri/src/mobile.rs).
    packaging {
        jniLibs {
            useLegacyPackaging = true
        }
    }

    buildTypes {
        release {
            signingConfig = signingConfigs.getByName(if (keystorePath != null) "release" else "debug")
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
