//! 正版（Microsoft）登录：OAuth2 授权码 + PKCE（本地回环 redirect）
//! → Xbox Live → XSTS → Minecraft 服务认证 → 拥有权与档案。
//!
//! 只依赖 `ureq`（经 `http` 模块）与标准库 `TcpListener`，浏览器由 `system::open_url` 打开。

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::services::http;

/// Azure 应用注册（公共客户端，无 secret）：SMCL
pub const CLIENT_ID: &str = "3f8b29da-ad0c-4749-824f-5348c144c9bf";
const AUTHORITY: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0";
const SCOPE: &str = "XboxLive.signin offline_access";
/// 门户里登记的公共客户端重定向 URI；回环允许任意端口（RFC 8252）
const REDIRECT_URI: &str = "http://localhost";
const XBL_URL: &str = "https://user.auth.xboxlive.com/user/authenticate";
const XSTS_URL: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
const MC_LOGIN_URL: &str = "https://api.minecraftservices.com/authentication/login_with_xbox";
const MC_ENTITLEMENTS_URL: &str = "https://api.minecraftservices.com/entitlements/mcstore";
const MC_PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";

/// 回调等待上限（浏览器里登录 + MFA 一般够用）
pub const CALLBACK_TIMEOUT: Duration = Duration::from_secs(300);

// ---------------------------------------------------------------- 工具

/// base64url（无填充），PKCE 与 state 用。
pub fn b64url(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(T[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(T[(n & 63) as usize] as char);
        }
    }
    out
}

fn random_bytes(n: usize) -> Vec<u8> {
    let mut buf = vec![0u8; n];
    if getrandom::fill(&mut buf).is_err() {
        // 极端情况下退回时间 + 进程号散列（仍然不可预测到足以防撞）
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e37_79b9_7f4a_7c15)
            ^ (std::process::id() as u64).wrapping_mul(0x9e37_79b9);
        let mut x = seed | 1;
        for b in buf.iter_mut() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *b = (x >> 24) as u8;
        }
    }
    buf
}

/// PKCE：`(code_verifier, code_challenge=S256(verifier))`。
pub fn pkce_pair() -> (String, String) {
    use sha2::{Digest, Sha256};
    let verifier = b64url(&random_bytes(32)); // 43 字符，落在 43~128 的规定区间
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = b64url(&digest);
    (verifier, challenge)
}

pub fn random_state() -> String {
    b64url(&random_bytes(16))
}

/// 构造 Microsoft 授权页 URL。
pub fn authorize_url(port: u16, challenge: &str, state: &str) -> String {
    let redirect = format!("{REDIRECT_URI}:{port}");
    format!(
        "{AUTHORITY}/authorize?{}",
        http::form_encode(&[
            ("client_id", CLIENT_ID),
            ("response_type", "code"),
            ("redirect_uri", &redirect),
            ("response_mode", "query"),
            ("scope", SCOPE),
            ("code_challenge", challenge),
            ("code_challenge_method", "S256"),
            ("state", state),
            ("prompt", "select_account"),
        ])
    )
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if url_decode(k) == key {
            return Some(url_decode(v));
        }
    }
    None
}

/// 解析回调请求行（`GET /?code=..&state=.. HTTP/1.1`），返回 (code, state)。
fn parse_callback(request_line: &str, expect_state: &str) -> Result<String, String> {
    let path = request_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| "回调请求格式异常".to_owned())?;
    let query = path.split_once('?').map(|(_, q)| q).unwrap_or("");
    if let Some(err) = query_param(query, "error") {
        let desc = query_param(query, "error_description").unwrap_or_default();
        if err == "access_denied" {
            return Err("已取消登录（access_denied）".to_owned());
        }
        return Err(format!("授权失败：{err} {desc}").trim().to_owned());
    }
    let state = query_param(query, "state").unwrap_or_default();
    if state != expect_state {
        return Err("state 不匹配，已忽略该回调".to_owned());
    }
    query_param(query, "code").ok_or_else(|| "回调里没有 code".to_owned())
}

fn respond(stream: &mut TcpStream, body: &str) {
    let page = format!(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\">\
         <title>SMCL · 正版登录</title><style>body{{font-family:system-ui,sans-serif;\
         background:#eaf4ff;color:#2d4664;display:flex;align-items:center;\
         justify-content:center;height:100vh;margin:0}}div{{text-align:center}}</style>\
         </head><body><div><h2>{body}</h2><p>可以关闭此页面，返回启动器。</p></div></body></html>"
    );
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        page.len(),
        page
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

/// 等待浏览器回跳，返回授权码。非阻塞轮询，可被 `cancel` 打断。
pub fn wait_for_callback(
    listener: &TcpListener,
    expect_state: &str,
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<String, String> {
    let _ = listener.set_nonblocking(true);
    let started = Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消登录".to_owned());
        }
        if started.elapsed() > timeout {
            return Err(format!(
                "等待浏览器登录超时（{} 秒）",
                timeout.as_secs()
            ));
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]);
                let first_line = text.lines().next().unwrap_or("").to_owned();
                // 浏览器常同时请求 /favicon.ico，忽略没有 query 的请求继续等
                if !first_line.contains("code=") && !first_line.contains("error=") {
                    respond(&mut stream, "等待登录结果…");
                    continue;
                }
                match parse_callback(&first_line, expect_state) {
                    Ok(code) => {
                        respond(&mut stream, "登录成功");
                        return Ok(code);
                    }
                    Err(e) => {
                        respond(&mut stream, "登录未完成");
                        return Err(e);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(60));
            }
            Err(e) => return Err(format!("本地回环监听失败：{e}")),
        }
    }
}

// ---------------------------------------------------------------- OAuth 令牌

#[derive(Clone, Debug)]
pub struct MsToken {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
}

/// 从 Microsoft 错误响应里抽出可读信息（优先 AADSTS 码）。
pub fn describe_ms_error(body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let desc = v
        .get("error_description")
        .and_then(|x| x.as_str())
        .or_else(|| v.get("error").and_then(|x| x.as_str()))
        .unwrap_or("未知错误");
    // 描述形如 "AADSTS65001: 用户或管理员未同意... Trace ID: ..."
    let head = desc.split(" Trace ID").next().unwrap_or(desc).trim();
    let (code_part, rest) = head.split_once(':').unwrap_or(("", head));
    let rest = rest.trim();
    let hint = match code_part.trim() {
        "AADSTS7000218" => "应用被当作机密客户端（需要在 Azure 打开「允许公共客户端流」）",
        "AADSTS50011" => "重定向 URI 与 Azure 注册值不一致（需要 http://localhost）",
        "AADSTS65001" => "尚未授权 XboxLive.signin 权限",
        "AADSTS70000" | "AADSTS70008" => "授权码已过期或已使用，请重新登录",
        "AADSTS50173" => "凭据已失效（可能改过密码），请重新登录",
        "AADSTS9002313" => "请求格式错误",
        "AADSTS7000012" => "授权码无效（不属于该应用或已过期）",
        "invalid_grant" => "刷新令牌已失效，请重新登录",
        _ => "",
    };
    if hint.is_empty() {
        if rest.is_empty() {
            format!("Microsoft 返回 {code_part}")
        } else {
            rest.to_owned()
        }
    } else if rest.is_empty() {
        hint.to_owned()
    } else {
        format!("{hint}（{}）", code_part.trim())
    }
}

fn parse_ms_token(status: u16, body: &str) -> Result<MsToken, String> {
    if !(200..300).contains(&status) {
        return Err(describe_ms_error(body));
    }
    let v: Value = serde_json::from_str(body).map_err(|e| format!("令牌响应解析失败：{e}"))?;
    let access_token = v
        .get("access_token")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_owned();
    if access_token.is_empty() {
        return Err("令牌响应缺少 access_token".to_owned());
    }
    Ok(MsToken {
        access_token,
        refresh_token: v
            .get("refresh_token")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_owned(),
        expires_in: v.get("expires_in").and_then(|x| x.as_i64()).unwrap_or(3600),
    })
}

/// 授权码换令牌（公共客户端 + PKCE，不需要 client_secret）。
pub fn exchange_code(code: &str, verifier: &str, port: u16) -> Result<MsToken, String> {
    let redirect = format!("{REDIRECT_URI}:{port}");
    let form = http::form_encode(&[
        ("client_id", CLIENT_ID),
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", &redirect),
        ("code_verifier", verifier),
        ("scope", SCOPE),
    ]);
    let (status, body) = http::post_form_status(&format!("{AUTHORITY}/token"), &form)?;
    parse_ms_token(status, &body)
}

/// 用 refresh_token 换新的 MS 令牌。
pub fn refresh_token(refresh_token: &str) -> Result<MsToken, String> {
    let form = http::form_encode(&[
        ("client_id", CLIENT_ID),
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("scope", SCOPE),
    ]);
    let (status, body) = http::post_form_status(&format!("{AUTHORITY}/token"), &form)?;
    let mut token = parse_ms_token(status, &body)?;
    if token.refresh_token.is_empty() {
        token.refresh_token = refresh_token.to_owned();
    }
    Ok(token)
}

// ---------------------------------------------------------------- Xbox / Minecraft

/// Xbox Live + XSTS 步骤的产物。
#[derive(Clone, Debug)]
pub struct XboxToken {
    pub xsts: String,
    pub uhs: String,
    pub xuid: String,
}

fn xsts_error_hint(code: i64) -> &'static str {
    match code {
        2148916233 => "该 Microsoft 账户还没有 Xbox 档案，请先到 xbox.com 创建",
        2148916235 => "当前地区不支持 Xbox Live",
        2148916236 | 2148916237 => "需要先完成 Xbox 成人验证",
        2148916238 => "未成年人账户需由家长加入 Microsoft 家庭组后再试",
        _ => "Xbox Live 认证失败",
    }
}

fn xuid_from(claims: &Value) -> String {
    claims
        .pointer("/DisplayClaims/xui/0/xid")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_owned()
}

fn uhs_from(claims: &Value) -> String {
    claims
        .pointer("/DisplayClaims/xui/0/uhs")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_owned()
}

/// 走完 XBL → XSTS，返回 XSTS 令牌与 uhs/xuid。
pub fn xbox_authenticate(ms_access: &str) -> Result<XboxToken, String> {
    // 1) Xbox Live
    let body = serde_json::json!({
        "Properties": {
            "AuthMethod": "RPS",
            "SiteName": "user.auth.xboxlive.com",
            "RpsTicket": format!("d={ms_access}")
        },
        "RelyingParty": "http://auth.xboxlive.com",
        "TokenType": "JWT"
    })
    .to_string();
    let (status, text) = http::post_json_status(XBL_URL, &body, None)?;
    if !(200..300).contains(&status) {
        return Err(format!("Xbox Live 认证失败（HTTP {status}）"));
    }
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("XBL 响应解析失败：{e}"))?;
    let xbl_token = v
        .get("Token")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_owned();
    let uhs = uhs_from(&v);
    let xuid = xuid_from(&v);
    if xbl_token.is_empty() || uhs.is_empty() {
        return Err("Xbox Live 返回缺少 Token/uhs".to_owned());
    }

    // 2) XSTS
    let body = serde_json::json!({
        "Properties": {
            "SandboxId": "RETAIL",
            "UserTokens": [xbl_token]
        },
        "RelyingParty": "rp://api.minecraftservices.com/",
        "TokenType": "JWT"
    })
    .to_string();
    let (status, text) = http::post_json_status(XSTS_URL, &body, None)?;
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        // 典型响应：{"XErr":2148916233,"Message":"","Redirect":"https://start.ui.xboxlive.com/CreateUser"}
        let xerr = v.get("XErr").and_then(|x| x.as_i64()).unwrap_or(0);
        let hint = xsts_error_hint(xerr);
        return Err(if xerr != 0 {
            format!("{hint}（XErr {xerr}）")
        } else {
            format!("Xbox Live 认证失败（HTTP {status}）")
        });
    }
    let xsts = v
        .get("Token")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_owned();
    if xsts.is_empty() {
        return Err("XSTS 响应缺少 Token".to_owned());
    }
    let xsts_uhs = uhs_from(&v);
    Ok(XboxToken {
        xsts,
        uhs: if xsts_uhs.is_empty() { uhs } else { xsts_uhs },
        xuid,
    })
}

/// 把 login_with_xbox 的失败响应翻成可读提示。
/// 403 且带 "Invalid app registration" 说明该 Azure 应用不在 Mojang 的第三方应用白名单里
/// （新应用必须在 https://aka.ms/mce-reviewappid 提交申请）。
pub fn describe_mc_login_error(status: u16, body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let detail = v
        .get("errorMessage")
        .and_then(|x| x.as_str())
        .or_else(|| v.get("error").and_then(|x| x.as_str()))
        .unwrap_or("")
        .trim()
        .to_owned();
    if status == 403 && detail.to_lowercase().contains("app registration") {
        return "Mojang 拒绝了这个应用：该 Azure 客户端 ID 不在 Minecraft 第三方应用白名单里\
                （新应用需在 https://aka.ms/mce-reviewappid 提交申请，Mojang 人工审核）"
            .to_owned();
    }
    if status == 401 {
        return format!("Minecraft 服务登录失败（HTTP 401：Xbox 令牌无效或已过期）");
    }
    if detail.is_empty() {
        format!("Minecraft 服务登录失败（HTTP {status}）")
    } else {
        format!("Minecraft 服务登录失败（HTTP {status}）：{detail}")
    }
}

/// Minecraft 服务登录，返回 (access_token, 过期时间戳)。
pub fn minecraft_login(xbox: &XboxToken) -> Result<(String, i64), String> {
    let body = serde_json::json!({
        "identityToken": format!("XBL3.0 x={};{}", xbox.uhs, xbox.xsts)
    })
    .to_string();
    let (status, text) = http::post_json_status(MC_LOGIN_URL, &body, None)?;
    if !(200..300).contains(&status) {
        return Err(describe_mc_login_error(status, &text));
    }
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("MC 响应解析失败：{e}"))?;
    let token = v
        .get("access_token")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_owned();
    if token.is_empty() {
        return Err("Minecraft 服务没有返回 access_token".to_owned());
    }
    let expires_in = v.get("expires_in").and_then(|x| x.as_i64()).unwrap_or(86_400);
    Ok((token, now_ts() + expires_in))
}

pub fn now_ts() -> i64 {
    chrono::Utc::now().timestamp()
}

/// 判断该 MC 令牌是否拥有游戏（`entitlements/mcstore`）。
pub fn owns_game(mc_token: &str) -> Result<bool, String> {
    let (status, text) = http::get_status(MC_ENTITLEMENTS_URL, Some(mc_token))?;
    if !(200..300).contains(&status) {
        return Err(format!("查询游戏拥有权失败（HTTP {status}）"));
    }
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let has = v
        .get("items")
        .and_then(|x| x.as_array())
        .map(|items| {
            items.iter().any(|it| {
                let name = it.get("name").and_then(|x| x.as_str()).unwrap_or("");
                name == "game_minecraft" || name == "product_minecraft"
            })
        })
        .unwrap_or(false);
    Ok(has)
}

/// Minecraft 档案（正确版 UUID、游戏名、当前皮肤）。
#[derive(Clone, Debug)]
pub struct McProfile {
    pub uuid: String,
    pub name: String,
    pub skin_url: Option<String>,
}

/// 解析 `/minecraft/profile` 响应，挑 `state == ACTIVE` 的皮肤。
pub fn parse_profile(text: &str) -> Result<McProfile, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("档案解析失败：{e}"))?;
    let uuid = v.get("id").and_then(|x| x.as_str()).unwrap_or("").to_owned();
    let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("").to_owned();
    if uuid.is_empty() || name.is_empty() {
        return Err("档案缺少 id/name".to_owned());
    }
    let skins = v.get("skins").and_then(|x| x.as_array());
    let mut skin_url = None;
    if let Some(list) = skins {
        let active = list
            .iter()
            .find(|s| s.get("state").and_then(|x| x.as_str()) == Some("ACTIVE"))
            .or_else(|| list.first());
        skin_url = active
            .and_then(|s| s.get("url").and_then(|x| x.as_str()))
            .filter(|u| !u.is_empty())
            .map(|u| u.to_owned());
    }
    Ok(McProfile {
        uuid,
        name,
        skin_url,
    })
}

/// 读取档案；404 表示该账户还没有 Minecraft 档案名，返回 `Ok(None)`。
pub fn profile(mc_token: &str) -> Result<Option<McProfile>, String> {
    let (status, text) = http::get_status(MC_PROFILE_URL, Some(mc_token))?;
    if status == 404 {
        return Ok(None);
    }
    if !(200..300).contains(&status) {
        return Err(format!("读取 Minecraft 档案失败（HTTP {status}）"));
    }
    Ok(Some(parse_profile(&text)?))
}

/// 一站式：用 MS 访问令牌完成 Xbox → Minecraft 登录，并校验拥有权 + 读档案。
pub struct LoginOutcome {
    pub mc_access_token: String,
    pub expires_at: i64,
    pub profile: McProfile,
}

pub fn complete_login(ms_access: &str) -> Result<LoginOutcome, String> {
    let xbox = xbox_authenticate(ms_access)?;
    let (mc_token, expires_at) = minecraft_login(&xbox)?;
    if !owns_game(&mc_token)? {
        return Err("该 Microsoft 账户没有购买 Minecraft Java 版".to_owned());
    }
    let Some(profile) = profile(&mc_token)? else {
        return Err("该账户还没有 Minecraft 档案名，请先到 minecraft.net 设置游戏名后再登录".to_owned());
    };
    Ok(LoginOutcome {
        mc_access_token: mc_token,
        expires_at,
        profile,
    })
}

/// 用 refresh_token 重新走完 Xbox → Minecraft，只换令牌（不查档案）。
pub fn refresh_minecraft(refresh: &str) -> Result<(String, i64, String), String> {
    let ms = refresh_token(refresh)?;
    let xbox = xbox_authenticate(&ms.access_token)?;
    let (mc_token, expires_at) = minecraft_login(&xbox)?;
    Ok((mc_token, expires_at, ms.refresh_token))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_rfc7636_vector() {
        use sha2::{Digest, Sha256};
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = b64url(&Sha256::digest(verifier.as_bytes()));
        assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn pkce_pair_shapes() {
        let (v, c) = pkce_pair();
        assert!((43..=128).contains(&v.len()));
        assert!(!v.contains('=') && !v.contains('+') && !v.contains('/'));
        assert_eq!(c.len(), 43);
    }

    #[test]
    fn authorize_url_contains_required_params() {
        let url = authorize_url(53211, "CHAL", "STATE");
        assert!(url.starts_with("https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize?"));
        assert!(url.contains("client_id=3f8b29da-ad0c-4749-824f-5348c144c9bf"));
        assert!(url.contains("redirect_uri=http%3A%2F%2Flocalhost%3A53211"));
        assert!(url.contains("code_challenge=CHAL"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("scope=XboxLive.signin+offline_access"));
    }

    #[test]
    fn parse_callback_ok() {
        let line = "GET /?code=M.R3_BAY.abc123&state=STATE HTTP/1.1";
        assert_eq!(parse_callback(line, "STATE").unwrap(), "M.R3_BAY.abc123");
    }

    #[test]
    fn parse_callback_state_mismatch() {
        let line = "GET /?code=abc&state=OTHER HTTP/1.1";
        assert!(parse_callback(line, "STATE").is_err());
    }

    #[test]
    fn parse_callback_denied() {
        let line = "GET /?error=access_denied&error_description=The+user+has+denied+consent HTTP/1.1";
        let err = parse_callback(line, "STATE").unwrap_err();
        assert!(err.contains("取消"), "{err}");
    }

    #[test]
    fn describe_errors() {
        let body = r#"{"error":"invalid_grant","error_description":"AADSTS70000: The provided value for the input parameter 'code' is not valid. Trace ID: abc"}"#;
        assert!(describe_ms_error(body).contains("授权码已过期"));
        let body = r#"{"error":"invalid_client","error_description":"AADSTS7000218: The request body must contain client_secret"}"#;
        assert!(describe_ms_error(body).contains("允许公共客户端流"));
    }

    #[test]
    fn mc_login_errors() {
        let body = r#"{"path":"/authentication/login_with_xbox","errorMessage":"Invalid app registration, see https://aka.ms/AppRegInfo for more information"}"#;
        let msg = describe_mc_login_error(403, body);
        assert!(msg.contains("白名单") && msg.contains("mce-reviewappid"), "{msg}");
        let msg = describe_mc_login_error(401, r#"{"error":"UNAUTHORIZED"}"#);
        assert!(msg.contains("401"), "{msg}");
        let msg = describe_mc_login_error(500, r#"{"errorMessage":"boom"}"#);
        assert!(msg.contains("500") && msg.contains("boom"), "{msg}");
    }

    #[test]
    fn xsts_hints() {
        assert!(xsts_error_hint(2148916233).contains("Xbox 档案"));
        assert!(xsts_error_hint(2148916238).contains("未成年人"));
    }

    #[test]
    fn profile_picks_active_skin() {
        let text = r#"{"id":"0feb8215425f4a7ca03475179c14de1f","name":"xlhmamc",
            "skins":[{"id":"a","state":"INACTIVE","url":"https://x/old.png"},
                     {"id":"b","state":"ACTIVE","url":"https://x/new.png"}]}"#;
        let p = parse_profile(text).unwrap();
        assert_eq!(p.uuid, "0feb8215425f4a7ca03475179c14de1f");
        assert_eq!(p.name, "xlhmamc");
        assert_eq!(p.skin_url.as_deref(), Some("https://x/new.png"));
    }

    #[test]
    fn profile_without_skin() {
        let text = r#"{"id":"abc","name":"steve"}"#;
        let p = parse_profile(text).unwrap();
        assert!(p.skin_url.is_none());
    }

    #[test]
    fn loopback_serves_callback() {
        use std::io::Write as _;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        let handle = std::thread::spawn(move || {
            wait_for_callback(&listener, "STATE", &c2, Duration::from_secs(5))
        });
        // 先来一个 favicon 请求（应被忽略），再来真正的回调
        let mut s = TcpStream::connect(addr).unwrap();
        s.write_all(b"GET /favicon.ico HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        drop(s);
        let mut s = TcpStream::connect(addr).unwrap();
        s.write_all(b"GET /?code=THECODE&state=STATE HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        drop(s);
        let code = handle.join().unwrap().unwrap();
        assert_eq!(code, "THECODE");
    }
}
