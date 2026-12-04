//! The cursor and displays on macOS, and the Input Monitoring permission.
//!
//! Both come from Quartz, in global display coordinates: the origin is the
//! top-left corner of the main display and y grows downwards. (AppKit's
//! NSEvent and NSScreen put the origin at the bottom left instead; mixing the
//! two would put the top and bottom edges in the wrong place.)

use std::{env, path::PathBuf};

use anyhow::{Context, Result, anyhow};
use core_graphics::{
    display::CGDisplay,
    event::{CGEvent, CGMouseButton},
    event_source::{CGEventSource, CGEventSourceStateID},
    geometry::CGPoint,
};

use edgehop::desktop::{self, Point};

pub struct Desktop {
    source: CGEventSource,
}

impl Desktop {
    pub fn new() -> Result<Self> {
        let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState)
            .map_err(|()| anyhow!("cannot create a Quartz event source"))?;
        Ok(Self { source })
    }
}

impl desktop::Desktop for Desktop {
    fn cursor(&self) -> Option<Point> {
        // An event created without a type carries the current cursor
        // location. Reading it needs no permission.
        let location = CGEvent::new(self.source.clone()).ok()?.location();
        // Locations are in points and can be fractional; flooring maps the
        // last point before a display's far side onto the display.
        Some(Point {
            x: location.x.floor() as i32,
            y: location.y.floor() as i32,
        })
    }

    fn button_held(&self) -> bool {
        [CGMouseButton::Left, CGMouseButton::Right]
            .into_iter()
            // SAFETY: plain Quartz call without pointers.
            .any(|button| unsafe {
                CGEventSourceButtonState(CGEventSourceStateID::CombinedSessionState, button)
            })
    }

    fn contains(&self, Point { x, y }: Point) -> bool {
        let point = CGPoint::new(f64::from(x), f64::from(y));
        CGDisplay::display_count_with_point(point).is_ok_and(|count| count > 0)
    }
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    // Missing from core-graphics.
    fn CGEventSourceButtonState(state: CGEventSourceStateID, button: CGMouseButton) -> bool;
}

// IOHIDRequestType and IOHIDAccessType from IOKit/hidsystem/IOHIDLib.h.
const LISTEN_EVENT: u32 = 1;
const ACCESS_GRANTED: u32 = 0;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOHIDCheckAccess(request: u32) -> u32;
}

/// Whether this process may open keyboards: the Input Monitoring permission.
///
/// macOS settles this once per process. A grant given while edgehop runs
/// applies only to a process started afterwards, and this keeps returning
/// the answer from the start.
pub fn access_granted() -> bool {
    // SAFETY: plain IOKit call without pointers.
    unsafe { IOHIDCheckAccess(LISTEN_EVENT) == ACCESS_GRANTED }
}

pub fn config_dir() -> Result<PathBuf> {
    let home = env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home).join("Library/Application Support"))
}
