//! Quartz coordinates throughout (top-left origin): AX position attributes
//! and `CGDisplay::bounds` share that space, so no flipping when comparing.

use core_graphics::display::{CGDisplay, CGDirectDisplayID};
use core_graphics::event::CGEvent;
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::geometry::{CGPoint, CGRect};

use crate::{app, window};

pub type DisplayId = CGDirectDisplayID;

/// Falls back to the mouse when no app has a focused window (e.g. only the
/// desktop is focused).
pub fn active_display() -> DisplayId {
    focused_window_display()
        .or_else(mouse_display)
        .unwrap_or_else(|| CGDisplay::main().id)
}

/// Display containing the centre of the window's frame.
pub fn window_display(win: &window::WindowEl) -> Option<DisplayId> {
    let frame = window::frame(win)?;
    display_for_point(centre(frame))
}

fn centre(r: CGRect) -> CGPoint {
    CGPoint::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

fn display_for_point(p: CGPoint) -> Option<DisplayId> {
    let ids = CGDisplay::active_displays().ok()?;
    ids.into_iter().find(|&id| contains(CGDisplay::new(id).bounds(), p))
}

fn contains(b: CGRect, p: CGPoint) -> bool {
    p.x >= b.origin.x
        && p.x < b.origin.x + b.size.width
        && p.y >= b.origin.y
        && p.y < b.origin.y + b.size.height
}

fn focused_window_display() -> Option<DisplayId> {
    let pid = app::frontmost_pid()?;
    let app_el = window::AppEl::for_pid(pid)?;
    let win = window::focused_window(&app_el)?;
    window_display(&win)
}

fn mouse_display() -> Option<DisplayId> {
    let src = CGEventSource::new(CGEventSourceStateID::CombinedSessionState).ok()?;
    let evt = CGEvent::new(src).ok()?;
    display_for_point(evt.location())
}
