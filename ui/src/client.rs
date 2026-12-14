//! Fetch client for /api/v1 with per-request sequence numbers.
//!
//! URLs are relative (`api/v1/...`, no leading slash): the browser resolves them
//! against the page, so the UI works at `/` and under a `url_base` like `/onerarrt/`.

use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Default)]
pub struct Client {
    base: String,
    seq: AtomicU64,
}

impl Client {
    pub fn new() -> Self {
        Self {
            base: "api/v1".to_string(),
            seq: AtomicU64::new(0),
        }
    }

    pub fn next_seq(&self) -> u64 {
        self.seq.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn url(&self, path: &str) -> String {
        let path = path.trim_start_matches('/');
        format!("{}/{}?seq={}", self.base, path, self.next_seq())
    }
}

/// Run a GET in the background and deliver the body to the UI state.
#[cfg(target_arch = "wasm32")]
pub fn spawn_get(path: &str, done: impl FnOnce(&mut crate::State, String) + Send + 'static) {
    let url = format!("api/v1/{}", path.trim_start_matches('/'));
    wasm_bindgen_futures::spawn_local(async move {
        let text = fetch_text(&url, "GET", None).await.unwrap_or_default();
        crate::with_handle(move |s| done(s, text));
    });
}

/// Run a DELETE in the background and deliver the body to the UI state.
#[cfg(target_arch = "wasm32")]
pub fn spawn_delete(
    path: &str,
    body: Option<String>,
    done: impl FnOnce(&mut crate::State, String) + Send + 'static,
) {
    let url = format!("api/v1/{}", path.trim_start_matches('/'));
    wasm_bindgen_futures::spawn_local(async move {
        let text = fetch_text(&url, "DELETE", body).await.unwrap_or_default();
        crate::with_handle(move |s| done(s, text));
    });
}

/// Run a POST with a JSON body and deliver the response to the UI state.
#[cfg(target_arch = "wasm32")]
pub fn spawn_post_json(
    path: &str,
    body: String,
    done: impl FnOnce(&mut crate::State, String) + Send + 'static,
) {
    let url = format!("api/v1/{}", path.trim_start_matches('/'));
    wasm_bindgen_futures::spawn_local(async move {
        let text = fetch_text(&url, "POST", Some(body))
            .await
            .unwrap_or_default();
        crate::with_handle(move |s| done(s, text));
    });
}

/// Listen to `/api/v1/events`. The browser reconnects by itself after a restart, and each
/// reconnect starts with a fresh `server` event, so no polling is needed.
#[cfg(target_arch = "wasm32")]
pub fn subscribe_events(on_event: fn(&mut crate::State, &str, &str)) {
    use wasm_bindgen::JsCast;
    let Ok(source) = web_sys::EventSource::new("api/v1/events") else {
        return;
    };
    for name in ["server", "library"] {
        let handler = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::MessageEvent)>::new(
            move |event: web_sys::MessageEvent| {
                let data = event.data().as_string().unwrap_or_default();
                crate::with_handle(move |s| on_event(s, name, &data));
            },
        );
        let _ = source.add_event_listener_with_callback(name, handler.as_ref().unchecked_ref());
        handler.forget();
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn subscribe_events(on_event: fn(&mut crate::State, &str, &str)) {
    crate::remote::subscribe_events(on_event);
}

/// Reload the page so it picks up the new wasm and fresh data.
#[cfg(target_arch = "wasm32")]
pub fn reload_page() {
    if let Some(window) = web_sys::window() {
        let _ = window.location().reload();
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn reload_page() {}

/// Put a message on the clipboard so a user can paste it into a bug report.
/// The browser wants the permission call close to the click, and the canvas
/// text cannot be selected, so this button is the only way out.
#[cfg(target_arch = "wasm32")]
pub fn copy_text(text: &str) {
    let Some(window) = web_sys::window() else {
        return;
    };
    if !window.is_secure_context() {
        let target = js_sys::global();
        web_sys::console::warn_1(&"Copy needs https; the clipboard API is off.".into());
        let _ = target;
        return;
    }
    let promise = window.navigator().clipboard().write_text(text);
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(error) = wasm_bindgen_futures::JsFuture::from(promise).await {
            web_sys::console::warn_1(&error);
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub fn copy_text(_text: &str) {}

/// Turn a server-relative link into the address a guest can open.
#[cfg(target_arch = "wasm32")]
pub fn absolute_url(path: &str) -> String {
    web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .map(|origin| format!("{origin}{path}"))
        .unwrap_or_else(|| path.to_string())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn absolute_url(path: &str) -> String {
    path.to_string()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_get(path: &str, done: impl FnOnce(&mut crate::State, String) + Send + 'static) {
    crate::remote::spawn(path, None, done);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_post_json(
    path: &str,
    body: String,
    done: impl FnOnce(&mut crate::State, String) + Send + 'static,
) {
    crate::remote::spawn_method("POST", path, Some(body), done);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_delete(
    path: &str,
    body: Option<String>,
    done: impl FnOnce(&mut crate::State, String) + Send + 'static,
) {
    crate::remote::spawn_method("DELETE", path, body, done);
}

#[cfg(target_arch = "wasm32")]
async fn fetch_text(url: &str, method: &str, body: Option<String>) -> Result<String, String> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;
    let window = web_sys::window().ok_or_else(|| "no window".to_string())?;
    let opts = web_sys::RequestInit::new();
    opts.set_method(method);
    if let Some(b) = body {
        opts.set_body(&wasm_bindgen::JsValue::from_str(&b));
        let headers = web_sys::Headers::new().map_err(|e| format!("{e:?}"))?;
        headers
            .set("Content-Type", "application/json")
            .map_err(|e| format!("{e:?}"))?;
        opts.set_headers(&headers);
    }
    let req = web_sys::Request::new_with_str_and_init(url, &opts).map_err(|e| format!("{e:?}"))?;
    let resp_value = JsFuture::from(window.fetch_with_request(&req))
        .await
        .map_err(|e| format!("{e:?}"))?;
    let resp: web_sys::Response = resp_value
        .dyn_into()
        .map_err(|_| "bad response".to_string())?;
    let text = JsFuture::from(resp.text().map_err(|e| format!("{e:?}"))?)
        .await
        .map_err(|e| format!("{e:?}"))?;
    Ok(text.as_string().unwrap_or_default())
}
