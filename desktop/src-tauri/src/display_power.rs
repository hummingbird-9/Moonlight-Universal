//! Native display power controls and local HID wake monitoring.
//!
//! Display power-save requests do not remove an output or change its mode.
//! A local-input monitor listens to physical host keyboard/mouse devices and
//! wakes the display without relying on Moonlight Web's remote-input path.

use std::sync::atomic::{AtomicBool, Ordering};

static DISPLAY_IS_OFF: AtomicBool = AtomicBool::new(false);
static INPUT_MONITOR_STARTED: AtomicBool = AtomicBool::new(false);

#[tauri::command]
pub fn turn_display_off() -> Result<String, String> {
    set_display_power(false)?;
    DISPLAY_IS_OFF.store(true, Ordering::SeqCst);
    Ok("Display power-save requested. The host and streaming services remain running.".into())
}

#[tauri::command]
pub fn wake_display() -> Result<String, String> {
    set_display_power(true)?;
    DISPLAY_IS_OFF.store(false, Ordering::SeqCst);
    Ok("Display wake requested.".into())
}

#[tauri::command]
pub fn start_local_input_monitor() -> Result<String, String> {
    if INPUT_MONITOR_STARTED.load(Ordering::SeqCst) {
        return Ok("Local keyboard and mouse wake monitoring is already active.".into());
    }

    #[cfg(target_os = "windows")]
    windows::start_local_input_monitor()?;

    #[cfg(target_os = "macos")]
    macos::start_local_input_monitor()?;

    #[cfg(target_os = "linux")]
    linux::start_local_input_monitor()?;

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    return Err("Local-input wake monitoring is not supported on this operating system.".into());

    INPUT_MONITOR_STARTED.store(true, Ordering::SeqCst);
    Ok("Local host keyboard and mouse wake monitoring is active.".into())
}

fn wake_on_local_input() {
    if DISPLAY_IS_OFF.swap(false, Ordering::SeqCst) {
        if let Err(error) = set_display_power(true) {
            DISPLAY_IS_OFF.store(true, Ordering::SeqCst);
            eprintln!("Moonlight Universal could not wake the display after local input: {error}");
        }
    }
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
    use super::wake_on_local_input;
    use std::{
        collections::HashMap,
        ffi::c_void,
        mem::size_of,
        ptr::{null, null_mut},
        sync::{mpsc::{sync_channel, SyncSender}, Mutex, OnceLock},
        thread,
        time::Duration,
    };

    type Hwnd = *mut c_void;
    type Hinstance = *mut c_void;
    type Hmenu = *mut c_void;
    type Hrawinput = *mut c_void;
    type Wparam = usize;
    type Lparam = isize;
    type Lresult = isize;

    const WM_INPUT: u32 = 0x00ff;
    const RID_INPUT: u32 = 0x10000003;
    const RIDI_DEVICENAME: u32 = 0x20000007;
    const RIM_TYPEMOUSE: u32 = 0;
    const RIM_TYPEKEYBOARD: u32 = 1;
    const RIDEV_INPUTSINK: u32 = 0x00000100;
    const WM_SYSCOMMAND: u32 = 0x0112;
    const SC_MONITORPOWER: usize = 0xf170;
    const SMTO_ABORTIFHUNG: u32 = 0x0002;
    static PHYSICAL_DEVICE_CACHE: OnceLock<Mutex<HashMap<usize, bool>>> = OnceLock::new();

    #[repr(C)]
    struct RawInputDevice {
        usage_page: u16,
        usage: u16,
        flags: u32,
        target: Hwnd,
    }

    #[repr(C)]
    struct RawInputHeader {
        kind: u32,
        size: u32,
        device: *mut c_void,
        wparam: Wparam,
    }

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    // lPrivate is present in the Win32 MSG structure on both 32-bit and
    // 64-bit Windows. Keeping it avoids a too-small GetMessageW buffer.
    #[repr(C)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        wparam: Wparam,
        lparam: Lparam,
        time: u32,
        point: Point,
        lprivate: u32,
    }

    type WindowProc = Option<
        unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult,
    >;

    #[repr(C)]
    struct WindowClassW {
        style: u32,
        wnd_proc: WindowProc,
        cls_extra: i32,
        wnd_extra: i32,
        instance: Hinstance,
        icon: *mut c_void,
        cursor: *mut c_void,
        background: *mut c_void,
        menu_name: *const u16,
        class_name: *const u16,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterClassW(class: *const WindowClassW) -> u16;
        fn CreateWindowExW(
            ex_style: u32,
            class_name: *const u16,
            window_name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: Hwnd,
            menu: Hmenu,
            instance: Hinstance,
            param: *const c_void,
        ) -> Hwnd;
        fn RegisterRawInputDevices(
            devices: *const RawInputDevice,
            count: u32,
            size: u32,
        ) -> i32;
        fn GetMessageW(message: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
        fn TranslateMessage(message: *const Msg) -> i32;
        fn DispatchMessageW(message: *const Msg) -> Lresult;
        fn DefWindowProcW(hwnd: Hwnd, message: u32, wparam: Wparam, lparam: Lparam) -> Lresult;
        fn GetRawInputData(
            input: Hrawinput,
            command: u32,
            data: *mut c_void,
            size: *mut u32,
            header_size: u32,
        ) -> u32;
        fn GetRawInputDeviceInfoW(
            device: *mut c_void,
            command: u32,
            data: *mut c_void,
            size: *mut u32,
        ) -> u32;
        fn SendMessageTimeoutW(
            hwnd: Hwnd,
            message: u32,
            wparam: Wparam,
            lparam: Lparam,
            flags: u32,
            timeout_ms: u32,
            result: *mut usize,
        ) -> isize;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> Hinstance;
    }

    pub fn set_power(on: bool) -> Result<(), String> {
        // SC_MONITORPOWER=-1 powers on; 2 requests monitor power-off.
        // This does not detach the monitor or change its display mode.
        let state: isize = if on { -1 } else { 2 };
        let mut result = 0_usize;
        let sent = unsafe {
            SendMessageTimeoutW(
                0xffff_usize as Hwnd,
                WM_SYSCOMMAND,
                SC_MONITORPOWER,
                state,
                SMTO_ABORTIFHUNG,
                2_000,
                &mut result,
            )
        };
        if sent == 0 {
            return Err("Windows did not accept the monitor power request. Make sure the app is running in the active desktop session.".into());
        }
        Ok(())
    }

    fn is_physical_input_device(device: *mut c_void) -> bool {
        if device.is_null() {
            return false;
        }

        let cache = PHYSICAL_DEVICE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let device_id = device as usize;
        if let Ok(cache) = cache.lock() {
            if let Some(is_physical) = cache.get(&device_id) {
                return *is_physical;
            }
        }

        let mut character_count = 0_u32;
        let first = unsafe {
            GetRawInputDeviceInfoW(
                device,
                RIDI_DEVICENAME,
                null_mut(),
                &mut character_count,
            )
        };
        if first == u32::MAX || character_count < 2 || character_count > 32_768 {
            return false;
        }

        let mut name = vec![0_u16; character_count as usize];
        let read = unsafe {
            GetRawInputDeviceInfoW(
                device,
                RIDI_DEVICENAME,
                name.as_mut_ptr() as *mut c_void,
                &mut character_count,
            )
        };
        if read == u32::MAX {
            return false;
        }

        let name = String::from_utf16_lossy(&name[..character_count.min(name.len() as u32) as usize])
            .to_ascii_uppercase();

        // Sunshine/Moonlight remote input is presented through virtual HID
        // devices. Ignore those device paths; only physical host devices
        // should wake the local monitor.
        let virtual_markers = [
            "ROOT#",
            "RDP",
            "VIGEM",
            "VIRTUAL",
            "MOONLIGHT",
            "SUNSHINE",
            "VHID",
            "VMWARE",
            "VBOX",
        ];
        let is_physical = !virtual_markers.iter().any(|marker| name.contains(marker));
        if let Ok(mut cache) = cache.lock() {
            cache.insert(device_id, is_physical);
        }
        is_physical
    }

    pub fn start_local_input_monitor() -> Result<(), String> {
        let (sender, receiver) = sync_channel(1);
        thread::Builder::new()
            .name("moonlight-local-hid-wake".into())
            .spawn(move || run_input_window(sender))
            .map_err(|error| format!("Could not start the Windows local-input monitor: {error}"))?;

        receiver.recv_timeout(Duration::from_secs(4)).map_err(|_| {
            "The Windows local-input monitor did not initialize in time.".to_string()
        })?
    }

    fn run_input_window(sender: SyncSender<Result<(), String>>) {
        let class_name: Vec<u16> = "MoonlightUniversalRawInput\0".encode_utf16().collect();
        let instance = unsafe { GetModuleHandleW(null()) };
        if instance.is_null() {
            let _ = sender.send(Err("Could not obtain the Windows application instance.".into()));
            return;
        }

        let class = WindowClassW {
            style: 0,
            wnd_proc: Some(window_proc),
            cls_extra: 0,
            wnd_extra: 0,
            instance,
            icon: null_mut(),
            cursor: null_mut(),
            background: null_mut(),
            menu_name: null(),
            class_name: class_name.as_ptr(),
        };
        unsafe {
            // ERROR_CLASS_ALREADY_EXISTS is harmless when the monitor is restarted.
            RegisterClassW(&class);
        }

        // HWND_MESSAGE creates an invisible message-only window.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                null(),
                0,
                0, 0, 0, 0,
                (-3_isize) as Hwnd,
                null_mut(),
                instance,
                null(),
            )
        };
        if hwnd.is_null() {
            let _ = sender.send(Err("Could not create the hidden Windows input window.".into()));
            return;
        }

        let devices = [
            RawInputDevice {
                usage_page: 0x01,
                usage: 0x06, // Keyboard
                flags: RIDEV_INPUTSINK,
                target: hwnd,
            },
            RawInputDevice {
                usage_page: 0x01,
                usage: 0x02, // Mouse
                flags: RIDEV_INPUTSINK,
                target: hwnd,
            },
        ];
        let registered = unsafe {
            RegisterRawInputDevices(
                devices.as_ptr(),
                devices.len() as u32,
                size_of::<RawInputDevice>() as u32,
            )
        };
        if registered == 0 {
            let _ = sender.send(Err("Windows refused to register local keyboard and mouse input monitoring.".into()));
            return;
        }

        let _ = sender.send(Ok(()));
        let mut message = Msg {
            hwnd: null_mut(),
            message: 0,
            wparam: 0,
            lparam: 0,
            time: 0,
            point: Point { x: 0, y: 0 },
            lprivate: 0,
        };
        loop {
            let status = unsafe { GetMessageW(&mut message, null_mut(), 0, 0) };
            if status <= 0 {
                break;
            }
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    unsafe extern "system" fn window_proc(
        hwnd: Hwnd,
        message: u32,
        wparam: Wparam,
        lparam: Lparam,
    ) -> Lresult {
        if message == WM_INPUT {
            let raw_handle = lparam as Hrawinput;
            let header_size = size_of::<RawInputHeader>() as u32;
            let mut byte_count = 0_u32;
            let size_result = unsafe {
                GetRawInputData(raw_handle, RID_INPUT, null_mut(), &mut byte_count, header_size)
            };

            if size_result != u32::MAX && byte_count as usize >= header_size as usize {
                // u64 storage keeps the header suitably aligned on x64.
                let word_count = (byte_count as usize + 7) / 8;
                let mut storage = vec![0_u64; word_count];
                let read = unsafe {
                    GetRawInputData(
                        raw_handle,
                        RID_INPUT,
                        storage.as_mut_ptr() as *mut c_void,
                        &mut byte_count,
                        header_size,
                    )
                };
                if read != u32::MAX && read as usize >= header_size as usize {
                    let header = unsafe {
                        &*(storage.as_ptr() as *const RawInputHeader)
                    };
                    if (header.kind == RIM_TYPEKEYBOARD || header.kind == RIM_TYPEMOUSE)
                        && is_physical_input_device(header.device)
                    {
                        wake_on_local_input();
                    }
                }
            }
        }

        // DefWindowProcW performs required cleanup for foreground WM_INPUT.
        unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::wake_on_local_input;
    use std::{
        collections::HashMap,
        ffi::c_void,
        ptr::null_mut,
        sync::{mpsc::sync_channel, Mutex, OnceLock},
        thread,
        time::Duration,
    };

    type HidManager = *mut c_void;
    type HidValue = *mut c_void;
    type HidElement = *mut c_void;
    type HidDevice = *mut c_void;
    type CfRunLoop = *mut c_void;
    type CfString = *const c_void;
    type IoReturn = i32;

    static PHYSICAL_HID_CACHE: OnceLock<Mutex<HashMap<usize, bool>>> = OnceLock::new();

    type InputValueCallback = unsafe extern "C" fn(
        context: *mut c_void,
        result: IoReturn,
        sender: *mut c_void,
        value: HidValue,
    );

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOHIDManagerCreate(allocator: *const c_void, options: u32) -> HidManager;
        fn IOHIDManagerSetDeviceMatching(manager: HidManager, matching: *const c_void);
        fn IOHIDManagerRegisterInputValueCallback(
            manager: HidManager,
            callback: Option<InputValueCallback>,
            context: *mut c_void,
        );
        fn IOHIDManagerScheduleWithRunLoop(
            manager: HidManager,
            run_loop: CfRunLoop,
            mode: CfString,
        );
        fn IOHIDManagerOpen(manager: HidManager, options: u32) -> IoReturn;
        fn IOHIDValueGetElement(value: HidValue) -> HidElement;
        fn IOHIDValueGetIntegerValue(value: HidValue) -> isize;
        fn IOHIDElementGetUsagePage(element: HidElement) -> u32;
        fn IOHIDElementGetUsage(element: HidElement) -> u32;
        fn IOHIDElementGetDevice(element: HidElement) -> HidDevice;
        fn IOHIDDeviceGetProperty(device: HidDevice, key: CfString) -> CfString;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRunLoopGetCurrent() -> CfRunLoop;
        fn CFRunLoopRun();
        fn CFStringCreateWithCString(
            allocator: *const c_void,
            value: *const std::ffi::c_char,
            encoding: u32,
        ) -> CfString;
        fn CFStringGetCString(
            value: CfString,
            buffer: *mut std::ffi::c_char,
            buffer_size: i64,
            encoding: u32,
        ) -> u8;
        fn CFRelease(value: *const c_void);
        static kCFRunLoopDefaultMode: CfString;
    }

    pub fn set_power(on: bool) -> Result<(), String> {
        let (program, args, action) = if on {
            ("/usr/bin/caffeinate", vec!["-u", "-t", "1"], "wake")
        } else {
            ("/usr/bin/pmset", vec!["displaysleepnow"], "turn off")
        };
        let output = std::process::Command::new(program)
            .args(args)
            .output()
            .map_err(|error| format!("Could not {action} the macOS display: {error}"))?;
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

    pub fn start_local_input_monitor() -> Result<(), String> {
        let (sender, receiver) = sync_channel(1);
        thread::Builder::new()
            .name("moonlight-local-hid-wake".into())
            .spawn(move || run_hid_monitor(sender))
            .map_err(|error| format!("Could not start the macOS local-input monitor: {error}"))?;

        receiver.recv_timeout(Duration::from_secs(4)).map_err(|_| {
            "The macOS local-input monitor did not initialize in time.".to_string()
        })?
    }

    fn run_hid_monitor(sender: std::sync::mpsc::SyncSender<Result<(), String>>) {
        let manager = unsafe { IOHIDManagerCreate(null_mut(), 0) };
        if manager.is_null() {
            let _ = sender.send(Err("macOS could not create a HID input monitor.".into()));
            return;
        }

        unsafe {
            // The callback filters to physical keyboard and pointer HID usages.
            IOHIDManagerSetDeviceMatching(manager, null_mut());
            IOHIDManagerRegisterInputValueCallback(manager, Some(input_value_callback), null_mut());
            IOHIDManagerScheduleWithRunLoop(
                manager,
                CFRunLoopGetCurrent(),
                kCFRunLoopDefaultMode,
            );
        }

        let opened = unsafe { IOHIDManagerOpen(manager, 0) };
        if opened != 0 {
            let _ = sender.send(Err(format!(
                "macOS denied access to the local HID devices (IOKit status {opened}). Check System Settings → Privacy & Security → Input Monitoring."
            )));
            return;
        }

        let _ = sender.send(Ok(()));
        unsafe { CFRunLoopRun() };
    }

    unsafe extern "C" fn input_value_callback(
        _context: *mut c_void,
        result: IoReturn,
        _sender: *mut c_void,
        value: HidValue,
    ) {
        if result != 0 || value.is_null() {
            return;
        }
        let element = unsafe { IOHIDValueGetElement(value) };
        if element.is_null() {
            return;
        }

        let page = unsafe { IOHIDElementGetUsagePage(element) };
        let usage = unsafe { IOHIDElementGetUsage(element) };
        let value = unsafe { IOHIDValueGetIntegerValue(value) };

        // Keyboard page 0x07; mouse buttons page 0x09; generic desktop
        // pointer X/Y/wheel usages 0x30, 0x31, and 0x38.
        let is_keyboard = page == 0x07;
        let is_mouse_button = page == 0x09;
        let is_pointer_motion = page == 0x01
            && (usage == 0x30 || usage == 0x31 || usage == 0x38);

        let device = unsafe { IOHIDElementGetDevice(element) };
        if value != 0
            && (is_keyboard || is_mouse_button || is_pointer_motion)
            && is_physical_device(device)
        {
            wake_on_local_input();
        }
    }

    fn is_physical_device(device: HidDevice) -> bool {
        if device.is_null() {
            return false;
        }

        let cache = PHYSICAL_HID_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let device_id = device as usize;
        if let Ok(cache) = cache.lock() {
            if let Some(is_physical) = cache.get(&device_id) {
                return *is_physical;
            }
        }

        // The transport property distinguishes attached USB/Bluetooth and
        // built-in SPI/I2C devices from software-created virtual HID devices.
        let key_name = b"Transport\\0";
        let key = unsafe {
            CFStringCreateWithCString(
                std::ptr::null(),
                key_name.as_ptr() as *const std::ffi::c_char,
                0x08000100, // kCFStringEncodingUTF8
            )
        };
        if key.is_null() {
            return false;
        }

        let transport = unsafe { IOHIDDeviceGetProperty(device, key) };
        unsafe { CFRelease(key) };
        if transport.is_null() {
            return false;
        }

        let mut buffer = [0_i8; 64];
        let converted = unsafe {
            CFStringGetCString(
                transport,
                buffer.as_mut_ptr(),
                buffer.len() as i64,
                0x08000100,
            )
        };
        if converted == 0 {
            return false;
        }

        let transport = unsafe { std::ffi::CStr::from_ptr(buffer.as_ptr()) }
            .to_string_lossy()
            .to_ascii_lowercase();

        matches!(
            transport.as_str(),
            "usb" | "bluetooth" | "spi" | "i2c" | "adb" | "serial"
        )
    }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::wake_on_local_input;
    use evdev::{BusType, Device, EventSummary};
    use std::{io, thread, time::Duration};

    pub fn set_power(on: bool) -> Result<(), String> {
        let session_type = std::env::var("XDG_SESSION_TYPE")
            .unwrap_or_default()
            .to_lowercase();
        let wayland_session = session_type == "wayland"
            || std::env::var_os("WAYLAND_DISPLAY").is_some();
        let x11_session = session_type == "x11"
            || (!wayland_session && std::env::var_os("DISPLAY").is_some());

        // X11 and Wayland are separate paths. A Wayland session may also
        // expose DISPLAY for XWayland; never send X11 DPMS commands in that case.
        if wayland_session {
            return run_checked(
                "wlopm",
                if on { &["--on", "*"] } else { &["--off", "*"] },
                if on { "wake" } else { "turn off" },
                "Wayland",
            );
        }

        if x11_session {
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

        Err("Could not identify a Linux desktop session. X11 uses xset/DPMS; Wayland requires a compositor that supports zwlr-output-power-management-v1 and the wlopm utility.".into())
    }

    fn run_checked(program: &str, args: &[&str], action: &str, session: &str) -> Result<(), String> {
        let output = std::process::Command::new(program)
            .args(args)
            .output()
            .map_err(|error| {
                if program == "wlopm" {
                    format!("Could not {action} the {session} display: install wlopm and use a compositor supporting zwlr-output-power-management-v1. ({error})")
                } else {
                    format!("Could not {action} the {session} display: xset is unavailable. ({error})")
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

    pub fn start_local_input_monitor() -> Result<(), String> {
        let mut monitor_count = 0usize;

        for (path, mut device) in evdev::enumerate() {
            // Sunshine/Moonlight software-created uinput devices are marked
            // BUS_VIRTUAL. Ignore them so remote input cannot trigger our
            // local-only wake callback.
            if device.input_id().bus_type() == BusType::BUS_VIRTUAL {
                continue;
            }

            let is_keyboard = device.supported_keys().is_some();
            let is_relative_pointer = device.supported_relative_axes().is_some();
            let is_absolute_pointer = device.supported_absolute_axes().is_some();
            if !(is_keyboard || is_relative_pointer || is_absolute_pointer) {
                continue;
            }

            device.set_nonblocking(false).map_err(|error| {
                format!("Could not listen to local input device {}: {error}", path.display())
            })?;

            monitor_count += 1;
            thread::Builder::new()
                .name(format!("moonlight-hid-{}", monitor_count))
                .spawn(move || loop {
                    match device.fetch_events() {
                        Ok(events) => {
                            for event in events {
                                let local_activity = match event.destructure() {
                                    EventSummary::Key(_, _, value) => value == 1,
                                    EventSummary::RelativeAxis(_, _, value) => value != 0,
                                    EventSummary::AbsoluteAxis(_, _, _) => true,
                                    _ => false,
                                };
                                if local_activity {
                                    wake_on_local_input();
                                }
                            }
                        }
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                        Err(error) => {
                            eprintln!("Local input monitor for {} stopped: {error}", path.display());
                            break;
                        }
                    }
                })
                .map_err(|error| format!("Could not start local input device monitor: {error}"))?;
        }

        if monitor_count == 0 {
            return Err("No accessible physical keyboard or mouse devices were found. Linux input-device permissions may need to allow the logged-in desktop user to read /dev/input/event*.".into());
        }

        Ok(())
    }
}
