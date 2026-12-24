//! Compiles the script engine for custom sources (vendor/quickjs/README.md) and the bridge to the
//! audio encoders of Windows (vendor/encode).
fn main() {
    println!("cargo:rerun-if-changed=vendor/quickjs");
    println!("cargo:rerun-if-changed=build.rs");
    cc::Build::new()
        .files(["vendor/quickjs/quickjs-amalgam.c", "vendor/quickjs/shim.c"])
        .include("vendor/quickjs")
        .define("_GNU_SOURCE", None)
        .define("NDEBUG", None)
        // Also in debug builds: unoptimised, the interpreter is slow and needs far more stack.
        .opt_level(2)
        .debug(false)
        .warnings(false)
        .flag_if_supported("-fno-strict-aliasing")
        .flag_if_supported("-funsigned-char")
        .compile("lxquickjs");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        println!("cargo:rerun-if-changed=vendor/encode");
        cc::Build::new()
            .cpp(true)
            .cpp_link_stdlib(None)
            .files(["vendor/encode/encode.cpp", "vendor/encode/listen.cpp"])
            .flag_if_supported("-fno-exceptions")
            .flag_if_supported("-fno-rtti")
            .opt_level(2)
            .debug(false)
            .warnings(false)
            .compile("lxencode");
        println!("cargo:rustc-link-lib=ole32");
    }
}
