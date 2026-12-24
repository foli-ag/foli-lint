# OpenAPI
- Document operations: `List notes`, blank line, `Returns notes in creation order.`
- Document exposed fields and variants, even nested ones.
- Infer contracts: `#[utoipa::path(get, path = "/notes")]`. Never patch operations.
- Add `params(NotePath, Filter)` for ordinary path/query arguments only.
- Register once in `http/router.rs`: `route!(Notes, handler::list_notes)` from `open_api.rs`.
- Merge `OpenApiRouter<S>` branches before `split_for_parts()` in `src/router.rs`.
- Bind shared state there; serve `/openapi.json`.
- Check both `notes` tags, closed input, 422 problem and matching POST 201/GET 200 item schemas.
