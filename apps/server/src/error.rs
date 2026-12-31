use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use metabiblos_renderer::RenderError;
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
    pub fn closed() -> Self {
        let message =
            "This book is no longer open. Books stay open until Metabiblos stops. Convert the file again.";
        Self::new(StatusCode::NOT_FOUND, "BOOK_CLOSED", message)
    }
    pub fn stale() -> Self {
        let message = "The book was changed elsewhere since it was loaded.";
        Self::new(StatusCode::PRECONDITION_FAILED, "STALE_REVISION", message)
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, "INVALID_MODEL", message)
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

impl From<RenderError> for ApiError {
    fn from(e: RenderError) -> Self {
        match e {
            RenderError::Io(_) | RenderError::Zip(_) => Self::internal(e),
            _ => Self::new(StatusCode::UNPROCESSABLE_ENTITY, e.code(), e.to_string()),
        }
    }
}
