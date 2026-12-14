//! The assistant's settings: where the endpoint is, which model, what may leave the
//! machine, and the API key (encrypted with Windows' DPAPI, never in settings.toml).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    /// Any OpenAI-compatible base URL: `http://127.0.0.1:8080/v1`, `https://openrouter.ai/api/v1`, ...
    pub endpoint: String,
    pub model: String,
    /// Give the model the file tools. Off: a plain chat about the open folder.
    pub tools: bool,
    /// Offer the assistant's rows in the context menus.
    pub menu: bool,
    /// Let the model read Office documents (DOCX, XLSX, PPTX, ODF, RTF, HTML).
    pub read_documents: bool,
    /// Let the model read the text in an image with Windows OCR.
    pub ocr: bool,
    /// Let the model turn changes into a plan. Off: questions only.
    pub allow_writes: bool,
    /// Send the selected image to endpoints that can see (only with `send_remote` for remote ones).
    pub vision: bool,
    /// Allow text and images to go to a non-local endpoint. Off by default.
    pub send_remote: bool,
    pub temperature: f32,
    pub max_tokens: u32,
    pub history: u8,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            endpoint: String::new(),
            model: String::new(),
            tools: true,
            menu: true,
            read_documents: true,
            ocr: true,
            allow_writes: true,
            vision: true,
            send_remote: false,
            temperature: 0.2,
            max_tokens: 2048,
            history: 8,
        }
    }
}

impl AiSettings {
    pub fn configured(&self) -> bool {
        !self.endpoint.trim().is_empty()
    }

    /// Endpoint and model are both set: the assistant can be offered in the menus.
    pub fn ready(&self) -> bool {
        self.configured() && !self.model.trim().is_empty()
    }

    /// The host part of the endpoint, without scheme, path or port.
    pub fn host(&self) -> String {
        let rest = self.endpoint.trim();
        let rest = rest.strip_prefix("https://").or_else(|| rest.strip_prefix("http://")).unwrap_or(rest);
        let host = rest.split('/').next().unwrap_or("");
        let host = host.rsplit('@').next().unwrap_or(host);
        if let Some(stripped) = host.strip_prefix('[') {
            return stripped.split(']').next().unwrap_or("").to_string();
        }
        host.split(':').next().unwrap_or("").to_ascii_lowercase()
    }

    pub fn is_local(&self) -> bool {
        matches!(self.host().as_str(), "127.0.0.1" | "localhost" | "::1" | "0.0.0.0")
    }

    /// Whether text and images may be sent at all: local always, remote only after a yes.
    pub fn may_send(&self) -> bool {
        self.is_local() || self.send_remote
    }

    pub fn key_present(&self) -> bool {
        get_key().is_some_and(|k| !k.trim().is_empty())
    }
}

#[cfg(windows)]
fn key_file() -> Option<std::path::PathBuf> {
    crate::settings::app_dir().map(|d| d.join("ai_keys.dat"))
}

#[cfg(windows)]
fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData};
    use windows::core::PCWSTR;
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: a plain buffer in, a buffer DPAPI allocates out; it is freed below.
    unsafe { CryptProtectData(&input, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) }
        .map_err(|e| format!("DPAPI: {e}"))?;
    let bytes = if out.pbData.is_null() {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec()
    };
    unsafe {
        LocalFree(Some(HLOCAL(out.pbData as *mut core::ffi::c_void)));
    }
    Ok(bytes)
}

#[cfg(windows)]
fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData};
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: as in `protect`.
    unsafe { CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) }
        .map_err(|e| format!("DPAPI: {e}"))?;
    let bytes = if out.pbData.is_null() {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec()
    };
    unsafe {
        LocalFree(Some(HLOCAL(out.pbData as *mut core::ffi::c_void)));
    }
    Ok(bytes)
}

/// Stores the key for this Windows user. An empty key removes it.
pub fn set_key(key: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        let Some(path) = key_file() else { return Err("no settings folder".into()) };
        if key.trim().is_empty() {
            let _ = std::fs::remove_file(path);
            return Ok(());
        }
        let bytes = protect(key.trim().as_bytes())?;
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    }
    #[cfg(not(windows))]
    {
        let _ = key;
        Err("key storage is Windows-only in this build".into())
    }
}

/// The key: the environment wins (tests, scripts), then the DPAPI file.
pub fn get_key() -> Option<String> {
    for var in ["FILEWARDEN_AI_KEY", "RUSTYFILES_AI_KEY"] {
        if let Ok(k) = std::env::var(var) {
            if !k.trim().is_empty() {
                return Some(k);
            }
        }
    }
    #[cfg(windows)]
    {
        let bytes = std::fs::read(key_file()?).ok()?;
        let plain = unprotect(&bytes).ok()?;
        String::from_utf8(plain).ok()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::AiSettings;
    #[cfg(windows)]
    use super::{protect, unprotect};

    #[test]
    fn the_host_is_read_without_scheme_or_port() {
        let s = |e: &str| AiSettings { endpoint: e.into(), ..AiSettings::default() };
        assert_eq!(s("http://127.0.0.1:8080/v1").host(), "127.0.0.1");
        assert_eq!(s("http://localhost:11434/v1").host(), "localhost");
        assert_eq!(s("https://openrouter.ai/api/v1").host(), "openrouter.ai");
        assert_eq!(s("http://[::1]:8080/v1").host(), "::1");
        assert!(s("http://localhost:8080").is_local());
        assert!(!s("https://api.openai.com/v1").is_local());
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_round_trips_a_key() {
        let secret = b"sk-filewarden-test-123";
        let sealed = protect(secret).expect("DPAPI encrypt");
        assert_ne!(sealed, secret);
        assert_eq!(unprotect(&sealed).expect("DPAPI decrypt"), secret);
    }

    #[test]
    fn a_remote_endpoint_needs_the_yes_before_anything_is_sent() {
        let mut s = AiSettings { endpoint: "https://api.example.com/v1".into(), ..AiSettings::default() };
        assert!(!s.may_send());
        s.send_remote = true;
        assert!(s.may_send());
        s.endpoint = "http://127.0.0.1:8080/v1".into();
        s.send_remote = false;
        assert!(s.may_send());
        assert!(!AiSettings::default().configured());
        assert!(!AiSettings::default().ready());
        let mut ready = AiSettings { endpoint: "http://127.0.0.1:8080/v1".into(), ..AiSettings::default() };
        assert!(!ready.ready(), "a model is part of a valid setup");
        ready.model = "qwen3.5-2b".into();
        assert!(ready.ready());
    }

    #[test]
    fn everything_is_on_until_the_user_turns_it_off() {
        let d = AiSettings::default();
        assert!(d.menu && d.read_documents && d.ocr && d.allow_writes);
        let old: AiSettings = toml::from_str("endpoint = 'http://127.0.0.1:8080/v1'\n")
            .expect("an older settings file still loads");
        assert!(old.menu && old.read_documents && old.ocr && old.allow_writes, "a missing switch keeps the feature on");
    }
}
