#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod display_power;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use tauri::{webview::WebviewWindowBuilder, AppHandle, Emitter, Manager, RunEvent, State, WebviewUrl};

#[derive(Deserialize, Clone)]
struct SunshinePin {
    release: String,
    asset: String,
    sha256: String,
}

#[derive(Deserialize)]
struct SunshineLock {
    platforms: std::collections::BTreeMap<String, SunshinePin>,
}

fn sunshine_pin() -> Result<SunshinePin, String> {
    let platform = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "linux-x86_64"
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        "linux-aarch64"
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        "windows-x86_64"
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "macos-aarch64"
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        "macos-x86_64"
    } else {
        return Err("No pinned Sunshine build is available for this platform.".into());
    };
    let lock: SunshineLock = serde_json::from_str(include_str!("../../../sunshine-lock.json"))
        .map_err(|error| format!("The bundled Sunshine version lock is invalid: {error}"))?;
    lock.platforms
        .get(platform)
        .cloned()
        .ok_or_else(|| format!("The Sunshine version lock has no entry for {platform}."))
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path)
        .map_err(|error| format!("Could not open downloaded Sunshine package: {error}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|error| format!("Could not verify downloaded Sunshine package: {error}"))?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

const DEFAULT_WORKER_URL: &str =
    "https://moonlight-universal-rendezvous.humming6ird-9.workers.dev";
const PUBLIC_CONNECT_PAGE: &str = "https://hummingbird-9.github.io/Moonlight-Universal/";
const LOCAL_MOONLIGHT_PAGE: &str = "http://127.0.0.1:8080";
const SUNSHINE_SETTINGS_URL: &str = "https://localhost:47990";
const SOURCE_PAGE_URL: &str = "https://github.com/hummingbird-9/Moonlight-Universal";
const UPSTREAM_PAGE_URL: &str = "https://github.com/MrCreativ3001/moonlight-web-stream";

#[derive(Default)]
struct HostState {
    child: Mutex<Option<Child>>,
}

#[derive(Serialize)]
struct HostStatus {
    running: bool,
    pid: Option<u32>,
}

fn platform_executable(base: &Path) -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        base.with_extension("exe")
    }
    #[cfg(not(target_os = "windows"))]
    {
        base.to_path_buf()
    }
}

fn emit_log(app: &AppHandle, message: impl Into<String>) {
    let _ = app.emit("host-log", message.into());
}

fn config_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map_err(|error| format!("Could not locate the app settings folder: {error}"))
}

fn worker_url_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(config_dir(app)?.join("connector").join("rendezvous-url"))
}

fn get_saved_worker_url(app: &AppHandle) -> Result<String, String> {
    let path = worker_url_path(app)?;
    match fs::read_to_string(path) {
        Ok(value) if !value.trim().is_empty() => Ok(value.trim().to_string()),
        _ => Ok(DEFAULT_WORKER_URL.to_string()),
    }
}

#[tauri::command]
fn get_worker_url(app: AppHandle) -> Result<String, String> {
    get_saved_worker_url(&app)
}

#[tauri::command]
fn save_worker_url(app: AppHandle, worker_url: String) -> Result<(), String> {
    let worker_url = worker_url.trim().trim_end_matches('/');
    if !(worker_url.starts_with("https://")
        || worker_url.starts_with("http://localhost:")
        || worker_url.starts_with("http://127.0.0.1:"))
    {
        return Err("The Rendezvous URL must use HTTPS (HTTP is allowed for local testing).".into());
    }
    if worker_url.len() > 512 {
        return Err("The Rendezvous URL is too long.".into());
    }

    let path = worker_url_path(&app)?;
    let parent = path.parent().ok_or_else(|| "Could not locate the settings folder.".to_string())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create app settings folder: {error}"))?;
    fs::write(path, format!("{worker_url}\n"))
        .map_err(|error| format!("Could not save the Rendezvous URL: {error}"))?;
    Ok(())
}


#[derive(Deserialize)]
struct SavedMoonlightIdentity {
    admin_username: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteLinksResponse {
    authenticated: bool,
    streaming: bool,
    cloudflare_url: Option<String>,
    local_url: Option<String>,
    error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RemoteLinks {
    cloudflare_url: String,
    local_url: Option<String>,
}

#[tauri::command]
fn get_saved_account(app: AppHandle) -> Result<Option<String>, String> {
    let path = config_dir(&app)?.join("connector").join("moonlight-engine.json");
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("Could not read the saved Moonlight Web account: {error}"))?;
    let identity: SavedMoonlightIdentity = serde_json::from_str(&text)
        .map_err(|error| format!("The saved Moonlight Web account file is invalid: {error}"))?;
    Ok(Some(identity.admin_username))
}


fn download_asset(
    url: &str,
    destination: &Path,
    expected_sha256: &str,
) -> Result<(), String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(600))
        .user_agent("Moonlight-Universal")
        .build()
        .map_err(|error| format!("Could not prepare the Sunshine download: {error}"))?;
    let mut response = client
        .get(url)
        .send()
        .map_err(|error| format!("Could not download Sunshine: {error}"))?;
    if !response.status().is_success() {
        return Err(format!("The Sunshine download returned HTTP {}.", response.status()));
    }

    let parent = destination
        .parent()
        .ok_or_else(|| "Could not locate the private Sunshine folder.".to_string())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create the private Sunshine folder: {error}"))?;
    let temporary = destination.with_extension("download");
    let write_result = (|| -> Result<(), String> {
        let mut file = fs::File::create(&temporary)
            .map_err(|error| format!("Could not create the Sunshine download file: {error}"))?;
        std::io::copy(&mut response, &mut file)
            .map_err(|error| format!("Could not write the Sunshine download: {error}"))?;
        file.sync_all()
            .map_err(|error| format!("Could not finish writing the Sunshine download: {error}"))?;
        Ok(())
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }

    let actual_sha256 = match sha256_file(&temporary) {
        Ok(value) => value,
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
    };
    if !actual_sha256.eq_ignore_ascii_case(expected_sha256) {
        let _ = fs::remove_file(&temporary);
        return Err(format!(
            "The Sunshine package checksum did not match the pinned release. Expected {expected_sha256}, got {actual_sha256}. The file was discarded."
        ));
    }

    fs::rename(&temporary, destination)
        .map_err(|error| format!("Could not install the downloaded Sunshine file: {error}"))?;
    Ok(())
}

fn save_sunshine_version(
    private_root: &Path,
    release: &str,
    sha256: &str,
) -> Result<(), String> {
    fs::write(private_root.join(".moonlight-version"), format!("{release}\n"))
        .map_err(|error| format!("Could not record the downloaded Sunshine version: {error}"))?;
    fs::write(private_root.join(".moonlight-sha256"), format!("{sha256}\n"))
        .map_err(|error| format!("Could not record the Sunshine package checksum: {error}"))
}

fn private_sunshine_is_ready(private_root: &Path, pin: &SunshinePin) -> bool {
    let version_matches = fs::read_to_string(private_root.join(".moonlight-version"))
        .is_ok_and(|version| version.trim() == pin.release);
    let checksum_matches = fs::read_to_string(private_root.join(".moonlight-sha256"))
        .is_ok_and(|checksum| checksum.trim().eq_ignore_ascii_case(&pin.sha256));
    if !version_matches || !checksum_matches {
        return false;
    }

    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        let appimage = private_root.join("sunshine.AppImage");
        return fs::metadata(&appimage).is_ok_and(|metadata| {
            metadata.is_file()
                && metadata.len() > 10 * 1024 * 1024
                && metadata.permissions().mode() & 0o111 != 0
        });
    }

    #[cfg(target_os = "windows")]
    {
        find_named_path(private_root, "sunshine.exe", false, 12).is_some()
    }

    #[cfg(target_os = "macos")]
    {
        find_named_path(private_root, "sunshine", false, 12).is_some()
            || find_named_path(private_root, "Sunshine", false, 12).is_some()
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn find_named_path(root: &Path, name: &str, want_directory: bool, depth: usize) -> Option<PathBuf> {
    if depth == 0 || !root.is_dir() {
        return None;
    }
    for entry in fs::read_dir(root).ok()?.flatten() {
        let path = entry.path();
        let file_type = entry.file_type().ok()?;
        let matches = path
            .file_name()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.eq_ignore_ascii_case(name));
        if matches && ((want_directory && file_type.is_dir()) || (!want_directory && file_type.is_file())) {
            return Some(path);
        }
        if file_type.is_dir() {
            if let Some(found) = find_named_path(&path, name, want_directory, depth - 1) {
                return Some(found);
            }
        }
    }
    None
}

#[tauri::command]
fn download_sunshine(app: AppHandle) -> Result<String, String> {
    let pin = sunshine_pin()?;
    let private_root = config_dir(&app)?.join("sunshine");
    fs::create_dir_all(&private_root)
        .map_err(|error| format!("Could not create the private Sunshine folder: {error}"))?;
    if private_sunshine_is_ready(&private_root, &pin) {
        return Ok(format!(
            "Sunshine {} is already available in Moonlight Universal's private app folder.",
            pin.release
        ));
    }

    let url = format!(
        "https://github.com/SunshineStream/Sunshine/releases/download/v{}/{}",
        pin.release, pin.asset
    );

    #[cfg(target_os = "linux")]
    {
        let destination = private_root.join("sunshine.AppImage");
        download_asset(&url, &destination, &pin.sha256)?;
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(&destination)
            .map_err(|error| format!("Could not inspect downloaded Sunshine: {error}"))?
            .permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&destination, permissions)
            .map_err(|error| format!("Could not make Sunshine executable: {error}"))?;
    }

    #[cfg(target_os = "windows")]
    {
        let archive = private_root.join("sunshine-windows.zip");
        download_asset(&url, &archive, &pin.sha256)?;
        let status = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Expand-Archive -LiteralPath $args[0] -DestinationPath $args[1] -Force",
            ])
            .arg(&archive)
            .arg(&private_root)
            .status()
            .map_err(|error| format!("Could not unpack the Sunshine download: {error}"))?;
        let _ = fs::remove_file(&archive);
        if !status.success() {
            return Err("Windows could not unpack the pinned Sunshine download.".into());
        }
        if find_named_path(&private_root, "sunshine.exe", false, 12).is_none() {
            return Err("The pinned Sunshine package downloaded, but sunshine.exe was not found inside it.".into());
        }
    }

    #[cfg(target_os = "macos")]
    {
        let archive = private_root.join("sunshine-macos.dmg");
        download_asset(&url, &archive, &pin.sha256)?;
        let mount_point = std::env::temp_dir().join(format!("moonlight-sunshine-mount-{}", std::process::id()));
        fs::create_dir_all(&mount_point)
            .map_err(|error| format!("Could not create the temporary Sunshine mount folder: {error}"))?;
        let attach = Command::new("hdiutil")
            .args(["attach", "-nobrowse", "-readonly", "-mountpoint"])
            .arg(&mount_point)
            .arg(&archive)
            .status()
            .map_err(|error| format!("Could not open the Sunshine disk image: {error}"))?;
        if !attach.success() {
            let _ = fs::remove_file(&archive);
            return Err("macOS could not mount the pinned Sunshine download.".into());
        }

        let copy_result = (|| -> Result<(), String> {
            let app_bundle = find_named_path(&mount_point, "Sunshine.app", true, 8)
                .ok_or_else(|| "The Sunshine disk image does not contain Sunshine.app.".to_string())?;
            let destination = private_root.join("Sunshine.app");
            if destination.exists() {
                fs::remove_dir_all(&destination)
                    .map_err(|error| format!("Could not replace the previous Sunshine app: {error}"))?;
            }
            let status = Command::new("ditto")
                .arg(&app_bundle)
                .arg(&destination)
                .status()
                .map_err(|error| format!("Could not copy Sunshine into its private app folder: {error}"))?;
            if !status.success() {
                return Err("macOS could not copy Sunshine into its private app folder.".into());
            }
            Ok(())
        })();
        let _ = Command::new("hdiutil").args(["detach", "-quiet"]).arg(&mount_point).status();
        let _ = fs::remove_file(&archive);
        let _ = fs::remove_dir(&mount_point);
        copy_result?;
    }

    save_sunshine_version(&private_root, &pin.release, &pin.sha256)?;
    Ok(format!(
        "Pinned Sunshine {} was checksum-verified and installed in Moonlight Universal's private app folder.",
        pin.release
    ))
}

#[tauri::command]
fn find_remote_links(app: AppHandle, username: String, password: String) -> Result<RemoteLinks, String> {
    let username = username.trim();
    if username.is_empty() || username.len() > 256 || password.is_empty() || password.len() > 1024 {
        return Err("Enter a valid Moonlight Web username and password.".to_string());
    }

    let worker_url = get_saved_worker_url(&app)?;
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(40))
        .build()
        .map_err(|error| format!("Could not prepare the secure link request: {error}"))?;
    let response = client
        .post(format!("{worker_url}/v1/host/start"))
        .json(&serde_json::json!({ "username": username, "password": password }))
        .send()
        .map_err(|error| format!("Could not contact the rendezvous service: {error}"))?;

    let status = response.status();
    let body = response.text()
        .map_err(|error| format!("Could not read the link response: {error}"))?;
    let value: serde_json::Value = serde_json::from_str(&body)
        .map_err(|_| format!("The rendezvous service returned an unreadable response (HTTP {status})."))?;

    if !status.is_success() {
        let message = value.get("error").and_then(serde_json::Value::as_str)
            .unwrap_or("The rendezvous service could not retrieve the remote link.");
        return Err(message.to_string());
    }

    let result: RemoteLinksResponse = serde_json::from_value(value)
        .map_err(|_| "The rendezvous service returned an incomplete link response.".to_string())?;
    if !result.authenticated {
        return Err(result.error.unwrap_or_else(|| "That Moonlight Web username or password was not accepted.".to_string()));
    }
    if !result.streaming {
        return Err(result.error.unwrap_or_else(|| "The host has not created its remote link yet. Start Moonlight Universal on the host PC.".to_string()));
    }
    let cloudflare_url = result.cloudflare_url
        .filter(|url| is_cloudflare_quick_tunnel_url(url))
        .ok_or_else(|| "The host did not return a valid Cloudflare Quick Tunnel link.".to_string())?;

    Ok(RemoteLinks {
        cloudflare_url,
        local_url: result.local_url.filter(|url| is_local_network_url(url)),
    })
}

fn is_local_network_url(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else { return false; };
    if parsed.scheme() != "http" || parsed.port_or_known_default() != Some(8080) { return false; }
    let Some(host) = parsed.host_str() else { return false; };
    if host == "localhost" { return true; }
    let Ok(address) = host.parse::<std::net::IpAddr>() else { return false; };
    match address {
        std::net::IpAddr::V4(ip) => {
            let o = ip.octets();
            ip.is_loopback() || o[0] == 10 || (o[0] == 172 && (16..=31).contains(&o[1]))
                || (o[0] == 192 && o[1] == 168) || (o[0] == 169 && o[1] == 254)
        }
        std::net::IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
    }
}

#[tauri::command]
fn host_status(state: State<'_, HostState>) -> HostStatus {
    let Ok(mut guard) = state.child.lock() else {
        return HostStatus { running: false, pid: None };
    };

    let Some(child) = guard.as_mut() else {
        return HostStatus { running: false, pid: None };
    };

    match child.try_wait() {
        Ok(Some(_)) => {
            *guard = None;
            HostStatus { running: false, pid: None }
        }
        Ok(None) => HostStatus { running: true, pid: Some(child.id()) },
        Err(_) => HostStatus { running: true, pid: Some(child.id()) },
    }
}

fn pump_output<R: std::io::Read + Send + 'static>(
    reader: R,
    app: AppHandle,
    prefix: &'static str,
) {
    thread::spawn(move || {
        for line in BufReader::new(reader).lines() {
            match line {
                Ok(line) => emit_log(&app, format!("{prefix}{line}")),
                Err(error) => {
                    emit_log(&app, format!("Log stream closed: {error}"));
                    break;
                }
            }
        }
    });
}

#[tauri::command]
fn start_host(
    app: AppHandle,
    state: State<'_, HostState>,
    worker_url: String,
    admin_username: Option<String>,
    admin_password: Option<String>,
) -> Result<HostStatus, String> {
    let worker_url = worker_url.trim().trim_end_matches('/').to_string();
    if !(worker_url.starts_with("https://")
        || worker_url.starts_with("http://localhost:")
        || worker_url.starts_with("http://127.0.0.1:"))
    {
        return Err("The Rendezvous URL must use HTTPS (HTTP is allowed for local testing).".into());
    }
    if worker_url.len() > 512 {
        return Err("The Rendezvous URL is too long.".into());
    }
    let account = match (admin_username, admin_password) {
        (Some(username), Some(password)) => {
            let username = username.trim().to_string();
            if username.is_empty() || username.len() > 256 || password.is_empty() || password.len() > 1024 {
                return Err("Enter a valid Moonlight Web username and password.".into());
            }
            Some((username, password))
        }
        (None, None) => None,
        _ => return Err("Enter both the Moonlight Web username and password.".into()),
    };

    let mut guard = state.child.lock().map_err(|_| "Host state is unavailable.".to_string())?;
    if let Some(child) = guard.as_mut() {
        match child.try_wait() {
            Ok(None) => {
                return Ok(HostStatus { running: true, pid: Some(child.id()) });
            }
            Ok(Some(_)) => *guard = None,
            Err(error) => return Err(format!("Could not check the existing host process: {error}")),
        }
    }

    let resources = app.path().resource_dir()
        .map_err(|error| format!("Could not locate the installed app resources: {error}"))?;
    let host_dir = resources.join("host");
    let connector = platform_executable(&host_dir.join("moonlight-universal-connector"));
    let engine = platform_executable(&host_dir.join("engine").join("web-server"));
    let static_dir = host_dir.join("static");

    for (label, path) in [
        ("host connector", &connector),
        ("Moonlight Web engine", &engine),
    ] {
        if !path.is_file() {
            return Err(format!("The installed package is missing the {label}: {}", path.display()));
        }
    }
    if !static_dir.join("index.html").is_file() {
        return Err(format!("The installed package is missing frontend files: {}", static_dir.display()));
    }

    let app_config = config_dir(&app)?;
    let rendezvous_file = app_config.join("connector").join("rendezvous-url");
    if let Some(parent) = rendezvous_file.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("Could not create app settings folder: {error}"))?;
    }
    fs::write(&rendezvous_file, format!("{worker_url}\n"))
        .map_err(|error| format!("Could not save the Rendezvous URL: {error}"))?;

    emit_log(&app, "Starting the Moonlight Universal host...");
    emit_log(&app, "Checking installed Sunshine and starting Moonlight Web.");

    let mut command = Command::new(&connector);
    command
        .arg("--engine").arg(&engine)
        .arg("--static-dir").arg(&static_dir)
        .arg("--config-dir").arg(&app_config)
        .arg("--rendezvous-url").arg(&worker_url)
        .arg("--share")
        .arg("run")
        .current_dir(&host_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some((username, password)) = account {
        command
            .env("MOONLIGHT_WEB_ADMIN_USERNAME", username)
            .env("MOONLIGHT_WEB_ADMIN_PASSWORD", password);
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(&connector)
            .map_err(|error| format!("Could not inspect the connector executable: {error}"))?
            .permissions();
        if permissions.mode() & 0o111 == 0 {
            permissions.set_mode(0o755);
            fs::set_permissions(&connector, permissions)
                .map_err(|error| format!("Could not make the connector executable: {error}"))?;
        }
    }

    let mut child = command.spawn()
        .map_err(|error| format!("Could not start the host connector: {error}"))?;
    let pid = child.id();

    if let Some(stdout) = child.stdout.take() {
        pump_output(stdout, app.clone(), "");
    }
    if let Some(stderr) = child.stderr.take() {
        pump_output(stderr, app.clone(), "ERROR: ");
    }

    let address = SocketAddr::from(([127, 0, 0, 1], 8080));
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut ready = false;
    while Instant::now() < deadline {
        if TcpStream::connect_timeout(&address, Duration::from_millis(150)).is_ok() {
            ready = true;
            break;
        }
        if let Some(status) = child.try_wait().map_err(|error| format!("Could not monitor host startup: {error}"))? {
            return Err(format!("The host connector exited during startup ({status}). Check Activity for the reason."));
        }
        thread::sleep(Duration::from_millis(200));
    }
    if !ready {
        stop_child(&mut child);
        return Err("Moonlight Web did not become ready within 60 seconds. Check Activity for the startup error.".into());
    }

    *guard = Some(child);
    emit_log(&app, format!("Host controller started (process {pid})."));
    emit_log(&app, format!("Local Moonlight Web: {LOCAL_MOONLIGHT_PAGE}"));
    emit_log(&app, format!("Public connect page: {PUBLIC_CONNECT_PAGE}"));

    Ok(HostStatus { running: true, pid: Some(pid) })
}

fn stop_child(child: &mut Child) {
    let pid = child.id();

    #[cfg(unix)]
    {
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGINT);
        }
    }

    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        if child.try_wait().ok().flatten().is_some() {
            return;
        }
        thread::sleep(Duration::from_millis(150));
    }

    let _ = child.kill();
    let _ = child.wait();
}

#[tauri::command]
fn stop_host(app: AppHandle, state: State<'_, HostState>) -> Result<(), String> {
    let mut guard = state.child.lock().map_err(|_| "Host state is unavailable.".to_string())?;
    if let Some(mut child) = guard.take() {
        emit_log(&app, "Stopping the host controller...");
        stop_child(&mut child);
    }
    Ok(())
}

#[tauri::command]
async fn open_moonlight_web(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("moonlight-web") {
        window
            .set_focus()
            .map_err(|error| format!("Could not focus the Moonlight Web window: {error}"))?;
        return Ok(());
    }

    let url = LOCAL_MOONLIGHT_PAGE
        .parse()
        .map_err(|error| format!("The local Moonlight Web address is invalid: {error}"))?;
    WebviewWindowBuilder::new(
        &app,
        "moonlight-web",
        WebviewUrl::External(url),
    )
    .title("Moonlight Web")
    .inner_size(1280.0, 820.0)
    .min_inner_size(850.0, 600.0)
    .build()
    .map_err(|error| format!("Could not open Moonlight Web: {error}"))?;
    Ok(())
}

fn is_cloudflare_quick_tunnel_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(|character| matches!(character, '/' | '?' | '#')).next().unwrap_or("");
    host.ends_with(".trycloudflare.com")
        && host.len() <= 253
        && !url.contains('?')
        && !url.contains('#')
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|character| character.is_ascii_alphanumeric() || character == '-')
        })
}

#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    if url != LOCAL_MOONLIGHT_PAGE
        && url != PUBLIC_CONNECT_PAGE
        && url != SUNSHINE_SETTINGS_URL
        && url != SOURCE_PAGE_URL
        && url != UPSTREAM_PAGE_URL
        && !is_cloudflare_quick_tunnel_url(&url)
        && !is_local_network_url(&url)
    {
        return Err("This app can only open approved Moonlight Universal pages or Cloudflare Quick Tunnel links.".into());
    }

    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("cmd");
        command.args(["/C", "start", "", &url]);
        command
    };

    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        command.arg(&url);
        command
    };

    #[cfg(target_os = "linux")]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(&url);
        command
    };

    command.spawn().map_err(|error| format!("Could not open the page: {error}"))?;
    Ok(())
}

fn main() {
    let app = tauri::Builder::default()
        .manage(HostState::default())
        .invoke_handler(tauri::generate_handler![
            get_worker_url,
            save_worker_url,
            get_saved_account,
            download_sunshine,
            find_remote_links,
            host_status,
            start_host,
            stop_host,
            open_moonlight_web,
            open_url,
            display_power::turn_display_off,
            display_power::wake_display,
            display_power::start_local_input_monitor
        ])
        .build(tauri::generate_context!())
        .expect("error while building Moonlight Universal");

    app.run(|handle, event| {
        if matches!(event, RunEvent::Exit) {
            if let Ok(mut guard) = handle.state::<HostState>().child.lock() {
                if let Some(mut child) = guard.take() {
                    stop_child(&mut child);
                }
            }
        }
    });
}
