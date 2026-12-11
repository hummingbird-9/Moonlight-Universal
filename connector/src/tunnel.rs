use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use reqwest::blocking::{Client, Response};
use reqwest::{Method, Url};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc,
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

pub struct HostTunnel {
    stop: Arc<AtomicBool>,
}

impl HostTunnel {
    pub fn start(
        rendezvous_url: &str,
        host_id: &str,
        host_token: &str,
        local_engine_url: &str,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let rendezvous_url = rendezvous_url.to_string();
        let host_id = host_id.to_string();
        let host_token = host_token.to_string();
        let local_engine_url = local_engine_url.trim_end_matches('/').to_string();

        thread::spawn(move || {
            run_tunnel(
                thread_stop,
                &rendezvous_url,
                &host_id,
                &host_token,
                &local_engine_url,
            );
        });

        Self { stop }
    }
}

impl Drop for HostTunnel {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn run_tunnel(
    stop: Arc<AtomicBool>,
    rendezvous_url: &str,
    host_id: &str,
    host_token: &str,
    local_engine_url: &str,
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
                loop {
                    if stop.load(Ordering::SeqCst) {
                        let _ = socket.close(None);
                        return;
                    }

                    match socket.read() {
                        Ok(Message::Text(text)) => {
                            let response =
                                handle_rpc_message(&http, local_engine_url, text.as_str());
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
        "cache-control",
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
