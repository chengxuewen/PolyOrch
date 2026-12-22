//! Embedded pinned official Bellard QuickJS (`VERSION`) runner shim.
//!
//! The Phase 0a slice links the vendored, statically compiled engine and exposes
//! a minimal eval seam; the full task runtime/host API lands in T1A-5.

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int};
use std::ptr;

#[repr(C)]
struct PoQjs {
    _private: [u8; 0],
}

extern "C" {
    fn po_qjs_version() -> *const c_char;
    fn po_qjs_new(memory_limit: usize, stack_limit: usize) -> *mut PoQjs;
    fn po_qjs_free(q: *mut PoQjs);
    fn po_qjs_eval(
        q: *mut PoQjs,
        src: *const c_char,
        len: usize,
        filename: *const c_char,
        out: *mut *mut c_char,
        err: *mut *mut c_char,
    ) -> c_int;
    fn po_qjs_eval_bridge(
        q: *mut PoQjs,
        src: *const c_char,
        len: usize,
        filename: *const c_char,
        out: *mut *mut c_char,
        err: *mut *mut c_char,
    ) -> c_int;
    fn po_qjs_free_str(p: *mut c_char);
}

/// Embedded QuickJS snapshot version.
pub fn engine_version() -> &'static str {
    unsafe {
        CStr::from_ptr(po_qjs_version())
            .to_str()
            .unwrap_or("unknown")
    }
}

/// Minimal isolated QuickJS runtime for Phase 0a smoke/security checks.
pub struct Engine {
    raw: *mut PoQjs,
}

impl Engine {
    pub fn new(memory_limit: usize, stack_limit: usize) -> Result<Self, String> {
        let raw = unsafe { po_qjs_new(memory_limit, stack_limit) };
        if raw.is_null() {
            return Err("failed to create QuickJS runtime".to_string());
        }
        Ok(Self { raw })
    }

    pub fn eval(&mut self, source: &str, filename: &str) -> Result<String, String> {
        self.eval_inner(source, filename, false)
    }

    pub fn eval_bridge(&mut self, source: &str, filename: &str) -> Result<String, String> {
        self.eval_inner(source, filename, true)
    }

    fn eval_inner(&mut self, source: &str, filename: &str, bridge: bool) -> Result<String, String> {
        let src = CString::new(source).map_err(|_| "source contains NUL byte".to_string())?;
        let fname = CString::new(filename).map_err(|_| "filename contains NUL byte".to_string())?;
        let mut out: *mut c_char = ptr::null_mut();
        let mut err: *mut c_char = ptr::null_mut();
        let rc = unsafe {
            if bridge {
                po_qjs_eval_bridge(
                    self.raw,
                    src.as_ptr(),
                    source.len(),
                    fname.as_ptr(),
                    &mut out,
                    &mut err,
                )
            } else {
                po_qjs_eval(
                    self.raw,
                    src.as_ptr(),
                    source.len(),
                    fname.as_ptr(),
                    &mut out,
                    &mut err,
                )
            }
        };
        let result = if rc == 0 {
            Ok(unsafe { c_str_to_string(out) }.unwrap_or_default())
        } else {
            Err(unsafe { c_str_to_string(err) }.unwrap_or_else(|| "unsupported error".to_string()))
        };
        unsafe {
            if !out.is_null() {
                po_qjs_free_str(out);
            }
            if !err.is_null() {
                po_qjs_free_str(err);
            }
        }
        result
    }
}

unsafe fn c_str_to_string(p: *mut c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let s = CStr::from_ptr(p).to_string_lossy().into_owned();
    Some(s)
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { po_qjs_free(self.raw) };
    }
}

// The raw QuickJS handle is not synchronized; a single Engine is used by one thread.
unsafe impl Send for Engine {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_reports_pinned_snapshot() {
        assert_eq!(engine_version(), env!("POLYORCH_QUICKJS_VERSION"));
    }

    #[test]
    fn engine_evaluates_basic_js() {
        let mut e = Engine::new(256 * 1024, 256 * 1024).expect("runtime");
        assert_eq!(e.eval("1+2", "smoke.js").unwrap(), "3");
        assert_eq!(e.eval("'a' + 'b'", "smoke.js").unwrap(), "ab");
        let err = e.eval("throw new Error('boom')", "smoke.js").unwrap_err();
        assert!(err.contains("boom"), "unexpected error: {err}");
    }

    #[test]
    fn engine_has_no_std_or_os_modules() {
        let mut e = Engine::new(256 * 1024, 256 * 1024).expect("runtime");
        assert!(e.eval("typeof std", "smoke.js").unwrap() == "undefined");
        assert!(e.eval("typeof os", "smoke.js").unwrap() == "undefined");
    }

    #[test]
    fn engine_host_bridge_stub_is_present() {
        let mut e = Engine::new(256 * 1024, 256 * 1024).expect("runtime");
        assert_eq!(
            e.eval_bridge("polyorch.task.id", "bridge.js").unwrap(),
            "fuzz"
        );
        assert_eq!(
            e.eval_bridge("polyorch.log('x'), 'ok'", "bridge.js")
                .unwrap(),
            "ok"
        );
    }
}
