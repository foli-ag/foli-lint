# Notes API
- Serve `notes_api::app()` from `main.rs`; share `Arc<RwLock<Vec<Note>>>` in memory.
- Test one app with `app.clone().oneshot(req)`: POST `{"text":"buy milk"}` to `/notes`.
- Expect `{"id":1,"text":"buy milk"}`; check GET order after another POST.
- Verify blank text and supplied IDs never change the list.

```nu
cargo new notes-api
cd notes-api
cargo add axum@0.8 sebs_problem@0.1 sebs_utoipa_axum@0.1 utoipa@6 utoipa-axum@0.3
cargo add serde@1 --features derive
cargo add tokio@1 --features macros,rt-multi-thread,net,sync
cargo add --dev tower@0.5 --features util
cargo add --dev serde_json@1
```
