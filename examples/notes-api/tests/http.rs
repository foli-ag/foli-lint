use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header::CONTENT_TYPE},
};
use serde_json::{Value, json};
use tower::ServiceExt;

async fn request(app: &Router, req: Request<Body>, status: StatusCode) -> Value {
    let response = app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), status);
    let content_type = if status.is_success() {
        "application/json"
    } else {
        "application/problem+json"
    };
    assert_eq!(response.headers()[CONTENT_TYPE], content_type);
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn get(path: &str) -> Request<Body> {
    Request::get(path).body(Body::empty()).unwrap()
}

fn post(body: Value) -> Request<Body> {
    Request::post("/notes")
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn notes_are_created_and_listed_in_order() {
    let app = notes_api::app();
    assert_eq!(
        request(&app, get("/notes"), StatusCode::OK).await,
        json!([])
    );

    for (id, text) in [(1, "buy milk"), (2, "call Sam")] {
        let note = request(&app, post(json!({"text": text})), StatusCode::CREATED).await;
        assert_eq!(note, json!({"id": id, "text": text}));
    }

    assert_eq!(
        request(&app, get("/notes"), StatusCode::OK).await,
        json!([{"id": 1, "text": "buy milk"}, {"id": 2, "text": "call Sam"}])
    );
}

#[tokio::test]
async fn invalid_notes_are_rejected_without_writing() {
    let app = notes_api::app();
    let error = request(
        &app,
        post(json!({"text": " \t\n"})),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    assert_eq!(error["title"], "Note text must not be blank");
    assert_eq!(error["status"], 422);

    for invalid in [
        json!({}),
        json!({"text": 42}),
        json!({"text": "hello", "id": 4}),
    ] {
        let response = app.clone().oneshot(post(invalid)).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(
        request(&app, get("/notes"), StatusCode::OK).await,
        json!([])
    );
}

#[tokio::test]
async fn openapi_describes_both_operations_and_their_types() {
    let app = notes_api::app();
    let spec = request(&app, get("/openapi.json"), StatusCode::OK).await;
    assert_eq!(spec["info"]["title"], "notes-api");
    let notes = &spec["paths"]["/notes"];
    let input = &notes["post"]["requestBody"]["content"]["application/json"]["schema"];
    assert_eq!(input["$ref"], "#/components/schemas/CreateNote");
    let created = &notes["post"]["responses"]["201"]["content"]["application/json"]["schema"];
    assert_eq!(created["properties"]["id"]["type"], "integer");
    assert_eq!(created["properties"]["text"]["type"], "string");
    let list = &notes["get"]["responses"]["200"]["content"]["application/json"]["schema"];
    assert_eq!(list["type"], "array");
    assert_eq!(list["items"], *created);
    let request_schema = &spec["components"]["schemas"]["CreateNote"];
    assert_eq!(request_schema["properties"]["text"]["type"], "string");
    assert_eq!(request_schema["additionalProperties"], false);
    for method in ["get", "post"] {
        assert_eq!(notes[method]["tags"], json!(["notes"]));
    }
    assert!(
        notes["post"]["responses"]["422"]["content"]["application/problem+json"]["schema"]
            .is_object()
    );
}
