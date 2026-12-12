//! 外置登录（Yggdrasil / LittleSkin）。正版 Microsoft 登录不在本期范围内。

use serde_json::Value;

use crate::services::http;

pub const LITTLESKIN_API: &str = "https://littleskin.cn/api/yggdrasil";

pub struct AuthResult {
    pub access_token: String,
    pub uuid: String,
    pub username: String,
}

pub fn authenticate(server: &str, username: &str, password: &str) -> Result<AuthResult, String> {
    let endpoint = format!("{}/authserver/authenticate", server.trim_end_matches('/'));
    let body = serde_json::json!({
        "agent": { "name": "Minecraft", "version": 1 },
        "username": username,
        "password": password,
        "requestUser": true
    });
    let text = serde_json::to_string(&body).map_err(|e| e.to_string())?;
    let resp = http::post_json(&endpoint, &text)?;
    let v: Value = serde_json::from_str(&resp).map_err(|e| format!("响应解析失败: {e}"))?;

    let token = v
        .get("accessToken")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_owned();
    let profile = v.get("selectedProfile");
    let uuid = profile
        .and_then(|p| p.get("id"))
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_owned();
    let name = profile
        .and_then(|p| p.get("name"))
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_owned();

    if token.is_empty() || uuid.is_empty() {
        let msg = v
            .get("errorMessage")
            .and_then(|x| x.as_str())
            .unwrap_or("账号或密码错误");
        return Err(msg.to_owned());
    }

    Ok(AuthResult {
        access_token: token,
        uuid,
        username: name,
    })
}
