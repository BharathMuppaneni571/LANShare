import javax.inject.Inject
import org.gradle.process.ExecOperations

plugins {
    alias(libs.plugins.android.application)
}

/** Builds LAN Share itself for phones, which needs Rust and Android's NDK. Without them the app still works with a computer, only not without one, so a release needs them. */
abstract class BuildServer @Inject constructor(private val exec: ExecOperations) : DefaultTask() {
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val sources: ConfigurableFileCollection
    @get:Input abstract val cargo: Property<String> // empty without Rust
    @get:Input abstract val required: Property<Boolean>
    @get:Internal abstract val repo: DirectoryProperty
    @get:Internal abstract val ndk: DirectoryProperty
    @get:OutputDirectory abstract val out: DirectoryProperty

    @TaskAction fun build() {
        out.get().asFile.run { deleteRecursively(); mkdirs() }
        if (cargo.get().isEmpty()) return missing("Rust")
        val ndkDir = ndk.orNull?.asFile ?: return missing("Android's NDK")
        val tools = ndkDir.resolve("toolchains/llvm/prebuilt").listFiles()?.singleOrNull { it.isDirectory }?.resolve("bin")
            ?: return missing("The NDK's toolchain")
        val end = if (File.separatorChar == '\\') ".cmd" else ""
        for ((abi, target, clang) in listOf(
            Triple("arm64-v8a", "aarch64-linux-android", "aarch64-linux-android26-clang"),
            Triple("armeabi-v7a", "armv7-linux-androideabi", "armv7a-linux-androideabi26-clang"),
            Triple("x86_64", "x86_64-linux-android", "x86_64-linux-android26-clang"),
        )) {
            exec.exec {
                workingDir = repo.get().asFile
                environment("CARGO_TARGET_${target.uppercase().replace('-', '_')}_LINKER", tools.resolve(clang + end).path)
                commandLine(cargo.get(), "build", "--release", "--locked", "--target", target)
            }
            // a program, but Android only unpacks and runs files with such a name
            repo.get().asFile.resolve("target/$target/release/lanshare").copyTo(out.get().asFile.resolve("$abi/liblanshare.so"))
        }
    }

    private fun missing(what: String) {
        val message = "$what isn't installed, so this app can't share without a computer. See android/README.md"
        if (required.get()) throw GradleException(message)
        logger.warn("warning: $message")
    }
}

android {
    namespace = "com.breysonlabs.lanshare"
    compileSdk = 37
    ndkVersion = "29.0.14206865"

    defaultConfig {
        applicationId = "com.breysonlabs.lanshare"
        minSdk = 26
        targetSdk = 36
        // the same version as the computer's app, from Cargo.toml
        val version = Regex("(?m)^version = \"(\\d+)\\.(\\d+)\\.(\\d+)\"").find(rootDir.resolve("../Cargo.toml").readText())!!.groupValues
        versionName = version.drop(1).joinToString(".")
        versionCode = version.drop(1).fold(0) { n, part -> n * 1000 + part.toInt() }
    }

    sourceSets["main"].assets.directories += "../../assets/fonts" // Inter, which the computer's app uses too

    packaging {
        jniLibs.useLegacyPackaging = true // unpacked when it's installed, so that it can run
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    lint {
        warningsAsErrors = true
        disable += listOf("OldTargetApi", "GradleDependency", "AndroidGradlePluginVersion", "NewerVersionAvailable") // new versions come out all the time
    }
}

androidComponents {
    val rust = System.getenv("PATH").split(File.pathSeparator).plus(System.getProperty("user.home") + "/.cargo/bin")
        .firstNotNullOfOrNull { dir -> listOf("cargo", "cargo.exe").map { File(dir, it) }.find(File::canExecute) }
    val ndkDir = try { sdkComponents.ndkDirectory.orNull } catch (_: Throwable) { null }
    onVariants { variant ->
        val server = tasks.register<BuildServer>("build${variant.name.replaceFirstChar(Char::uppercase)}Server") {
            required = variant.buildType == "release"
            repo = rootDir.parentFile
            ndkDir?.let { ndk.set(it) }
            cargo = rust?.path.orEmpty()
            sources.from(rootDir.parentFile.resolve("src"), rootDir.parentFile.resolve("Cargo.toml"), rootDir.parentFile.resolve("Cargo.lock"), rootDir.parentFile.resolve("build.rs"))
        }
        variant.sources.jniLibs?.addGeneratedSourceDirectory(server, BuildServer::out)
    }
}

dependencies {
    implementation(project(":core"))
}
