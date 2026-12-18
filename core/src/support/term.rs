//! How wide the terminal is, asked of the operating system directly.
//!
//! Hand-declared `ioctl` / `GetConsoleScreenBufferInfo` rather than a libc or winapi crate:
//! this crate has no dependencies, and one console query is not a reason to acquire the first.
//! Nothing here knows what GitDash prints — it answers a question about the terminal only.

/// How wide the terminal is.
///
/// This matters more than it looks: Terminal.app opens at 80 columns by default, and the old
/// fixed 40-column repository name left 7 for the remote — so on a Mac every row with a
/// remote wrapped, and a listing of sixty repositories became a wall. Windows Terminal opens
/// at 120, which is why it went unnoticed.
#[cfg(unix)]
pub fn columns() -> usize {
    #[repr(C)]
    struct Winsize {
        ws_row: u16,
        ws_col: u16,
        ws_xpixel: u16,
        ws_ypixel: u16,
    }

    // TIOCGWINSZ, declared by hand rather than pulling in libc — this crate has no
    // dependencies and one ioctl is not a reason to acquire the first.
    #[cfg(target_os = "macos")]
    const TIOCGWINSZ: u64 = 0x4008_7468;
    #[cfg(target_os = "linux")]
    const TIOCGWINSZ: u64 = 0x5413;

    extern "C" {
        fn ioctl(fd: i32, request: u64, ...) -> i32;
    }

    let mut ws = Winsize {
        ws_row: 0,
        ws_col: 0,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: fd 1 is always valid, and the kernel writes exactly a Winsize through the
    // pointer. A failure (piped output, no tty) is reported by the return value and leaves
    // the struct untouched, which is why the result is checked before it is read.
    if unsafe { ioctl(1, TIOCGWINSZ, &mut ws as *mut Winsize) } == 0 && ws.ws_col >= 40 {
        return ws.ws_col as usize;
    }
    std::env::var("COLUMNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(80)
}

/// The same question on Windows, which answers it through the console API rather than an
/// ioctl. COLUMNS alone was not enough: it is a shell convention, and neither cmd.exe nor
/// PowerShell exports it, so every console got the 120 that only Windows Terminal actually
/// opens at — while a classic cmd.exe window is 80 and wrapped exactly as Terminal.app did.
#[cfg(windows)]
pub fn columns() -> usize {
    #[repr(C)]
    struct Coord {
        _x: i16,
        _y: i16,
    }
    #[repr(C)]
    struct SmallRect {
        left: i16,
        _top: i16,
        right: i16,
        _bottom: i16,
    }
    #[repr(C)]
    struct ScreenBufferInfo {
        _size: Coord,
        _cursor_position: Coord,
        _attributes: u16,
        window: SmallRect,
        _maximum_window_size: Coord,
    }

    // Declared by hand for the same reason the ioctl above is: kernel32 is already linked
    // by std, so this costs nothing, and one console query is not a reason to take the
    // crate's first dependency.
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const INVALID_HANDLE_VALUE: isize = -1;

    extern "system" {
        fn GetStdHandle(which: u32) -> isize;
        fn GetConsoleScreenBufferInfo(handle: isize, info: *mut ScreenBufferInfo) -> i32;
    }

    let mut info = ScreenBufferInfo {
        _size: Coord { _x: 0, _y: 0 },
        _cursor_position: Coord { _x: 0, _y: 0 },
        _attributes: 0,
        window: SmallRect {
            left: 0,
            _top: 0,
            right: 0,
            _bottom: 0,
        },
        _maximum_window_size: Coord { _x: 0, _y: 0 },
    };
    // SAFETY: the handle is whatever GetStdHandle returns and is checked before use, and the
    // kernel writes exactly a ScreenBufferInfo through the pointer. A failure — output
    // redirected to a pipe or a file, so there is no console at all — is reported by the
    // return value and leaves the struct untouched, which is why it is checked before read.
    let cols = unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if handle == 0 || handle == INVALID_HANDLE_VALUE {
            0
        } else if GetConsoleScreenBufferInfo(handle, &mut info) == 0 {
            0
        } else {
            // The *window*, not the buffer. A console's buffer is routinely far taller than
            // the window and may be wider than it too — wrapping is decided by what is on
            // screen, so srWindow is the one that answers this question.
            i32::from(info.window.right) - i32::from(info.window.left) + 1
        }
    };
    if cols >= 40 {
        return cols as usize;
    }
    std::env::var("COLUMNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(120)
}

#[cfg(not(any(unix, windows)))]
pub fn columns() -> usize {
    std::env::var("COLUMNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(120)
}
