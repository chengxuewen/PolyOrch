fn main() {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let vendor = format!("{manifest_dir}/../../vendor/quickjs");
    let csrc = format!("{manifest_dir}/csrc");
    let c_files = [
        "quickjs.c",
        "dtoa.c",
        "libregexp.c",
        "libunicode.c",
        "cutils.c",
    ];
    let mut build = cc::Build::new();
    for f in c_files {
        let path = format!("{vendor}/{f}");
        println!("cargo:rerun-if-changed={path}");
        build.file(path);
    }
    let shim = format!("{csrc}/polyorch_qjs.c");
    println!("cargo:rerun-if-changed={shim}");
    build.file(shim);
    build
        .include(&vendor)
        .include(&csrc)
        .define("_GNU_SOURCE", None)
        .define("CONFIG_VERSION", "\"2026-06-04\"")
        .flag_if_supported("-fwrapv")
        .warnings(false)
        .compile("quickjs_vendor");
}
