//! Native display power controls for the local host desktop.
//!
//! These functions request a display power-save state without disabling the
//! display output or changing its mode. The operating system/compositor keeps
//! the output in its display topology so the streaming desktop can continue
//! rendering at the same resolution.

use std::process::Command;

#[tauri::command]
pub fn turn_display_off() -> Result<String, String> {
    set_display_power(false)?;
    Ok("Display power-off requested. The host and streaming services remain running.".into())
}

#[tauri::command]
pub fn wake_display() -> Result<String, String> {
    set_display_power(true)?;
    Ok("Display wake requested.".into())
}

fn set_display_power(on: bool) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        return windows::set_power(on);
    }

    #[cfg(target_os = "macos")]
    {
        return macos::set_power(on);
    }

    #[cfg(target_os = "linux")]
    {
        return linux::set_power(on);
    }

    #[allow(unreachable_code)]
    Err("Display power control is not supported on this operating system.".into())
}

#[cfg(target_os = "windows")]
mod windows {
    use std::ffi::c_void;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SendMessageTimeoutW(
            hwnd: *mut c_void,
            message: u32,
            wparam: usize,
            lparam: isize,
            flags: u32,
            timeout_ms: u32,
            result: *mut usize,
        ) -> isize;
    }

    const HWND_BROADCAST: *mut c_void = 0xffff_usize as *mut c_void;
    const WM_SYSCOMMAND: u32 = 0x0112;
    const SC_MONITORPOWER: usize = 0xF170;
    const SMTO_ABORTIFHUNG: u32 = 0x0002;

    pub fn set_power(on: bool) -> Result<(), String> {
        // -1 asks the monitor to power on; 2 asks it to power off. This is a
        // monitor power-state request, not a display-mode or device removal.
        let power_state: isize = if on { -1 } else { 2 };
        let mut message_result = 0_usize;

        let sent = unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SYSCOMMAND,
                SC_MONITORPOWER,
                power_state,
                SMTO_ABORTIFHUNG,
                2_000,
                &mut message_result,
            )
        };

        if sent == 0 {
            return Err("Windows did not accept the monitor power request. Check that this app is running in the active desktop session.".into());
        }

        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::process::Command;

    pub fn set_power(on: bool) -> Result<(), String> {
        let (program, args, action) = if on {
            ("/usr/bin/caffeinate", vec!["-u", "-t", "1"], "wake")
        } else {
            ("/usr/bin/pmset", vec!["displaysleepnow"], "turn off")
        };

        let output = Command::new(program)
            .args(args)
            .output()
            .map_err(|error| {
                format!("Could not {action} the macOS display: {error}")
            })?;

        if !output.status.success() {
            let details = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(if details.is_empty() {
                format!("macOS could not {action} the display ({}).", output.status)
            } else {
                format!("macOS could not {action} the display: {details}")
            });
        }

        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::{env, process::Command};

    pub fn set_power(on: bool) -> Result<(), String> {
        let session_type = env::var("XDG_SESSION_TYPE").unwrap_or_default().to_lowercase();
        let is_wayland = session_type == "wayland" || env::var_os("WAYLAND_DISPLAY").is_some();
        let is_x11 = session_type == "x11"
            || (!is_wayland && env::var_os("DISPLAY").is_some());

        if is_wayland {
            // wlopm uses zwlr-output-power-management-v1. This power-save
            // protocol keeps outputs in the compositor's output space; do not
            // use wlr-randr --off, which disables the output.
            return run_checked(
                "wlopm",
                if on { &["--on", "*"] } else { &["--off", "*"] },
                if on { "wake" } else { "turn off" },
                "Wayland",
            );
        }

        if is_x11 {
            return run_checked(
                "xset",
                if on {
                    &["dpms", "force", "on"]
                } else {
                    &["dpms", "force", "off"]
                },
                if on { "wake" } else { "turn off" },
                "X11",
            );
        }

        Err("Could not identify an active Linux graphical session. This feature needs an X11 session or a Wayland compositor that supports zwlr-output-power-management-v1 (with wlopm installed).".into())
    }

    fn run_checked(
        program: &str,
        args: &[&str],
        action: &str,
        session: &str,
    ) -> Result<(), String> {
        let output = Command::new(program).args(args).output().map_err(|error| {
            if program == "wlopm" {
                format!(
                    "Could not {action} the {session} display: wlopm is not installed or could not be started. Install the wlopm package and use a compositor that supports zwlr-output-power-management-v1. ({error})"
                )
            } else {
                format!(
                    "Could not {action} the {session} display: xset is not installed or could not be started. ({error})"
                )
            }
        })?;

        if !output.status.success() {
            let details = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(if details.is_empty() {
                format!("The {session} compositor did not accept the display power request ({}).", output.status)
            } else {
                format!("The {session} compositor rejected the display power request: {details}")
            });
        }

        Ok(())
    }
}
