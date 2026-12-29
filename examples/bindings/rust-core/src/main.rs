use std::ffi::CString;

fn main() {
    let mut args = std::env::args().skip(1);
    let label = args.next().unwrap_or_else(|| "polyglot".to_string());
    let raw: i32 = args
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(150);
    let text = CString::new(label).expect("label must not contain NUL");
    let abi = polyglot_core::polyglot_core_abi_version();
    let score = polyglot_core::polyglot_core_score(text.as_ptr(), raw);
    println!("polyglot_core: abi={} score={}", abi, score);
}
