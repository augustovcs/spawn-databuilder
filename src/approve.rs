//! The person at the machine approves every generation in a window opened by this process. No request
//! and no environment variable skips it; only a build with the `unattended` feature (CI, benchmarks).

use std::sync::atomic::{AtomicBool, Ordering};

pub const MODE: &str = if cfg!(feature = "unattended") { "unattended" } else { "window" };

static OPEN: AtomicBool = AtomicBool::new(false);

/// Blocks until the person answers. One window at a time, so retries cannot stack them up.
pub fn approve(message: &str) -> Result<bool, String> {
    if OPEN.swap(true, Ordering::SeqCst) {
        return Err("an approval window is already open; wait for the user to answer it".into());
    }
    let answer = ask(message);
    OPEN.store(false, Ordering::SeqCst);
    answer
}

#[cfg(feature = "unattended")]
fn ask(_: &str) -> Result<bool, String> {
    Ok(true)
}

#[cfg(all(windows, not(feature = "unattended")))]
fn ask(message: &str) -> Result<bool, String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(message), wide("Spawn: approve generation"));
    // "No" is the default button, so a stray Enter does not approve
    let style = MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_SETFOREGROUND | MB_TOPMOST;
    match unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), style) } {
        0 => Err("could not open the approval window (no desktop session)".into()),
        answer => Ok(answer == IDYES),
    }
}

// shortcut: written for macOS and Linux but only tried on Windows
#[cfg(all(unix, not(feature = "unattended")))]
fn ask(message: &str) -> Result<bool, String> {
    use std::process::Command;
    // absolute paths, so a fake program earlier in PATH cannot answer for the person
    let output = if cfg!(target_os = "macos") {
        Command::new("/usr/bin/osascript")
            .args(["-e", "on run argv", "-e", r#"display dialog (item 1 of argv) with title "Spawn" buttons {"No", "Yes"} default button "No""#])
            .args(["-e", "return button returned of result", "-e", "end run", message])
            .output()
    } else {
        Command::new("/usr/bin/zenity").args(["--question", "--default-cancel", "--no-markup", "--title=Spawn", &format!("--text={message}")]).output()
    };
    let output = output.map_err(|e| format!("could not open the approval window: {e}"))?;
    Ok(output.status.success() && (!cfg!(target_os = "macos") || String::from_utf8_lossy(&output.stdout).trim() == "Yes"))
}
