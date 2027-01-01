import java.util.Properties

plugins {
    id("com.android.application")
}

// The upload key lives outside the repository: ~/.android/carterware-upload.properties holds
// storeFile, storePassword, keyAlias and keyPassword. Without it, release builds are unsigned.
val uploadKey = Properties().apply {
    val file = File(System.getProperty("user.home"), ".android/carterware-upload.properties")
    if (file.exists()) file.inputStream().use { load(it) }
}

// versionName follows the Cargo workspace version; versionCode is major*10000 + minor*100 + patch.
val workspaceVersion: String = File(rootDir, "../../../Cargo.toml").readLines()
    .dropWhile { !it.startsWith("[workspace.package]") }
    .firstOrNull { it.trim().startsWith("version") }
    ?.substringAfter('"')?.substringBefore('"') ?: "0.0.0"
val versionParts = workspaceVersion.split('.').map { it.toIntOrNull() ?: 0 } + listOf(0, 0, 0)

android {
    namespace = "com.carterware.cartercanvas"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.carterware.cartercanvas"
        minSdk = 30
        targetSdk = 36
        versionCode = versionParts[0] * 10000 + versionParts[1] * 100 + versionParts[2]
        versionName = workspaceVersion
        ndk {
            abiFilters += listOf("arm64-v8a")
        }
    }

    signingConfigs {
        if (uploadKey.containsKey("storeFile")) {
            create("upload") {
                storeFile = File(uploadKey.getProperty("storeFile"))
                storePassword = uploadKey.getProperty("storePassword")
                keyAlias = uploadKey.getProperty("keyAlias")
                keyPassword = uploadKey.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.findByName("upload")
        }
    }

    buildFeatures {
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
    }
}

dependencies {
    implementation("com.android.billingclient:billing:9.2.1")
    implementation("androidx.core:core:1.17.0")
}
