//! Native builds talk to a server somewhere else: the address and the basic-auth login come
//! from the sign-in screen, and are kept in `client.json` so the next launch reconnects.
//! The web build needs none of this: the page and the API share one origin.

use std::io::BufRead;
use std::sync::RwLock;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Login {
    /// What the user typed, such as `https://seedbox.example/onerarrt`.
    pub server: String,
    pub user: String,
    pub password: String,
}

struct Server {
    /// `https://host/prefix/api/v1`, no trailing slash.
    api: String,
    /// `Basic …` header value, when a user is set.
    auth: Option<String>,
}

static SERVER: RwLock<Option<Server>> = RwLock::new(None);

/// `seedbox.example/onerarrt/` becomes `https://seedbox.example/onerarrt/api/v1`.
fn api_base(server: &str) -> String {
    let server = server.trim().trim_end_matches('/');
    if server.contains("://") {
        format!("{server}/api/v1")
    } else {
        format!("https://{server}/api/v1")
    }
}

fn basic_auth(user: &str, password: &str) -> Option<String> {
    use base64::Engine;
    if user.is_empty() {
        return None;
    }
    let token = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}"));
    Some(format!("Basic {token}"))
}

fn request(method: &str, path: &str, body: Option<&str>) -> Result<String, String> {
    let (url, auth) = {
        let guard = SERVER.read().map_err(|e| e.to_string())?;
        let server = guard.as_ref().ok_or("not connected")?;
        let path = path.trim_start_matches('/');
        (format!("{}/{path}", server.api), server.auth.clone())
    };
    let mut builder = ureq::http::Request::builder().method(method).uri(&url);
    if let Some(auth) = &auth {
        builder = builder.header("Authorization", auth);
    }
    let mut response = match body {
        Some(body) => {
            let req = builder
                .header("Content-Type", "application/json")
                .body(body.to_string())
                .map_err(|e| e.to_string())?;
            ureq::run(req)
        }
        None => {
            let req = builder.body(()).map_err(|e| e.to_string())?;
            ureq::run(req)
        }
    }
    .map_err(|e| match e {
        ureq::Error::StatusCode(401) => "Wrong username or password".to_string(),
        ureq::Error::StatusCode(404) => "No onerarrt server at this address".to_string(),
        e => e.to_string(),
    })?;
    response
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())
}

/// Same contract as the web build: errors become an empty body.
pub fn spawn(
    path: &str,
    body: Option<String>,
    done: impl FnOnce(&mut crate::State, String) + Send + 'static,
) {
    spawn_method("GET", path, body, done);
}

/// Run one request with an explicit HTTP method and deliver its body to the UI state.
pub fn spawn_method(
    method: &str,
    path: &str,
    body: Option<String>,
    done: impl FnOnce(&mut crate::State, String) + Send + 'static,
) {
    let method = method.to_string();
    let path = path.to_string();
    std::thread::spawn(move || {
        let text = request(&method, &path, body.as_deref()).unwrap_or_default();
        crate::with_handle(move |s| done(s, text));
    });
}

/// Check the login against `/version`; on success it becomes the server every request uses,
/// and is saved for the next launch.
pub fn connect(
    login: Login,
    done: impl FnOnce(&mut crate::State, Result<(), String>) + Send + 'static,
) {
    std::thread::spawn(move || {
        let previous = SERVER.write().ok().and_then(|mut slot| {
            slot.replace(Server {
                api: api_base(&login.server),
                auth: basic_auth(&login.user, &login.password),
            })
        });
        let result = request("GET", "version", None).map(|_| ());
        match &result {
            Ok(()) => save(&login),
            Err(_) => {
                if let Ok(mut slot) = SERVER.write() {
                    *slot = previous;
                }
            }
        }
        crate::with_handle(move |s| done(s, result));
    });
}

/// Follow `/events` for as long as the app runs, reconnecting after a drop or a server restart.
pub fn subscribe_events(on_event: fn(&mut crate::State, &str, &str)) {
    std::thread::spawn(move || {
        loop {
            let _ = follow_events(on_event);
            std::thread::sleep(std::time::Duration::from_secs(3));
        }
    });
}

fn follow_events(on_event: fn(&mut crate::State, &str, &str)) -> Result<(), String> {
    let (url, auth) = {
        let guard = SERVER.read().map_err(|e| e.to_string())?;
        let server = guard.as_ref().ok_or("not connected")?;
        (format!("{}/events", server.api), server.auth.clone())
    };
    let mut req = ureq::get(&url).header("Accept", "text/event-stream");
    if let Some(auth) = &auth {
        req = req.header("Authorization", auth);
    }
    let mut response = req.call().map_err(|e| e.to_string())?;
    let reader = std::io::BufReader::new(response.body_mut().as_reader());
    let mut events = SseParser::default();
    for line in reader.lines() {
        let line = line.map_err(|e| e.to_string())?;
        if let Some((name, data)) = events.line(&line) {
            crate::with_handle(move |s| on_event(s, &name, &data));
        }
    }
    Ok(())
}

/// Server-sent events, one line at a time: an event ends at its blank line.
#[derive(Default)]
struct SseParser {
    name: String,
    data: Vec<String>,
}

impl SseParser {
    fn line(&mut self, line: &str) -> Option<(String, String)> {
        if line.is_empty() {
            let name = std::mem::take(&mut self.name);
            let data = std::mem::take(&mut self.data).join("\n");
            let name = if name.is_empty() {
                "message".to_string()
            } else {
                name
            };
            return (!data.is_empty()).then_some((name, data));
        }
        if let Some(name) = line.strip_prefix("event:") {
            self.name = name.trim_start().to_string();
        } else if let Some(data) = line.strip_prefix("data:") {
            self.data
                .push(data.strip_prefix(' ').unwrap_or(data).to_string());
        }
        None
    }
}

fn login_file() -> Option<std::path::PathBuf> {
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(std::path::PathBuf::from))
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join(".config"))
        })?;
    Some(dir.join("onerarrt").join("client.json"))
}

/// The login from the last successful connection, if any.
pub fn saved() -> Option<Login> {
    let text = std::fs::read_to_string(login_file()?).ok()?;
    serde_json::from_str(&text).ok()
}

// ponytail: the password sits in a file only this user can read; move it to the OS
// keyring (Secret Service, Keychain, Credential Manager) when that matters.
fn save(login: &Login) {
    let Some(path) = login_file() else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let Ok(text) = serde_json::to_string_pretty(login) else {
        return;
    };
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    if let Ok(mut file) = options.open(&path) {
        // `mode` only applies when the file is created; tighten one that already existed.
        #[cfg(unix)]
        let _ = file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600));
        let _ = std::io::Write::write_all(&mut file, text.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_base_accepts_what_people_type() {
        assert_eq!(
            api_base("http://127.0.0.1:8096"),
            "http://127.0.0.1:8096/api/v1"
        );
        assert_eq!(
            api_base(" seedbox.example/onerarrt/ "),
            "https://seedbox.example/onerarrt/api/v1"
        );
    }

    #[test]
    fn sse_lines_make_events() {
        let mut parser = SseParser::default();
        let mut events = Vec::new();
        for line in [
            "event: server",
            "data: {\"a\":1}",
            "",
            ": keep-alive",
            "",
            "data: x",
            "data: y",
            "",
        ] {
            events.extend(parser.line(line));
        }
        assert_eq!(
            events,
            [
                ("server".to_string(), "{\"a\":1}".to_string()),
                ("message".to_string(), "x\ny".to_string()),
            ]
        );
    }
}
