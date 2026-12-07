//! Runtime plugin host for notification formatting.
//!
//! See `docs/interop.md` §4.4. A plugin is a `.wasm` module loaded from a
//! configured directory at startup. The host never imports anything into
//! the module (an empty [`wasmtime::Linker`] is not even needed, since
//! `Instance::new` is called with no imports): a plugin has no network, no
//! filesystem, and no way to call back into the host.
//!
//! Guest contract (the "simplest string-in/string-out calling convention"):
//! a plugin exports
//! - `memory`: its own linear memory.
//! - `alloc(size: u32) -> u32`: allocate `size` bytes in that memory,
//!   returning a pointer the host can write into.
//! - `format(ptr: u32, len: u32) -> u64`: read `len` UTF-8 bytes of event
//!   JSON starting at `ptr`, and return `(out_ptr << 32) | out_len` for a
//!   formatted UTF-8 string written into memory the plugin itself
//!   allocated (via its own `alloc`).
//!
//! `tests/plugins.rs` builds a small example plugin from WAT and exercises
//! this contract end to end.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use wasmtime::{Engine, Instance, Module, Store, TypedFunc};

/// Domain-shaped contract a plugin fulfills; the host stays the only caller.
pub trait NotificationFormatter {
    fn format(&self, event_json: &str) -> anyhow::Result<String>;
}

/// One plugin the host could list, whether or not it loaded.
#[derive(Debug, Clone, serde::Serialize)]
pub struct PluginInfo {
    pub name: String,
    pub loaded: bool,
    pub error: Option<String>,
}

struct LoadedPlugin {
    engine: Engine,
    module: Module,
}

impl NotificationFormatter for LoadedPlugin {
    fn format(&self, event_json: &str) -> anyhow::Result<String> {
        let mut store = Store::new(&self.engine, ());
        // No imports: nothing for the guest to call back into the host with.
        let instance = Instance::new(&mut store, &self.module, &[])?;
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or_else(|| anyhow::anyhow!("plugin does not export \"memory\""))?;
        let alloc: TypedFunc<u32, u32> = instance.get_typed_func(&mut store, "alloc")?;
        let format: TypedFunc<(u32, u32), u64> = instance.get_typed_func(&mut store, "format")?;

        let input = event_json.as_bytes();
        let in_ptr = alloc.call(&mut store, input.len() as u32)?;
        memory.write(&mut store, in_ptr as usize, input)?;

        let packed = format.call(&mut store, (in_ptr, input.len() as u32))?;
        let out_ptr = (packed >> 32) as u32 as usize;
        let out_len = (packed & 0xffff_ffff) as u32 as usize;

        let mut buf = vec![0u8; out_len];
        memory.read(&store, out_ptr, &mut buf)?;
        Ok(String::from_utf8(buf)?)
    }
}

/// Plugins loaded from a directory at startup. The file stem of each
/// `.wasm` file (without extension) is the plugin's name.
pub struct PluginHost {
    loaded: BTreeMap<String, LoadedPlugin>,
    errors: BTreeMap<String, String>,
}

impl PluginHost {
    /// Scan `dir` for `.wasm` files and compile each. A plugin that fails to
    /// load (malformed module, missing exports) is logged and skipped, not
    /// a startup failure. A missing directory is treated the same as an
    /// empty one.
    pub fn load(dir: impl AsRef<Path>) -> Self {
        let dir: PathBuf = dir.as_ref().to_path_buf();
        let mut loaded = BTreeMap::new();
        let mut errors = BTreeMap::new();

        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) => {
                tracing::debug!(dir = %dir.display(), error = %e, "no plugins directory; skipping plugin load");
                return Self { loaded, errors };
            }
        };

        let engine = Engine::default();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("wasm") {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let name = name.to_string();
            match Module::from_file(&engine, &path) {
                Ok(module) => {
                    loaded.insert(
                        name,
                        LoadedPlugin {
                            engine: engine.clone(),
                            module,
                        },
                    );
                }
                Err(e) => {
                    tracing::warn!(plugin = %name, path = %path.display(), error = %e, "failed to load plugin, skipping");
                    errors.insert(name, e.to_string());
                }
            }
        }
        Self { loaded, errors }
    }

    /// An empty host: no plugins directory configured.
    pub fn empty() -> Self {
        Self {
            loaded: BTreeMap::new(),
            errors: BTreeMap::new(),
        }
    }

    pub fn list(&self) -> Vec<PluginInfo> {
        let mut out: Vec<PluginInfo> = self
            .loaded
            .keys()
            .map(|name| PluginInfo {
                name: name.clone(),
                loaded: true,
                error: None,
            })
            .collect();
        out.extend(self.errors.iter().map(|(name, error)| PluginInfo {
            name: name.clone(),
            loaded: false,
            error: Some(error.clone()),
        }));
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    pub fn is_loaded(&self, name: &str) -> bool {
        self.loaded.contains_key(name)
    }

    /// Run a loaded plugin's formatter. `None` if no plugin by that name
    /// loaded; `Some(Err(_))` if it loaded but the call itself failed.
    pub fn format(&self, name: &str, event_json: &str) -> Option<anyhow::Result<String>> {
        self.loaded.get(name).map(|p| p.format(event_json))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_directory_is_empty_not_an_error() {
        let host = PluginHost::load("/does/not/exist/onerarrt-plugins-test");
        assert!(host.list().is_empty());
    }

    #[test]
    fn malformed_wasm_file_is_logged_and_skipped() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("broken.wasm"), b"not a wasm module").unwrap();
        let host = PluginHost::load(dir.path());
        let listed = host.list();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "broken");
        assert!(!listed[0].loaded);
        assert!(listed[0].error.is_some());
        assert!(!host.is_loaded("broken"));
        assert!(host.format("broken", "{}").is_none());
    }

    #[test]
    fn non_wasm_files_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("notes.txt"), b"hello").unwrap();
        let host = PluginHost::load(dir.path());
        assert!(host.list().is_empty());
    }
}
