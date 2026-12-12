pub struct Config {
    pub api_key: String,
    pub endpoint: String,
}

fn read_key() -> Option<String> {
    let key = std::env::var("GEMINI_API_KEY")
        .ok()
        .filter(|value| !value.trim().is_empty());
    if let Some(key) = key {
        return Some(key.trim().to_string());
    }
    let path = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            let mut p = std::path::PathBuf::from(
                std::env::var_os("HOME").unwrap_or_else(|| "/root".into()),
            );
            p.push(".config");
            p
        })
        .join("static-dictation/gemini_api_key");
    let key = std::fs::read_to_string(path).ok()?;
    let key = key.trim();
    if key.is_empty() {
        None
    } else {
        Some(key.to_string())
    }
}

fn compose_endpoint(base: &str) -> String {
    let mut base = base.trim_end_matches('/');
    if base.is_empty() {
        base = "https://generativelanguage.googleapis.com";
    }
    format!("{base}/v1beta/interactions")
}

pub fn load() -> Config {
    let api_key = read_key().unwrap_or_else(|| {
        eprintln!("GEMINI_API_KEY not set and no key file at ~/.config/static-dictation/gemini_api_key — get one at aistudio.google.com/api-keys");
        std::process::exit(1);
    });
    let base = std::env::var("GEMINI_BASE_URL")
        .unwrap_or_else(|_| "https://generativelanguage.googleapis.com".into());
    Config {
        api_key,
        endpoint: compose_endpoint(&base),
    }
}

#[cfg(test)]
mod tests {
    use super::compose_endpoint;

    #[test]
    fn default_no_trailing_slash() {
        assert_eq!(
            compose_endpoint("https://generativelanguage.googleapis.com"),
            "https://generativelanguage.googleapis.com/v1beta/interactions"
        );
    }

    #[test]
    fn strips_trailing_slash() {
        assert_eq!(
            compose_endpoint("https://generativelanguage.googleapis.com/"),
            "https://generativelanguage.googleapis.com/v1beta/interactions"
        );
        assert_eq!(
            compose_endpoint("https://example.com///"),
            "https://example.com/v1beta/interactions"
        );
    }

    #[test]
    fn empty_means_default() {
        assert_eq!(
            compose_endpoint(""),
            "https://generativelanguage.googleapis.com/v1beta/interactions"
        );
    }
}
