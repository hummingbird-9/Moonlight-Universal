use std::{
    env, fs,
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::{self, Child, Command, ExitStatus},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

mod moonlight;
mod rendezvous;
mod tunnel;
use moonlight::MoonlightEngineClient;
use rendezvous::RendezvousClient;

const DEFAULT_PORT: u16 = 8080;
const DEFAULT_SUNSHINE_PORT: u16 = 47989;
const SUNSHINE_STARTUP_TIMEOUT: Duration = Duration::from_secs(45);
fn packaged_sunshine_pin() -> Result<(String, String), String> {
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
    let lock: serde_json::Value = serde_json::from_str(include_str!("../../sunshine-lock.json"))
        .map_err(|error| format!("The Sunshine version lock is invalid: {error}"))?;
    let pin = lock
        .get("platforms")
        .and_then(|platforms| platforms.get(platform))
        .ok_or_else(|| format!("The Sunshine version lock has no entry for {platform}."))?;
    let release = pin
        .get("release")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| format!("The Sunshine release pin for {platform} is invalid."))?;
    let sha256 = pin
        .get("sha256")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| format!("The Sunshine checksum pin for {platform} is invalid."))?;
    Ok((release.to_string(), sha256.to_string()))
}
static SHUTDOWN_REQUESTED: AtomicBool = AtomicBool::new(false);

#[derive(Debug)]
struct Options {
    command: String,
    engine: Option<PathBuf>,
    sunshine: Option<PathBuf>,
    static_dir: Option<PathBuf>,
    config_dir: Option<PathBuf>,
    rendezvous_url: Option<String>,
    port: u16,
    sunshine_port: u16,
    no_sunshine: bool,
    share: bool,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Moonlight Web App Connector: {error}");
        process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    let options = parse_options(&args)?;

    match options.command.as_str() {
        "help" => print_help(),
        "version" => {
            println!(
                "Moonlight Web App Connector {} ({}-{})",
                env!("CARGO_PKG_VERSION"),
                env::consts::OS,
                env::consts::ARCH
            );
        }
        "doctor" => doctor(&options)?,
        "run" => run_stack(&options)?,
        other => {
            return Err(format!(
                "unknown command '{other}'. Run with --help for usage."
            ));
        }
    }

    Ok(())
}

fn parse_options(args: &[String]) -> Result<Options, String> {
    let mut command = None;
    let mut engine = None;
    let mut sunshine = None;
    let mut static_dir = None;
    let mut config_dir = None;
    let mut rendezvous_url = env::var("MOONLIGHT_RENDEZVOUS_URL").ok();
    let mut port = DEFAULT_PORT;
    let mut sunshine_port = DEFAULT_SUNSHINE_PORT;
    let mut no_sunshine = false;
    let mut share = false;
    let mut index = 1;

    while index < args.len() {
        let arg = args[index].as_str();

        let mut take_value = |option: &str| -> Result<String, String> {
            index += 1;
            args.get(index)
                .cloned()
                .ok_or_else(|| format!("{option} requires a value"))
        };

        match arg {
            "--engine" => engine = Some(PathBuf::from(take_value("--engine")?)),
            "--sunshine" => sunshine = Some(PathBuf::from(take_value("--sunshine")?)),
            "--static-dir" => static_dir = Some(PathBuf::from(take_value("--static-dir")?)),
            "--config-dir" => config_dir = Some(PathBuf::from(take_value("--config-dir")?)),
            "--rendezvous-url" => rendezvous_url = Some(take_value("--rendezvous-url")?),
            "--port" => port = parse_port(&take_value("--port")?, "--port")?,
            "--sunshine-port" => {
                sunshine_port = parse_port(&take_value("--sunshine-port")?, "--sunshine-port")?;
            }
            "--no-sunshine" => no_sunshine = true,
            "--share" => share = true,
            "--help" | "-h" => command = Some("help".to_string()),
            "--version" | "-V" => command = Some("version".to_string()),
            "run" | "doctor" | "version" | "help" => {
                if command.is_some() {
                    return Err("only one command can be selected".to_string());
                }
                command = Some(arg.to_string());
            }
            value if value.starts_with('-') => {
                return Err(format!("unknown option '{value}'"));
            }
            value => return Err(format!("unexpected argument '{value}'")),
        }

        index += 1;
    }

    Ok(Options {
        command: command.unwrap_or_else(|| "run".to_string()),
        engine,
        sunshine,
        static_dir,
        config_dir,
        rendezvous_url,
        port,
        sunshine_port,
        no_sunshine,
        share,
    })
}

fn configure_forwarded_header(path: &Path) -> Result<(), String> {
    let contents = fs::read_to_string(path)
        .map_err(|error| format!("could not read Moonlight Web configuration: {error}"))?;
    let mut config: serde_json::Value = serde_json::from_str(&contents)
        .map_err(|error| format!("Moonlight Web configuration is invalid JSON: {error}"))?;

    let root = config
        .as_object_mut()
        .ok_or_else(|| "Moonlight Web configuration must be a JSON object.".to_string())?;
    let web_server = root
        .entry("web_server")
        .or_insert_with(|| serde_json::json!({}));
    let web_server = web_server
        .as_object_mut()
        .ok_or_else(|| "Moonlight Web web_server configuration must be an object.".to_string())?;

    web_server.insert(
        "forwarded_header".to_string(),
        serde_json::json!({
            "username_header": "X-Forwarded-User",
            "auto_create_missing_user": true,
            "ignore_case": false
        }),
    );

    // The connector creates its local Moonlight Web admin on first login.
    // Existing configs may have this disabled, causing /api/login to return
    // UserNotFound before the connector can provision roles and the Sunshine host.
    web_server.insert(
        "first_login_create_admin".to_string(),
        serde_json::Value::Bool(true),
    );

    let updated = serde_json::to_vec_pretty(&config)
        .map_err(|error| format!("could not encode Moonlight Web configuration: {error}"))?;
    fs::write(path, updated)
        .map_err(|error| format!("could not enable the authenticated visitor header: {error}"))?;

    println!("Moonlight Web is configured to accept proxy-authenticated visitor identities.");
    Ok(())
}

fn parse_port(value: &str, option: &str) -> Result<u16, String> {
    let port = value
        .parse::<u16>()
        .map_err(|_| format!("invalid port '{value}' for {option}"))?;
    if port == 0 {
        return Err(format!("{option} must be between 1 and 65535"));
    }
    Ok(port)
}

fn print_help() {
    println!(
        "Moonlight Web App Connector

Usage:
  moonlight-universal-connector [OPTIONS] [COMMAND]

Commands:
  run       Start Sunshine (when available) and the local Moonlight Web engine
  doctor    Check the engine, frontend assets, and Sunshine installation
  version   Print connector version and platform
  help      Show this help

Options:
  --engine PATH        Path to the web-server executable
  --sunshine PATH      Path to the Sunshine executable or AppImage
  --static-dir PATH    Path to the built frontend directory (static/ or dist/)
  --config-dir PATH    Override the connector configuration directory
  --rendezvous-url URL Enable remote host control through this service
                       (or set MOONLIGHT_RENDEZVOUS_URL)
  --port PORT          Local engine port (default: {DEFAULT_PORT})
  --sunshine-port PORT Sunshine HTTP port (default: {DEFAULT_SUNSHINE_PORT})
  --no-sunshine        Run only Moonlight Web (development mode)
  --share              Keep a remote start controller available and allow LAN links
  -h, --help           Show this help
  -V, --version        Show version

The engine stays on 127.0.0.1 by default. Use --share to allow local network
links and remote start requests. The host controller must remain running; no
router port forwarding is configured."
    );
}

fn doctor(options: &Options) -> Result<(), String> {
    println!("Platform: {}-{}", env::consts::OS, env::consts::ARCH);
    println!("Config directory: {}", config_dir(options).display());
    match options.rendezvous_url.as_deref() {
        Some(url) => println!("Rendezvous service: {url}"),
        None => println!(
            "Rendezvous service: disabled (set --rendezvous-url or MOONLIGHT_RENDEZVOUS_URL)"
        ),
    }

    report_path("Moonlight Web engine", find_engine(options));
    report_path("Frontend assets", find_static_dir(options));

    if options.no_sunshine {
        println!("Sunshine: disabled by --no-sunshine (development mode)");
    } else if tcp_is_ready(options.sunshine_port) {
        println!(
            "Sunshine: already responding on 127.0.0.1:{}",
            options.sunshine_port
        );
    } else {
        report_path("Sunshine executable", find_sunshine(options));
    }

    Ok(())
}

fn report_path(label: &str, result: Result<PathBuf, String>) {
    match result {
        Ok(path) => println!("{label}: {}", path.display()),
        Err(error) => println!("{label}: missing ({error})"),
    }
}

fn run_stack(options: &Options) -> Result<(), String> {
    ctrlc::set_handler(|| {
        SHUTDOWN_REQUESTED.store(true, Ordering::SeqCst);
    })
    .map_err(|error| format!("could not install shutdown handler: {error}"))?;

    let engine = find_engine(options)?;
    let root = config_dir(options);
    let server_dir = root.join("server");
    let config_file = server_dir.join("config.json");

    fs::create_dir_all(&server_dir).map_err(|error| {
        format!(
            "could not create configuration directory '{}': {error}",
            server_dir.display()
        )
    })?;

    let static_dir = find_static_dir(options)?;
    let installed_static = root.join("static");
    copy_directory_contents(&static_dir, &installed_static).map_err(|error| {
        format!(
            "could not install frontend assets from '{}' to '{}': {error}",
            static_dir.display(),
            installed_static.display()
        )
    })?;
    copy_web_resources(&installed_static)?;

    println!("Frontend assets: {}", installed_static.display());

    if !config_file.exists() {
        println!("First run: generating the Moonlight Web server configuration...");
        let status = Command::new(&engine)
            .arg("--config-path")
            .arg(&config_file)
            .arg("config")
            .arg("generate")
            .current_dir(&root)
            .status()
            .map_err(|error| format!("could not start the streaming engine: {error}"))?;

        if !status.success() {
            return Err(format!(
                "the streaming engine failed to generate its configuration ({status})"
            ));
        }
    }

    if options.rendezvous_url.is_some() {
        configure_forwarded_header(&config_file)?;
    }

    let (mut sunshine_child, sunshine_credentials) = if options.no_sunshine {
        println!("Sunshine management disabled (development mode).");
        (None, None)
    } else {
        start_or_attach_sunshine(options)?
    };

    let bind_host = if options.share {
        "0.0.0.0"
    } else {
        "127.0.0.1"
    };
    let bind_address = format!("{bind_host}:{}", options.port);
    println!("Starting Moonlight Web engine...");
    println!("Local engine address: http://127.0.0.1:{}", options.port);
    if options.share {
        println!(
            "Network exposure: local network enabled; router port forwarding is not configured."
        );
    } else {
        println!("Network exposure: loopback only.");
    }
    println!("Configuration: {}", config_file.display());
    println!("Press Ctrl+C to stop both managed processes.");

    let mut engine_child = match Command::new(&engine)
        .arg("--config-path")
        .arg(&config_file)
        .arg("--bind-address")
        .arg(&bind_address)
        .arg("run")
        .current_dir(&root)
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            stop_child(&mut sunshine_child);
            return Err(format!("could not start the Moonlight Web engine: {error}"));
        }
    };

    let _moonlight_engine = if !options.no_sunshine && tcp_is_ready(options.sunshine_port) {
        if !wait_for_tcp_port(options.port, Duration::from_secs(20)) {
            eprintln!(
                "Moonlight Web did not open 127.0.0.1:{} in time; host provisioning was skipped.",
                options.port
            );
            None
        } else {
            match MoonlightEngineClient::connect(
                &format!("http://127.0.0.1:{}", options.port),
                &root.join("connector"),
                options.sunshine_port,
                options.rendezvous_url.is_some(),
                sunshine_credentials.clone(),
            ) {
                Ok(client) => Some(client),
                Err(error) => {
                    eprintln!("Moonlight Web / Sunshine setup: {error}");
                    eprintln!(
                        "The local web engine will remain running; fix the setup and restart the connector."
                    );
                    None
                }
            }
        }
    } else if options.no_sunshine {
        println!(
            "Moonlight Web / Sunshine host provisioning skipped in --no-sunshine development mode."
        );
        None
    } else {
        println!(
            "Sunshine is not listening yet; Moonlight Web host provisioning is deferred until Sunshine is available. Restart the connector after Sunshine finishes starting."
        );
        None
    };

    let mut rendezvous = match options.rendezvous_url.as_deref() {
        Some(url) => match RendezvousClient::connect(url, &root) {
            Ok(client) => Some(client),
            Err(error) => {
                stop_process(&mut engine_child);
                stop_child(&mut sunshine_child);
                return Err(error);
            }
        },
        None => {
            println!(
                "Rendezvous is disabled. Set --rendezvous-url or MOONLIGHT_RENDEZVOUS_URL to enable temporary host codes."
            );
            None
        }
    };
    let approval_input = rendezvous.as_ref().map(|_| rendezvous::input_receiver());
    let _host_tunnel = if _moonlight_engine.is_some() && options.share {
        let prefix = read_web_path_prefix(&config_file);
        rendezvous.as_ref().map(|client| {
            client.start_host_tunnel(
                &format!("http://127.0.0.1:{}", options.port),
                options.port,
                &prefix,
            )
        })
    } else {
        None
    };

    loop {
        if SHUTDOWN_REQUESTED.load(Ordering::SeqCst) {
            println!("Shutdown requested; stopping managed processes...");
            stop_process(&mut engine_child);
            stop_child(&mut sunshine_child);
            println!("Moonlight Web App stopped.");
            return Ok(());
        }

        match engine_child.try_wait() {
            Ok(Some(status)) => {
                stop_child(&mut sunshine_child);
                return exit_status_result("Moonlight Web engine", status);
            }
            Ok(None) => {}
            Err(error) => {
                stop_process(&mut engine_child);
                stop_child(&mut sunshine_child);
                return Err(format!(
                    "could not monitor the Moonlight Web engine: {error}"
                ));
            }
        }

        if let Some(child) = sunshine_child.as_mut() {
            match child.try_wait() {
                Ok(Some(status)) => {
                    stop_process(&mut engine_child);
                    return Err(format!(
                        "Sunshine exited while Moonlight Web was running ({status}); the web engine was stopped"
                    ));
                }
                Ok(None) => {}
                Err(error) => {
                    stop_process(&mut engine_child);
                    stop_child(&mut sunshine_child);
                    return Err(format!("could not monitor Sunshine: {error}"));
                }
            }
        }

        if let (Some(client), Some(receiver)) = (rendezvous.as_mut(), approval_input.as_ref()) {
            while let Ok(line) = receiver.try_recv() {
                client.handle_command(&line);
            }
        }
        if let Some(client) = rendezvous.as_mut() {
            client.poll();
        }

        thread::sleep(Duration::from_millis(400));
    }
}

fn read_web_path_prefix(config_file: &Path) -> String {
    let Ok(contents) = fs::read_to_string(config_file) else {
        return String::new();
    };
    let Ok(config) = serde_json::from_str::<serde_json::Value>(&contents) else {
        return String::new();
    };
    let Some(prefix) = config
        .get("web_server")
        .and_then(|value| value.get("url_path_prefix"))
        .and_then(serde_json::Value::as_str)
    else {
        return String::new();
    };
    let prefix = prefix.trim_matches('/');
    if prefix.is_empty() {
        String::new()
    } else {
        format!("/{prefix}")
    }
}

/// Starts Sunshine when we manage to find an executable. If Sunshine is already
/// listening on its HTTP port, it is treated as externally managed and is not
/// stopped when the connector exits.
fn start_or_attach_sunshine(
    options: &Options,
) -> Result<(Option<Child>, Option<moonlight::SunshineCredentials>), String> {
    let config_root = config_dir(options);
    if tcp_is_ready(options.sunshine_port) {
        println!(
            "Sunshine is already responding on 127.0.0.1:{}; leaving its process ownership unchanged.",
            options.sunshine_port
        );
        let credentials = moonlight::load_saved_sunshine_credentials(&config_root)?;
        if credentials.is_none() {
            println!(
                "Sunshine is externally managed; automatic pairing is unavailable for this session."
            );
        }
        return Ok((None, credentials));
    }

    let sunshine = find_sunshine(options).map_err(|_| {
        "Sunshine was not found. Moonlight Web App should place its pinned copy in the private app folder. For local backend-only development, pass --no-sunshine.".to_string()
    })?;
    let working_dir = sunshine
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let bundled_root = executable_dir()?.join("sunshine");
    let private_sunshine_root = config_root.join("sunshine");
    let is_bundled =
        sunshine.starts_with(&bundled_root) || sunshine.starts_with(&private_sunshine_root);
    let is_appimage = sunshine
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case("AppImage"));

    let private_config = config_root.join("sunshine-config");
    let private_data = config_root.join("sunshine-data");
    let private_cache = config_root.join("sunshine-cache");
    if is_bundled {
        for directory in [&private_config, &private_data, &private_cache] {
            fs::create_dir_all(directory).map_err(|error| {
                format!("could not create private Sunshine data folder: {error}")
            })?;
        }
    }

    let credentials = if is_bundled {
        Some(moonlight::load_or_create_sunshine_credentials(
            &config_root,
        )?)
    } else {
        None
    };

    if let Some(credentials) = credentials.as_ref() {
        // Sunshine's --creds subcommand persists the Web manager account and
        // exits. Run it separately before the long-running server process.
        let mut setup = Command::new(&sunshine);
        if is_appimage {
            setup.arg("--appimage-extract-and-run");
        }
        setup
            .arg("--creds")
            .arg(&credentials.username)
            .arg(&credentials.password)
            .current_dir(&working_dir)
            .env("XDG_CONFIG_HOME", &private_config)
            .env("XDG_DATA_HOME", &private_data)
            .env("XDG_CACHE_HOME", &private_cache);
        #[cfg(target_os = "windows")]
        setup
            .env("APPDATA", &private_config)
            .env("LOCALAPPDATA", &private_data);

        let status = setup.status().map_err(|error| {
            format!("Could not configure Sunshine's private administrator account: {error}")
        })?;
        if !status.success() {
            return Err("Sunshine could not configure its private administrator account. Automatic pairing cannot continue.".into());
        }
    }

    println!("Starting Sunshine: {}", sunshine.display());
    let mut sunshine_command = Command::new(&sunshine);
    sunshine_command.current_dir(&working_dir);
    if is_appimage {
        sunshine_command.arg("--appimage-extract-and-run");
    }
    if is_bundled {
        sunshine_command
            .env("XDG_CONFIG_HOME", &private_config)
            .env("XDG_DATA_HOME", &private_data)
            .env("XDG_CACHE_HOME", &private_cache);
        #[cfg(target_os = "windows")]
        sunshine_command
            .env("APPDATA", &private_config)
            .env("LOCALAPPDATA", &private_data);
    }

    let mut child = sunshine_command.spawn().map_err(|error| {
        format!(
            "could not start Sunshine at '{}': {error}",
            sunshine.display()
        )
    })?;

    let deadline = Instant::now() + SUNSHINE_STARTUP_TIMEOUT;
    let mut announced = false;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) => {
                return Err(format!(
                    "Sunshine exited during startup with status {status}. Check the Sunshine startup log."
                ));
            }
            Ok(None) => {}
            Err(error) => {
                stop_process(&mut child);
                return Err(format!("could not monitor Sunshine startup: {error}"));
            }
        }

        if tcp_is_ready(options.sunshine_port) {
            println!(
                "Sunshine is responding on 127.0.0.1:{}.",
                options.sunshine_port
            );
            announced = true;
            break;
        }
        thread::sleep(Duration::from_millis(500));
    }

    if !announced {
        stop_process(&mut child);
        return Err(format!(
            "Sunshine did not open its local service port {} within 45 seconds. Check the Sunshine startup log.",
            options.sunshine_port
        ));
    }

    Ok((Some(child), credentials))
}

fn exit_status_result(label: &str, status: ExitStatus) -> Result<(), String> {
    if status.success() {
        println!("{label} stopped.");
        Ok(())
    } else {
        Err(format!("{label} exited with status {status}"))
    }
}

fn stop_process(child: &mut Child) {
    if child.try_wait().ok().flatten().is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();
}

fn stop_child(child: &mut Option<Child>) {
    if let Some(mut process) = child.take() {
        stop_process(&mut process);
    }
}

fn tcp_is_ready(port: u16) -> bool {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&address, Duration::from_millis(250)).is_ok()
}

fn wait_for_tcp_port(port: u16, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if tcp_is_ready(port) {
            return true;
        }
        thread::sleep(Duration::from_millis(100));
    }
    tcp_is_ready(port)
}

fn find_engine(options: &Options) -> Result<PathBuf, String> {
    if let Some(path) = options
        .engine
        .clone()
        .or_else(|| env::var_os("MOONLIGHT_ENGINE_PATH").map(PathBuf::from))
    {
        return validate_file(&path, "streaming engine");
    }

    let executable_name = if cfg!(windows) {
        "web-server.exe"
    } else {
        "web-server"
    };

    let executable_dir = executable_dir()?;
    let current_dir = current_dir()?;
    let candidates = [
        executable_dir.join(executable_name),
        executable_dir.join("engine").join(executable_name),
        current_dir.join("engine").join(executable_name),
        current_dir
            .join("target")
            .join("release")
            .join(executable_name),
        current_dir
            .join("target")
            .join("debug")
            .join(executable_name),
    ];

    find_first_file(&candidates, executable_name, "streaming engine")
}

fn find_static_dir(options: &Options) -> Result<PathBuf, String> {
    if let Some(path) = options
        .static_dir
        .clone()
        .or_else(|| env::var_os("MOONLIGHT_STATIC_DIR").map(PathBuf::from))
    {
        return validate_static_dir(&path);
    }

    let executable_dir = executable_dir()?;
    let current_dir = current_dir()?;
    let candidates = [
        executable_dir.join("static"),
        executable_dir.join("dist"),
        executable_dir.join("engine").join("static"),
        current_dir.join("static"),
        current_dir.join("dist"),
        current_dir.join("engine").join("static"),
    ];

    for candidate in candidates {
        if candidate.join("index.html").is_file() {
            return candidate.canonicalize().map_err(|error| {
                format!(
                    "could not resolve frontend directory '{}': {error}",
                    candidate.display()
                )
            });
        }
    }

    Err("could not find a frontend directory containing index.html; bundle 'static/' beside the connector or build the frontend into 'dist/'".to_string())
}

fn validate_static_dir(path: &Path) -> Result<PathBuf, String> {
    if !path.is_dir() || !path.join("index.html").is_file() {
        return Err(format!(
            "frontend directory '{}' does not contain index.html",
            path.display()
        ));
    }
    path.canonicalize().map_err(|error| {
        format!(
            "could not resolve frontend directory '{}': {error}",
            path.display()
        )
    })
}

fn find_sunshine(options: &Options) -> Result<PathBuf, String> {
    if let Some(path) = options
        .sunshine
        .clone()
        .or_else(|| env::var_os("MOONLIGHT_SUNSHINE_PATH").map(PathBuf::from))
    {
        return validate_file(&path, "Sunshine executable");
    }

    let executable_dir = executable_dir()?;
    let current_dir = current_dir()?;
    let executable_name = if cfg!(windows) {
        "sunshine.exe"
    } else {
        "sunshine"
    };

    let private_sunshine_root = config_dir(options).join("sunshine");
    let (expected_release, expected_sha256) = packaged_sunshine_pin()?;
    let private_version_matches =
        fs::read_to_string(private_sunshine_root.join(".moonlight-version"))
            .is_ok_and(|version| version.trim() == expected_release);
    let private_checksum_matches =
        fs::read_to_string(private_sunshine_root.join(".moonlight-sha256"))
            .is_ok_and(|checksum| checksum.trim().eq_ignore_ascii_case(&expected_sha256));
    if private_version_matches && private_checksum_matches {
        #[cfg(target_os = "linux")]
        {
            let private_appimage = private_sunshine_root.join("sunshine.AppImage");
            if private_appimage.is_file() {
                return validate_file(
                    &private_appimage,
                    "privately downloaded Sunshine executable",
                );
            }
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            if let Some(private_copy) =
                find_file_recursive(&private_sunshine_root, executable_name, 10)
            {
                return validate_file(&private_copy, "privately downloaded Sunshine executable");
            }
            #[cfg(target_os = "macos")]
            if let Some(private_copy) = find_file_recursive(&private_sunshine_root, "Sunshine", 10)
            {
                return validate_file(&private_copy, "privately downloaded Sunshine executable");
            }
        }
    }

    let mut candidates = vec![
        executable_dir.join("sunshine").join(executable_name),
        executable_dir
            .join("sunshine")
            .join("bin")
            .join(executable_name),
        executable_dir
            .join("sunshine")
            .join("Sunshine.app")
            .join("Contents")
            .join("MacOS")
            .join("sunshine"),
        executable_dir
            .join("Sunshine.app")
            .join("Contents")
            .join("MacOS")
            .join("sunshine"),
        executable_dir
            .join("Sunshine.app")
            .join("Contents")
            .join("MacOS")
            .join("Sunshine"),
        executable_dir.join("sunshine.AppImage"),
        executable_dir.join("sunshine").join("sunshine.AppImage"),
        current_dir.join("sunshine").join(executable_name),
        current_dir
            .join("sunshine")
            .join("bin")
            .join(executable_name),
        current_dir
            .join("sunshine")
            .join("Sunshine.app")
            .join("Contents")
            .join("MacOS")
            .join("sunshine"),
        current_dir.join("sunshine.AppImage"),
        current_dir.join("sunshine").join("sunshine.AppImage"),
        PathBuf::from("/usr/bin/sunshine"),
        PathBuf::from("/usr/local/bin/sunshine"),
        PathBuf::from("/opt/sunshine/sunshine"),
    ];

    if let Some(bundled) = find_file_recursive(&executable_dir.join("sunshine"), executable_name, 8)
    {
        return validate_file(&bundled, "bundled Sunshine executable");
    }
    #[cfg(target_os = "windows")]
    {
        for variable in ["ProgramFiles", "ProgramW6432", "LOCALAPPDATA"] {
            if let Some(base) = env::var_os(variable) {
                let base = PathBuf::from(base);
                candidates.push(base.join("Sunshine").join("sunshine.exe"));
                candidates.push(
                    base.join("LizardByte")
                        .join("Sunshine")
                        .join("sunshine.exe"),
                );
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from(
            "/Applications/Sunshine.app/Contents/MacOS/sunshine",
        ));
        candidates.push(PathBuf::from(
            "/Applications/Sunshine.app/Contents/MacOS/Sunshine",
        ));
    }

    if let Some(path_value) = env::var_os("PATH") {
        for directory in env::split_paths(&path_value) {
            candidates.push(directory.join(executable_name));
            #[cfg(target_os = "linux")]
            candidates.push(directory.join("sunshine.AppImage"));
        }
    }

    find_first_file(&candidates, executable_name, "Sunshine executable")
}

fn find_file_recursive(root: &Path, file_name: &str, remaining_depth: usize) -> Option<PathBuf> {
    if remaining_depth == 0 || !root.is_dir() {
        return None;
    }
    for entry in fs::read_dir(root).ok()?.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .file_name()
                .and_then(|v| v.to_str())
                .is_some_and(|v| v.eq_ignore_ascii_case(file_name))
        {
            return Some(path);
        }
        if path.is_dir() {
            if let Some(found) = find_file_recursive(&path, file_name, remaining_depth - 1) {
                return Some(found);
            }
        }
    }
    None
}

fn find_first_file(
    candidates: &[PathBuf],
    display_name: &str,
    kind: &str,
) -> Result<PathBuf, String> {
    for candidate in candidates {
        if candidate.is_file() {
            return validate_file(candidate, kind);
        }
    }

    Err(format!(
        "could not find {display_name}; searched the application directory, bundled subdirectories, and PATH"
    ))
}

fn validate_file(path: &Path, kind: &str) -> Result<PathBuf, String> {
    if !path.is_file() {
        return Err(format!(
            "{kind} does not exist or is not a file: {}",
            path.display()
        ));
    }

    path.canonicalize()
        .map_err(|error| format!("could not resolve {kind} '{}': {error}", path.display()))
}

fn copy_directory_contents(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::create_dir_all(destination)?;
    let source = source.canonicalize()?;
    let destination = destination.canonicalize()?;

    if source == destination {
        return Ok(());
    }

    for entry in fs::read_dir(&source)? {
        let entry = entry?;
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        let file_type = entry.file_type()?;

        if file_type.is_dir() {
            copy_directory_contents(&source_path, &destination_path)?;
        } else if file_type.is_file() {
            if let Some(parent) = destination_path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&source_path, &destination_path)?;
        }
    }

    Ok(())
}

fn copy_web_resources(installed_static: &Path) -> Result<(), String> {
    let current_dir = current_dir()?;
    let executable_dir = executable_dir()?;
    let candidates = [
        current_dir.join("web").join("resources"),
        executable_dir.join("web").join("resources"),
        executable_dir.join("..").join("web").join("resources"),
    ];

    for candidate in candidates {
        if candidate.is_dir() {
            let destination = installed_static.join("resources");
            copy_directory_contents(&candidate, &destination).map_err(|error| {
                format!(
                    "could not copy frontend resources from '{}' to '{}': {error}",
                    candidate.display(),
                    destination.display()
                )
            })?;
            return Ok(());
        }
    }

    // A packaged frontend may already contain resources/ and does not need
    // the original repository's web/resources directory.
    if !installed_static.join("resources").is_dir() {
        println!("Note: no separate web/resources directory was found in this package.");
    }

    Ok(())
}

fn executable_dir() -> Result<PathBuf, String> {
    env::current_exe()
        .map_err(|error| format!("could not locate the connector executable: {error}"))?
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "could not determine the connector directory".to_string())
}

fn current_dir() -> Result<PathBuf, String> {
    env::current_dir()
        .map_err(|error| format!("could not determine the current directory: {error}"))
}

fn config_dir(options: &Options) -> PathBuf {
    if let Some(path) = &options.config_dir {
        return path.clone();
    }

    if let Some(path) = env::var_os("MOONLIGHT_UNIVERSAL_CONFIG_DIR") {
        return PathBuf::from(path);
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(path) = env::var_os("APPDATA") {
            return PathBuf::from(path).join("Moonlight Web App");
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(path) = env::var_os("HOME") {
            return PathBuf::from(path)
                .join("Library")
                .join("Application Support")
                .join("Moonlight Web App");
        }
    }

    #[cfg(target_os = "linux")]
    {
        if let Some(path) = env::var_os("XDG_CONFIG_HOME") {
            return PathBuf::from(path).join("moonlight-universal");
        }
    }

    if let Some(path) = env::var_os("HOME") {
        return PathBuf::from(path)
            .join(".config")
            .join("moonlight-universal");
    }

    env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".moonlight-universal")
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_PORT, DEFAULT_SUNSHINE_PORT, parse_options, parse_port};

    fn args(values: &[&str]) -> Vec<String> {
        std::iter::once("connector".to_string())
            .chain(values.iter().map(|value| (*value).to_string()))
            .collect()
    }

    #[test]
    fn defaults_to_managing_sunshine_and_loopback_engine_port() {
        let options = parse_options(&args(&[])).expect("default options should parse");
        assert_eq!(options.command, "run");
        assert_eq!(options.port, DEFAULT_PORT);
        assert_eq!(options.sunshine_port, DEFAULT_SUNSHINE_PORT);
        assert!(!options.no_sunshine);
    }

    #[test]
    fn parses_custom_paths_and_ports() {
        let options = parse_options(&args(&[
            "--engine",
            "./engine/web-server",
            "--sunshine",
            "./sunshine/sunshine",
            "--static-dir",
            "./static",
            "--port",
            "9000",
            "--sunshine-port",
            "48000",
            "--config-dir",
            "./test-config",
            "--rendezvous-url",
            "https://stream.example.test",
            "doctor",
        ]))
        .expect("options should parse");

        assert_eq!(options.command, "doctor");
        assert_eq!(
            options.engine.as_deref().unwrap().to_string_lossy(),
            "./engine/web-server"
        );
        assert_eq!(
            options.sunshine.as_deref().unwrap().to_string_lossy(),
            "./sunshine/sunshine"
        );
        assert_eq!(
            options.static_dir.as_deref().unwrap().to_string_lossy(),
            "./static"
        );
        assert_eq!(options.port, 9000);
        assert_eq!(options.sunshine_port, 48000);
        assert_eq!(
            options.config_dir.as_deref().unwrap().to_string_lossy(),
            "./test-config"
        );
        assert_eq!(
            options.rendezvous_url.as_deref(),
            Some("https://stream.example.test")
        );
    }

    #[test]
    fn allows_backend_only_development_mode() {
        let options = parse_options(&args(&["--no-sunshine"])).expect("option should parse");
        assert!(options.no_sunshine);
    }

    #[test]
    fn rejects_zero_ports() {
        assert!(parse_port("0", "--port").is_err());
        assert!(parse_port("0", "--sunshine-port").is_err());
    }

    #[test]
    fn rejects_unknown_options() {
        assert!(parse_options(&args(&["--unknown"])).is_err());
    }
}
