use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use reqwest::blocking::{Client, Response};
use reqwest::{Method, Url};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    net::UdpSocket,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use tungstenite::{
    client::IntoClientRequest,
    connect,
    http::header::{AUTHORIZATION, HeaderValue},
    protocol::Message,
};

const MAX_RPC_BODY_BYTES: usize = 8 * 1024 * 1024;
const RECONNECT_DELAY: Duration = Duration::from_secs(3);

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProxyRequest {
    id: String,
    request_id: String,
    method: String,
    path: String,
    #[serde(default)]
    headers: HashMap<String, String>,
    body_base64: Option<String>,
}

#[derive(Default)]
struct ShareState {
    child: Option<Child>,
    cloudflare_url: Option<String>,
    local_url: Option<String>,
    log_path: Option<PathBuf>,
}

impl ShareState {
    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.cloudflare_url = None;
        self.local_url = None;
        if let Some(path) = self.log_path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

pub struct HostTunnel {
    stop: Arc<AtomicBool>,
    share_state: Arc<Mutex<ShareState>>,
}

impl HostTunnel {
    pub fn start(
        rendezvous_url: &str,
        host_id: &str,
        host_token: &str,
        local_engine_url: &str,
        port: u16,
        web_path_prefix: &str,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let rendezvous_url = rendezvous_url.to_string();
        let host_id = host_id.to_string();
        let host_token = host_token.to_string();
        let local_engine_url = local_engine_url.trim_end_matches('/').to_string();
        let web_path_prefix = web_path_prefix.trim_end_matches('/').to_string();
        let share_state = Arc::new(Mutex::new(ShareState::default()));
        let thread_share_state = share_state.clone();

        thread::spawn(move || {
            run_tunnel(
                thread_stop,
                &rendezvous_url,
                &host_id,
                &host_token,
                &local_engine_url,
                port,
                &web_path_prefix,
                thread_share_state,
            );
        });

        Self { stop, share_state }
    }
}

impl Drop for HostTunnel {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Ok(mut state) = self.share_state.lock() {
            state.stop();
        }
    }
}

fn run_tunnel(
    stop: Arc<AtomicBool>,
    rendezvous_url: &str,
    host_id: &str,
    host_token: &str,
    local_engine_url: &str,
    port: u16,
    web_path_prefix: &str,
    share_state: Arc<Mutex<ShareState>>,
) {
    let http = match Client::builder()
        .timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            eprintln!("Could not create the host tunnel HTTP client: {error}");
            return;
        }
    };

    let mut ws_url = match Url::parse(&format!("{rendezvous_url}/v1/hosts/{host_id}/tunnel")) {
        Ok(url) => url,
        Err(error) => {
            eprintln!("Invalid rendezvous URL for host tunnel: {error}");
            return;
        }
    };

    let websocket_scheme = match ws_url.scheme() {
        "https" => "wss",
        "http" => "ws",
        _ => {
            eprintln!("Host tunnel URL must use HTTPS or localhost HTTP.");
            return;
        }
    };
    if ws_url.set_scheme(websocket_scheme).is_err() {
        eprintln!("Could not create a WebSocket URL for the rendezvous service.");
        return;
    }

    while !stop.load(Ordering::SeqCst) {
        let mut request = match ws_url.as_str().into_client_request() {
            Ok(request) => request,
            Err(error) => {
                eprintln!("Could not create the host tunnel request: {error}");
                return;
            }
        };

        let authorization = match HeaderValue::from_str(&format!("Bearer {host_token}")) {
            Ok(value) => value,
            Err(error) => {
                eprintln!("Could not encode host tunnel authentication: {error}");
                return;
            }
        };
        request.headers_mut().insert(AUTHORIZATION, authorization);

        match connect(request) {
            Ok((mut socket, _response)) => {
                println!("Authenticated rendezvous tunnel connected.");
                if let Ok(mut state) = share_state.lock() {
                    if let Err(error) = ensure_quick_tunnel(port, web_path_prefix, &mut state) {
                        eprintln!("Automatic Cloudflare Quick Tunnel startup failed: {error}");
                    }
                }
                loop {
                    if stop.load(Ordering::SeqCst) {
                        let _ = socket.close(None);
                        return;
                    }

                    match socket.read() {
                        Ok(Message::Text(text)) => {
                            let value = serde_json::from_str::<Value>(text.as_str()).ok();
                            let response = if value
                                .as_ref()
                                .and_then(|v| v.get("type"))
                                .and_then(Value::as_str)
                                == Some("control_request")
                            {
                                match share_state.lock() {
                                    Ok(mut state) => handle_control_message(
                                        local_engine_url,
                                        port,
                                        web_path_prefix,
                                        &mut state,
                                        text.as_str(),
                                    ),
                                    Err(_) => control_error(
                                        value
                                            .as_ref()
                                            .and_then(|v| v.get("id"))
                                            .and_then(Value::as_str)
                                            .unwrap_or(""),
                                        "Host control is unavailable.",
                                    ),
                                }
                            } else {
                                handle_rpc_message(&http, local_engine_url, text.as_str())
                            };
                            if let Err(error) = socket.send(Message::Text(response.into())) {
                                eprintln!("Host tunnel send failed: {error}");
                                break;
                            }
                        }
                        Ok(Message::Ping(payload)) => {
                            if let Err(error) = socket.send(Message::Pong(payload)) {
                                eprintln!("Host tunnel ping response failed: {error}");
                                break;
                            }
                        }
                        Ok(Message::Close(_)) => break,
                        Ok(_) => {}
                        Err(error) => {
                            eprintln!("Host tunnel disconnected: {error}");
                            break;
                        }
                    }
                }
            }
            Err(error) => {
                eprintln!("Could not connect the authenticated host tunnel: {error}");
            }
        }

        for _ in 0..(RECONNECT_DELAY.as_millis() / 100) {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

fn control_error(id: &str, message: &str) -> String {
    json!({
        "type": "control_response",
        "id": id,
        "authenticated": false,
        "streaming": false,
        "error": message
    })
    .to_string()
}

fn handle_control_message(
    local_engine_url: &str,
    port: u16,
    web_path_prefix: &str,
    share_state: &mut ShareState,
    text: &str,
) -> String {
    let value = match serde_json::from_str::<Value>(text) {
        Ok(value) => value,
        Err(_) => return control_error("", "Invalid control request."),
    };
    let id = value.get("id").and_then(Value::as_str).unwrap_or("");
    let command = value.get("command").and_then(Value::as_str).unwrap_or("");
    let username = value.get("username").and_then(Value::as_str).unwrap_or("");
    let password = value.get("password").and_then(Value::as_str).unwrap_or("");

    if id.is_empty()
        || username.trim().is_empty()
        || username.len() > 256
        || password.is_empty()
        || password.len() > 1024
    {
        return control_error(id, "Enter a valid Moonlight Web username and password.");
    }

    if let Err(message) = verify_credentials(local_engine_url, web_path_prefix, username, password)
    {
        return control_error(id, &message);
    }

    if command == "check_login" {
        refresh_tunnel_state(share_state);
        let local_url = share_state.local_url.clone().or_else(|| {
            discover_local_ipv4().map(|ip| format!("http://{ip}:{port}{web_path_prefix}"))
        });
        return json!({
            "type": "control_response",
            "id": id,
            "authenticated": true,
            "streaming": share_state.child.is_some(),
            "cloudflareUrl": share_state.cloudflare_url,
            "localUrl": local_url
        })
        .to_string();
    }

    if command != "start_stream" {
        return control_error(id, "Unsupported host command.");
    }

    if let Err(error) = ensure_quick_tunnel(port, web_path_prefix, share_state) {
        return json!({
            "type": "control_response",
            "id": id,
            "authenticated": true,
            "streaming": false,
            "error": error
        })
        .to_string();
    }

    json!({
        "type": "control_response",
        "id": id,
        "authenticated": true,
        "streaming": true,
        "cloudflareUrl": share_state.cloudflare_url,
        "localUrl": share_state.local_url
    })
    .to_string()
}

fn verify_credentials(
    local_engine_url: &str,
    web_path_prefix: &str,
    username: &str,
    password: &str,
) -> Result<(), String> {
    let http = Client::builder()
        .timeout(Duration::from_secs(15))
        .cookie_store(true)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Could not create a temporary Moonlight login session.".to_string())?;
    let api_url = format!("{}{}/api", local_engine_url, web_path_prefix);
    let login = http
        .post(format!("{api_url}/login"))
        .json(&json!({ "name": username, "password": password }))
        .send()
        .map_err(|_| "Could not contact Moonlight Web on the host PC.".to_string())?;

    if !login.status().is_success() {
        return Err("That Moonlight Web username or password was not accepted.".to_string());
    }

    let authenticated = http
        .get(format!("{api_url}/authenticate"))
        .send()
        .map_err(|_| "Moonlight Web could not confirm the login.".to_string())?;
    if !authenticated.status().is_success() {
        return Err("Moonlight Web could not confirm the login.".to_string());
    }
    Ok(())
}

fn refresh_tunnel_state(state: &mut ShareState) {
    let Some(child) = state.child.as_mut() else {
        return;
    };
    match child.try_wait() {
        Ok(None) => {}
        _ => state.stop(),
    }
}

fn ensure_quick_tunnel(
    port: u16,
    web_path_prefix: &str,
    state: &mut ShareState,
) -> Result<String, String> {
    refresh_tunnel_state(state);
    if let Some(url) = state.cloudflare_url.as_ref() {
        return Ok(url.clone());
    }

    let (child, cloudflare_url, local_url, log_path) = start_quick_tunnel(port, web_path_prefix)?;
    println!("Cloudflare Quick Tunnel URL: {cloudflare_url}");
    state.child = Some(child);
    state.cloudflare_url = Some(cloudflare_url.clone());
    state.local_url = local_url;
    state.log_path = Some(log_path);
    Ok(cloudflare_url)
}

fn start_quick_tunnel(
    port: u16,
    web_path_prefix: &str,
) -> Result<(Child, String, Option<String>, PathBuf), String> {
    let log_path = std::env::temp_dir().join(format!(
        "moonlight-universal-cloudflared-{}-{}.log",
        std::process::id(),
        port
    ));
    let stdout = fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&log_path)
        .map_err(|error| format!("Could not create the Cloudflare log: {error}"))?;
    let stderr = stdout
        .try_clone()
        .map_err(|error| format!("Could not open the Cloudflare log: {error}"))?;

    let origin = format!("http://127.0.0.1:{port}");
    let cloudflared = find_cloudflared()?;
    let mut child = Command::new(&cloudflared)
        .args(["tunnel", "--no-autoupdate", "--url", &origin])
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr))
        .spawn()
        .map_err(|error| format!("Could not start bundled cloudflared: {error}"))?;

    let deadline = std::time::Instant::now() + Duration::from_secs(25);
    let tunnel_url = loop {
        if let Ok(log) = fs::read_to_string(&log_path) {
            if let Some(url) = extract_quick_tunnel_url(&log) {
                break url;
            }
        }

        match child.try_wait() {
            Ok(Some(status)) => {
                let _ = fs::remove_file(&log_path);
                return Err(format!(
                    "Cloudflare Quick Tunnel exited before it was ready ({status})."
                ));
            }
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = fs::remove_file(&log_path);
                return Err(format!("Could not check Cloudflare startup: {error}"));
            }
        }

        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&log_path);
            return Err(
                "Cloudflare did not provide a temporary link within 25 seconds.".to_string(),
            );
        }
        thread::sleep(Duration::from_millis(500));
    };

    let cloudflare_url = format!("{tunnel_url}{web_path_prefix}");
    let local_url = discover_local_ipv4().map(|ip| format!("http://{ip}:{port}{web_path_prefix}"));
    Ok((child, cloudflare_url, local_url, log_path))
}

fn find_cloudflared() -> Result<PathBuf, String> {
    let executable_name = if cfg!(windows) {
        "cloudflared.exe"
    } else {
        "cloudflared"
    };
    if let Ok(executable) = std::env::current_exe() {
        if let Some(directory) = executable.parent() {
            let bundled = directory.join(executable_name);
            if bundled.is_file() {
                return bundled
                    .canonicalize()
                    .map_err(|error| format!("Could not resolve bundled cloudflared: {error}"));
            }
        }
    }
    if let Some(path_value) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path_value) {
            let candidate = directory.join(executable_name);
            if candidate.is_file() {
                return candidate
                    .canonicalize()
                    .map_err(|error| format!("Could not resolve cloudflared: {error}"));
            }
        }
    }
    Err("The package is missing its Cloudflare tunnel helper.".to_string())
}

fn extract_quick_tunnel_url(log: &str) -> Option<String> {
    for (index, _) in log.match_indices("https://") {
        let suffix = &log[index + "https://".len()..];
        let end = suffix
            .find(|character: char| {
                character.is_whitespace()
                    || matches!(character, '/' | '"' | '\'' | ')' | ']' | ',' | '>')
            })
            .unwrap_or(suffix.len());
        let host = suffix[..end].trim_end_matches('.');
        if host.ends_with(".trycloudflare.com") {
            return Some(format!("https://{host}"));
        }
    }
    None
}

fn discover_local_ipv4() -> Option<std::net::IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("1.1.1.1:80").ok()?;
    let address = socket.local_addr().ok()?;
    let ip = address.ip();
    if ip.is_ipv4() && !ip.is_loopback() && !ip.is_unspecified() {
        Some(ip)
    } else {
        None
    }
}

fn handle_rpc_message(http: &Client, local_engine_url: &str, text: &str) -> String {
    let parsed = match serde_json::from_str::<Value>(text) {
        Ok(value) => value,
        Err(_) => {
            return json!({ "type": "http_response", "id": "", "status": 400, "bodyBase64": "" })
                .to_string();
        }
    };

    if parsed.get("type").and_then(Value::as_str) != Some("http_request") {
        return json!({
            "type": "http_response",
            "id": parsed.get("id").and_then(Value::as_str).unwrap_or(""),
            "status": 400,
            "headers": {},
            "bodyBase64": BASE64.encode(b"Unsupported tunnel message.")
        })
        .to_string();
    }

    let request: ProxyRequest = match serde_json::from_value(parsed.clone()) {
        Ok(value) => value,
        Err(_) => {
            return json!({
                "type": "http_response",
                "id": parsed.get("id").and_then(Value::as_str).unwrap_or(""),
                "status": 400,
                "headers": {},
                "bodyBase64": BASE64.encode(b"Invalid proxy request.")
            })
            .to_string();
        }
    };

    let result = proxy_local_request(http, local_engine_url, &request);
    json!({
        "type": "http_response",
        "id": request.id,
        "status": result.0,
        "headers": result.1,
        "bodyBase64": BASE64.encode(result.2)
    })
    .to_string()
}

fn proxy_local_request(
    http: &Client,
    local_engine_url: &str,
    request: &ProxyRequest,
) -> (u16, HashMap<String, String>, Vec<u8>) {
    if !valid_request_id(&request.request_id) || !valid_local_path(&request.path) {
        return proxy_error(400, "Invalid local proxy target.");
    }

    let method = match request.method.as_str() {
        "GET" => Method::GET,
        "HEAD" => Method::HEAD,
        "POST" => Method::POST,
        "PUT" => Method::PUT,
        "PATCH" => Method::PATCH,
        "DELETE" => Method::DELETE,
        "OPTIONS" => Method::OPTIONS,
        _ => return proxy_error(405, "HTTP method is not allowed through this tunnel."),
    };

    let body = match request.body_base64.as_deref() {
        Some(value) => match BASE64.decode(value) {
            Ok(bytes) if bytes.len() <= MAX_RPC_BODY_BYTES => Some(bytes),
            Ok(_) => return proxy_error(413, "Proxy request body is too large."),
            Err(_) => return proxy_error(400, "Proxy request body is invalid."),
        },
        None => None,
    };

    let username = format!("mu_guest_{}", request.request_id.replace('-', ""));
    let mut builder = http
        .request(method, format!("{local_engine_url}{}", request.path))
        .header("X-Forwarded-User", username);

    for name in ["content-type", "accept", "if-match"] {
        if let Some(value) = request.headers.get(name) {
            builder = builder.header(name, value);
        }
    }

    if let Some(body) = body {
        builder = builder.body(body);
    }

    let response = match builder.send() {
        Ok(response) => response,
        Err(error) => {
            return proxy_error(502, &format!("Local Moonlight Web request failed: {error}"));
        }
    };

    response_to_rpc(response)
}

fn response_to_rpc(response: Response) -> (u16, HashMap<String, String>, Vec<u8>) {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_RPC_BODY_BYTES as u64)
    {
        return proxy_error(
            502,
            "The local response is too large for the control tunnel.",
        );
    }

    let status = response.status().as_u16();
    let mut headers = HashMap::new();
    for name in [
        "content-type",
        "link",
        "location",
        "accept-post",
        "content-disposition",
    ] {
        if let Some(value) = response.headers().get(name)
            && let Ok(value) = value.to_str()
        {
            headers.insert(name.to_string(), value.to_string());
        }
    }

    match response.bytes() {
        Ok(body) if body.len() <= MAX_RPC_BODY_BYTES => (status, headers, body.to_vec()),
        Ok(_) => proxy_error(
            502,
            "The local response is too large for the control tunnel.",
        ),
        Err(error) => proxy_error(
            502,
            &format!("Could not read local Moonlight Web response: {error}"),
        ),
    }
}

fn proxy_error(status: u16, message: &str) -> (u16, HashMap<String, String>, Vec<u8>) {
    let body = json!({ "error": message }).to_string().into_bytes();
    let headers = HashMap::from([("content-type".to_string(), "application/json".to_string())]);
    (status, headers, body)
}

fn valid_request_id(value: &str) -> bool {
    value.len() == 36
        && value
            .chars()
            .all(|character| character.is_ascii_hexdigit() || character == '-')
}

fn valid_local_path(value: &str) -> bool {
    if !value.starts_with('/')
        || value.starts_with("//")
        || value.contains('\\')
        || value.chars().any(char::is_control)
    {
        return false;
    }

    let path = value.split('?').next().unwrap_or(value);
    let path_lower = path.to_ascii_lowercase();
    if path_lower.contains("%2e") || path_lower.contains("%2f") || path_lower.contains("%5c") {
        return false;
    }

    !path
        .split('/')
        .any(|segment| segment == "." || segment == "..")
}
