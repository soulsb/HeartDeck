plugins {
    id("com.android.application") version "9.5.0" apply false
}

// One version for the whole project: the apps are released together with the program.
val cargo = rootDir.resolve("../../Cargo.toml").readText()
val version = Regex("""(?m)^version = "(\d+)\.(\d+)\.(\d+)"""").find(cargo)!!
extra["versionName"] = version.groupValues.drop(1).joinToString(".")
extra["versionCode"] = version.groupValues.drop(1).fold(0) { sum, part -> sum * 1000 + part.toInt() }
