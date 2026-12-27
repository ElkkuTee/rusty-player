plugins {
    id("com.android.application")
}

// packaging/android.sh builds the Rust library first and passes these in.
fun given(name: String) = providers.gradleProperty(name).get()

val version = Regex("""(?m)^version = "(\d+)\.(\d+)\.(\d+)"""")
    .find(rootProject.file("../app/Cargo.toml").readText())!!
    .groupValues.drop(1).map { it.toInt() }
val keystore = System.getenv("ANDROID_KEYSTORE")

android {
    namespace = "io.github.elkkutee.rustyplayer"
    compileSdk = 36

    defaultConfig {
        applicationId = "io.github.elkkutee.rustyplayer"
        minSdk = 26
        targetSdk = 36
        versionCode = version[0] * 10000 + version[1] * 100 + version[2]
        versionName = version.joinToString(".")
    }

    signingConfigs {
        if (keystore != null) {
            create("release") {
                storeFile = file(keystore)
                storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
                keyAlias = "rusty-player"
                keyPassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.findByName("release")
        }
        debug { applicationIdSuffix = ".debug" }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    sourceSets.getByName("main") {
        jniLibs.srcDirs(given("jniDir"))
        val mobile = File(given("gpuiMobile"), "src")
        java.srcDirs(
            File(mobile, "android/java"),
            File(mobile, "packages/clipboard/java"),
        )
        assets.srcDirs(given("assetsDir"))
    }

    androidResources.noCompress += "ttf"
    packaging.jniLibs.keepDebugSymbols += "**/librusty_player.so"

    lint {
        abortOnError = false
        checkReleaseBuilds = false
    }
}

dependencies {
    implementation("androidx.core:core:1.12.0")
    implementation("androidx.core:core-splashscreen:1.0.1")
}
