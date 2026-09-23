use anyhow::{anyhow, Context, Result};
use objc2::rc::Retained;
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSWorkspace};
use objc2_foundation::NSString;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Minimizing Finder tucks away the desktop itself.
pub fn is_persistent_shell(bundle_id: &str, _name: &str) -> bool {
    bundle_id == "com.apple.finder"
}

/// A bundle id contains a dot and no whitespace (com.foo.bar).
pub fn looks_like_bundle_id(s: &str) -> bool {
    s.contains('.') && !s.chars().any(char::is_whitespace)
}

pub fn find_running(ident: &str) -> Option<Retained<NSRunningApplication>> {
    find_running_filtered(ident, None)
}

/// `cmdline_filter` picks between PIDs sharing a bundle id (Playwright's
/// Chrome vs the user's, Electron apps sharing `com.electron.*`).
pub fn find_running_filtered(
    ident: &str,
    cmdline_filter: Option<&str>,
) -> Option<Retained<NSRunningApplication>> {
    if looks_like_bundle_id(ident) {
        if let Some(app) = find_by_bundle_id_filtered(ident, cmdline_filter) {
            return Some(app);
        }
    }
    find_by_name_filtered(ident, cmdline_filter)
}

pub fn find_by_bundle_id(bid: &str) -> Option<Retained<NSRunningApplication>> {
    find_by_bundle_id_filtered(bid, None)
}

pub fn find_by_bundle_id_filtered(
    bid: &str,
    cmdline_filter: Option<&str>,
) -> Option<Retained<NSRunningApplication>> {
    // O(1) system-side lookup vs iterating runningApplications.
    let ns = NSString::from_str(bid);
    let arr = unsafe { NSRunningApplication::runningApplicationsWithBundleIdentifier(&ns) };
    let n = arr.count();
    if n == 0 {
        return None;
    }
    let Some(needle) = cmdline_filter else {
        return Some(unsafe { arr.objectAtIndex(0) });
    };
    for i in 0..n {
        let app: Retained<NSRunningApplication> = unsafe { arr.objectAtIndex(i) };
        let pid = unsafe { app.processIdentifier() };
        if crate::proc::cmdline_contains(pid, needle) {
            return Some(app);
        }
    }
    None
}

pub fn find_by_name(name: &str) -> Option<Retained<NSRunningApplication>> {
    find_by_name_filtered(name, None)
}

pub fn find_by_name_filtered(
    name: &str,
    cmdline_filter: Option<&str>,
) -> Option<Retained<NSRunningApplication>> {
    for_each_app(|app| {
        let name_match = unsafe { app.localizedName() }
            .map(|ns| ns.to_string().eq_ignore_ascii_case(name))
            .unwrap_or(false);
        if !name_match {
            return false;
        }
        match cmdline_filter {
            None => true,
            Some(needle) => {
                let pid = unsafe { app.processIdentifier() };
                crate::proc::cmdline_contains(pid, needle)
            }
        }
    })
}

fn for_each_app<F>(mut matches: F) -> Option<Retained<NSRunningApplication>>
where
    F: FnMut(&NSRunningApplication) -> bool,
{
    let workspace = unsafe { NSWorkspace::sharedWorkspace() };
    let apps = unsafe { workspace.runningApplications() };
    let n = apps.count();
    for i in 0..n {
        let app: Retained<NSRunningApplication> = unsafe { apps.objectAtIndex(i) };
        if matches(&app) {
            return Some(app);
        }
    }
    None
}

pub fn launch(ident: &str) -> Result<()> {
    let mut cmd = Command::new("/usr/bin/open");
    if looks_like_bundle_id(ident) {
        cmd.arg("-b").arg(ident);
    } else {
        cmd.arg("-a").arg(ident);
    }
    let status = cmd
        .status()
        .with_context(|| format!("spawning open for {ident}"))?;
    if !status.success() {
        return Err(anyhow!("`open` for '{}' exited with {}", ident, status));
    }
    Ok(())
}

pub fn launch_and_wait(
    ident: &str,
    timeout: Duration,
) -> Result<Retained<NSRunningApplication>> {
    launch_and_wait_filtered(ident, timeout, None)
}

pub fn launch_and_wait_filtered(
    ident: &str,
    timeout: Duration,
    cmdline_filter: Option<&str>,
) -> Result<Retained<NSRunningApplication>> {
    launch(ident)?;
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(app) = find_running_filtered(ident, cmdline_filter) {
            return Ok(app);
        }
        if Instant::now() >= deadline {
            return Err(anyhow!("timed out waiting for '{}' to launch", ident));
        }
        sleep(Duration::from_millis(50));
    }
}

pub fn ensure_visible(app: &NSRunningApplication) {
    unsafe {
        if app.isHidden() {
            app.unhide();
        }
    }
}

/// NSApplicationActivateAllWindows is deliberately not set: it raises the
/// app's windows on every display, undoing the caller's active-display pick.
pub fn activate(app: &NSRunningApplication) {
    // NSApplicationActivateIgnoringOtherApps (1<<1)
    let opts = NSApplicationActivationOptions(2);
    unsafe {
        let _ = app.activateWithOptions(opts);
    }
}

pub fn pid(app: &NSRunningApplication) -> i32 {
    unsafe { app.processIdentifier() }
}

/// Cmd+H equivalent.
pub fn hide(app: &NSRunningApplication) -> bool {
    unsafe { app.hide() }
}

pub fn for_pid(pid: i32) -> Option<Retained<NSRunningApplication>> {
    unsafe { NSRunningApplication::runningApplicationWithProcessIdentifier(pid) }
}

/// Use this rather than `NSRunningApplication.isActive()`, which is
/// KVO-driven from the main runloop and can be stale.
pub fn frontmost_pid() -> Option<i32> {
    let ws = unsafe { NSWorkspace::sharedWorkspace() };
    unsafe { ws.frontmostApplication() }.map(|a| unsafe { a.processIdentifier() })
}

pub fn bundle_id(app: &NSRunningApplication) -> Option<String> {
    unsafe { app.bundleIdentifier() }.map(|ns| ns.to_string())
}

pub fn name(app: &NSRunningApplication) -> Option<String> {
    unsafe { app.localizedName() }.map(|ns| ns.to_string())
}

/// Having a localized name is the proxy for "user-visible app".
pub fn list_running_apps() -> Vec<(String, String)> {
    let workspace = unsafe { NSWorkspace::sharedWorkspace() };
    let apps = unsafe { workspace.runningApplications() };
    let n = apps.count();
    let mut out: Vec<(String, String)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for i in 0..n {
        let app: Retained<NSRunningApplication> = unsafe { apps.objectAtIndex(i) };
        let Some(display) = unsafe { app.localizedName() }.map(|ns| ns.to_string()) else {
            continue;
        };
        if display.is_empty() {
            continue;
        }
        let ident = unsafe { app.bundleIdentifier() }
            .map(|ns| ns.to_string())
            .unwrap_or_else(|| display.clone());
        if seen.insert(ident.clone()) {
            out.push((ident, display));
        }
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}
