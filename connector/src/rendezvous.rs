use reqwest::blocking::{Client, Response};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    env, fs,
    fs::OpenOptions,
    io::Write,
    path::Path,
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const POLL_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HostIdentity {
    host_id: String,
    host_token: String,
    rendezvous_url: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegistrationResponse {
    host_id: String,
    host_token: String,
    display_name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HostStatus {
    code: Option<String>,
    code_expires_at: Option<u64>,
    pending: Vec<PendingConnection>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct PendingConnection {
    request_id: String,
    display_name: String,
    expires_at: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CodeResponse {
    code: String,
    expires_at: u64,
}

#[derive(Debug, Deserialize)]
struct ApiError {
    error: Option<String>,
}

pub struct RendezvousClient {
    http: Client,
    base_url: String,
    identity: HostIdentity,
    current_code: Option<String>,
    pending: Vec<PendingConnection>,
    last_pending_order: Vec<String>,
    next_poll: Instant,
    last_error: Option<String>,
}

impl RendezvousClient {
    pub fn start_host_tunnel(
        &self,
        local_engine_url: &str,
        port: u16,
        web_path_prefix: &str,
    ) -> super::tunnel::HostTunnel {
        super::tunnel::HostTunnel::start(
            &self.base_url,
            &self.identity.host_id,
            &self.identity.host_token,
            local_engine_url,
            port,
            web_path_prefix,
        )
    }

    pub fn connect(base_url: &str, config_dir: &Path) -> Result<Self, String> {
        let base_url = normalize_base_url(base_url)?;
        let http = Client::builder()
            .timeout(Duration::from_secs(8))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!(
                "Moonlight-Universal-Connector/",
                env!("CARGO_PKG_VERSION")
            ))
            .build()
            .map_err(|error| format!("could not create rendezvous HTTP client: {error}"))?;

        let connector_dir = config_dir.join("connector");
        fs::create_dir_all(&connector_dir).map_err(|error| {
            format!(
                "could not create connector identity directory '{}': {error}",
                connector_dir.display()
            )
        })?;
        set_private_directory_permissions(&connector_dir)?;

        let identity_path = connector_dir.join("identity.json");
        let identity = if identity_path.exists() {
            let contents = fs::read_to_string(&identity_path).map_err(|error| {
                format!(
                    "could not read connector identity '{}': {error}",
                    identity_path.display()
                )
            })?;
            let identity: HostIdentity = serde_json::from_str(&contents).map_err(|error| {
                format!(
                    "connector identity '{}' is invalid: {error}",
                    identity_path.display()
                )
            })?;

            if identity.rendezvous_url == base_url {
                identity
            } else {
                println!(
                    "Rendezvous URL changed from '{}' to '{}'; registering this PC with the new service.",
                    identity.rendezvous_url, base_url
                );
                let display_name = local_computer_name();
                let response = http
                    .post(format!("{base_url}/v1/hosts"))
                    .json(&serde_json::json!({ "displayName": display_name }))
                    .send()
                    .map_err(|error| format!("could not register host: {error}"))?;
                let registered: RegistrationResponse =
                    parse_response(response, "host registration")?;

                let identity = HostIdentity {
                    host_id: registered.host_id,
                    host_token: registered.host_token,
                    rendezvous_url: base_url.clone(),
                };
                store_identity(&identity_path, &identity)?;
                println!(
                    "Registered host for remote start: {}",
                    registered.display_name
                );
                identity
            }
        } else {
            println!("Registering this PC with the Moonlight Universal rendezvous service...");
            let display_name = local_computer_name();
            let response = http
                .post(format!("{base_url}/v1/hosts"))
                .json(&serde_json::json!({ "displayName": display_name }))
                .send()
                .map_err(|error| format!("could not register host: {error}"))?;
            let registered: RegistrationResponse = parse_response(response, "host registration")?;

            let identity = HostIdentity {
                host_id: registered.host_id,
                host_token: registered.host_token,
                rendezvous_url: base_url.clone(),
            };
            store_identity(&identity_path, &identity)?;

            println!(
                "Registered host for remote start: {}",
                registered.display_name
            );
            identity
        };

        let mut client = Self {
            http,
            base_url,
            identity,
            current_code: None,
            pending: Vec::new(),
            last_pending_order: Vec::new(),
            next_poll: Instant::now(),
            last_error: None,
        };

        let mut status = client.fetch_status()?;
        if status.code.is_none() {
            let code = client.rotate_code()?;
            status.code = Some(code.code);
            status.code_expires_at = Some(code.expires_at);
        }
        client.apply_status(status);
        Ok(client)
    }

    pub fn poll(&mut self) {
        if Instant::now() < self.next_poll {
            return;
        }
        self.next_poll = Instant::now() + POLL_INTERVAL;

        match self.fetch_status() {
            Ok(mut status) => {
                if status.code.is_none() {
                    match self.rotate_code() {
                        Ok(code) => {
                            status.code = Some(code.code);
                            status.code_expires_at = Some(code.expires_at);
                        }
                        Err(error) => {
                            self.report_error(error);
                        }
                    }
                }
                self.last_error = None;
                self.apply_status(status);
            }
            Err(error) => self.report_error(error),
        }
    }

    pub fn handle_command(&mut self, line: &str) {
        let mut parts = line.split_whitespace();
        let Some(command) = parts.next() else {
            return;
        };

        if command.eq_ignore_ascii_case("help") {
            print_approval_help();
            return;
        }

        if command.eq_ignore_ascii_case("rotate") {
            if parts.next().is_some() {
                println!("Use: rotate");
                return;
            }
            match self.rotate_code() {
                Ok(code) => {
                    self.current_code = Some(code.code.clone());
                    println!("New connection code: {}", format_code(&code.code));
                    println!("Code expires: {}", format_expiry(code.expires_at));
                }
                Err(error) => println!("Could not rotate connection code: {error}"),
            }
            return;
        }

        let approved = match command.to_ascii_lowercase().as_str() {
            "approve" | "a" => true,
            "deny" | "d" => false,
            _ => {
                println!("Unknown host command. Type 'help' for approval shortcuts.");
                return;
            }
        };

        let selector = parts.next();
        if parts.next().is_some() {
            println!("Use: a <number> or d <number> (or approve/deny with one pending visitor).");
            return;
        }

        let request_index = match selector {
            None if self.pending.len() == 1 => 0,
            None if self.pending.is_empty() => {
                println!("There are no pending connection requests.");
                return;
            }
            None => {
                println!("Choose a visitor number: type 'a 1' to approve or 'd 1' to deny.");
                return;
            }
            Some(value) => {
                if let Ok(number) = value.parse::<usize>() {
                    if number == 0 || number > self.pending.len() {
                        println!(
                            "No visitor numbered {number}. Choose a number from 1 to {}.",
                            self.pending.len()
                        );
                        return;
                    }
                    number - 1
                } else {
                    let matches: Vec<usize> = self
                        .pending
                        .iter()
                        .enumerate()
                        .filter(|(_, request)| request.request_id.starts_with(value))
                        .map(|(index, _)| index)
                        .collect();

                    match matches.as_slice() {
                        [index] => *index,
                        [] => {
                            println!("No pending request matches '{value}'.");
                            return;
                        }
                        _ => {
                            println!(
                                "That request prefix is ambiguous. Use a visitor number instead."
                            );
                            return;
                        }
                    }
                }
            }
        };

        let request = &self.pending[request_index];
        let request_id = request.request_id.clone();
        let display_name = request.display_name.clone();
        let url = format!(
            "{}/v1/hosts/{}/connections/{}/decision",
            self.base_url, self.identity.host_id, request_id
        );

        let response = self
            .http
            .post(url)
            .bearer_auth(&self.identity.host_token)
            .json(&serde_json::json!({ "approved": approved }))
            .send();

        match response {
            Ok(response) => {
                let result: Result<serde_json::Value, String> =
                    parse_response(response, "connection decision");
                match result {
                    Ok(_) => {
                        if approved {
                            println!("Approved connection request from {display_name}.");
                        } else {
                            println!("Denied connection request from {display_name}.");
                        }
                        self.pending.retain(|item| item.request_id != request_id);
                        self.render_pending_menu();
                    }
                    Err(error) => println!("Could not record the decision: {error}"),
                }
            }
            Err(error) => println!("Could not contact rendezvous service: {error}"),
        }
    }

    fn fetch_status(&self) -> Result<HostStatus, String> {
        let url = format!(
            "{}/v1/hosts/{}/status",
            self.base_url, self.identity.host_id
        );
        let response = self
            .http
            .get(url)
            .bearer_auth(&self.identity.host_token)
            .send()
            .map_err(|error| format!("could not get host status: {error}"))?;
        parse_response(response, "host status")
    }

    fn rotate_code(&self) -> Result<CodeResponse, String> {
        let url = format!("{}/v1/hosts/{}/code", self.base_url, self.identity.host_id);
        let response = self
            .http
            .post(url)
            .bearer_auth(&self.identity.host_token)
            .send()
            .map_err(|error| format!("could not request a new connection code: {error}"))?;
        parse_response(response, "connection code")
    }

    fn apply_status(&mut self, mut status: HostStatus) {
        self.current_code = status.code.clone();

        status.pending.sort_by(|left, right| {
            left.expires_at
                .cmp(&right.expires_at)
                .then_with(|| left.request_id.cmp(&right.request_id))
        });
        self.pending = status.pending;
        self.render_pending_menu();
    }

    fn render_pending_menu(&mut self) {
        let current_order: Vec<String> = self
            .pending
            .iter()
            .map(|request| request.request_id.clone())
            .collect();

        if current_order == self.last_pending_order {
            return;
        }

        if self.pending.is_empty() {
            if !self.last_pending_order.is_empty() {
                println!("\nNo pending connection requests.");
            }
        } else {
            println!("\nPending connection requests:");
            for (index, request) in self.pending.iter().enumerate() {
                let number = index + 1;
                println!(
                    "  [{number}] {} — expires {}",
                    request.display_name,
                    format_expiry(request.expires_at)
                );
                println!("      [A] Approve: a {number}    [D] Deny: d {number}");
            }
            println!("Type the shortcut shown above and press Enter. No request ID needed.");
        }

        self.last_pending_order = current_order;
    }

    fn report_error(&mut self, message: String) {
        if self.last_error.as_deref() != Some(message.as_str()) {
            eprintln!("Rendezvous: {message}");
            self.last_error = Some(message);
        }
    }
}

pub fn input_receiver() -> Receiver<String> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let stdin = std::io::stdin();
        loop {
            let mut line = String::new();
            match stdin.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    receiver
}

fn normalize_base_url(value: &str) -> Result<String, String> {
    let parsed = reqwest::Url::parse(value.trim())
        .map_err(|error| format!("invalid rendezvous URL '{value}': {error}"))?;

    if parsed.query().is_some()
        || parsed.fragment().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || (parsed.path() != "/" && !parsed.path().is_empty())
    {
        return Err(
            "rendezvous URL must be an origin without a path, query, credentials, or fragment"
                .to_string(),
        );
    }

    let local_http = parsed.scheme() == "http"
        && matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if parsed.scheme() != "https" && !local_http {
        return Err(
            "rendezvous URL must use HTTPS (HTTP is allowed only for localhost development)"
                .to_string(),
        );
    }

    Ok(parsed.as_str().trim_end_matches('/').to_string())
}

fn parse_response<T: DeserializeOwned>(response: Response, label: &str) -> Result<T, String> {
    let status = response.status();
    let body = response
        .text()
        .map_err(|error| format!("could not read {label} response: {error}"))?;

    if !status.is_success() {
        let message = serde_json::from_str::<ApiError>(&body)
            .ok()
            .and_then(|value| value.error)
            .unwrap_or_else(|| body.chars().take(240).collect());
        return Err(format!("{label} returned HTTP {status}: {message}"));
    }

    serde_json::from_str(&body).map_err(|error| format!("invalid {label} response: {error}"))
}

fn store_identity(path: &Path, identity: &HostIdentity) -> Result<(), String> {
    let temporary = path.with_extension("json.tmp");
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);

    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    let mut file = options
        .open(&temporary)
        .map_err(|error| format!("could not create host identity file: {error}"))?;
    serde_json::to_writer_pretty(&mut file, identity)
        .map_err(|error| format!("could not serialize host identity: {error}"))?;
    file.write_all(b"\n")
        .map_err(|error| format!("could not finish host identity file: {error}"))?;
    file.sync_all()
        .map_err(|error| format!("could not flush host identity file: {error}"))?;

    fs::rename(&temporary, path)
        .map_err(|error| format!("could not save host identity: {error}"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("could not protect host identity file: {error}"))?;
    }

    Ok(())
}

fn set_private_directory_permissions(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("could not protect connector data directory: {error}"))?;
    }

    #[cfg(not(unix))]
    let _ = path;

    Ok(())
}

fn local_computer_name() -> String {
    env::var("COMPUTERNAME")
        .or_else(|_| env::var("HOSTNAME"))
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "Moonlight host".to_string())
}

fn format_code(code: &str) -> String {
    if code.len() == 10 {
        format!("{}-{}", &code[..5], &code[5..])
    } else {
        code.to_string()
    }
}

fn format_expiry(milliseconds: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let expiry = Duration::from_millis(milliseconds);

    if expiry <= now {
        return "expired".to_string();
    }

    let remaining = expiry - now;
    let minutes = remaining.as_secs() / 60;
    let seconds = remaining.as_secs() % 60;

    if minutes > 0 {
        format!("in {minutes}m {seconds}s")
    } else {
        format!("in {seconds}s")
    }
}

fn print_approval_help() {
    println!("Host approval shortcuts:");
    println!("  a <number>                   Approve the numbered visitor");
    println!("  d <number>                   Deny the numbered visitor");
    println!("  a                            Approve the only pending visitor");
    println!("  d                            Deny the only pending visitor");
    println!("  approve <request-id-prefix>  Legacy approval syntax");
    println!("  deny <request-id-prefix>     Legacy denial syntax");
    println!("  rotate                       Invalidate the old code and issue a new one");
    println!("  help                         Show this help");
}

#[cfg(test)]
mod tests {
    use super::{format_code, normalize_base_url};

    #[test]
    fn accepts_https_and_localhost_development_urls() {
        assert_eq!(
            normalize_base_url("https://stream.example.test/").unwrap(),
            "https://stream.example.test"
        );
        assert_eq!(
            normalize_base_url("http://localhost:8787").unwrap(),
            "http://localhost:8787"
        );
    }

    #[test]
    fn rejects_non_loopback_http_and_url_paths() {
        assert!(normalize_base_url("http://example.test").is_err());
        assert!(normalize_base_url("https://example.test/api").is_err());
    }

    #[test]
    fn formats_ten_character_codes_in_two_groups() {
        assert_eq!(format_code("ABCDEFGHJK"), "ABCDE-FGHJK");
        assert_eq!(format_code("short"), "short");
    }
}
