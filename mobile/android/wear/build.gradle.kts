plugins {
    id("com.android.application")
}

android {
    namespace = "io.github.soulsb.heartdeck.wear"
    compileSdk = 36

    defaultConfig {
        // The same for the phone and the watch, as Google Play expects.
        applicationId = "io.github.soulsb.heartdeck"
        minSdk = 30
        targetSdk = 36
        versionCode = rootProject.extra["versionCode"] as Int + 500_000_000
        versionName = rootProject.extra["versionName"] as String
    }
    buildFeatures { buildConfig = true }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    // Without the key from the secrets of the repository the app is signed for tests only, and
    // such an app cannot be updated later.
    val keys = System.getenv("ANDROID_KEYSTORE")?.takeIf { it.isNotEmpty() }
    signingConfigs {
        if (keys != null) {
            create("release") {
                storeFile = file(keys)
                storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
                keyAlias = "heartdeck"
                keyPassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
            }
        }
    }
    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
            signingConfig = signingConfigs.getByName(if (keys != null) "release" else "debug")
        }
    }
    lint {
        warningsAsErrors = true
        // New versions appear every week, and that is no reason for a failed check.
        disable += setOf("GradleDependency", "AndroidGradlePluginVersion", "NewerVersionAvailable", "OldTargetApi")
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.16.0")
}
