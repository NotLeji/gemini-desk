use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Serializer;
use serde_json::json;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Unauthorized: {0}")]
    Auth(String),
    #[error("Workspace access denied: {0}")]
    WorkspaceDenied(String),
    #[error("Invalid input: {0}")]
    InvalidInput(String),
    #[error("Tunnel error: {0}")]
    Tunnel(String),
    #[error("Bridge error: {0}")]
    Bridge(String),
    #[error("MCP error: {0}")]
    Mcp(String),
    #[error("Internal error: {0}")]
    Internal(String),
}

impl serde::Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = match self {
            Self::Auth(_) => StatusCode::UNAUTHORIZED,
            Self::WorkspaceDenied(_) => StatusCode::FORBIDDEN,
            Self::InvalidInput(_) => StatusCode::BAD_REQUEST,
            Self::Io(_)
            | Self::Db(_)
            | Self::Json(_)
            | Self::Tunnel(_)
            | Self::Bridge(_)
            | Self::Mcp(_)
            | Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (status, Json(json!({ "error": self.to_string() }))).into_response()
    }
}
