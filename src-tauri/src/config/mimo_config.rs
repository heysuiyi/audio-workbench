use std::time::Duration;
use reqwest::Client;
use crate::client::mimo::mimo_client::MimoClient;
use crate::error::{AppError, AppResult, ErrorCode};

pub(crate) fn initialize() -> AppResult<MimoClient> {
    let client = Client::builder()
        .read_timeout(Duration::from_secs(120))
        .connect_timeout(Duration::from_secs(15))
        .retry(reqwest::retry::never())
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| AppError::with_source(ErrorCode::Configuration, "无法初始化 MiMo 网络客户端", error))?;
    Ok(MimoClient::new(client, read_api_key))
}

fn read_api_key() -> Option<String> {
    if let Ok(key) = std::env::var("MIMO_API_KEY") {
        if !key.trim().is_empty() {
            return Some(key);
        }
    }
    read_user_api_key()
}

#[cfg(windows)]
fn read_user_api_key() -> Option<String> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};

    let environment = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Environment")
        .ok()?;
    let key: String = environment.get_value("MIMO_API_KEY").ok()?;
    if key.trim().is_empty() {
        None
    } else {
        Some(key)
    }
}

#[cfg(not(windows))]
fn read_user_api_key() -> Option<String> {
    None
}
