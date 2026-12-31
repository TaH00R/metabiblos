use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use metabiblos_renderer::RenderError;
use metabiblos_storage::StoreError;
use serde_json::json;

#[derive(Debug)]
pub(crate) struct ApiError {
    pub status: StatusCode,
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

pub(crate) type ApiResult<T = Response> = Result<T, ApiError>;

impl ApiError {
    pub fn new(status: StatusCode, code: &str, message: impl Into<String>) -> Self {
        Self { status, code: code.into(), message: message.into(), retryable: false }
    }
    pub fn retryable(mut self) -> Self {
        self.retryable = true;
        self
    }
    pub fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "NOT_FOUND", "There is nothing at this address.")
    }
    pub fn internal(detail: impl std::fmt::Display) -> Self {
        eprintln!("{}", json!({"level": "error", "message": detail.to_string()}));
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", "Something went wrong on the server.")
            .retryable()
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = json!({"error": {
            "code": self.code,
            "message": self.message,
            "requestId": metabiblos_model::new_id(),
            "retryable": self.retryable,
        }});
        (self.status, Json(body)).into_response()
    }
}

impl From<StoreError> for ApiError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::NotFound => Self::not_found(),
            StoreError::Stale { .. } => {
                Self::new(StatusCode::PRECONDITION_FAILED, "STALE_REVISION", e.to_string())
            }
            StoreError::Invalid(_) => {
                Self::new(StatusCode::UNPROCESSABLE_ENTITY, "INVALID_MODEL", e.to_string())
            }
            StoreError::Exists(_) => {
                Self::new(StatusCode::CONFLICT, "CONFLICT", "This project already exists.")
            }
            StoreError::Corrupt(_) => {
                Self::new(StatusCode::INTERNAL_SERVER_ERROR, "PROJECT_DAMAGED", e.to_string())
            }
            StoreError::Io(_) | StoreError::Sql(_) => Self::internal(e),
        }
    }
}

impl From<RenderError> for ApiError {
    fn from(e: RenderError) -> Self {
        match e {
            RenderError::Io(_) | RenderError::Zip(_) => Self::internal(e),
            _ => Self::new(StatusCode::UNPROCESSABLE_ENTITY, e.code(), e.to_string()),
        }
    }
}
