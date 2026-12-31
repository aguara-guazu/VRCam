import java.io.ByteArrayOutputStream
import javax.inject.Inject

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

/**
 * Builds the tracking engine (`slam/`), which is written in Rust, for each kind
 * of processor. It needs `cargo` and, once, for each target:
 * `rustup target add aarch64-linux-android x86_64-linux-android`.
 */
abstract class BuildSlam : DefaultTask() {
    @get:Inject abstract val exec: ExecOperations
    @get:Inject abstract val files: FileSystemOperations

    @get:InputFiles
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val sources: ConfigurableFileCollection

    /** The target of Rust for each name that Android gives to a processor. */
    @get:Input abstract val targets: MapProperty<String, String>
    @get:Input abstract val api: Property<Int>
    @get:Internal abstract val folder: DirectoryProperty
    @get:Internal abstract val ndk: DirectoryProperty
    @get:Internal abstract val work: DirectoryProperty
    @get:OutputDirectory abstract val output: DirectoryProperty

    @TaskAction
    fun build() {
        // One folder, with the name of the system this runs on.
        val tools = ndk.get().dir("toolchains/llvm/prebuilt").asFile.listFiles().orEmpty().single { it.isDirectory }.resolve("bin")
        val clang = listOf("clang.exe", "clang").map(tools::resolve).first { it.exists() }
        val said = ByteArrayOutputStream()
        val result = exec.exec {
            workingDir = folder.get().asFile
            commandLine(listOf("cargo", "build", "--lib", "--release", "--locked", "--features", "android") + targets.get().values.flatMap { listOf("--target", it) })
            environment("CARGO_TARGET_DIR", work.get().asFile.path)
            for (target in targets.get().values) {
                val name = "CARGO_TARGET_${target.uppercase().replace('-', '_')}"
                environment("${name}_LINKER", clang.path)
                // The newest phones read the memory in pages of 16 KB.
                environment("${name}_RUSTFLAGS", "-Clink-arg=--target=$target${api.get()} -Clink-arg=-Wl,-z,max-page-size=16384")
            }
            errorOutput = said
            isIgnoreExitValue = true
        }
        if (result.exitValue != 0) throw GradleException("The tracking engine could not be built:\n$said")
        files.sync {
            for ((abi, target) in targets.get()) from(work.file("$target/release/libvrcam_slam.so")) { into(abi) }
            into(output)
        }
    }
}

android {
    namespace = "app.vrcam.phone"
    ndkVersion = "30.0.16248370"
    compileSdk {
        version = release(37) {
            minorApiLevel = 2
        }
    }

    defaultConfig {
        applicationId = "app.vrcam.phone"
        minSdk = 29
        // From 37 on, the local network needs a permission of its own.
        targetSdk = 36
        // The one thing to change for a new version. The number that Android compares comes from it.
        versionName = "0.2.0"
        versionCode = versionName!!.split('.').map(String::toInt).let { (a, b, c) -> a * 1_000_000 + b * 1_000 + c }
    }

    androidResources {
        generateLocaleConfig = true
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    // The key that signs what is given to others is not in the repository: the
    // workflow of GitHub that publishes a version takes it from its secrets.
    // Without it, the release build is left without a signature.
    val keys = System.getenv("VRCAM_KEYSTORE")
    if (!keys.isNullOrEmpty()) {
        signingConfigs.create("release") {
            storeFile = File(keys)
            storePassword = System.getenv("VRCAM_KEYSTORE_PASSWORD")
            keyAlias = System.getenv("VRCAM_KEY_ALIAS")
            keyPassword = System.getenv("VRCAM_KEYSTORE_PASSWORD")
        }
    }

    buildTypes {
        release {
            signingConfig = signingConfigs.findByName("release")
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    testOptions {
        unitTests.all {
            it.testLogging {
                events("failed", "skipped", "standardOut")
                exceptionFormat = org.gradle.api.tasks.testing.logging.TestExceptionFormat.FULL
            }
            it.maxParallelForks = 3
        }
    }

    lint {
        abortOnError = true
        // See `targetSdk`.
        disable += "OldTargetApi"
    }
}

androidComponents {
    val slam = tasks.register<BuildSlam>("buildSlam") {
        folder = rootProject.layout.projectDirectory.dir("../slam")
        sources.from(folder.dir("src"), folder.file("Cargo.toml"), folder.file("Cargo.lock"))
        targets = mapOf("arm64-v8a" to "aarch64-linux-android", "x86_64" to "x86_64-linux-android")
        api = android.defaultConfig.minSdk
        ndk = sdkComponents.ndkDirectory
        // Its own folder takes some hundred megabytes: whoever keeps them in
        // another place has it there too.
        work = providers.environmentVariable("CARGO_TARGET_DIR").map { File(it) }.let(layout::dir).orElse(layout.buildDirectory.dir("slam"))
    }
    onVariants { it.sources.jniLibs?.addGeneratedSourceDirectory(slam, BuildSlam::output) }
}

dependencies {
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.foundation)
    implementation(libs.compose.material3)
    implementation(libs.activity.compose)
    implementation(libs.arcore)
    implementation(libs.zxing)
    testImplementation(libs.junit)
    testImplementation(libs.json)
}
