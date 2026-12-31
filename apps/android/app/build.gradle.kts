plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "io.github.ayasukaran.rread"
    compileSdk = 35
    defaultConfig {
        applicationId = namespace
        minSdk = 28
        targetSdk = 35
        versionCode = 10
        versionName = "0.3.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk { abiFilters.add(System.getenv("RIME_ANDROID_TEST_ABI") ?: "arm64-v8a") }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
    androidResources { ignoreAssetsPattern = "!.svn:!.git:.*:README.md:!*~" }
    buildFeatures { compose = true; buildConfig = true }
    sourceSets.getByName("androidTest").assets.srcDir("../../../tests/fixtures")
    flavorDimensions += "edition"
    productFlavors {
        create("online") { dimension = "edition" }
        create("offline") { dimension = "edition" }
    }
    for (edition in listOf("online", "offline")) {
        sourceSets.getByName(edition) {
            java.srcDirs("../../generated/android/$edition/uniffi", "../../android-shared/$edition")
            jniLibs.srcDir("../../generated/android/$edition/jniLibs")
            assets.srcDir("../../generated/android/$edition/assets")
        }
    }
    sourceSets.getByName("test").java.srcDir("../../android-shared/test")
    sourceSets.getByName("main") {
        java.srcDir("../../android-shared/src")
        res.srcDir("../../android-shared/res")
        assets.srcDirs("../../desktop/assets")
    }
}

dependencies {
    // Embedded, on-device QR reader. Keep the camera out of Offline and PICO.
    add("onlineImplementation", "com.journeyapps:zxing-android-embedded:4.3.0")
    add("onlineImplementation", "com.google.zxing:core:3.5.4")
    implementation(platform("androidx.compose:compose-bom:2025.05.01"))
    implementation("androidx.activity:activity-compose:1.10.1")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.8.7")
    implementation("androidx.lifecycle:lifecycle-viewmodel-ktx:2.8.7")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation(platform("androidx.compose:compose-bom:2025.05.01"))
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")

    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
    implementation("net.java.dev.jna:jna:5.17.0@aar")
}
