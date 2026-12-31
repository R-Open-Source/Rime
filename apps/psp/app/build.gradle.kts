import java.awt.image.BufferedImage
import javax.imageio.ImageIO
import kotlin.math.*

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.compose.compiler)
}

android {
    namespace = "io.github.ayasukaran.rread.psp"
    compileSdk = 35

    defaultConfig {
        applicationId = "io.github.ayasukaran.rread.psp"
        minSdk = 35
        targetSdk = 35
        versionCode = 10
        versionName = "0.3.0"

        ndk { abiFilters.add("arm64-v8a") }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }
    kotlinOptions {
        jvmTarget = "11"
    }
    androidResources { ignoreAssetsPattern = "!.svn:!.git:.*:README.md:!*~" }
    buildFeatures {
        compose = true
    }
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
        assets.srcDirs("../../desktop/assets", layout.buildDirectory.dir("reader-sky"))
    }
}

// Seamless, still 2:1 sky for the single optional Stage. No camera or tracking.
val readerSky = tasks.register("readerSky") {
    val target = layout.buildDirectory.file("reader-sky/dusk.png")
    outputs.file(target)
    doLast {
        val path = target.get().asFile
        path.parentFile.mkdirs()
        val sky = BufferedImage(512, 256, BufferedImage.TYPE_INT_RGB)
        for (y in 0 until sky.height) for (x in 0 until sky.width) {
            val angle = x * 2 * PI / sky.width
            val elevation = (y - 128.0) / 128.0
            val band = exp(-((elevation + .018 * cos(angle * 3)).pow(2)) * 19)
            val dusk = band * (.5 + .5 * cos(angle))
            val red = (10 + band * 13 + dusk * 24).roundToInt()
            val green = (16 + band * 21 + dusk * 13).roundToInt()
            val blue = (32 + band * 32 + dusk * 7).roundToInt()
            sky.setRGB(x, y, (red shl 16) or (green shl 8) or blue)
        }
        ImageIO.write(sky, "png", path)
    }
}
tasks.named("preBuild") { dependsOn(readerSky) }

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(platform(libs.spatial.bom))
    implementation(libs.spatial.core)
    implementation(libs.spatial.ui.platform)
    implementation(libs.spatial.ui.foundation)
    implementation(libs.spatial.ui.design)
    implementation("androidx.activity:activity-compose:1.10.1")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.8.7")
    implementation("androidx.lifecycle:lifecycle-viewmodel-ktx:2.8.7")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
    implementation("net.java.dev.jna:jna:5.17.0@aar")
    testImplementation(libs.junit)
}

configurations.all {
    resolutionStrategy {
        exclude("androidx.compose.ui", "ui")
        exclude("androidx.compose.ui", "ui-graphics")
        exclude("androidx.compose.ui", "ui-text")
        exclude("androidx.compose.foundation", "foundation")
    }
}
