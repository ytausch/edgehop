//! The cursor and displays on macOS, and the Input Monitoring permission.
//!
//! Both come from Quartz, in global display coordinates: the origin is the
//! top-left corner of the main display and y grows downwards. (AppKit's
//! NSEvent and NSScreen put the origin at the bottom left instead; mixing the
//! two would put the top and bottom edges in the wrong place.)

use std::{
    env,
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow};
use core_graphics::{
    display::CGDisplay,
    event::{CGEvent, CGMouseButton},
    event_source::{CGEventSource, CGEventSourceStateID},
    geometry::CGPoint,
};
use log::{debug, info, warn};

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

/// How often a missing Input Monitoring grant is checked for again.
const ACCESS_CHECK_INTERVAL: Duration = Duration::from_secs(2);
/// Set on the process that replaces itself after the grant, so that it does
/// not do so again if the grant still does not apply.
const RESTARTED_VAR: &str = "EDGEHOP_RESTARTED_FOR_INPUT_MONITORING";

// IOHIDRequestType and IOHIDAccessType from IOKit/hidsystem/IOHIDLib.h.
const LISTEN_EVENT: u32 = 1;
const ACCESS_GRANTED: u32 = 0;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOHIDCheckAccess(request: u32) -> u32;
    fn IOHIDRequestAccess(request: u32) -> bool;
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

/// Waits for a missing Input Monitoring grant, and then replaces the process
/// with a fresh copy of itself, which the grant applies to.
///
/// Whether the grant has been given is asked of a child process (edgehop
/// with `--check-access`), as only a fresh process sees it.
pub struct AccessWatch {
    exe: PathBuf,
    next: Instant,
}

impl AccessWatch {
    /// Returns `None` if Input Monitoring is granted, or if this process is
    /// already the replacement and still lacks it. Otherwise asks for it,
    /// which shows the system prompt once and adds edgehop to the list in
    /// System Settings, switched off.
    pub fn new() -> Result<Option<Self>> {
        let restarted = env::var_os(RESTARTED_VAR).is_some();
        // SAFETY: only this thread runs yet, so nothing reads the environment
        // concurrently.
        unsafe { env::remove_var(RESTARTED_VAR) };
        if access_granted() {
            return Ok(None);
        }
        let exe = env::current_exe().context("cannot find the edgehop binary")?;
        if restarted {
            warn!(
                "Input Monitoring is still not granted after restarting; grant it to {} and restart edgehop",
                exe.display()
            );
            return Ok(None);
        }
        // SAFETY: plain IOKit call without pointers. It returns at once and
        // leaves the prompt to the system.
        unsafe { IOHIDRequestAccess(LISTEN_EVENT) };
        warn!(
            "Input Monitoring is not granted, so devices cannot be opened. \
             Grant it to {} under System Settings → Privacy & Security → Input Monitoring; \
             edgehop restarts itself once it is",
            exe.display()
        );
        Ok(Some(Self {
            exe,
            next: Instant::now() + ACCESS_CHECK_INTERVAL,
        }))
    }

    /// Checks for the grant when it is time to. Once it is there, replaces
    /// the process and does not return, except with the error that kept it
    /// from doing so.
    pub fn poll(&mut self, now: Instant) -> Result<()> {
        if now < self.next {
            return Ok(());
        }
        self.next = now + ACCESS_CHECK_INTERVAL;
        if !self.granted_to_new_process() {
            return Ok(());
        }
        info!("Input Monitoring granted; restarting to use it");
        let error = Command::new(&self.exe)
            .args(env::args_os().skip(1))
            .env(RESTARTED_VAR, "1")
            .exec();
        Err(error).context("cannot restart edgehop")
    }

    fn granted_to_new_process(&self) -> bool {
        Command::new(&self.exe)
            .arg("--check-access")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .inspect_err(|e| debug!("cannot check for Input Monitoring: {e}"))
            .is_ok_and(|status| status.success())
    }
}

pub fn config_dir() -> Result<PathBuf> {
    let home = env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home).join("Library/Application Support"))
}
