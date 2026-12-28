fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // Recording what a Mac plays uses a function that exists since macOS 14.2. Linked the normal
    // way, Sayso would not even start on older ones. `audio::system_audio` checks the version.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,CoreAudio");
    }
}
