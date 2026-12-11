use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{self, Command},
};

const DEFAULT_PORT: u16 = 8080;

#[derive(Debug)]
struct Options {
    command: String,
    engine: Option<PathBuf>,
    config_dir: Option<PathBuf>,
    port: u16,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Moonlight Universal Connector: {error}");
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
                "Moonlight Universal Connector {} ({}-{})",
                env!("CARGO_PKG_VERSION"),
                env::consts::OS,
                env::consts::ARCH
            );
        }
        "doctor" => doctor(&options)?,
        "run" => run_engine(&options)?,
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
    let mut config_dir = None;
    let mut port = DEFAULT_PORT;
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
            "--config-dir" => {
                config_dir = Some(PathBuf::from(take_value("--config-dir")?));
            }
            "--port" => {
                let value = take_value("--port")?;
                port = value
                    .parse::<u16>()
                    .map_err(|_| format!("invalid port '{value}'"))?;
                if port == 0 {
                    return Err("port must be between 1 and 65535".to_string());
                }
            }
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
        config_dir,
        port,
    })
}

fn print_help() {
    println!(
        "Moonlight Universal Connector

Usage:
  moonlight-universal-connector [OPTIONS] [COMMAND]

Commands:
  run       Start the bundled Moonlight Web streaming engine (default)
  doctor    Check whether the streaming engine can be found
  version   Print connector version and platform
  help      Show this help

Options:
  --engine PATH       Path to the web-server executable
  --config-dir PATH   Override the connector configuration directory
  --port PORT         Local engine port (default: {DEFAULT_PORT})
  -h, --help          Show this help
  -V, --version       Show version

The connector currently binds the engine to 127.0.0.1 only.
Internet rendezvous and relay support are not implemented yet."
    );
}

fn doctor(options: &Options) -> Result<(), String> {
    println!("Platform: {}-{}", env::consts::OS, env::consts::ARCH);
    println!("Config directory: {}", config_dir(options).display());

    match find_engine(options) {
        Ok(path) => {
            println!("Streaming engine: {}", path.display());
            println!("Engine status: found");
            Ok(())
        }
        Err(error) => {
            println!("Engine status: missing");
            Err(error)
        }
    }
}

fn run_engine(options: &Options) -> Result<(), String> {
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

    let bind_address = format!("127.0.0.1:{}", options.port);
    println!("Starting bundled Moonlight Web engine...");
    println!("Local engine address: http://{bind_address}");
    println!("Network exposure: loopback only (no router port forwarding).");
    println!("Configuration: {}", config_file.display());
    println!("Press Ctrl+C to stop.");

    let status = Command::new(&engine)
        .arg("--config-path")
        .arg(&config_file)
        .arg("--bind-address")
        .arg(&bind_address)
        .arg("run")
        .current_dir(&root)
        .status()
        .map_err(|error| format!("could not start the streaming engine: {error}"))?;

    if status.success() {
        Ok(())
    } else {
        Err(format!("the streaming engine exited with status {status}"))
    }
}

fn find_engine(options: &Options) -> Result<PathBuf, String> {
    if let Some(path) = options
        .engine
        .clone()
        .or_else(|| env::var_os("MOONLIGHT_ENGINE_PATH").map(PathBuf::from))
    {
        return validate_engine(&path);
    }

    let executable_name = if cfg!(windows) {
        "web-server.exe"
    } else {
        "web-server"
    };

    let executable_dir = env::current_exe()
        .map_err(|error| format!("could not locate the connector executable: {error}"))?
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "could not determine the connector directory".to_string())?;

    let current_dir = env::current_dir()
        .map_err(|error| format!("could not determine the current directory: {error}"))?;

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

    for candidate in candidates {
        if candidate.is_file() {
            return validate_engine(&candidate);
        }
    }

    Err(format!(
        "could not find {executable_name}. Place it beside the connector or in an 'engine' subdirectory, or pass --engine PATH."
    ))
}

fn validate_engine(path: &Path) -> Result<PathBuf, String> {
    if !path.is_file() {
        return Err(format!(
            "streaming engine does not exist or is not a file: {}",
            path.display()
        ));
    }

    path.canonicalize().map_err(|error| {
        format!(
            "could not resolve engine path '{}': {error}",
            path.display()
        )
    })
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
            return PathBuf::from(path).join("Moonlight Universal");
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(path) = env::var_os("HOME") {
            return PathBuf::from(path)
                .join("Library")
                .join("Application Support")
                .join("Moonlight Universal");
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
    use super::parse_options;

    fn args(values: &[&str]) -> Vec<String> {
        std::iter::once("connector".to_string())
            .chain(values.iter().map(|value| (*value).to_string()))
            .collect()
    }

    #[test]
    fn defaults_to_run_on_loopback_engine_port() {
        let options = parse_options(&args(&[])).expect("default options should parse");
        assert_eq!(options.command, "run");
        assert_eq!(options.port, 8080);
    }

    #[test]
    fn parses_custom_engine_port_and_config_directory() {
        let options = parse_options(&args(&[
            "--engine",
            "./engine/web-server",
            "--port",
            "9000",
            "--config-dir",
            "./test-config",
            "doctor",
        ]))
        .expect("options should parse");

        assert_eq!(options.command, "doctor");
        assert_eq!(
            options.engine.as_deref().unwrap().to_string_lossy(),
            "./engine/web-server"
        );
        assert_eq!(options.port, 9000);
        assert_eq!(
            options.config_dir.as_deref().unwrap().to_string_lossy(),
            "./test-config"
        );
    }

    #[test]
    fn rejects_zero_port() {
        assert!(parse_options(&args(&["--port", "0"])).is_err());
    }

    #[test]
    fn rejects_unknown_options() {
        assert!(parse_options(&args(&["--unknown"])).is_err());
    }
}
