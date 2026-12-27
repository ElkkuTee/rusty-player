plugins {
    id("com.android.application") version "9.1.0" apply false
}

// packaging/android.sh keeps the build output next to Cargo's, outside a synced folder.
val out = providers.gradleProperty("outDir").orNull
if (out != null) {
    allprojects { layout.buildDirectory.set(File(out, project.name)) }
}
