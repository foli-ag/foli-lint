# HTTP inputs
- Extract `State(notes): State<NotesWorkflow>`, not `State<AppState>`.
- Use unaliased `sebs_utoipa_axum::response::Json` both ways. Extract bodies last.
- Define text-only `CreateNote` in `http/model.rs`: derive `Deserialize, ToSchema`.
- Require `#[serde(deny_unknown_fields)]`. Justify `foli::http_unknown_fields` per open type.
- Name path/query types; derive `Deserialize, IntoParams`.
- Mark passwords `write_only`; never serialize them. Tag competing object variants.
- Compose admission: `RateLimited<Json<CreateNote>, CreateLimit>`.
- Use `FromRef<S>` and typed rejections in `http/extractor.rs`. Describe wrappers via `Extractor`.
- Delegate to `notes.create(input.text).await` in `http/handler.rs`. Keep SQL outside HTTP.
