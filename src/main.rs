use anyhow::{bail, Context};
use tetrad::api::{app, AppState};
use tetrad::db;
use tetrad::joplin::{self, JoplinConfig};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;

fn config_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("tetrad");
        }
    }
    #[cfg(target_os = "windows")]
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.trim().is_empty() {
            return PathBuf::from(appdata).join("Tetrad");
        }
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".config").join("tetrad")
}

fn open_url(url: &str) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    let _ = url;
}

fn resolve_auth_token(explicit: Option<String>, loopback: bool) -> anyhow::Result<Option<String>> {
    if let Some(t) = explicit {
        let t = t.trim().to_string();
        if !t.is_empty() {
            return Ok(Some(t));
        }
    }
    if let Ok(t) = std::env::var("TETRAD_AUTH_TOKEN") {
        let t = t.trim().to_string();
        if !t.is_empty() {
            return Ok(Some(t));
        }
    }
    if loopback {
        return Ok(None);
    }
    let dir = config_dir();
    let path = dir.join("auth-token");
    if let Ok(t) = std::fs::read_to_string(&path) {
        let t = t.trim().to_string();
        if !t.is_empty() {
            return Ok(Some(t));
        }
    }
    std::fs::create_dir_all(&dir)?;
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    std::fs::write(&path, &token)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(Some(token))
}

fn display_url(addr: &str) -> String {
    match addr.parse::<std::net::SocketAddr>() {
        Ok(sa) if sa.ip().is_unspecified() => format!("http://127.0.0.1:{}", sa.port()),
        Ok(sa) => format!("http://{sa}"),
        Err(_) => format!("http://{addr}"),
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut db_path = PathBuf::from("tetrad.db");
    let lan_env = std::env::var("TETRAD_LAN")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
        .unwrap_or(false);
    let mut bind = if lan_env { "0.0.0.0:3000" } else { "127.0.0.1:3000" }.to_string();
    let mut do_sync = false;
    let mut open_browser = true;
    let mut auth_token_arg: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--auth-token" => {
                i += 1;
                let v = args.get(i).context("--auth-token needs a value")?;
                auth_token_arg = Some(v.clone());
            }
            "--db" => {
                i += 1;
                let v = args.get(i).context("--db needs a path")?;
                db_path = PathBuf::from(v);
            }
            "--bind" => {
                i += 1;
                let v = args.get(i).context("--bind needs an address")?;
                bind = v.clone();
            }
            "--no-open" => open_browser = false,
            "--lan" => bind = "0.0.0.0:3000".to_string(),
            "sync-joplin" => do_sync = true,
            other => bail!("unknown argument: {other}"),
        }
        i += 1;
    }

    let backup_dir = db_path
        .parent()
        .map(|p| if p.as_os_str().is_empty() { PathBuf::from(".") } else { p.to_path_buf() })
        .unwrap_or_else(|| PathBuf::from("."))
        .join("backups");
    let conn = db::open_db(&db_path)?;
    let cfg_dir = config_dir();
    if do_sync {
        let cfg = joplin::effective_config(&conn, JoplinConfig::from_env(), &cfg_dir);
        match joplin::sync_joplin(&conn, &cfg) {
            Ok(report) => {
                println!(
                    "Synced '{}': added {}, updated {}, unlinked {}",
                    report.notebook, report.added, report.updated, report.unlinked
                );
                return Ok(());
            }
            Err(e) => bail!("{e}"),
        }
    }

    let listener = match TcpListener::bind(&bind).await {
        Ok(listener) => listener,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            let url = display_url(&bind);
            println!("Already running at {url}");
            if open_browser {
                open_url(&url);
            }
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    };
    let addr = listener.local_addr()?;
    let url = display_url(&addr.to_string());
    let auth_token = resolve_auth_token(auth_token_arg, addr.ip().is_loopback())?;
    println!("Serving on {url}");
    if let Some(token) = auth_token.as_deref() {
        if !addr.ip().is_loopback() {
            println!("Phone login token: {token}");
            println!("Phone pairing: open Settings → Phone / LAN to scan the QR code");
        }
    }
    if open_browser {
        open_url(&url);
    }
    if let Ok(path) = db::backup_database(&conn, &backup_dir, 14) {
        println!("Backup: {}", path.display());
    }
    let state = Arc::new(AppState {
        db: Arc::new(Mutex::new(conn)),
        joplin: JoplinConfig::from_env(),
        auth_token,
        backup_dir,
        bind_addr: addr.to_string(),
        config_dir: cfg_dir,
        pairing_codes: Mutex::new(std::collections::HashMap::new()),
    });
    let bg_state = state.clone();
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(12 * 3600));
        ticker.tick().await;
        loop {
            ticker.tick().await;
            let conn = bg_state.db.lock().unwrap();
            let _ = db::backup_database(&conn, &bg_state.backup_dir, 14);
        }
    });
    axum::serve(
        listener,
        app(state).into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await?;
    Ok(())
}
