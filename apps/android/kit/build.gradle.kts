// What the app knows without a screen: the contract's types, the calls, the feed and the chat store. It is plain
// Kotlin, so its tests run on the computer in seconds, with no Android phone.
plugins {
    alias(libs.plugins.kotlin.jvm)
    alias(libs.plugins.kotlin.serialization)
}

kotlin {
    jvmToolchain(17)
}

dependencies {
    api(libs.coroutines.core)
    api(libs.serialization.json)
    implementation(libs.okhttp)
    testImplementation(kotlin("test"))
    testImplementation(libs.coroutines.test)
    testImplementation(libs.junit)
    testRuntimeOnly(libs.junit.launcher)
}

tasks.test {
    useJUnitPlatform()
    // The feed both other readers of the contract are held to.
    val sample = rootDir.resolve("../ios/OrbKit/Tests/OrbKitTests/events.jsonl")
    inputs.file(sample)
    systemProperty("sample.feed", sample.path)
}
