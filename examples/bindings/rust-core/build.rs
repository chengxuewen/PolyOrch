use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let workspace = manifest_dir.parent().expect("rust-core has a parent workspace");
    let sdk = std::env::var("POLYORCH_CPP_UTIL_SDK")
        .map(PathBuf::from)
        .unwrap_or_else(|_| workspace.join(".polyorch/build/cpp_util/release/install"));
    let lib_dir = sdk.join("lib");
    let archive = lib_dir.join("libcpp_util.a");
    let header = sdk.join("include/cpp_util/cpp_util_c.h");
    println!("cargo:rerun-if-changed={}", archive.display());
    println!("cargo:rerun-if-changed={}", header.display());
    if !archive.is_file() {
        panic!(
            "cpp_util SDK archive missing at {}; run `polyorch pack target:cpp_util` or `polyorch build target:rust_core` first",
            archive.display()
        );
    }
    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-lib=static=cpp_util");
    if cfg!(target_os = "linux") {
        println!("cargo:rustc-link-lib=dylib=stdc++");
        println!("cargo:rustc-link-arg-cdylib=-Wl,-soname,libpolyglot_core.so.1");
    }
}
