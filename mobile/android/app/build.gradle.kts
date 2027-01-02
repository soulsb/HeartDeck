plugins {
    id("com.android.application")
}

android {
    namespace = "io.github.soulsb.heartdeck"
    compileSdk = 37

    defaultConfig {
        // The same for the phone and the watch, as Google Play expects.
        applicationId = "io.github.soulsb.heartdeck"
        minSdk = 29
        targetSdk = 36
        versionCode = rootProject.extra["versionCode"] as Int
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
        // Older phones skip attributes that they do not know, and nothing here depends on them.
        disable += "UnusedAttribute"
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.16.0")
    implementation("com.squareup.okhttp3:okhttp:5.5.1")
    implementation("com.journeyapps:zxing-android-embedded:4.3.0")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20250517")
}
