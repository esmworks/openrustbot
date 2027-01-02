import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.google.services) apply false
}

// Notices come through Firebase, whose project belongs to whoever releases the app: without its file the app is built
// all the same, and works without notices.
if (file("google-services.json").exists()) apply(plugin = libs.plugins.google.services.get().pluginId)

// One version for everything the project releases; the server says the oldest app it talks to by it.
val version = Regex("(?m)^version = \"(\\d+)\\.(\\d+)\\.(\\d+)\"").find(providers.fileContents(layout.settingsDirectory.file("../../Cargo.toml")).asText.get())!!

android {
    namespace = "com.openrustbot.phone"
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }

    defaultConfig {
        applicationId = "com.openrustbot.phone"
        minSdk = 28
        targetSdk = 37
        versionName = version.destructured.toList().joinToString(".")
        versionCode = version.destructured.toList().fold(0) { all, part -> all * 1000 + part.toInt() }.coerceAtLeast(1)
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    androidResources {
        generateLocaleConfig = true
    }

    // The figures a bot can be, read from where every app's are kept.
    sourceSets.named("main") {
        assets.directories.add(layout.settingsDirectory.dir("../../assets/mascots").asFile.path)
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_17
    }
}

dependencies {
    implementation(project(":kit"))
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.foundation)
    implementation(libs.compose.material3)
    implementation(libs.activity.compose)
    implementation(libs.core.ktx)
    implementation(libs.lifecycle.runtime.compose)
    implementation(libs.lifecycle.process)
    implementation(libs.coroutines.android)
    implementation(libs.code.scanner)
    implementation(libs.firebase.messaging)
}
