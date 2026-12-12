use open;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    net::TcpStream,
    path::{Path, PathBuf},
    sync::Arc,
    process::{Child, Command, Stdio},
    sync::Mutex,
    thread,
    time::Duration,
};
use tauri::{
    AppHandle, Emitter, Manager, State, WebviewUrl,
    webview::WebviewWindowBuilder,
};

const MOONLIGHT_ORIGIN: &str = "http://127.0.0.1:8080";
const SUNSHINE_SETTINGS_PAGE: &str = "https://localhost:47990";
const SUNSHINE_PORT: u16 = 47989;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DesktopStatus {
    sunshine_installed: bool,
    sunshine_running: bool,
    moonlight_running: bool,
    cloudflared_installed: bool,
    paired: bool,
    share_url: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct SavedSetup {
    host_id: Option<u32>,
    paired: bool,
}

struct DesktopState {
    app_data_dir: PathBuf,
    server_child: Mutex<Option<Child>>,
    sunshine_child: Mutex<Option<Child>>,
    tunnel_child: Mutex<Option<Child>>,
    share_url: Arc<Mutex<Option<String>>>,
}

impl DesktopState {
    fn saved_path(&self) -> PathBuf {
        self.app_data_dir.join("desktop-setup.json")
    }

    fn load_saved(&self) -> SavedSetup {
        fs::read_to_string(self.saved_path())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

}

fn port_open(port: u16) -> bool {
    TcpStream::connect_timeout(
        &format!("127.0.0.1:{port}").parse().expect("valid local socket address"),
        Duration::from_millis(350),
    )
    .is_ok()
}

fn find_in_path(program: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|path| path.join(program))
        .find(|candidate| candidate.is_file())
}

fn sunshine_program(state: &DesktopState) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let name = "sunshine.exe";
    #[cfg(not(target_os = "windows"))]
    let name = "sunshine";

    find_in_path(name).or_else(|| {
        #[cfg(target_os = "linux")]
        {
            let local = state.app_data_dir.join("bin/sunshine.AppImage");
            if local.is_file() {
                return Some(local);
            }
        }
        None
    })
}

fn copy_directory(source: &Path, destination: &Path) -> Result<(), String> {
    fs::create_dir_all(destination)
        .map_err(|error| format!("Could not create {}: {error}", destination.display()))?;

    for entry in fs::read_dir(source)
        .map_err(|error| format!("Could not read {}: {error}", source.display()))?
    {
        let entry = entry.map_err(|error| error.to_string())?;
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        let metadata = entry.metadata().map_err(|error| error.to_string())?;

        if metadata.is_dir() {
            copy_directory(&source_path, &destination_path)?;
        } else {
            fs::copy(&source_path, &destination_path)
                .map_err(|error| format!("Could not copy {}: {error}", source_path.display()))?;
        }
    }
    Ok(())
}

fn wait_for_port(port: u16, seconds: u64) -> bool {
    for _ in 0..(seconds * 4) {
        if port_open(port) {
            return true;
        }
        thread::sleep(Duration::from_millis(250));
    }
    false
}

#[tauri::command]
fn get_status(state: State<'_, DesktopState>) -> DesktopStatus {
    let saved = state.load_saved();
    DesktopStatus {
        sunshine_installed: sunshine_program(&state).is_some() || port_open(SUNSHINE_PORT),
        sunshine_running: port_open(SUNSHINE_PORT),
        moonlight_running: port_open(8080),
        cloudflared_installed: cloudflared_program(&state).is_some(),
        paired: saved.paired,
        share_url: state
            .share_url
            .lock()
            .ok()
            .and_then(|url| url.clone()),
    }
}

#[tauri::command]
fn install_sunshine(state: State<'_, DesktopState>) -> Result<String, String> {
    if sunshine_program(&state).is_some() || port_open(SUNSHINE_PORT) {
        return Ok("Sunshine is already installed.".to_string());
    }

    #[cfg(target_os = "linux")]
    {
        install_sunshine_linux(&state)?;
        if sunshine_program(&state).is_none() {
            return Err("The installer finished, but Sunshine was not found on PATH. Sign out and back in, then retry.".to_string());
        }
        return Ok("Sunshine installed successfully.".to_string());
    }

    #[cfg(target_os = "macos")]
    {
        return Err("The macOS Sunshine installer is being added next. You can install Sunshine from https://sunshine.lizardbyte.dev/ for now.".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        return Err("The Windows Sunshine installer is being added next. You can install Sunshine from https://sunshine.lizardbyte.dev/ for now.".to_string());
    }
}

#[cfg(target_os = "linux")]
fn install_sunshine_linux(state: &DesktopState) -> Result<(), String> {
    let os_release = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let mut os_id = String::new();
    let mut version = String::new();
    for line in os_release.lines() {
        if let Some(value) = line.strip_prefix("ID=") {
            os_id = value.trim_matches('"').to_ascii_lowercase();
        } else if let Some(value) = line.strip_prefix("VERSION_ID=") {
            version = value.trim_matches('"').to_string();
        }
    }

    if os_id == "arch" || Path::new("/etc/arch-release").exists() {
        let pacman_config = fs::read_to_string("/etc/pacman.conf").unwrap_or_default();
        if !pacman_config.contains("[lizardbyte]") {
            return Err(
                "The official LizardByte pacman repository is not configured. Add the [lizardbyte] repository from https://github.com/LizardByte/pacman-repo, then retry Install Sunshine.".to_string()
            );
        }
        let status = Command::new("pkexec")
            .args(["pacman", "-S", "--needed", "--noconfirm", "sunshine"])
            .status()
            .map_err(|error| format!("Could not start the Arch installer. Install polkit first: {error}"))?;
        if !status.success() {
            return Err("Arch could not install Sunshine. Check the package manager output and retry.".to_string());
        }
        return Ok(());
    }

    if os_id == "ubuntu" || os_id == "debian" {
        let arch = match std::env::consts::ARCH {
            "x86_64" => "amd64",
            "aarch64" => "arm64",
            other => {
                return Err(format!("Automatic Sunshine installation is not configured for Linux architecture {other}."));
            }
        };
        let asset = if os_id == "ubuntu" && version.starts_with("24.04") {
            format!("sunshine-ubuntu-24.04-{arch}.deb")
        } else if os_id == "ubuntu" && version.starts_with("22.04") {
            format!("sunshine-ubuntu-22.04-{arch}.deb")
        } else if os_id == "debian" && (version.starts_with("13") || version.to_ascii_lowercase().contains("trixie")) {
            format!("sunshine-debian-trixie-{arch}.deb")
        } else {
            return Err(format!("Automatic Sunshine installation is not configured for {os_id} {version}. Install the package from https://sunshine.lizardbyte.dev/ and reopen this app."));
        };

        let package = download_release_asset(&asset, &state.app_data_dir.join("downloads"))?;
        let status = Command::new("pkexec")
            .arg("apt")
            .arg("install")
            .arg("-y")
            .arg(package)
            .status()
            .map_err(|error| format!("Could not start the package installer: {error}"))?;
        if !status.success() {
            return Err("The Debian package installer did not complete. Check the package manager message and retry.".to_string());
        }
        return Ok(());
    }

    if os_id == "fedora" {
        let enable = Command::new("pkexec")
            .args(["dnf", "copr", "enable", "lizardbyte/stable", "-y"])
            .status()
            .map_err(|error| format!("Could not enable the official Sunshine repository: {error}"))?;
        if !enable.success() {
            return Err("Could not enable the LizardByte stable repository.".to_string());
        }
        let install = Command::new("pkexec")
            .args(["dnf", "install", "Sunshine", "-y"])
            .status()
            .map_err(|error| format!("Could not start the Sunshine package installer: {error}"))?;
        if !install.success() {
            return Err("Fedora could not install Sunshine.".to_string());
        }
        return Ok(());
    }

    Err(format!("Automatic Sunshine installation is not configured for this Linux distribution ({os_id}). Install Sunshine from https://sunshine.lizardbyte.dev/ and reopen this app."))
}

#[cfg(target_os = "linux")]
fn download_release_asset(asset: &str, destination: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    let url = format!("https://github.com/LizardByte/Sunshine/releases/latest/download/{asset}");
    let response = Client::builder()
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|error| error.to_string())?
        .get(&url)
        .send()
        .map_err(|error| format!("Could not download Sunshine: {error}"))?
        .error_for_status()
        .map_err(|error| format!("Sunshine download failed: {error}"))?;
    let path = destination.join(asset);
    let bytes = response.bytes().map_err(|error| error.to_string())?;
    fs::write(&path, &bytes).map_err(|error| format!("Could not save Sunshine installer: {error}"))?;
    Ok(path)
}

fn cloudflared_program(state: &DesktopState) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let name = "cloudflared.exe";
    #[cfg(not(target_os = "windows"))]
    let name = "cloudflared";

    find_in_path(name).or_else(|| {
        let local = state.app_data_dir.join("bin").join(name);
        local.is_file().then_some(local)
    })
}

#[cfg(target_os = "linux")]
fn ensure_cloudflared(state: &DesktopState) -> Result<PathBuf, String> {
    if let Some(path) = cloudflared_program(state) {
        return Ok(path);
    }

    let asset = match std::env::consts::ARCH {
        "x86_64" => "cloudflared-linux-amd64",
        "aarch64" => "cloudflared-linux-arm64",
        other => return Err(format!("Automatic cloudflared installation is not configured for Linux architecture {other}.")),
    };

    let bin_dir = state.app_data_dir.join("bin");
    fs::create_dir_all(&bin_dir).map_err(|error| format!("Could not create the app binary directory: {error}"))?;
    let binary = bin_dir.join("cloudflared");
    let url = format!("https://github.com/cloudflare/cloudflared/releases/latest/download/{asset}");
    let response = Client::builder()
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|error| error.to_string())?
        .get(&url)
        .send()
        .map_err(|error| format!("Could not download Cloudflare Tunnel: {error}"))?
        .error_for_status()
        .map_err(|error| format!("Cloudflare Tunnel download failed: {error}"))?;
    let bytes = response.bytes().map_err(|error| error.to_string())?;
    fs::write(&binary, &bytes).map_err(|error| format!("Could not save cloudflared: {error}"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o755))
            .map_err(|error| format!("Could not make cloudflared executable: {error}"))?;
    }

    Ok(binary)
}

#[cfg(not(target_os = "linux"))]
fn ensure_cloudflared(state: &DesktopState) -> Result<PathBuf, String> {
    cloudflared_program(state).ok_or_else(|| {
        "Cloudflared is not installed. Install it from https://developers.cloudflare.com/tunnel/downloads/ and restart Moonlight Universal.".to_string()
    })
}

fn extract_quick_tunnel_url(line: &str) -> Option<String> {
    for part in line.split_whitespace() {
        let candidate = part.trim_matches(|character: char| {
            matches!(character, '(' | ')' | '[' | ']' | '"' | '\'' | ',' | ';')
        });
        if candidate.starts_with("https://") && candidate.ends_with(".trycloudflare.com") {
            return Some(candidate.to_string());
        }
    }
    None
}

fn watch_cloudflared_output<R>(reader: R, app: AppHandle, share_url: Arc<Mutex<Option<String>>>)
where
    R: Read + Send + 'static,
{
    thread::spawn(move || {
        for line in BufReader::new(reader).lines().flatten() {
            let Some(url) = extract_quick_tunnel_url(&line) else {
                continue;
            };

            let Ok(mut saved_url) = share_url.lock() else {
                return;
            };
            if saved_url.is_none() {
                *saved_url = Some(url.clone());
                drop(saved_url);
                let _ = app.emit("share-url", url);
            }
        }
    });
}

fn start_quick_tunnel(app: &AppHandle, state: &DesktopState) -> Result<(), String> {
    {
        let mut slot = state.tunnel_child.lock().map_err(|_| "Tunnel process lock failed")?;
        if let Some(child) = slot.as_mut() {
            match child.try_wait() {
                Ok(None) => {
                    if let Some(url) = state
                        .share_url
                        .lock()
                        .map_err(|_| "Share URL lock failed")?
                        .clone()
                    {
                        let _ = app.emit("share-url", url);
                    }
                    return Ok(());
                }
                Ok(Some(_)) | Err(_) => {
                    *slot = None;
                    if let Ok(mut url) = state.share_url.lock() {
                        *url = None;
                    }
                }
            }
        }
    }

    let binary = ensure_cloudflared(state)?;
    let mut child = Command::new(binary)
        .args(["tunnel", "--no-autoupdate", "--url", MOONLIGHT_ORIGIN])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start Cloudflare Tunnel: {error}"))?;

    if let Some(stdout) = child.stdout.take() {
        watch_cloudflared_output(stdout, app.clone(), state.share_url.clone());
    }
    if let Some(stderr) = child.stderr.take() {
        watch_cloudflared_output(stderr, app.clone(), state.share_url.clone());
    }

    *state.tunnel_child.lock().map_err(|_| "Tunnel process lock failed")? = Some(child);
    Ok(())
}

#[tauri::command]
fn start_sharing(app: AppHandle, state: State<'_, DesktopState>) -> Result<(), String> {
    if !port_open(8080) {
        return Err("Start Moonlight Web before creating a share link.".to_string());
    }
    start_quick_tunnel(&app, &state)
}

#[tauri::command]
fn start_services(app: AppHandle, state: State<'_, DesktopState>) -> Result<String, String> {
    start_sunshine(&state)?;
    start_moonlight(&app, &state)?;
    Ok("Sunshine and Moonlight Web are running.".to_string())
}

fn start_sunshine(state: &DesktopState) -> Result<(), String> {
    if port_open(SUNSHINE_PORT) {
        return Ok(());
    }
    let program = sunshine_program(state)
        .ok_or_else(|| "Sunshine is not installed. Install it first.".to_string())?;

    #[cfg(target_os = "linux")]
    {
        let unit = Command::new("systemctl")
            .args(["--user", "cat", "sunshine.service"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if matches!(unit, Ok(status) if status.success()) {
            let status = Command::new("systemctl")
                .args(["--user", "start", "sunshine.service"])
                .status()
                .map_err(|error| format!("Could not start Sunshine: {error}"))?;
            if !status.success() {
                return Err("Could not start the Sunshine user service.".to_string());
            }
        } else {
            let child = Command::new(program)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|error| format!("Could not start Sunshine: {error}"))?;
            *state.sunshine_child.lock().map_err(|_| "Sunshine process lock failed")? = Some(child);
        }
    }

    #[cfg(target_os = "macos")]
    {
        let status = Command::new("open")
            .args(["-a", "Sunshine"])
            .status()
            .map_err(|error| format!("Could not open Sunshine: {error}"))?;
        if !status.success() {
            return Err("Could not open the Sunshine app.".to_string());
        }
    }

    #[cfg(target_os = "windows")]
    {
        let child = Command::new(program)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("Could not start Sunshine: {error}"))?;
        *state.sunshine_child.lock().map_err(|_| "Sunshine process lock failed")? = Some(child);
    }

    if !wait_for_port(SUNSHINE_PORT, 25) {
        return Err("Sunshine did not start listening on port 47989. Check its installation and display-capture permissions.".to_string());
    }
    Ok(())
}

fn start_moonlight(app: &AppHandle, state: &DesktopState) -> Result<(), String> {
    if port_open(8080) {
        return Ok(());
    }

    let resource_dir = app.path().resource_dir().map_err(|error| error.to_string())?;
    let binary_name = if cfg!(target_os = "windows") {
        "web-server.exe"
    } else {
        "web-server"
    };
    let binary = resource_dir.join("resources").join(binary_name);
    if !binary.is_file() {
        return Err(format!("The Moonlight Web server binary is missing from the app resources: {}", binary.display()));
    }

    let bundled_static = resource_dir.join("resources").join("static");
    if !bundled_static.is_dir() {
        return Err("The bundled Moonlight Web frontend is missing from app resources.".to_string());
    }

    let static_dir = state.app_data_dir.join("static");
    if static_dir.exists() {
        fs::remove_dir_all(&static_dir).map_err(|error| error.to_string())?;
    }
    copy_directory(&bundled_static, &static_dir)?;

    fs::create_dir_all(state.app_data_dir.join("server"))
        .map_err(|error| format!("Could not prepare Moonlight Web data directory: {error}"))?;

    let logs = state.app_data_dir.join("logs");
    fs::create_dir_all(&logs).map_err(|error| error.to_string())?;
    let log_path = logs.join("moonlight-web.log");
    let log = File::create(&log_path).map_err(|error| error.to_string())?;
    let error_log = log.try_clone().map_err(|error| error.to_string())?;

    let child = Command::new(binary)
        .current_dir(&state.app_data_dir)
        .env("BIND_ADDRESS", "127.0.0.1:8080")
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(error_log))
        .spawn()
        .map_err(|error| format!("Could not start Moonlight Web: {error}"))?;

    *state.server_child.lock().map_err(|_| "Moonlight Web process lock failed")? = Some(child);

    if !wait_for_port(8080, 30) {
        return Err(format!("Moonlight Web did not start. Its log is at {}", log_path.display()));
    }
    Ok(())
}

#[tauri::command]
fn start_pairing(
    app: AppHandle,
    state: State<'_, DesktopState>,
    username: String,
    password: String,
) -> Result<(), String> {
    if username.trim().is_empty() || password.is_empty() {
        return Err("Enter your Moonlight Web username and password.".to_string());
    }
    if !port_open(8080) || !port_open(SUNSHINE_PORT) {
        return Err("Start Sunshine and Moonlight Web before pairing.".to_string());
    }

    let app_data_dir = state.app_data_dir.clone();
    thread::spawn(move || {
        if let Err(error) = perform_pairing(&app, &app_data_dir, username, password) {
            let _ = app.emit("pair-error", error);
        }
    });
    Ok(())
}

fn perform_pairing(
    app: &AppHandle,
    app_data_dir: &Path,
    username: String,
    password: String,
) -> Result<(), String> {
    let client = Client::builder()
        .cookie_store(true)
        .timeout(Duration::from_secs(60 * 60))
        .build()
        .map_err(|error| format!("Could not create the Moonlight Web API client: {error}"))?;

    client
        .post(format!("{MOONLIGHT_ORIGIN}/api/login"))
        .json(&json!({ "name": username, "password": password }))
        .send()
        .map_err(|error| format!("Could not sign into Moonlight Web: {error}"))?
        .error_for_status()
        .map_err(|_| "Moonlight Web rejected those credentials. On first launch, this also creates the administrator account.".to_string())?;

    let state_path = app_data_dir.join("desktop-setup.json");
    let mut saved: SavedSetup = fs::read_to_string(&state_path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();

    let host_id = if let Some(id) = saved.host_id {
        id
    } else {
        let host: Value = client
            .post(format!("{MOONLIGHT_ORIGIN}/api/host"))
            .json(&json!({ "address": "localhost", "http_port": null }))
            .send()
            .map_err(|error| format!("Could not add this PC to Moonlight Web: {error}"))?
            .error_for_status()
            .map_err(|error| format!("Could not add this PC to Moonlight Web: {error}"))?
            .json()
            .map_err(|error| format!("Moonlight Web returned an invalid host response: {error}"))?;

        let id = host
            .get("host")
            .and_then(|host| host.get("host_id"))
            .and_then(Value::as_u64)
            .ok_or_else(|| "Moonlight Web did not return a host ID.".to_string())? as u32;
        saved.host_id = Some(id);
        fs::write(&state_path, serde_json::to_vec_pretty(&saved).map_err(|e| e.to_string())?)
            .map_err(|error| format!("Could not save the host setup: {error}"))?;
        id
    };

    // Recover cleanly if the app closed after Sunshine accepted the PIN but
    // before the paired state was written to the desktop setup file.
    if let Ok(response) = client
        .get(format!("{MOONLIGHT_ORIGIN}/api/host"))
        .query(&[("host_id", host_id)])
        .send()
        && let Ok(response) = response.error_for_status()
        && let Ok(host_response) = response.json::<Value>()
        && host_response
            .get("host")
            .and_then(|host| host.get("paired"))
            .and_then(Value::as_str)
            == Some("Paired")
    {
        saved.paired = true;
        fs::write(
            &state_path,
            serde_json::to_vec_pretty(&saved).map_err(|error| error.to_string())?,
        )
        .map_err(|error| format!("Could not save the paired status: {error}"))?;
        app.emit("pair-success", "Sunshine is already paired with Moonlight Web.")
            .map_err(|error| error.to_string())?;
        return Ok(());
    }

    let mut response = client
        .post(format!("{MOONLIGHT_ORIGIN}/api/pair"))
        .json(&json!({ "host_id": host_id }))
        .send()
        .map_err(|error| format!("Could not start Sunshine pairing: {error}"))?
        .error_for_status()
        .map_err(|error| format!("Moonlight Web could not start pairing: {error}"))?;

    let mut reader = BufReader::new(&mut response);
    let mut first_line = String::new();
    reader
        .read_line(&mut first_line)
        .map_err(|error| format!("Could not read the Sunshine pairing PIN: {error}"))?;
    let first: Value = serde_json::from_str(first_line.trim())
        .map_err(|error| format!("Moonlight Web returned an invalid pairing response: {error}"))?;

    if let Some(pin) = first.get("Pin").and_then(Value::as_str) {
        app.emit("pair-pin", pin.to_string())
            .map_err(|error| format!("Could not display the pairing PIN: {error}"))?;
    } else {
        return Err(format!("Moonlight Web could not create a pairing PIN: {first}"));
    }

    let mut second_line = String::new();
    reader
        .read_line(&mut second_line)
        .map_err(|error| format!("Could not read the pairing result: {error}"))?;
    if second_line.trim().is_empty() {
        return Err("Sunshine closed the pairing request before it completed.".to_string());
    }

    let second: Value = serde_json::from_str(second_line.trim())
        .map_err(|error| format!("Moonlight Web returned an invalid pairing result: {error}"))?;
    if second.get("Paired").is_none() {
        return Err("Sunshine did not accept the pairing PIN. Check the PIN page and try again.".to_string());
    }

    saved.paired = true;
    fs::write(&state_path, serde_json::to_vec_pretty(&saved).map_err(|e| e.to_string())?)
        .map_err(|error| format!("The PC paired, but the app could not save that status: {error}"))?;
    app.emit("pair-success", "Sunshine is paired with Moonlight Web.")
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn find_local_pairing_id(pairings: &[Value]) -> Result<String, String> {
    let local: Vec<&Value> = pairings
        .iter()
        .filter(|pairing| {
            let address = pairing
                .get("address")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            address.starts_with("127.")
                || address == "::1"
                || address.starts_with("[::1]")
                || address == "localhost"
                || address.starts_with("::ffff:127.")
        })
        .collect();

    let selected = if local.len() == 1 {
        Some(local[0])
    } else if pairings.len() == 1 {
        Some(&pairings[0])
    } else {
        None
    };
    let selected = selected.ok_or_else(|| {
        "Sunshine has multiple pending pairing requests. Cancel the other request in Sunshine and try again.".to_string()
    })?;

    let id = selected
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| "Sunshine's pairing request did not include an ID.".to_string())?
        .to_string();
    if id.len() != 32 || !id.chars().all(|character| character.is_ascii_hexdigit()) {
        return Err("Sunshine returned an invalid pairing request ID.".to_string());
    }
    Ok(id)
}

fn send_sunshine_pin(username: String, password: String, pin: String) -> Result<(), String> {
    if username.trim().is_empty() || password.is_empty() {
        return Err("Enter your Sunshine username and password.".to_string());
    }
    if pin.len() != 4 || !pin.chars().all(|character| character.is_ascii_digit()) {
        return Err("The pairing code must be four digits.".to_string());
    }

    let client = Client::builder()
        .danger_accept_invalid_certs(true)
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(60 * 10))
        .build()
        .map_err(|error| format!("Could not create a connection to Sunshine: {error}"))?;

    let initial = client
        .get("https://localhost:47990/api/pin")
        .basic_auth(&username, Some(&password))
        .send()
        .map_err(|error| format!("Could not sign in to Sunshine's local API: {error}"))?;

    if initial.status().as_u16() == 401 || initial.status().as_u16() == 403 {
        return Err("Sunshine rejected the login. Check the Sunshine username and password from Sunshine settings.".to_string());
    }

    // Older Sunshine versions support POST /api/pin but do not expose the
    // pending-pairing list or pairing IDs.
    if initial.status().as_u16() == 404 || initial.status().as_u16() == 405 {
        let result: Value = client
            .post("https://localhost:47990/api/pin")
            .basic_auth(&username, Some(&password))
            .json(&json!({ "pin": pin, "name": "Moonlight Universal" }))
            .send()
            .map_err(|error| format!("Could not send the PIN to Sunshine: {error}"))?
            .error_for_status()
            .map_err(|error| format!("Sunshine did not accept the PIN: {error}"))?
            .json()
            .map_err(|error| format!("Sunshine returned an invalid PIN response: {error}"))?;

        return if result.get("status").and_then(Value::as_bool) == Some(true) {
            Ok(())
        } else {
            Err("Sunshine did not confirm the PIN. Check the code and try again.".to_string())
        };
    }

    let mut pending: Value = initial
        .error_for_status()
        .map_err(|error| format!("Sunshine could not list pending pairing requests: {error}"))?
        .json()
        .map_err(|error| format!("Sunshine returned an invalid pending-pairing response: {error}"))?;

    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let pairing_id = loop {
        let pairings = pending
            .get("pairings")
            .and_then(Value::as_array)
            .ok_or_else(|| "Sunshine did not return its pending pairing list.".to_string())?;

        if !pairings.is_empty() {
            break find_local_pairing_id(pairings)?;
        }
        if std::time::Instant::now() >= deadline {
            return Err("Sunshine did not show the pairing request. Make sure Sunshine is running, then try again.".to_string());
        }

        thread::sleep(Duration::from_millis(400));
        pending = client
            .get("https://localhost:47990/api/pin")
            .basic_auth(&username, Some(&password))
            .send()
            .map_err(|error| format!("Could not check Sunshine's pending pairings: {error}"))?
            .error_for_status()
            .map_err(|error| format!("Sunshine could not list pending pairing requests: {error}"))?
            .json()
            .map_err(|error| format!("Sunshine returned an invalid pending-pairing response: {error}"))?;
    };

    let result: Value = client
        .post("https://localhost:47990/api/pin")
        .basic_auth(&username, Some(&password))
        .json(&json!({
            "pairing_id": pairing_id,
            "pin": pin,
            "name": "Moonlight Universal"
        }))
        .send()
        .map_err(|error| format!("Could not send the PIN to Sunshine: {error}"))?
        .error_for_status()
        .map_err(|error| format!("Sunshine did not accept the PIN: {error}"))?
        .json()
        .map_err(|error| format!("Sunshine returned an invalid PIN response: {error}"))?;

    if result.get("status").and_then(Value::as_bool) == Some(true) {
        Ok(())
    } else {
        Err("Sunshine did not confirm the PIN. Check the code and try again.".to_string())
    }
}

#[tauri::command]
fn submit_sunshine_pin(
    app: AppHandle,
    username: String,
    password: String,
    pin: String,
) -> Result<(), String> {
    thread::spawn(move || {
        if let Err(error) = send_sunshine_pin(username, password, pin) {
            let _ = app.emit("pair-error", error);
        }
    });
    Ok(())
}

#[tauri::command]
fn open_sunshine_settings_page(state: State<'_, DesktopState>) -> Result<(), String> {
    start_sunshine(&state)?;
    open::that(SUNSHINE_SETTINGS_PAGE)
        .map_err(|error| format!("Could not open Sunshine settings: {error}"))
}


#[tauri::command]
async fn open_moonlight_window(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("stream") {
        return window
            .set_focus()
            .map_err(|error| format!("Could not focus the Moonlight Web window: {error}"));
    }

    let url = WebviewUrl::External(
        MOONLIGHT_ORIGIN
            .parse()
            .expect("the local Moonlight Web URL is valid"),
    );

    WebviewWindowBuilder::new(&app, "stream", url)
        .title("Moonlight Web")
        .inner_size(1360.0, 860.0)
        .min_inner_size(900.0, 600.0)
        .on_navigation(|url| {
            (url.scheme() == "http"
                && url.host_str() == Some("127.0.0.1")
                && url.port() == Some(8080))
                || (url.scheme() == "ws"
                    && url.host_str() == Some("127.0.0.1")
                    && url.port() == Some(8080))
        })
        .build()
        .map(|_| ())
        .map_err(|error| format!("Could not open the Moonlight Web window: {error}"))
}

pub fn run() {
    let app = tauri::Builder::default()
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;
            fs::create_dir_all(&app_data_dir)?;
            app.manage(DesktopState {
                app_data_dir,
                server_child: Mutex::new(None),
                sunshine_child: Mutex::new(None),
                tunnel_child: Mutex::new(None),
                share_url: Arc::new(Mutex::new(None)),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_status,
            install_sunshine,
            start_services,
            start_pairing,
            submit_sunshine_pin,
            open_sunshine_settings_page,
            open_moonlight_window,
            start_sharing
        ])
        .build(tauri::generate_context!())
        .expect("error while building Moonlight Universal");

    app.run(|app_handle, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            if let Some(state) = app_handle.try_state::<DesktopState>() {
                if let Ok(mut child) = state.tunnel_child.lock() {
                    if let Some(mut child) = child.take() {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                }
                if let Ok(mut child) = state.server_child.lock() {
                    if let Some(mut child) = child.take() {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                }
                if let Ok(mut child) = state.sunshine_child.lock() {
                    if let Some(mut child) = child.take() {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                }
            }
        }
    });
}
