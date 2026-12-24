//! Terminal/session ownership, panic hooks, and signal guards for the full-screen TUI.

use std::cell::Cell;
use std::io::{self, Write};
use std::panic;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Once, OnceLock};

use ratatui::crossterm::terminal::{disable_raw_mode, enable_raw_mode};

use crate::tui::sanitize_terminal_text;
use crate::tui_exec::signal_active_child;

pub(crate) static TERMINATE_REQUESTED: AtomicI32 = AtomicI32::new(0);
pub(crate) static PANIC_ACTIVE: AtomicBool = AtomicBool::new(false);
pub(crate) static PANIC_RAW: AtomicBool = AtomicBool::new(false);
pub(crate) static PANIC_ALT: AtomicBool = AtomicBool::new(false);
pub(crate) static PANIC_MOUSE: AtomicBool = AtomicBool::new(false);
pub(crate) static PANIC_HOOK: Once = Once::new();
pub(crate) static ORIGINAL_TERMIOS: OnceLock<libc::termios> = OnceLock::new();
pub(crate) static SUSPEND_REQUESTED: AtomicBool = AtomicBool::new(false);

thread_local! {
    pub(crate) static IS_UI_THREAD: Cell<bool> = const { Cell::new(false) };
}

pub(crate) static TERM_ENTER_ALT: &[u8] = b"\x1b[?1049h";
pub(crate) static TERM_LEAVE_ALT: &[u8] = b"\x1b[?1049l";
pub(crate) static TERM_HIDE_CURSOR: &[u8] = b"\x1b[?25l";
pub(crate) static TERM_SHOW_CURSOR: &[u8] = b"\x1b[?25h";
pub(crate) static MOUSE_ENABLE: &[u8] = b"\x1b[?1000h\x1b[?1002h\x1b[?1015h\x1b[?1006h";
pub(crate) static MOUSE_DISABLE: &[u8] = b"\x1b[?1006l\x1b[?1015l\x1b[?1002l\x1b[?1000l";
pub(crate) static MOUSE_FIRST_ENABLE: &[u8] = b"\x1b[?1000h";

pub(crate) fn debug_hook_enabled_with(
    name: &str,
    debug_build: bool,
    mut lookup: impl FnMut(&str) -> bool,
) -> bool {
    debug_build && lookup(name)
}

pub(crate) fn debug_hook_enabled(name: &str) -> bool {
    debug_hook_enabled_with(name, cfg!(debug_assertions), |key| {
        std::env::var_os(key).is_some()
    })
}

pub(crate) trait TerminalOps {
    fn enable_raw(&mut self) -> io::Result<()>;
    fn disable_raw(&mut self) -> io::Result<()>;
    fn enter_alt(&mut self) -> io::Result<()>;
    fn leave_alt(&mut self) -> io::Result<()>;
    fn hide_cursor(&mut self) -> io::Result<()>;
    fn show_cursor(&mut self) -> io::Result<()>;
    fn enable_mouse(&mut self) -> io::Result<()>;
    fn disable_mouse(&mut self) -> io::Result<()>;
    fn disarm_panic(&mut self) {}
}

pub(crate) struct RealOps;

pub(crate) fn write_stdout(bytes: &[u8]) -> io::Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(bytes)?;
    out.flush()
}

impl TerminalOps for RealOps {
    fn enable_raw(&mut self) -> io::Result<()> {
        let mut term: libc::termios = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(libc::STDIN_FILENO, &mut term) } == 0 {
            let _ = ORIGINAL_TERMIOS.set(term);
        }
        enable_raw_mode()?;
        PANIC_RAW.store(true, Ordering::SeqCst);
        PANIC_ACTIVE.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn disable_raw(&mut self) -> io::Result<()> {
        let result = disable_raw_mode();
        if let Some(term) = ORIGINAL_TERMIOS.get() {
            unsafe {
                libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, term);
            }
        }
        PANIC_RAW.store(false, Ordering::SeqCst);
        result
    }

    fn enter_alt(&mut self) -> io::Result<()> {
        write_stdout(TERM_ENTER_ALT)?;
        PANIC_ALT.store(true, Ordering::SeqCst);
        PANIC_ACTIVE.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn leave_alt(&mut self) -> io::Result<()> {
        let result = write_stdout(TERM_LEAVE_ALT);
        PANIC_ALT.store(false, Ordering::SeqCst);
        result
    }

    fn hide_cursor(&mut self) -> io::Result<()> {
        write_stdout(TERM_HIDE_CURSOR)?;
        PANIC_ACTIVE.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn show_cursor(&mut self) -> io::Result<()> {
        write_stdout(TERM_SHOW_CURSOR)
    }

    fn enable_mouse(&mut self) -> io::Result<()> {
        if debug_hook_enabled("POLYORCH_TUI_TEST_MOUSE_FAIL") {
            write_stdout(MOUSE_FIRST_ENABLE)?;
            return Err(io::Error::other("simulated mouse capture failure"));
        }
        write_stdout(MOUSE_ENABLE)?;
        PANIC_MOUSE.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn disable_mouse(&mut self) -> io::Result<()> {
        let result = write_stdout(MOUSE_DISABLE);
        PANIC_MOUSE.store(false, Ordering::SeqCst);
        result
    }

    fn disarm_panic(&mut self) {
        PANIC_ACTIVE.store(false, Ordering::SeqCst);
        PANIC_RAW.store(false, Ordering::SeqCst);
        PANIC_ALT.store(false, Ordering::SeqCst);
        PANIC_MOUSE.store(false, Ordering::SeqCst);
    }
}

pub(crate) struct TerminalSession<O: TerminalOps = RealOps> {
    ops: O,
    raw: bool,
    alt: bool,
    cursor_hidden: bool,
    mouse: bool,
    mouse_failed: bool,
    restored: bool,
}

impl<O: TerminalOps> TerminalSession<O> {
    pub(crate) fn enter_with(ops: O, mouse_requested: bool) -> io::Result<Self> {
        let mut session = Self {
            ops,
            raw: false,
            alt: false,
            cursor_hidden: false,
            mouse: false,
            mouse_failed: false,
            restored: false,
        };
        if let Err(error) = session.ops.enable_raw() {
            session.restore();
            return Err(error);
        }
        session.raw = true;
        if let Err(error) = session.ops.enter_alt() {
            session.restore();
            return Err(error);
        }
        session.alt = true;
        if let Err(error) = session.ops.hide_cursor() {
            session.restore();
            return Err(error);
        }
        session.cursor_hidden = true;
        if mouse_requested {
            if session.ops.enable_mouse().is_ok() {
                session.mouse = true;
            } else {
                let _ = session.ops.disable_mouse();
                session.mouse_failed = true;
            }
        }
        Ok(session)
    }

    pub(crate) fn mouse_enabled(&self) -> bool {
        self.mouse
    }

    pub(crate) fn mouse_failed(&self) -> bool {
        self.mouse_failed
    }

    pub(crate) fn restore(&mut self) {
        if self.restored {
            return;
        }
        self.restored = true;
        if self.mouse {
            let _ = self.ops.disable_mouse();
            self.mouse = false;
        }
        if self.raw {
            let _ = self.ops.disable_raw();
            self.raw = false;
        }
        if self.cursor_hidden {
            let _ = self.ops.show_cursor();
            self.cursor_hidden = false;
        }
        if self.alt {
            let _ = self.ops.leave_alt();
            self.alt = false;
        }
        self.ops.disarm_panic();
    }
}

impl<O: TerminalOps> Drop for TerminalSession<O> {
    fn drop(&mut self) {
        self.restore();
    }
}

pub(crate) fn emergency_restore() {
    if !PANIC_ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    if PANIC_MOUSE.swap(false, Ordering::SeqCst) {
        unsafe {
            libc::write(
                libc::STDOUT_FILENO,
                MOUSE_DISABLE.as_ptr() as *const libc::c_void,
                MOUSE_DISABLE.len(),
            );
        }
    }
    let bytes: &[u8] = b"\x1b[?25h\x1b[?1049l";
    unsafe {
        libc::write(
            libc::STDOUT_FILENO,
            bytes.as_ptr() as *const libc::c_void,
            bytes.len(),
        );
    }
    if PANIC_RAW.swap(false, Ordering::SeqCst) {
        if let Some(term) = ORIGINAL_TERMIOS.get() {
            unsafe {
                libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, term);
            }
        }
    }
    PANIC_ALT.store(false, Ordering::SeqCst);
}

pub(crate) fn install_panic_hook() {
    PANIC_HOOK.call_once(|| {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if IS_UI_THREAD.with(Cell::get) {
                emergency_restore();
                previous(info);
            } else if !PANIC_ACTIVE.load(Ordering::SeqCst) {
                previous(info);
            }
        }));
    });
}

#[cfg(unix)]
extern "C" fn request_terminate(signal: i32) {
    TERMINATE_REQUESTED.store(signal, Ordering::SeqCst);
    let _ = signal_active_child(signal);
}

#[cfg(unix)]
extern "C" fn request_suspend(_signal: i32) {
    SUSPEND_REQUESTED.store(true, Ordering::SeqCst);
}

#[cfg(unix)]
pub(crate) struct SignalGuard {
    old_int: libc::sigaction,
    old_term: libc::sigaction,
    old_hup: libc::sigaction,
    old_tstp: libc::sigaction,
    installed_int: bool,
    installed_term: bool,
    installed_hup: bool,
    installed_tstp: bool,
    restored: bool,
}

#[cfg(unix)]
impl SignalGuard {
    pub(crate) fn install() -> Self {
        TERMINATE_REQUESTED.store(0, Ordering::SeqCst);
        SUSPEND_REQUESTED.store(false, Ordering::SeqCst);
        let mut guard = Self {
            old_int: unsafe { std::mem::zeroed() },
            old_term: unsafe { std::mem::zeroed() },
            old_hup: unsafe { std::mem::zeroed() },
            old_tstp: unsafe { std::mem::zeroed() },
            installed_int: false,
            installed_term: false,
            installed_hup: false,
            installed_tstp: false,
            restored: false,
        };
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = request_terminate as *const () as usize;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            if libc::sigaction(libc::SIGINT, &action, &mut guard.old_int) == 0 {
                guard.installed_int = true;
            }
            if libc::sigaction(libc::SIGTERM, &action, &mut guard.old_term) == 0 {
                guard.installed_term = true;
            }
            if libc::sigaction(libc::SIGHUP, &action, &mut guard.old_hup) == 0 {
                guard.installed_hup = true;
            }
            let mut suspend_action: libc::sigaction = std::mem::zeroed();
            suspend_action.sa_sigaction = request_suspend as *const () as usize;
            suspend_action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut suspend_action.sa_mask);
            if libc::sigaction(libc::SIGTSTP, &suspend_action, &mut guard.old_tstp) == 0 {
                guard.installed_tstp = true;
            }
        }
        guard
    }

    pub(crate) fn restore(&mut self) {
        if self.restored {
            return;
        }
        self.restored = true;
        unsafe {
            if self.installed_int {
                libc::sigaction(libc::SIGINT, &self.old_int, std::ptr::null_mut());
            }
            if self.installed_term {
                libc::sigaction(libc::SIGTERM, &self.old_term, std::ptr::null_mut());
            }
            if self.installed_hup {
                libc::sigaction(libc::SIGHUP, &self.old_hup, std::ptr::null_mut());
            }
            if self.installed_tstp {
                libc::sigaction(libc::SIGTSTP, &self.old_tstp, std::ptr::null_mut());
            }
        }
    }
}

#[cfg(unix)]
impl Drop for SignalGuard {
    fn drop(&mut self) {
        self.restore();
    }
}

#[cfg(not(unix))]
pub(crate) struct SignalGuard;

#[cfg(not(unix))]
impl SignalGuard {
    pub(crate) fn install() -> Self {
        Self
    }
    pub(crate) fn restore(&mut self) {}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SuspendOutcome {
    Reentered,
    Terminate,
}

pub(crate) fn perform_suspend<O: TerminalOps>(
    session: &mut TerminalSession<O>,
    mouse_requested: bool,
    new_ops: impl FnOnce() -> io::Result<O>,
    raise_stop: impl FnOnce(),
) -> Result<SuspendOutcome, String> {
    session.restore();
    raise_stop();
    if TERMINATE_REQUESTED.load(Ordering::SeqCst) != 0 {
        return Ok(SuspendOutcome::Terminate);
    }
    let ops = new_ops()
        .map_err(|error| format!("error tui: {}", sanitize_terminal_text(&error.to_string())))?;
    let fresh = TerminalSession::enter_with(ops, mouse_requested)
        .map_err(|error| format!("error tui: {}", sanitize_terminal_text(&error.to_string())))?;
    *session = fresh;
    Ok(SuspendOutcome::Reentered)
}

pub(crate) fn report_suspend_error(error: &str) -> i32 {
    eprintln!("{error}");
    1
}
