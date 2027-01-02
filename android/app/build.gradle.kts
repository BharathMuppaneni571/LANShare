plugins {
    alias(libs.plugins.android.application)
}

android {
    namespace = "com.breysonlabs.lanshare"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.breysonlabs.lanshare"
        minSdk = 26
        targetSdk = 36
        // the same version as the computer's app, from Cargo.toml
        val version = Regex("(?m)^version = \"(\\d+)\\.(\\d+)\\.(\\d+)\"").find(rootDir.resolve("../Cargo.toml").readText())!!.groupValues
        versionName = version.drop(1).joinToString(".")
        versionCode = version.drop(1).fold(0) { n, part -> n * 1000 + part.toInt() }
    }

    sourceSets["main"].assets.srcDir("../../assets/fonts") // Inter, which the computer's app uses too

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    lint {
        warningsAsErrors = true
        textReport = true
        disable += listOf("OldTargetApi", "GradleDependency", "AndroidGradlePluginVersion", "NewerVersionAvailable") // new versions come out all the time
    }
}

dependencies {
    implementation(project(":core"))
}
