//! The cursor and monitors on Windows.
//!
//! Both are in virtual-screen coordinates: the origin is the top-left corner
//! of the primary monitor, and monitors left of or above it have negative
//! coordinates. The process declares itself per-monitor DPI aware so that
//! both are in physical pixels; otherwise Windows scales them per monitor and
//! the edges of a scaled monitor land in the wrong place.

use std::{env, path::PathBuf, time::Instant};

use anyhow::{Context, Result};
use log::warn;
use windows::Win32::{
    Foundation::POINT,
    Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromPoint},
    UI::{
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON},
        WindowsAndMessaging::GetCursorPos,
    },
};

use edgehop::desktop::{self, Point};

pub struct Desktop;

impl Desktop {
    pub fn new() -> Result<Self> {
        // SAFETY: plain Win32 call without pointers.
        if let Err(e) =
            unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
        {
            warn!("cannot become DPI aware, edges of scaled monitors may be off: {e}");
        }
        Ok(Self)
    }
}

impl desktop::Desktop for Desktop {
    fn cursor(&self) -> Option<Point> {
        let mut point = POINT::default();
        // SAFETY: `point` is a valid, writable POINT. This fails while the
        // secure desktop (lock screen, UAC prompt) is shown.
        unsafe { GetCursorPos(&mut point) }.ok()?;
        Some(Point {
            x: point.x,
            y: point.y,
        })
    }

    fn button_held(&self) -> bool {
        // The most significant bit is set while the button is down. These are
        // the physical buttons, before swapping the primary and secondary
        // button, which does not matter when checking both.
        [VK_LBUTTON, VK_RBUTTON]
            .into_iter()
            // SAFETY: plain Win32 call without pointers.
            .any(|button| unsafe { GetAsyncKeyState(i32::from(button.0)) } < 0)
    }

    fn contains(&self, Point { x, y }: Point) -> bool {
        // SAFETY: plain Win32 call without pointers.
        !unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) }.is_invalid()
    }
}

/// Opening HID devices needs no permission on Windows.
pub fn access_granted() -> bool {
    true
}

/// Never exists on Windows: there is no permission to wait for.
pub enum AccessWatch {}

impl AccessWatch {
    pub fn new() -> Result<Option<Self>> {
        Ok(None)
    }

    pub fn poll(&mut self, _now: Instant) -> Result<()> {
        match *self {}
    }
}

pub fn config_dir() -> Result<PathBuf> {
    env::var_os("APPDATA")
        .map(PathBuf::from)
        .context("APPDATA is not set")
}
