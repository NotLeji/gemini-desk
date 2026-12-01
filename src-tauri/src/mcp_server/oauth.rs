use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

use axum::extract::{Form, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::config::AppConfig;
use crate::db::{unix_now_secs, OAuthClientRecord, OAuthCodeRecord, StateDb};
use crate::error::AppError;

const ACCESS_TOKEN_TTL_SECS: i64 = 3600;
const AUTH_CODE_TTL_SECS: i64 = 600;
const REFRESH_GRACE_SECS: i64 = 300;

#[derive(Debug, Clone)]
pub struct TokenPair {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
}

#[derive(Debug, Clone)]
struct GraceEntry {
    client_id: String,
    expires_at: i64,
    pair: TokenPair,
}

#[derive(Clone)]
pub struct OAuthService {
    db: StateDb,
    owner_password: String,
    config: Arc<RwLock<AppConfig>>,
    grace_cache: Arc<Mutex<HashMap<String, GraceEntry>>>,
}

#[derive(Debug, Deserialize)]
pub struct DcrRequest {
    pub client_name: Option<String>,
    pub redirect_uris: Vec<String>,
    pub token_endpoint_auth_method: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DcrResponse {
    pub client_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    pub client_name: String,
    pub redirect_uris: Vec<String>,
    pub token_endpoint_auth_method: String,
}

#[derive(Debug, Deserialize)]
pub struct AuthorizeQuery {
    pub response_type: Option<String>,
    pub client_id: Option<String>,
    pub redirect_uri: Option<String>,
    pub state: Option<String>,
    pub code_challenge: Option<String>,
    pub code_challenge_method: Option<String>,
    pub scope: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AuthorizeForm {
    pub owner_password: String,
    pub client_id: String,
    pub redirect_uri: String,
    pub state: Option<String>,
    pub code_challenge: String,
    pub code_challenge_method: String,
    pub scope: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct TokenForm {
    pub grant_type: String,
    pub code: Option<String>,
    pub redirect_uri: Option<String>,
    pub code_verifier: Option<String>,
    pub client_id: String,
    pub client_secret: Option<String>,
    pub refresh_token: Option<String>,
}

impl OAuthService {
    pub fn new(db: StateDb, owner_password: String, config: Arc<RwLock<AppConfig>>) -> Self {
        Self {
            db,
            owner_password,
            config,
            grace_cache: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn router(oauth: Arc<Self>) -> Router {
        Router::new()
            .route(
                "/.well-known/oauth-protected-resource",
                get(protected_resource_metadata),
            )
            .route(
                "/.well-known/oauth-protected-resource/mcp",
                get(protected_resource_metadata),
            )
            .route(
                "/.well-known/oauth-authorization-server",
                get(authorization_server_metadata),
            )
            .route("/oauth/register", post(register_client_handler))
            .route(
                "/oauth/authorize",
                get(authorize_get_handler).post(authorize_post_handler),
            )
            .route("/oauth/token", post(token_handler))
            .with_state(oauth)
    }

    pub fn public_base_url(&self, headers: &HeaderMap) -> String {
        if let Ok(cfg) = self.config.read() {
            if let Some(url) = cfg.public_url.as_deref().map(str::trim) {
                if !url.is_empty() {
                    return url.trim_end_matches('/').to_string();
                }
            }
        }
        let proto = headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .filter(|s| !s.is_empty())
            .unwrap_or("http");
        let port = self.config.read().map(|c| c.port).unwrap_or(7676);
        let fallback_host = format!("127.0.0.1:{port}");
        let host = headers
            .get("x-forwarded-host")
            .or_else(|| headers.get(header::HOST))
            .and_then(|v| v.to_str().ok())
            .filter(|s| !s.is_empty())
            .unwrap_or(&fallback_host);
        format!("{proto}://{host}")
    }

    #[cfg(test)]
    pub fn register_client(
        &self,
        client_name: &str,
        redirect_uris: Vec<String>,
    ) -> Result<String, AppError> {
        let resp = self.register_client_full(client_name, redirect_uris, "none")?;
        Ok(resp.client_id)
    }

    pub fn register_client_full(
        &self,
        client_name: &str,
        redirect_uris: Vec<String>,
        auth_method: &str,
    ) -> Result<DcrResponse, AppError> {
        if redirect_uris.is_empty() || redirect_uris.iter().any(|u| !is_valid_redirect_uri(u)) {
            return Err(AppError::InvalidInput(
                "redirect_uris must be non-empty valid http/https URLs".into(),
            ));
        }

        let client_id = uuid::Uuid::new_v4().to_string();
        let (client_secret, secret_hash, method) = match auth_method {
            "client_secret_post" => {
                let secret = random_token();
                let hash = sha256_hex(&secret);
                (Some(secret), Some(hash), "client_secret_post".to_string())
            }
            "none" | "" => (None, None, "none".to_string()),
            other => {
                return Err(AppError::InvalidInput(format!(
                    "unsupported token_endpoint_auth_method: {other}"
                )));
            }
        };

        let name = if client_name.trim().is_empty() {
            "MCP Client"
        } else {
            client_name.trim()
        };
        self.db
            .insert_oauth_client(&client_id, name, &redirect_uris, secret_hash.as_deref())?;

        Ok(DcrResponse {
            client_id,
            client_secret,
            client_name: name.to_string(),
            redirect_uris,
            token_endpoint_auth_method: method,
        })
    }

    pub fn verify_bearer(&self, auth_header: Option<&str>) -> Result<String, AppError> {
        let raw =
            auth_header.ok_or_else(|| AppError::Auth("missing Authorization header".into()))?;
        let token = raw
            .split_once(' ')
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
            .map(|(_, tok)| tok.trim())
            .filter(|tok| !tok.is_empty())
            .ok_or_else(|| AppError::Auth("invalid Bearer authorization header".into()))?;

        let token_hash = sha256_hex(token);
        let record = self
            .db
            .get_oauth_token_by_hash(&token_hash)?
            .ok_or_else(|| AppError::Auth("unknown access token".into()))?;
        if unix_now_secs() > record.expires_at {
            return Err(AppError::Auth("access token expired".into()));
        }
        Ok(record.client_id)
    }

    pub fn exchange_refresh_token(
        &self,
        client_id: &str,
        refresh_token: &str,
        now_secs: i64,
    ) -> Result<TokenPair, AppError> {
        let refresh_hash = sha256_hex(refresh_token);
        let mut cache = self
            .grace_cache
            .lock()
            .map_err(|err| AppError::Internal(format!("grace cache mutex poisoned: {err}")))?;
        cache.retain(|_, entry| now_secs <= entry.expires_at);

        if let Some(entry) = cache.get(&refresh_hash) {
            if entry.client_id != client_id {
                return Err(AppError::Auth("refresh token client mismatch".into()));
            }
            return Ok(entry.pair.clone());
        }

        let access_token = random_token();
        let new_refresh_token = random_token();
        let new_expires_at = unix_now_secs().max(now_secs) + ACCESS_TOKEN_TTL_SECS;
        let grace_expires_at = now_secs + REFRESH_GRACE_SECS;

        let rotated = self.db.rotate_oauth_token(
            client_id,
            &refresh_hash,
            &sha256_hex(&access_token),
            &sha256_hex(&new_refresh_token),
            new_expires_at,
            grace_expires_at,
        )?;
        if !rotated {
            return Err(AppError::Auth("invalid or expired refresh token".into()));
        }

        let pair = TokenPair {
            access_token,
            refresh_token: new_refresh_token,
            expires_in: ACCESS_TOKEN_TTL_SECS,
        };
        cache.insert(
            refresh_hash,
            GraceEntry {
                client_id: client_id.to_string(),
                expires_at: grace_expires_at,
                pair: pair.clone(),
            },
        );
        Ok(pair)
    }

    fn issue_token_pair(&self, client_id: &str, now_secs: i64) -> Result<TokenPair, AppError> {
        let access_token = random_token();
        let refresh_token = random_token();
        self.db.insert_oauth_token(
            &sha256_hex(&access_token),
            client_id,
            &sha256_hex(&refresh_token),
            now_secs + ACCESS_TOKEN_TTL_SECS,
        )?;
        Ok(TokenPair {
            access_token,
            refresh_token,
            expires_in: ACCESS_TOKEN_TTL_SECS,
        })
    }

    fn validate_client_redirect(
        &self,
        client_id: &str,
        redirect_uri: &str,
    ) -> Result<OAuthClientRecord, AppError> {
        let client = self
            .db
            .get_oauth_client(client_id)?
            .ok_or_else(|| AppError::InvalidInput("unknown client_id".into()))?;
        if !client.redirect_uris.iter().any(|u| u == redirect_uri) {
            return Err(AppError::InvalidInput("redirect_uri not registered".into()));
        }
        Ok(client)
    }

    #[cfg(test)]
    pub fn issue_tokens_for_test(&self, client_id: &str) -> Result<TokenPair, AppError> {
        self.issue_token_pair(client_id, unix_now_secs())
    }
}

async fn protected_resource_metadata(
    State(oauth): State<Arc<OAuthService>>,
    headers: HeaderMap,
) -> Json<serde_json::Value> {
    let base = oauth.public_base_url(&headers);
    Json(json!({
        "resource": format!("{base}/mcp"),
        "authorization_servers": [base],
        "bearer_methods_supported": ["header"],
        "scopes_supported": ["mcp:tools"]
    }))
}

async fn authorization_server_metadata(
    State(oauth): State<Arc<OAuthService>>,
    headers: HeaderMap,
) -> Json<serde_json::Value> {
    let base = oauth.public_base_url(&headers);
    Json(json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}/oauth/authorize"),
        "token_endpoint": format!("{base}/oauth/token"),
        "registration_endpoint": format!("{base}/oauth/register"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none", "client_secret_post"],
        "scopes_supported": ["mcp:tools"]
    }))
}

async fn register_client_handler(
    State(oauth): State<Arc<OAuthService>>,
    Json(req): Json<DcrRequest>,
) -> Result<(StatusCode, Json<DcrResponse>), AppError> {
    let resp = oauth.register_client_full(
        req.client_name.as_deref().unwrap_or("MCP Client"),
        req.redirect_uris,
        req.token_endpoint_auth_method.as_deref().unwrap_or("none"),
    )?;
    Ok((StatusCode::CREATED, Json(resp)))
}

async fn authorize_get_handler(
    State(oauth): State<Arc<OAuthService>>,
    Query(q): Query<AuthorizeQuery>,
) -> Result<Response, AppError> {
    if q.response_type.as_deref() != Some("code") {
        return Err(AppError::InvalidInput("response_type must be code".into()));
    }
    if q.code_challenge_method.as_deref() != Some("S256") {
        return Err(AppError::InvalidInput(
            "code_challenge_method must be S256".into(),
        ));
    }
    let client_id = q
        .client_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::InvalidInput("missing client_id".into()))?;
    let redirect_uri = q
        .redirect_uri
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::InvalidInput("missing redirect_uri".into()))?;
    let code_challenge = q
        .code_challenge
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::InvalidInput("missing code_challenge".into()))?;
    let client = oauth.validate_client_redirect(client_id, redirect_uri)?;

    let html = render_authorize_html(
        &client.client_name,
        client_id,
        redirect_uri,
        q.state.as_deref().unwrap_or(""),
        code_challenge,
        q.scope.as_deref().unwrap_or("mcp:tools"),
        None,
    );
    Ok(with_security_headers(Html(html).into_response()))
}

async fn authorize_post_handler(
    State(oauth): State<Arc<OAuthService>>,
    Form(form): Form<AuthorizeForm>,
) -> Result<Response, AppError> {
    if form.code_challenge_method != "S256" || form.code_challenge.is_empty() {
        return Err(AppError::InvalidInput(
            "PKCE S256 challenge required".into(),
        ));
    }
    let client = oauth.validate_client_redirect(&form.client_id, &form.redirect_uri)?;

    if !constant_time_eq(&form.owner_password, &oauth.owner_password) {
        let html = render_authorize_html(
            &client.client_name,
            &form.client_id,
            &form.redirect_uri,
            form.state.as_deref().unwrap_or(""),
            &form.code_challenge,
            form.scope.as_deref().unwrap_or("mcp:tools"),
            Some("Invalid Owner Password."),
        );
        let mut resp = (StatusCode::FORBIDDEN, Html(html)).into_response();
        apply_security_headers(resp.headers_mut());
        return Ok(resp);
    }

    let code = random_token();
    let scope = form.scope.unwrap_or_else(|| "mcp:tools".to_string());
    oauth.db.insert_oauth_code(
        &sha256_hex(&code),
        &OAuthCodeRecord {
            client_id: form.client_id,
            redirect_uri: form.redirect_uri.clone(),
            code_challenge: form.code_challenge,
            code_challenge_method: form.code_challenge_method,
            scope,
            expires_at: unix_now_secs() + AUTH_CODE_TTL_SECS,
        },
    )?;

    let sep = if form.redirect_uri.contains('?') {
        "&"
    } else {
        "?"
    };
    let mut target = format!("{}{}code={}", form.redirect_uri, sep, url_encode(&code));
    if let Some(state) = form.state.filter(|s| !s.is_empty()) {
        target.push_str("&state=");
        target.push_str(&url_encode(&state));
    }
    if HeaderValue::from_str(&target).is_err() || !is_valid_redirect_uri(&target) {
        return Err(AppError::InvalidInput(
            "redirect target is not a valid HTTP Location header".into(),
        ));
    }
    Ok(with_security_headers(Redirect::to(&target).into_response()))
}

async fn token_handler(
    State(oauth): State<Arc<OAuthService>>,
    Form(form): Form<TokenForm>,
) -> Result<Response, AppError> {
    let client = oauth
        .db
        .get_oauth_client(&form.client_id)?
        .ok_or_else(|| AppError::Auth("unknown client_id".into()))?;

    if let Some(expected_hash) = client.client_secret_hash.as_deref() {
        let provided = form
            .client_secret
            .as_deref()
            .ok_or_else(|| AppError::Auth("missing client_secret".into()))?;
        if !constant_time_eq(&sha256_hex(provided), expected_hash) {
            return Err(AppError::Auth("invalid client_secret".into()));
        }
    }

    let now = unix_now_secs();
    let pair = match form.grant_type.as_str() {
        "authorization_code" => {
            let code = form
                .code
                .as_deref()
                .ok_or_else(|| AppError::InvalidInput("missing authorization code".into()))?;
            let redirect_uri = form
                .redirect_uri
                .as_deref()
                .ok_or_else(|| AppError::InvalidInput("missing redirect_uri".into()))?;
            let verifier = form
                .code_verifier
                .as_deref()
                .ok_or_else(|| AppError::InvalidInput("missing code_verifier".into()))?;

            let record = oauth
                .db
                .consume_oauth_code(&sha256_hex(code))?
                .ok_or_else(|| AppError::Auth("invalid authorization code".into()))?;
            if now > record.expires_at {
                return Err(AppError::Auth("authorization code expired".into()));
            }
            if record.client_id != form.client_id || record.redirect_uri != redirect_uri {
                return Err(AppError::Auth("authorization code binding mismatch".into()));
            }
            if record.code_challenge_method != "S256"
                || !verify_pkce_s256(verifier, &record.code_challenge)
            {
                return Err(AppError::Auth("PKCE verification failed".into()));
            }
            oauth.issue_token_pair(&form.client_id, now)?
        }
        "refresh_token" => {
            let rt = form
                .refresh_token
                .as_deref()
                .ok_or_else(|| AppError::InvalidInput("missing refresh_token".into()))?;
            oauth.exchange_refresh_token(&form.client_id, rt, now)?
        }
        other => {
            return Err(AppError::InvalidInput(format!(
                "unsupported grant_type: {other}"
            )));
        }
    };

    let mut resp = Json(json!({
        "access_token": pair.access_token,
        "token_type": "Bearer",
        "expires_in": pair.expires_in,
        "refresh_token": pair.refresh_token,
        "scope": "mcp:tools"
    }))
    .into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp.headers_mut()
        .insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    Ok(resp)
}

pub fn compute_s256_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

pub fn verify_pkce_s256(verifier: &str, challenge: &str) -> bool {
    if verifier.is_empty() || challenge.is_empty() {
        return false;
    }
    let computed = compute_s256_challenge(verifier);
    constant_time_eq(&computed, challenge)
}

fn sha256_hex(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let ha = Sha256::digest(a.as_bytes());
    let hb = Sha256::digest(b.as_bytes());
    bool::from(ha.as_slice().ct_eq(hb.as_slice()))
}

fn is_valid_redirect_uri(raw: &str) -> bool {
    if raw.chars().any(char::is_whitespace) {
        return false;
    }
    let Ok(parsed) = reqwest::Url::parse(raw) else {
        return false;
    };
    matches!(parsed.scheme(), "http" | "https")
        && parsed.host_str().is_some()
        && HeaderValue::from_str(raw).is_ok()
}

fn random_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn apply_security_headers(headers: &mut HeaderMap) {
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
}

fn with_security_headers(mut resp: Response) -> Response {
    apply_security_headers(resp.headers_mut());
    resp
}

fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn url_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn render_authorize_html(
    client_name: &str,
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
    scope: &str,
    error_msg: Option<&str>,
) -> String {
    let err_html = error_msg
        .map(|m| format!("<p style=\"color:#f87171;\">{}</p>", escape_html(m)))
        .unwrap_or_default();
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Authorize gemini-desk</title>\
<style>body{{font-family:system-ui,sans-serif;background:#09090b;color:#f4f4f5;display:flex;\
justify-content:center;align-items:center;min-height:100vh;margin:0}}\
form{{background:#18181b;border:1px solid #27272a;border-radius:12px;padding:24px;width:360px}}\
input[type=password]{{width:100%;box-sizing:border-box;padding:10px;margin:12px 0;\
border-radius:8px;border:1px solid #3f3f46;background:#09090b;color:#f4f4f5}}\
button{{width:100%;padding:10px;border:0;border-radius:8px;background:#2563eb;color:#fff;\
font-weight:600;cursor:pointer}}</style></head><body>\
<form method=\"post\" action=\"/oauth/authorize\">\
<h2>Connect {}</h2><p>Enter your gemini-desk Owner Password to authorize MCP access.</p>{}\
<input type=\"password\" name=\"owner_password\" placeholder=\"Owner Password\" required autofocus />\
<input type=\"hidden\" name=\"client_id\" value=\"{}\" />\
<input type=\"hidden\" name=\"redirect_uri\" value=\"{}\" />\
<input type=\"hidden\" name=\"state\" value=\"{}\" />\
<input type=\"hidden\" name=\"code_challenge\" value=\"{}\" />\
<input type=\"hidden\" name=\"code_challenge_method\" value=\"S256\" />\
<input type=\"hidden\" name=\"scope\" value=\"{}\" />\
<button type=\"submit\">Approve Connector</button></form></body></html>",
        escape_html(client_name),
        err_html,
        escape_html(client_id),
        escape_html(redirect_uri),
        escape_html(state),
        escape_html(code_challenge),
        escape_html(scope),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pkce_s256_verification() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = compute_s256_challenge(verifier);
        assert!(verify_pkce_s256(verifier, &challenge));
        assert!(!verify_pkce_s256("wrong-verifier", &challenge));
    }

    #[test]
    fn test_refresh_token_300s_grace_window() {
        let db = StateDb::open_in_memory().expect("db");
        let cfg = Arc::new(RwLock::new(AppConfig::with_public_url(
            "https://example.ts.net",
        )));
        let oauth = OAuthService::new(db, "owner-secret".into(), cfg);
        let client_id = oauth
            .register_client("Gemini", vec!["https://gemini.google.com/callback".into()])
            .expect("dcr");
        let pair1 = oauth.issue_tokens_for_test(&client_id).expect("pair1");
        let pair2 = oauth
            .exchange_refresh_token(&client_id, &pair1.refresh_token, 1_000)
            .expect("rotate 1");
        let pair3 = oauth
            .exchange_refresh_token(&client_id, &pair1.refresh_token, 1_010)
            .expect("grace hit");
        assert_eq!(pair3.access_token, pair2.access_token);
        assert!(oauth
            .verify_bearer(Some(&format!("Bearer {}", pair3.access_token)))
            .is_ok());
        let expired = oauth.exchange_refresh_token(&client_id, &pair1.refresh_token, 1_301);
        assert!(expired.is_err());
    }

    #[test]
    fn test_expired_bearer_token_rejected() {
        let db = StateDb::open_in_memory().expect("db");
        db.insert_oauth_token(&sha256_hex("expired-tok"), "c1", &sha256_hex("r1"), 1)
            .expect("insert");
        let cfg = Arc::new(RwLock::new(AppConfig::default()));
        let oauth = OAuthService::new(db, "owner-secret".into(), cfg);
        assert!(oauth.verify_bearer(Some("Bearer expired-tok")).is_err());
    }

    #[test]
    fn test_refresh_rotation_keeps_prior_access_tokens_valid_across_chained_rotations() {
        let db = StateDb::open_in_memory().expect("db");
        let cfg = Arc::new(RwLock::new(AppConfig::with_public_url(
            "https://example.ts.net",
        )));
        let oauth = OAuthService::new(db, "owner-secret".into(), cfg);
        let client_id = oauth
            .register_client("Gemini", vec!["https://gemini.google.com/callback".into()])
            .expect("dcr");
        let pair1 = oauth.issue_tokens_for_test(&client_id).expect("pair1");
        let pair2 = oauth
            .exchange_refresh_token(&client_id, &pair1.refresh_token, 1_000)
            .expect("rotate 1");
        let pair3 = oauth
            .exchange_refresh_token(&client_id, &pair2.refresh_token, 1_005)
            .expect("rotate 2");
        let grace_hit = oauth
            .exchange_refresh_token(&client_id, &pair1.refresh_token, 1_010)
            .expect("grace replay of r1 after r2");
        assert!(oauth
            .verify_bearer(Some(&format!("Bearer {}", pair1.access_token)))
            .is_ok());
        assert!(oauth
            .verify_bearer(Some(&format!("Bearer {}", grace_hit.access_token)))
            .is_ok());
        assert!(oauth
            .verify_bearer(Some(&format!("Bearer {}", pair3.access_token)))
            .is_ok());
    }

    #[test]
    fn test_register_client_rejects_malformed_redirect_uri() {
        let db = StateDb::open_in_memory().expect("db");
        let cfg = Arc::new(RwLock::new(AppConfig::default()));
        let oauth = OAuthService::new(db, "owner-secret".into(), cfg);
        assert!(oauth
            .register_client(
                "Bad",
                vec!["https://gemini.google.com/cb\r\nInjected: 1".into()]
            )
            .is_err());
        assert!(oauth
            .register_client("BadSpace", vec!["https://example.com/has space".into()])
            .is_err());
    }
}
