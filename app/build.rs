fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/studio_web.m");
        println!("cargo:rerun-if-changed=src/system_fonts.m");
        cc::Build::new()
            .file("src/studio_web.m")
            .file("src/system_fonts.m")
            .flag("-fobjc-arc")
            .compile("studio_web");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=WebKit");
        println!("cargo:rustc-link-lib=framework=CoreText");
        println!("cargo:rustc-link-lib=framework=UniformTypeIdentifiers");
    }
}
