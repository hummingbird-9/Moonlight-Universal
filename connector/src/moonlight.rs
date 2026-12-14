use reqwest::blocking::{Client, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    env, fs,
    fs::OpenOptions,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SunshineCredentials {
    pub username: String,
    pub password: String,
}

/// Load the app-managed Sunshine Web credentials without ever logging them.
pub fn load_saved_sunshine_credentials(
    config_root: &Path,
) -> Result<Option<SunshineCredentials>, String> {
    let directory = config_root.join("connector");
    let path = directory.join("sunshine-admin.json");
    if !path.is_file() {
        return Ok(None);
    }

    let content = fs::read_to_string(&path)
        .map_err(|error| format!("Could not read the private Sunshine account: {error}"))?;
    let credentials: SunshineCredentials = serde_json::from_str(&content)
        .map_err(|error| format!("The saved private Sunshine account is invalid: {error}"))?;
    if credentials.username.trim().is_empty() || credentials.password.is_empty() {
        return Err("The saved private Sunshine account is incomplete.".to_string());
    }

    set_private_directory_permissions(&directory)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("Could not protect the saved Sunshine account: {error}"))?;
    }
    Ok(Some(credentials))
}

/// Create a random Sunshine Web administrator for the private Sunshine copy.
pub fn load_or_create_sunshine_credentials(
    config_root: &Path,
) -> Result<SunshineCredentials, String> {
    if let Some(credentials) = load_saved_sunshine_credentials(config_root)? {
        return Ok(credentials);
    }

    let directory = config_root.join("connector");
    fs::create_dir_all(&directory).map_err(|error| {
        format!("Could not create the private connector settings folder: {error}")
    })?;
    set_private_directory_permissions(&directory)?;

    let credentials = SunshineCredentials {
        username: "MoonlightWebApp".to_string(),
        password: format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
    };
    let path = directory.join("sunshine-admin.json");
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
        .map_err(|error| format!("Could not create the private Sunshine account file: {error}"))?;
    serde_json::to_writer_pretty(&mut file, &credentials)
        .map_err(|error| format!("Could not save the private Sunshine account: {error}"))?;
    file.write_all(b"\n").map_err(|error| {
        format!("Could not finish saving the private Sunshine account: {error}")
    })?;
    file.sync_all()
        .map_err(|error| format!("Could not flush the private Sunshine account: {error}"))?;
    fs::rename(&temporary, &path)
        .map_err(|error| format!("Could not install the private Sunshine account file: {error}"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).map_err(|error| {
            format!("Could not protect the private Sunshine account file: {error}")
        })?;
    }
    Ok(credentials)
}

fn pending_sunshine_pairing_ids(
    client: &Client,
    base_url: &str,
    credentials: &SunshineCredentials,
) -> Result<HashSet<String>, String> {
    let response = client
        .get(format!("{base_url}/api/pin"))
        .basic_auth(&credentials.username, Some(&credentials.password))
        .send()
        .map_err(|error| format!("Could not read Sunshine's pending pairing requests: {error}"))?;
    let value = parse_json(response, "Sunshine pending pairing requests")?;
    let pairings = value
        .get("pairings")
        .and_then(Value::as_array)
        .ok_or_else(|| "Sunshine returned an invalid pending-pairing list.".to_string())?;
    Ok(pairings
        .iter()
        .filter_map(|pairing| pairing.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect())
}

#[derive(Debug, Serialize, Deserialize)]
struct EngineIdentity {
    admin_username: String,
    admin_password: String,
    host_id: Option<u32>,
}

pub struct MoonlightEngineClient {
    http: Client,
    base_url: String,
    identity: EngineIdentity,
    identity_path: PathBuf,
}

impl MoonlightEngineClient {
    pub fn connect(
        base_url: &str,
        connector_dir: &Path,
        sunshine_port: u16,
        create_guest_role: bool,
        sunshine_credentials: Option<SunshineCredentials>,
    ) -> Result<Self, String> {
        fs::create_dir_all(connector_dir).map_err(|error| {
            format!(
                "could not create Moonlight engine state directory '{}': {error}",
                connector_dir.display()
            )
        })?;
        set_private_directory_permissions(connector_dir)?;

        let identity_path = connector_dir.join("moonlight-engine.json");
        let (identity, generated_credentials) = load_or_create_identity(&identity_path)?;

        let http = Client::builder()
            .timeout(Duration::from_secs(20))
            .cookie_store(true)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!(
                "Moonlight-Web-App-Connector/",
                env!("CARGO_PKG_VERSION")
            ))
            .build()
            .map_err(|error| format!("could not create Moonlight Web API client: {error}"))?;

        let mut client = Self {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            identity,
            identity_path,
        };

        client.login().map_err(|error| {
            format!(
                "{error}\nIf this Moonlight Web data directory already has a different admin account, set MOONLIGHT_WEB_ADMIN_USERNAME and MOONLIGHT_WEB_ADMIN_PASSWORD to that account and remove the saved connector identity only after backing it up."
            )
        })?;

        if generated_credentials {
            println!("\nCreated the local Moonlight Web administrator account:");
            println!("  Username: {}", client.identity.admin_username);
            println!("  Password: {}", client.identity.admin_password);
            println!("  Saved privately in: {}", client.identity_path.display());
            println!("Keep this password private; it is for local host administration only.");
        }

        if create_guest_role {
            client.ensure_guest_role()?;
        }

        let (host_id, paired) = client.ensure_local_sunshine_host(sunshine_port)?;
        client.identity.host_id = Some(host_id);
        store_identity(&client.identity_path, &client.identity)?;

        println!("Moonlight Web is connected to local Sunshine host #{host_id}.");
        if paired {
            println!("Sunshine pairing: already paired.");
        } else if let Some(credentials) = sunshine_credentials {
            println!("Sunshine pairing: automatic pairing is starting.");
            client.begin_pairing(host_id, credentials);
        } else {
            println!(
                "Automatic Sunshine pairing is unavailable because this Sunshine server is managed outside Moonlight Web App. Stop that server and restart Moonlight Web App to enable automatic pairing."
            );
        }

        Ok(client)
    }

    fn login(&self) -> Result<(), String> {
        let response = self
            .http
            .post(format!("{}/api/login", self.base_url))
            .json(&json!({
                "name": self.identity.admin_username,
                "password": self.identity.admin_password,
            }))
            .send()
            .map_err(|error| {
                format!("could not contact the local Moonlight Web login API: {error}")
            })?;

        ensure_success(response, "Moonlight Web login")?;
        let response = self
            .http
            .get(format!("{}/api/authenticate", self.base_url))
            .send()
            .map_err(|error| {
                format!("could not verify the Moonlight Web admin session: {error}")
            })?;
        ensure_success(response, "Moonlight Web authentication")?;
        Ok(())
    }

    fn ensure_guest_role(&self) -> Result<(), String> {
        let response = self
            .http
            .get(format!("{}/api/roles", self.base_url))
            .send()
            .map_err(|error| format!("could not list Moonlight Web roles: {error}"))?;
        let value = parse_json(response, "Moonlight Web roles")?;

        let roles = value
            .get("roles")
            .and_then(Value::as_array)
            .ok_or_else(|| "Moonlight Web returned an invalid roles list.".to_string())?;

        let role_id = roles
            .iter()
            .find(|role| {
                role.get("name").and_then(Value::as_str) == Some("Moonlight Web App Guest")
            })
            .and_then(|role| role.get("id").and_then(Value::as_u64))
            .and_then(|id| u32::try_from(id).ok());

        let role_id = match role_id {
            Some(id) => id,
            None => {
                let response = self
                    .http
                    .post(format!("{}/api/role", self.base_url))
                    .json(&json!({
                        "name": "Moonlight Web App Guest",
                        "ty": "User",
                        "default_settings": {},
                        "permissions": {
                            "allow_add_hosts": false,
                            "maximum_bitrate_kbps": 40000,
                            "allow_codec_h264": true,
                            "allow_codec_h265": true,
                            "allow_codec_av1": true,
                            "allow_hdr": false,
                            "allow_transport_webrtc": true,
                            "allow_transport_websockets": false
                        }
                    }))
                    .send()
                    .map_err(|error| {
                        format!("could not create the restricted visitor role: {error}")
                    })?;
                let value = parse_json(response, "create visitor role")?;
                value
                    .pointer("/role/id")
                    .and_then(Value::as_u64)
                    .and_then(|id| u32::try_from(id).ok())
                    .ok_or_else(|| {
                        "Moonlight Web created a visitor role but did not return its ID."
                            .to_string()
                    })?
            }
        };

        let response = self
            .http
            .patch(format!("{}/api/role", self.base_url))
            .json(&json!({
                "id": role_id,
                "ty": "User",
                "permissions": {
                    "allow_add_hosts": false,
                    "maximum_bitrate_kbps": 40000,
                    "allow_codec_h264": true,
                    "allow_codec_h265": true,
                    "allow_codec_av1": true,
                    "allow_hdr": false,
                    "allow_transport_webrtc": true,
                    "allow_transport_websockets": false
                }
            }))
            .send()
            .map_err(|error| format!("could not enforce the restricted visitor role: {error}"))?;
        ensure_success(response, "restrict visitor role permissions")?;

        let response = self
            .http
            .put(format!("{}/api/role/default", self.base_url))
            .json(&json!({ "id": role_id }))
            .send()
            .map_err(|error| format!("could not set the restricted visitor role: {error}"))?;
        ensure_success(response, "set visitor role as default")?;

        println!(
            "Moonlight Web visitor role configured (streaming allowed; host management disabled)."
        );
        Ok(())
    }

    fn ensure_local_sunshine_host(&mut self, sunshine_port: u16) -> Result<(u32, bool), String> {
        let host_id = if let Some(host_id) = self.identity.host_id {
            let response = self
                .http
                .get(format!("{}/api/host?host_id={host_id}", self.base_url))
                .send()
                .map_err(|error| format!("could not check the saved Sunshine host: {error}"))?;

            if response.status().is_success() {
                Some(host_id)
            } else {
                None
            }
        } else {
            None
        };

        let host_id = match host_id {
            Some(id) => id,
            None => {
                let response = self
                    .http
                    .post(format!("{}/api/host", self.base_url))
                    .json(&json!({
                        "address": "127.0.0.1",
                        "http_port": sunshine_port
                    }))
                    .send()
                    .map_err(|error| {
                        format!("could not register the local Sunshine host: {error}")
                    })?;
                let value = parse_json(response, "register local Sunshine host")?;
                let id = value
                    .pointer("/host/host_id")
                    .and_then(Value::as_u64)
                    .and_then(|id| u32::try_from(id).ok())
                    .ok_or_else(|| {
                        "Moonlight Web did not return the new Sunshine host ID.".to_string()
                    })?;
                self.identity.host_id = Some(id);
                store_identity(&self.identity_path, &self.identity)?;
                id
            }
        };

        // A global host is visible to the restricted visitor accounts created
        // by the authenticated reverse proxy. They cannot add or modify hosts.
        let response = self
            .http
            .patch(format!("{}/api/host", self.base_url))
            .json(&json!({
                "host_id": host_id,
                "change_owner": true,
                "owner": null
            }))
            .send()
            .map_err(|error| {
                format!("could not make the Sunshine host available to visitors: {error}")
            })?;
        ensure_success(response, "make Sunshine host global")?;

        let response = self
            .http
            .get(format!("{}/api/host?host_id={host_id}", self.base_url))
            .send()
            .map_err(|error| format!("could not read the Sunshine host state: {error}"))?;
        let value = parse_json(response, "Sunshine host status")?;
        let paired = value
            .pointer("/host/paired")
            .and_then(Value::as_str)
            .map(|status| status == "Paired")
            .unwrap_or(false);

        Ok((host_id, paired))
    }

    fn begin_pairing(&self, host_id: u32, sunshine_credentials: SunshineCredentials) {
        let engine_http = self.http.clone();
        let engine_url = format!("{}/api/pair", self.base_url);
        thread::spawn(move || {
            // This API request stays on loopback. Sunshine uses a self-signed
            // HTTPS certificate, so certificate validation is disabled only
            // for this fixed local endpoint, never for remote URLs.
            let sunshine_base = "https://127.0.0.1:47990";
            let sunshine_http = match Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(12))
                .danger_accept_invalid_certs(true)
                .user_agent(concat!(
                    "Moonlight-Web-App-Connector/",
                    env!("CARGO_PKG_VERSION")
                ))
                .build()
            {
                Ok(client) => client,
                Err(error) => {
                    eprintln!(
                        "Automatic Sunshine pairing could not initialize its local API client: {error}"
                    );
                    return;
                }
            };

            // Snapshot IDs first, so the app only approves the request it creates.
            let existing_ids = match pending_sunshine_pairing_ids(
                &sunshine_http,
                sunshine_base,
                &sunshine_credentials,
            ) {
                Ok(ids) => ids,
                Err(error) => {
                    eprintln!(
                        "Automatic Sunshine pairing could not authenticate to the private Sunshine API: {error}"
                    );
                    return;
                }
            };

            // Moonlight Web returns a one-time PIN internally and holds this
            // streamed response open until Sunshine completes its handshake.
            let response = match engine_http
                .post(engine_url)
                .timeout(Duration::from_secs(120))
                .json(&json!({ "host_id": host_id }))
                .send()
            {
                Ok(response) if response.status().is_success() => response,
                Ok(response) => {
                    eprintln!(
                        "Automatic Sunshine pairing could not start (Moonlight Web HTTP {}).",
                        response.status()
                    );
                    return;
                }
                Err(error) => {
                    eprintln!("Automatic Sunshine pairing could not start: {error}");
                    return;
                }
            };

            let mut reader = BufReader::new(response);
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                eprintln!(
                    "Automatic Sunshine pairing ended before Moonlight Web began the handshake."
                );
                return;
            }

            let initial: Value = match serde_json::from_str(line.trim()) {
                Ok(value) => value,
                Err(error) => {
                    eprintln!(
                        "Automatic Sunshine pairing received an invalid Moonlight Web response: {error}"
                    );
                    return;
                }
            };
            let Some(pin) = initial.get("Pin").and_then(Value::as_str) else {
                eprintln!(
                    "Automatic Sunshine pairing could not obtain its internal pairing token."
                );
                return;
            };

            // Wait for the new pairing to appear; never approve a pre-existing
            // request or an ambiguous batch of requests from other devices.
            let deadline = std::time::Instant::now() + Duration::from_secs(20);
            let pairing_id = loop {
                let current_ids = match pending_sunshine_pairing_ids(
                    &sunshine_http,
                    sunshine_base,
                    &sunshine_credentials,
                ) {
                    Ok(ids) => ids,
                    Err(error) => {
                        eprintln!(
                            "Automatic Sunshine pairing could not inspect the pending request: {error}"
                        );
                        return;
                    }
                };

                let new_ids: Vec<String> = current_ids.difference(&existing_ids).cloned().collect();
                match new_ids.len() {
                    1 => break new_ids.into_iter().next().unwrap(),
                    count if count > 1 => {
                        eprintln!(
                            "Automatic Sunshine pairing found multiple new requests and refused to approve an ambiguous device."
                        );
                        return;
                    }
                    _ if std::time::Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(300));
                    }
                    _ => {
                        eprintln!("Automatic Sunshine pairing could not find its pending request.");
                        return;
                    }
                }
            };

            let approval = match sunshine_http
                .post(format!("{sunshine_base}/api/pin"))
                .basic_auth(
                    &sunshine_credentials.username,
                    Some(&sunshine_credentials.password),
                )
                .timeout(Duration::from_secs(120))
                .json(&json!({
                    "pairing_id": pairing_id,
                    "pin": pin,
                    "name": "Moonlight Web App"
                }))
                .send()
            {
                Ok(response) => response,
                Err(error) => {
                    eprintln!("Sunshine could not complete automatic pairing: {error}");
                    return;
                }
            };
            let approval = match parse_json(approval, "Sunshine automatic pairing") {
                Ok(value) => value,
                Err(error) => {
                    eprintln!("{error}");
                    return;
                }
            };
            if approval.get("status").and_then(Value::as_bool) != Some(true) {
                eprintln!("Sunshine rejected the automatic pairing request.");
                return;
            }

            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => eprintln!(
                    "Sunshine accepted the request, but Moonlight Web closed the pairing session early."
                ),
                Ok(_) => match serde_json::from_str::<Value>(line.trim()) {
                    Ok(value) if value.get("Paired").is_some() => {
                        println!("Sunshine paired successfully with Moonlight Web App.");
                    }
                    Ok(_) => eprintln!(
                        "Sunshine accepted the request, but Moonlight Web did not confirm pairing."
                    ),
                    Err(error) => eprintln!("Could not read the automatic pairing result: {error}"),
                },
                Err(error) => eprintln!("Could not wait for the automatic pairing result: {error}"),
            }
        });
    }
}

fn load_or_create_identity(path: &Path) -> Result<(EngineIdentity, bool), String> {
    if path.exists() {
        let content = fs::read_to_string(path)
            .map_err(|error| format!("could not read Moonlight engine identity: {error}"))?;
        let mut identity: EngineIdentity = serde_json::from_str(&content)
            .map_err(|error| format!("Moonlight engine identity is invalid: {error}"))?;
        let mut changed = false;

        if let Ok(username) = env::var("MOONLIGHT_WEB_ADMIN_USERNAME") {
            if username.trim().is_empty() {
                return Err("MOONLIGHT_WEB_ADMIN_USERNAME cannot be empty.".to_string());
            }
            if identity.admin_username != username {
                identity.admin_username = username;
                changed = true;
            }
        }
        if let Ok(password) = env::var("MOONLIGHT_WEB_ADMIN_PASSWORD") {
            if password.is_empty() {
                return Err("MOONLIGHT_WEB_ADMIN_PASSWORD cannot be empty.".to_string());
            }
            if identity.admin_password != password {
                identity.admin_password = password;
                changed = true;
            }
        }

        if changed {
            store_identity(path, &identity)?;
        }
        return Ok((identity, false));
    }

    let username = env::var("MOONLIGHT_WEB_ADMIN_USERNAME")
        .unwrap_or_else(|_| "MoonlightWebAppHost".to_string());
    let password = match env::var("MOONLIGHT_WEB_ADMIN_PASSWORD") {
        Ok(value) if !value.is_empty() => value,
        Ok(_) => return Err("MOONLIGHT_WEB_ADMIN_PASSWORD cannot be empty.".to_string()),
        Err(_) => format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
    };

    let identity = EngineIdentity {
        admin_username: username,
        admin_password: password,
        host_id: None,
    };
    store_identity(path, &identity)?;
    Ok((
        identity,
        env::var_os("MOONLIGHT_WEB_ADMIN_PASSWORD").is_none(),
    ))
}

fn parse_json(response: Response, label: &str) -> Result<Value, String> {
    let status = response.status();
    let body = response
        .text()
        .map_err(|error| format!("could not read {label} response: {error}"))?;
    if !status.is_success() {
        let message = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|value| {
                value
                    .get("error")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| body.chars().take(240).collect());
        return Err(format!("{label} returned HTTP {status}: {message}"));
    }
    serde_json::from_str(&body).map_err(|error| format!("invalid {label} response: {error}"))
}

fn ensure_success(response: Response, label: &str) -> Result<(), String> {
    let status = response.status();
    if status.is_success() {
        Ok(())
    } else {
        let body = response.text().unwrap_or_default();
        let message = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|value| {
                value
                    .get("error")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| body.chars().take(240).collect());
        Err(format!("{label} returned HTTP {status}: {message}"))
    }
}

fn store_identity(path: &Path, identity: &EngineIdentity) -> Result<(), String> {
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
        .map_err(|error| format!("could not create Moonlight engine identity file: {error}"))?;
    serde_json::to_writer_pretty(&mut file, identity)
        .map_err(|error| format!("could not save Moonlight engine identity: {error}"))?;
    file.write_all(b"\n")
        .map_err(|error| format!("could not finish Moonlight engine identity file: {error}"))?;
    file.sync_all()
        .map_err(|error| format!("could not flush Moonlight engine identity file: {error}"))?;
    fs::rename(&temporary, path)
        .map_err(|error| format!("could not install Moonlight engine identity file: {error}"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(|error| {
            format!("could not protect Moonlight engine identity file: {error}")
        })?;
    }
    Ok(())
}

fn set_private_directory_permissions(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("could not protect connector state directory: {error}"))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}
