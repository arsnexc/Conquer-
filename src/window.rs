//! Finding and screenshotting the Lichess window (Windows only).
//!
//! No Lichess API is involved: we enumerate visible top-level windows, let
//! the user pick the Lichess one (anything whose title mentions Lichess is
//! preselected), then capture its client area with BitBlt and hand the
//! pixels to the board detector.

use crate::detect::ImageData;

#[derive(Clone, Debug, PartialEq)]
pub struct RectPx {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowInfo {
    /// HWND stored as an integer so this stays `Send` across platforms.
    pub hwnd: isize,
    pub title: String,
    pub rect: RectPx,
}

pub fn is_lichess_title(title: &str) -> bool {
    title.to_ascii_lowercase().contains("lichess")
}

/// True for a chess.com browser tab, e.g. "Play Chess Online | Chess.com",
/// "Chess.com - Play Chess Online", or the short `chess.co` form.
pub fn is_chesscom_title(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    lower.contains("chess.com") || lower.contains("chess.co")
}

/// Lower is picked first when auto-selecting a game window.
/// chess.com ranks ahead of Lichess because the new scanner targets it,
/// but both are supported by the same capture pipeline.
pub fn site_priority(title: &str) -> u8 {
    if is_chesscom_title(title) {
        0
    } else if is_lichess_title(title) {
        1
    } else {
        2
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use winapi::ctypes::c_void;
    use std::sync::Mutex;
    use winapi::shared::minwindef::{BOOL, FALSE, LPARAM, TRUE, UINT};
    use winapi::shared::windef::{HBITMAP, HWND, RECT};
    use winapi::um::wingdi::{
        BitBlt, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC,
        DeleteDC, DeleteObject, GetDIBits, SelectObject, DIB_RGB_COLORS, SRCCOPY,
    };
    use winapi::um::winuser::{
        EnumWindows, GetClientRect, GetDC, GetWindowRect, GetWindowTextW, IsWindowVisible,
        ReleaseDC,
    };

    static FOUND: Mutex<Vec<WindowInfo>> = Mutex::new(Vec::new());

    extern "system" fn enum_cb(hwnd: HWND, _lparam: LPARAM) -> BOOL {
        unsafe {
            if IsWindowVisible(hwnd) == FALSE {
                return TRUE;
            }
            let mut buffer = [0u16; 256];
            let len = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32);
            if len <= 0 {
                return TRUE;
            }
            let title: String = String::from_utf16_lossy(&buffer[..len as usize]);
            if title.trim().is_empty() {
                return TRUE;
            }
            let mut rect = std::mem::zeroed::<RECT>();
            if GetWindowRect(hwnd, &mut rect) == FALSE {
                return TRUE;
            }
            if let Ok(mut found) = FOUND.lock() {
                found.push(WindowInfo {
                    hwnd: hwnd as isize,
                    title,
                    rect: RectPx {
                        x: rect.left,
                        y: rect.top,
                        width: (rect.right - rect.left).max(0) as u32,
                        height: (rect.bottom - rect.top).max(0) as u32,
                    },
                });
            }
        }
        TRUE
    }

    pub fn list_windows() -> Vec<WindowInfo> {
        let mut found: Vec<WindowInfo> = {
            let mut guard = FOUND.lock().unwrap_or_else(|e| e.into_inner());
            guard.clear();
            unsafe { EnumWindows(Some(enum_cb), 0) };
            std::mem::take(&mut *guard)
        };
        // chess.com first, then Lichess, keeping the rest in discovery order.
        found.sort_by_key(|w| site_priority(&w.title));
        found
    }

    pub fn capture_window(hwnd_value: isize) -> Result<ImageData, String> {
        unsafe {
        let hwnd = hwnd_value as HWND;
        let mut client = std::mem::zeroed::<RECT>();
        if GetClientRect(hwnd, &mut client) == FALSE {
            return Err("could not read the window's client rectangle".to_string());
        }
        let width = client.right - client.left;
        let height = client.bottom - client.top;
        if width <= 0 || height <= 0 {
            return Err("the selected window has no visible client area".to_string());
        }
        let hdc = GetDC(hwnd);
        if hdc.is_null() {
            return Err("GetDC failed for the selected window".to_string());
        }
        let mem_dc = CreateCompatibleDC(hdc);
        if mem_dc.is_null() {
            ReleaseDC(hwnd, hdc);
            return Err("CreateCompatibleDC failed".to_string());
        }
        let bitmap: HBITMAP = CreateCompatibleBitmap(hdc, width, height);
        if bitmap.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(hwnd, hdc);
            return Err("CreateCompatibleBitmap failed".to_string());
        }
        let old = SelectObject(mem_dc, bitmap as *mut c_void);
        BitBlt(mem_dc, 0, 0, width, height, hdc, 0, 0, SRCCOPY);

        // Top-down 24bpp DIB: rows arrive in top-to-bottom order.
        let mut bmi = std::mem::zeroed::<BITMAPINFO>();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = width;
        bmi.bmiHeader.biHeight = -height;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 24;
        let stride = (((width * 3 + 3) / 4) * 4) as usize;
        let mut raw = vec![0u8; stride * height as usize];
        let got = GetDIBits(
            mem_dc,
            bitmap,
            0,
            height as UINT,
            raw.as_mut_ptr() as *mut c_void,
            &mut bmi,
            DIB_RGB_COLORS,
        );

        SelectObject(mem_dc, old);
        DeleteObject(bitmap as *mut c_void);
        DeleteDC(mem_dc);
        ReleaseDC(hwnd, hdc);

        if got != height {
            return Err(format!(
                "GetDIBits returned {got} of {height} rows"
            ));
        }
        let mut pixels = Vec::with_capacity((width as usize) * (height as usize));
        for row in 0..height as usize {
            for col in 0..width as usize {
                let offset = row * stride + col * 3;
                // DIB stores B, G, R.
                pixels.push([raw[offset + 2], raw[offset + 1], raw[offset]]);
            }
        }
        Ok(ImageData::new(width as usize, height as usize, pixels))
        }
    }
}

#[cfg(windows)]
pub use imp::{capture_window, list_windows};

#[cfg(not(windows))]
pub fn list_windows() -> Vec<WindowInfo> {
    Vec::new()
}

#[cfg(not(windows))]
pub fn capture_window(_hwnd: isize) -> Result<ImageData, String> {
    Err("Window capture is Windows-only. On this platform, paste a FEN and analyse it directly.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lichess_title_detection() {
        assert!(is_lichess_title("lichess.org - Google Chrome"));
        assert!(is_lichess_title("Lichess • Play Chess Online"));
        assert!(!is_lichess_title("Stockfish GUI"));
    }

    #[test]
    fn chesscom_title_detection_and_priority() {
        assert!(is_chesscom_title("Play Chess Online | Chess.com - Google Chrome"));
        assert!(is_chesscom_title("Chess.com - Play Chess Online"));
        assert!(is_chesscom_title("chess.co - play"));
        assert!(!is_chesscom_title("lichess.org - Google Chrome"));
        assert_eq!(site_priority("Play Chess Online | Chess.com"), 0);
        assert_eq!(site_priority("lichess.org"), 1);
        assert_eq!(site_priority("Notepad"), 2);
    }
}
