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
    let version_path = format!("{vendor}/VERSION");
    println!("cargo:rerun-if-changed={version_path}");
    let version = std::fs::read_to_string(&version_path)
        .expect("read vendor/quickjs/VERSION")
        .trim()
        .to_string();
    println!("cargo:rustc-env=POLYORCH_QUICKJS_VERSION={version}");
    println!("cargo:rustc-env=QJS_VERSION={version}");
    build
        .include(&vendor)
        .include(&csrc)
        .define("_GNU_SOURCE", None)
        .define("CONFIG_VERSION", format!("\"{}\"", version).as_str())
        .flag_if_supported("-fwrapv")
        .warnings(false)
        .compile("quickjs_vendor");
}
