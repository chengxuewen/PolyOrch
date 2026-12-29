use std::ffi::{c_char, c_int, c_uint};

extern "C" {
    fn cpp_util_clamp(value: c_int, lo: c_int, hi: c_int) -> c_int;
    fn cpp_util_stable_hash(text: *const c_char) -> c_uint;
}

pub const ABI_VERSION: c_uint = 1;
const EMPTY_LABEL: &[u8] = b"\0";

#[no_mangle]
pub extern "C" fn polyglot_core_abi_version() -> c_uint {
    ABI_VERSION
}

#[no_mangle]
pub extern "C" fn polyglot_core_score(label: *const c_char, raw: c_int) -> c_uint {
    let hash = unsafe {
        let text = if label.is_null() {
            EMPTY_LABEL.as_ptr() as *const c_char
        } else {
            label
        };
        cpp_util_stable_hash(text)
    };
    let clamped = unsafe { cpp_util_clamp(raw, 0, 100) } as u32;
    hash.wrapping_add(clamped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    #[test]
    fn abi_version_is_one() {
        assert_eq!(polyglot_core_abi_version(), 1);
    }

    #[test]
    fn deterministic_score_and_clamp() {
        let label = CString::new("polyglot").unwrap();
        assert_eq!(polyglot_core_score(label.as_ptr(), 150), 2966450979);
        assert_eq!(polyglot_core_score(label.as_ptr(), 50), 2966450929);
        assert_eq!(polyglot_core_score(label.as_ptr(), -5), 2966450879);
    }

    #[test]
    fn null_and_empty_labels_are_equivalent() {
        let empty = CString::new("").unwrap();
        assert_eq!(
            polyglot_core_score(std::ptr::null(), -5),
            polyglot_core_score(empty.as_ptr(), -5)
        );
        assert_eq!(polyglot_core_score(std::ptr::null(), -5), 2166136261);
    }

    #[test]
    fn utf8_label_is_hashed_by_bytes() {
        let label = CString::new("café").unwrap();
        assert_eq!(polyglot_core_score(label.as_ptr(), 150), 2821410989);
    }
}
