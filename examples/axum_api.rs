//! A JSON API over HTTP with Axum: list, create, read, update and delete users.
//!
//! ```sh
//! cargo run --example axum_api              # sends the requests below and checks every answer
//! cargo run --example axum_api -- serve     # serves on http://127.0.0.1:3000
//! ```
//!
//! The handlers take no database argument and Axum needs no shared state:
//! TideORM's calls use the database `TideConfig::connect` set up.

use axum::{
    Json, Router,
    body::Body,
    extract::Path,
    http::{Request, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tideorm::prelude::*;
use tideorm_examples::{database_url, section};
use tower::ServiceExt;

#[tideorm::model(table = "users")]
#[unique_index("email")]
pub struct User {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    #[validate(required, email)]
    pub email: String,
    #[validate(required, max_length = 50)]
    pub name: String,
}

/// What a client may send: never the id, which the database assigns.
#[derive(Deserialize)]
struct UserInput {
    email: String,
    name: String,
}

/// Any TideORM error, answered with its HTTP status.
struct ApiError(tideorm::Error);

impl From<tideorm::Error> for ApiError {
    fn from(error: tideorm::Error) -> Self {
        Self(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let error = self.0;
        let status = if error.is_unique_violation() {
            StatusCode::CONFLICT
        } else {
            StatusCode::from_u16(error.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
        };
        // Only a validation message is meant for clients; others can name tables or SQL.
        let message = match &error {
            tideorm::Error::Validation { .. } => error.to_string(),
            _ => status.canonical_reason().unwrap_or("Error").to_string(),
        };
        if status.is_server_error() {
            eprintln!("{}", error.log_format());
        }
        (status, Json(json!({ "error": message }))).into_response()
    }
}

type ApiResult<T> = Result<T, ApiError>;

fn not_found() -> ApiError {
    ApiError(tideorm::Error::not_found("no such user"))
}

async fn list_users() -> ApiResult<Json<Vec<User>>> {
    let users = User::query().order_asc(User::ID).limit(100).get().await?;
    Ok(Json(users))
}

async fn create_user(Json(input): Json<UserInput>) -> ApiResult<(StatusCode, Json<User>)> {
    let user = User::create(User {
        email: input.email,
        name: input.name,
        ..Default::default()
    })
    .await?;
    Ok((StatusCode::CREATED, Json(user)))
}

async fn show_user(Path(id): Path<i64>) -> ApiResult<Json<User>> {
    let user = User::find(id).await?.ok_or_else(not_found)?;
    Ok(Json(user))
}

async fn update_user(Path(id): Path<i64>, Json(input): Json<UserInput>) -> ApiResult<Json<User>> {
    let mut user = User::find(id).await?.ok_or_else(not_found)?;
    user.email = input.email;
    user.name = input.name;
    // Writes only the columns that changed.
    Ok(Json(user.update().await?))
}

async fn delete_user(Path(id): Path<i64>) -> ApiResult<StatusCode> {
    let user = User::find(id).await?.ok_or_else(not_found)?;
    user.delete().await?;
    Ok(StatusCode::NO_CONTENT)
}

fn app() -> Router {
    Router::new()
        .route("/users", get(list_users).post(create_user))
        .route(
            "/users/{id}",
            get(show_user).put(update_user).delete(delete_user),
        )
}

/// Send one request through the router, as a client would, and read the JSON answer.
async fn call(method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
        .unwrap();
    let response = app().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    println!("{method} {uri} -> {status} {json}");
    (status, json)
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    TideConfig::init()
        .database(database_url())
        .models::<User>()
        // Create the table from the model, emptied on every run. For development
        // only: deployed schemas come from migrations (see the `migrations` example).
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;

    if std::env::args().any(|arg| arg == "serve") {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:3000").await?;
        println!("listening on http://127.0.0.1:3000/users");
        axum::serve(listener, app()).await?;
        return Ok(());
    }

    section("Create");
    let ada = json!({ "email": "ada@example.com", "name": "Ada" });
    let (status, created) = call("POST", "/users", Some(ada.clone())).await;
    assert_eq!(status, StatusCode::CREATED);
    let id = created["id"].as_i64().unwrap();
    assert!(id > 0);

    // The unique index answers a second user with the same email.
    let (status, _) = call("POST", "/users", Some(ada)).await;
    assert_eq!(status, StatusCode::CONFLICT);

    // A rule broken: nothing reaches the database.
    let bad = json!({ "email": "not an email", "name": "Bad" });
    let (status, body) = call("POST", "/users", Some(bad)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body["error"].as_str().unwrap().contains("email"));

    section("Read");
    let (status, users) = call("GET", "/users", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(users.as_array().unwrap().len(), 1);
    let (status, user) = call("GET", &format!("/users/{id}"), None).await;
    assert_eq!(
        (status, user["name"].as_str()),
        (StatusCode::OK, Some("Ada"))
    );
    let (status, _) = call("GET", "/users/999999", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    section("Update");
    let change = json!({ "email": "ada@example.com", "name": "Ada Lovelace" });
    let (status, user) = call("PUT", &format!("/users/{id}"), Some(change)).await;
    assert_eq!(
        (status, user["name"].as_str()),
        (StatusCode::OK, Some("Ada Lovelace"))
    );

    section("Delete");
    let (status, _) = call("DELETE", &format!("/users/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call("GET", &format!("/users/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    println!("\naxum_api: done");
    Ok(())
}
