//! Realtime data fetchers — the I/O half of `services/realtime_service.py`.
//! HTTP/subprocess results feed the pure sentence builders in
//! `launchtype_core::realtime`; every fetcher returns a ready-to-speak
//! sentence or a `RealtimeError` with the localized reason.

use std::time::Duration;

// Only the WMI sensor path base64-encodes a PowerShell command.
#[cfg(windows)]
use base64::Engine;
use chrono::Local;
use launchtype_core::ai_auth::jwt_is_expired;
use launchtype_core::realtime::history::{HistoryStore, HISTORY_FILE};
use launchtype_core::realtime::market::{
    bitcoin_sentence, brent_sentence, coingecko_price_url, ethereum_sentence, eur_usd_sentence,
    gold_sentence, ibex_sentence, yahoo_chart_url, BRENT_SYMBOL, COINGECKO_BITCOIN_ID,
    COINGECKO_ETHEREUM_ID, FRANKFURTER_URL, GOLD_SYMBOL, IBEX_SYMBOL,
};
use launchtype_core::realtime::rss::{rss_headline_sentence, BBC, CATALUNYA, ELPAIS, VILAWEB};
use launchtype_core::realtime::temperatures::{
    collect_hwmonitor_sensors, parse_nvidia_smi, temperatures_sentence, HwSensor,
    HWMONITOR_TIMEOUT_SECONDS, HWMONITOR_URL, NVIDIA_SMI_ARGS,
};
#[cfg(windows)]
use launchtype_core::realtime::temperatures::{parse_windows_sensors, SENSORS_POWERSHELL};
use launchtype_core::realtime::usage::{
    claude_api_cost_url, claude_api_probe_body, claude_api_sentence, claude_usage_sentence,
    elevenlabs_credits_sentence, elevenlabs_unauthorized, openai_usage_sentence, parse_cost_report,
    parse_rate_limit_headers, CLAUDE_API_MESSAGES_URL, CLAUDE_API_VERSION, CLAUDE_OAUTH_BETA,
    CLAUDE_USAGE_URL, CODEX_USAGE_URL, ELEVENLABS_SUBSCRIPTION_URL,
};
use launchtype_core::realtime::weather::{
    open_meteo_url, parse_location, weather_sentence, IPINFO_URL,
};
use launchtype_core::realtime::{RealtimeError, TIMEOUT_SECONDS, USER_AGENT};

use crate::ai::{
    claude_token_from_disk, load_codex_auth_for_usage, refresh_claude_session,
    refresh_codex_tokens_for_usage,
};

fn now_epoch() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn http_get(url: &str, headers: &[(&str, &str)]) -> Result<String, RealtimeError> {
    http_get_with_timeout(url, headers, Duration::from_secs(TIMEOUT_SECONDS))
}

fn http_get_with_timeout(
    url: &str,
    headers: &[(&str, &str)],
    timeout: Duration,
) -> Result<String, RealtimeError> {
    let agent = ureq::AgentBuilder::new().timeout(timeout).build();
    let mut request = agent.get(url).set("User-Agent", USER_AGENT);
    for (name, value) in headers {
        request = request.set(name, value);
    }
    match request.call() {
        Ok(response) => response
            .into_string()
            .map_err(|e| RealtimeError::Unexpected(e.to_string())),
        Err(ureq::Error::Status(code, _)) => Err(RealtimeError::HttpStatus(code)),
        Err(ureq::Error::Transport(t)) => Err(RealtimeError::Network(t.to_string())),
    }
}

/// Fetch the realtime value for `key` and return a speakable sentence.
/// `api_key` is the item's own, for the ones that need one (see
/// `Settings::realtime_api_key_mut`); the others ignore it.
pub fn fetch_value(key: &str, api_key: &str) -> Result<String, RealtimeError> {
    let history = HistoryStore::new(HISTORY_FILE);
    match key {
        "bitcoin" => {
            let body = http_get(&coingecko_price_url(COINGECKO_BITCOIN_ID), &[])?;
            bitcoin_sentence(&body, &history, now_epoch())
        }
        "ethereum" => {
            let body = http_get(&coingecko_price_url(COINGECKO_ETHEREUM_ID), &[])?;
            ethereum_sentence(&body, &history, now_epoch())
        }
        "eur_usd" => {
            let body = http_get(FRANKFURTER_URL, &[])?;
            eur_usd_sentence(&body, &history, now_epoch())
        }
        "brent" => {
            let body = http_get(&yahoo_chart_url(BRENT_SYMBOL), &[])?;
            brent_sentence(&body, &history, now_epoch())
        }
        "gold" => {
            let body = http_get(&yahoo_chart_url(GOLD_SYMBOL), &[])?;
            gold_sentence(&body, &history, now_epoch())
        }
        "ibex" => {
            let body = http_get(&yahoo_chart_url(IBEX_SYMBOL), &[])?;
            ibex_sentence(&body, &history, now_epoch())
        }
        "weather" => {
            let location_body = http_get(IPINFO_URL, &[]).ok();
            let (city, latitude, longitude) = parse_location(location_body.as_deref());
            let body = http_get(&open_meteo_url(latitude, longitude), &[])?;
            weather_sentence(&body, &city)
        }
        "elpais" => rss_headline_sentence(&http_get(ELPAIS.url, &[])?, ELPAIS.name),
        "catalunya" => rss_headline_sentence(&http_get(CATALUNYA.url, &[])?, CATALUNYA.name),
        "vilaweb" => rss_headline_sentence(&http_get(VILAWEB.url, &[])?, VILAWEB.name),
        "bbc" => rss_headline_sentence(&http_get(BBC.url, &[])?, BBC.name),
        "claude" => fetch_claude_usage(),
        "claude_api" => fetch_claude_api_usage(api_key),
        "openai" => fetch_openai_usage(),
        "elevenlabs" => fetch_elevenlabs_credits(api_key),
        "temperatures" => fetch_temperatures(),
        _ => Err(RealtimeError::UnknownItem),
    }
}

fn fetch_claude_usage() -> Result<String, RealtimeError> {
    let query = || {
        let token = claude_token_from_disk().ok_or(RealtimeError::ClaudeCredentialsMissing)?;
        http_get(
            CLAUDE_USAGE_URL,
            &[
                ("Authorization", &format!("Bearer {token}")),
                ("anthropic-beta", CLAUDE_OAUTH_BETA),
            ],
        )
    };

    let body = match query() {
        Ok(body) => body,
        // The token has most likely just gone stale: have Claude Code renew
        // it, then ask again with whatever it wrote back.
        Err(e) if e.code() == Some(401) => {
            if !refresh_claude_session() {
                return Err(RealtimeError::ClaudeSessionExpired);
            }
            query().map_err(|e| {
                if e.code() == Some(401) {
                    RealtimeError::ClaudeSessionExpired
                } else {
                    e
                }
            })?
        }
        Err(e) => return Err(e),
    };
    claude_usage_sentence(&body, &Local::now())
}

/// What a Claude API key can tell about itself. Two kinds of key exist and
/// each answers one question only: an admin key reads the organization's cost
/// report but may not send messages, a regular key sends messages (whose
/// response headers carry its rate limits) but is turned away by the Admin
/// API. So both are asked, a 401 from either is just "not that kind of key",
/// and only a key that neither accepts is reported as rejected.
fn fetch_claude_api_usage(api_key: &str) -> Result<String, RealtimeError> {
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Err(RealtimeError::ClaudeApiKeyMissing);
    }
    let now = Local::now();
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(TIMEOUT_SECONDS)).build();
    let with_auth = |request: ureq::Request| {
        request
            .set("User-Agent", USER_AGENT)
            .set("x-api-key", api_key)
            .set("anthropic-version", CLAUDE_API_VERSION)
    };

    let cost = match with_auth(agent.get(&claude_api_cost_url(&now))).call() {
        Ok(response) => {
            let body = response.into_string().map_err(|e| RealtimeError::Unexpected(e.to_string()))?;
            Some(parse_cost_report(&body, &now)?)
        }
        Err(ureq::Error::Status(401, _)) => None,
        Err(ureq::Error::Status(code, _)) => return Err(RealtimeError::HttpStatus(code)),
        Err(ureq::Error::Transport(t)) => return Err(RealtimeError::Network(t.to_string())),
    };

    let probe = with_auth(agent.post(CLAUDE_API_MESSAGES_URL))
        .set("content-type", "application/json")
        .send_string(&claude_api_probe_body());
    let limits = match probe {
        Ok(response) => {
            let names = response.headers_names();
            Some(parse_rate_limit_headers(
                names
                    .iter()
                    .filter_map(|name| response.header(name).map(|value| (name.as_str(), value))),
            ))
        }
        Err(ureq::Error::Status(401, _)) => None,
        Err(ureq::Error::Status(code, _)) => return Err(RealtimeError::HttpStatus(code)),
        Err(ureq::Error::Transport(t)) => return Err(RealtimeError::Network(t.to_string())),
    };

    if cost.is_none() && limits.is_none() {
        return Err(RealtimeError::ClaudeApiKeyInvalid);
    }
    claude_api_sentence(limits.as_ref(), cost.as_ref(), &now)
}

fn fetch_elevenlabs_credits(api_key: &str) -> Result<String, RealtimeError> {
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Err(RealtimeError::ElevenLabsApiKeyMissing);
    }
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(TIMEOUT_SECONDS)).build();
    let request =
        agent.get(ELEVENLABS_SUBSCRIPTION_URL).set("User-Agent", USER_AGENT).set("xi-api-key", api_key);
    match request.call() {
        Ok(response) => {
            let body = response.into_string().map_err(|e| RealtimeError::Unexpected(e.to_string()))?;
            elevenlabs_credits_sentence(&body, &Local::now())
        }
        Err(ureq::Error::Status(401, response)) => {
            Err(elevenlabs_unauthorized(&response.into_string().unwrap_or_default()))
        }
        Err(ureq::Error::Status(code, _)) => Err(RealtimeError::HttpStatus(code)),
        Err(ureq::Error::Transport(t)) => Err(RealtimeError::Network(t.to_string())),
    }
}

fn fetch_openai_usage() -> Result<String, RealtimeError> {
    let (path, mut auth) =
        load_codex_auth_for_usage().map_err(|_| RealtimeError::CodexCredentialsMissing)?;
    if jwt_is_expired(&auth.tokens.access_token, now_epoch(), 60.0) {
        refresh_codex_tokens_for_usage(&path, &mut auth)
            .map_err(|_| RealtimeError::CodexSessionExpired)?;
    }

    let query = |auth: &launchtype_core::ai_auth::CodexAuth| {
        let bearer = format!("Bearer {}", auth.tokens.access_token);
        let mut headers: Vec<(&str, &str)> = vec![("Authorization", &bearer)];
        let account_id = auth.tokens.extra.get("account_id").and_then(|v| v.as_str());
        if let Some(account_id) = account_id {
            headers.push(("chatgpt-account-id", account_id));
        }
        http_get(CODEX_USAGE_URL, &headers)
    };

    let body = match query(&auth) {
        Ok(body) => body,
        // The token was rejected despite not looking expired; refresh once.
        Err(e) if e.code() == Some(401) => {
            refresh_codex_tokens_for_usage(&path, &mut auth)
                .map_err(|_| RealtimeError::CodexSessionExpired)?;
            query(&auth)?
        }
        Err(e) => return Err(e),
    };
    openai_usage_sentence(&body, &Local::now())
}

fn fetch_temperatures() -> Result<String, RealtimeError> {
    // Off PATH, never by bare name: see [`crate::program`] for why the folder
    // the app runs from must not get to answer for a tool name.
    let nvidia = crate::program::on_path("nvidia-smi")
        .and_then(|program| run_command(&program.to_string_lossy(), &NVIDIA_SMI_ARGS))
        .as_deref()
        .and_then(parse_nvidia_smi);
    let blob = read_windows_sensors();
    let sensors = read_hwmonitor_sensors();
    temperatures_sentence(nvidia.as_ref(), &blob, &sensors)
}

#[cfg(windows)]
fn read_windows_sensors() -> serde_json::Map<String, serde_json::Value> {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(utf16_le_bytes(SENSORS_POWERSHELL));
    // The real Windows PowerShell, by its fixed location. A bare "powershell"
    // would be resolved starting from the app's own folder.
    let powershell =
        crate::program::in_windows_dir(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    match run_command(
        &powershell.to_string_lossy(),
        &[
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            &encoded,
        ],
    ) {
        Some(output) => parse_windows_sensors(&output),
        None => Default::default(),
    }
}

#[cfg(not(windows))]
fn read_windows_sensors() -> serde_json::Map<String, serde_json::Value> {
    // WMI does not exist off Windows; the sentence builder degrades to
    // "no sensor data" when everything is empty.
    Default::default()
}

#[cfg(windows)]
fn utf16_le_bytes(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(|unit| unit.to_le_bytes()).collect()
}

fn read_hwmonitor_sensors() -> Vec<HwSensor> {
    let Ok(body) = http_get_with_timeout(
        HWMONITOR_URL,
        &[],
        Duration::from_secs(HWMONITOR_TIMEOUT_SECONDS),
    ) else {
        return Vec::new();
    };
    match serde_json::from_str::<serde_json::Value>(&body) {
        Ok(payload) => collect_hwmonitor_sensors(&payload),
        Err(_) => Vec::new(),
    }
}

/// Run a command hidden and capture stdout; `None` on spawn failure or
/// non-UTF8-decodable output (lossy decoding is applied first).
fn run_command(program: &str, args: &[&str]) -> Option<String> {
    let mut command = std::process::Command::new(program);
    command.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = command.output().ok()?;
    if !output.status.success() && output.stdout.is_empty() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Live: reads the real Claude Code login and asks for the usage limits,
    /// renewing the session through the CLI if the token has gone stale.
    #[test]
    #[ignore]
    fn claude_usage_over_the_subscription() {
        let sentence = fetch_value("claude", "").expect("claude usage");
        println!("{sentence}");
        assert!(!sentence.is_empty());
    }

    /// Live: asks the API about the key in `CLAUDE_API_KEY_UNDER_TEST`.
    #[test]
    #[ignore]
    fn claude_api_key_reports_spend_or_limits() {
        let key = std::env::var("CLAUDE_API_KEY_UNDER_TEST").expect("CLAUDE_API_KEY_UNDER_TEST");
        let sentence = fetch_value("claude_api", &key).expect("claude api usage");
        println!("{sentence}");
        assert!(sentence.starts_with("Claude API: "));
    }

    #[test]
    fn claude_api_without_a_key_asks_for_one() {
        assert_eq!(fetch_value("claude_api", "  "), Err(RealtimeError::ClaudeApiKeyMissing));
    }

    #[test]
    fn elevenlabs_without_a_key_asks_for_one() {
        assert_eq!(fetch_value("elevenlabs", "  "), Err(RealtimeError::ElevenLabsApiKeyMissing));
    }

    /// Live: asks about the key in `ELEVENLABS_API_KEY_UNDER_TEST`.
    #[test]
    #[ignore]
    fn elevenlabs_key_reports_credits() {
        let key =
            std::env::var("ELEVENLABS_API_KEY_UNDER_TEST").expect("ELEVENLABS_API_KEY_UNDER_TEST");
        let sentence = fetch_value("elevenlabs", &key).expect("elevenlabs credits");
        println!("{sentence}");
        assert!(sentence.starts_with("ElevenLabs: "));
    }

    /// Live: a key ElevenLabs does not know is told apart from other failures.
    #[test]
    #[ignore]
    fn elevenlabs_rejects_a_wrong_key() {
        assert_eq!(
            fetch_value("elevenlabs", "not-a-key"),
            Err(RealtimeError::ElevenLabsApiKeyInvalid)
        );
    }

    /// Live: the CLI renews the session and the token on disk is still usable.
    #[test]
    #[ignore]
    fn claude_code_renews_its_session() {
        assert!(refresh_claude_session(), "claude -p did not exit cleanly");
        assert!(claude_token_from_disk().is_some());
    }
}
