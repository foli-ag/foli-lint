# Rule coverage

Each of the 58 rules belongs to one group. The three `structure` rules are source errors; the other 55 are compiler lints, **deny** by default unless marked **warn**. Every run checks all groups; use a typed group’s name in lint attributes, e.g. `allow(foli::pedantic)`. A row describes what the implementation recognizes, not every case in the policy. See [aggregates](index.md#configure-your-application) and [exception syntax](architecture.md#stable-rust-and-exceptions).

Typed checks see compiled code one crate at a time. They rely on specific framework definitions, expansion shapes and recoverable source spans. Compiler or macro errors can prevent them from running. They do not execute SQL, assemble the application, inspect a generated API document or exercise requests.

## [Structure](structure.md) and [workflows](workflow.md) — source

These checks read authored files under `src/`, including inactive declarations, without expanding macros or `include!`.

| Rule | Group | Scope and limits |
| --- | --- | --- |
| `foli::project_structure` | `structure` | Checks entry points, recursive roles, split modules, SQL paths, ownership in both directions and layout exceptions. Either HTTP operation file requires its partner; no endpoint inference. Rejects symlinks and path redirects except recognized private test links. |
| `foli::multiple_workflows` | `structure` | Reports each authored struct after the first in a `workflow.rs`, including nested, local and inactive declarations. Cannot be suppressed. Obsolete `struct_in_workflow` markers are unused exceptions. |
| `foli::missing_workflow` | `structure` | Reports a `workflow.rs` with no authored struct. A reasoned omission belongs on the owning external `mod workflow;` and becomes stale when any struct is present. |

## [Stores](store.md)

| Rule | Group | Scope and limits |
| --- | --- | --- |
| `foli::store_borrowed_db` | `architecture` | Checks for one private mutable borrow using known SQLx handles, bounds, accessor returns and forwarding. Wrappers and associated types can defeat inference. |
| `foli::store_accessor` | `architecture` | Checks matching store/extension types and mutable accessors along the feature path, including namespace parents and shortcuts. Does not prove generic capability preservation or transaction-only intent. |
| `foli::store_transaction_boundary` | `architecture` | Flags resolved SQLx acquisition, begin, commit and rollback calls, including qualified calls. Does not follow wrappers or function pointers. |
| `foli::store_query_file` | `architecture` | Checks recognized SQLx macros and literal paths against the feature’s `sql/`; flags direct query functions and string execution. Cannot trace dynamic SQL or recover every macro site. |
| `foli::store_query_model` | `pedantic` | Resolves `query_file_as!` mapper structs to the owning `model/mod.rs` when available. Reports misplaced same-feature `model.rs` projections once per feature. Accepts `query_file_scalar!` only when the resolved SQLx expansion proves zero or one output column. Rejects explicit `allow` and `expect` overrides. No independent metadata or row-count check. |
| `foli::store_method` | `architecture` | **Warn.** Checks async inherent store methods for `&mut self` and visible free functions for direct query construction or execution. Does not follow helpers. |

## [Domain models](model.md)

Projection checks relate SQLx rows to known JSON success types of async handlers, including some containers and local envelopes. Matching a type does not establish that a specific query feeds a route.

| Rule | Group | Scope and limits |
| --- | --- | --- |
| `foli::model_serde_implementation` | `architecture` | Checks handwritten `Serialize`/`Deserialize` placement in `model/serde.rs` and local callbacks identifiable from derive spans, not helper chains. |
| `foli::model_sqlx_implementation` | `architecture` | Checks handwritten `Type`, `Encode`, `Decode` and `FromRow` placement in `model/sqlx.rs`, not arbitrary helpers. |
| `foli::model_utoipa_implementation` | `architecture` | Checks `ToSchema`/`PartialSchema` placement in `model/utoipa.rs`; `schema_with` detection depends on surviving callback spans. |
| `foli::split_query_response_model` | `pedantic` | Flags complete field copies from one row binding into a response literal, including known timestamp conversions. Misses destructuring and multistep mappings; generic instances share type identity. |
| `foli::model_explicit_projection` | `pedantic` | Scans available SQL literals for output wildcards on shared projections, including `RETURNING` and expanded file queries. Not a full SQL parser; no dynamic SQL. |
| `foli::model_hidden_fields` | `pedantic` | Flags Serde `skip`/`skip_serializing` on shared rows. Custom or opaque response shapes can hide sharing. |
| `foli::model_database_access` | `architecture` | Recognizes SQLx handles, executors, queries and known store accesses. Generic capabilities and wrappers can escape. |
| `foli::model_orchestration` | `architecture` | Flags workflow-module types and calls, async handler references, HTTP payloads and common HTTP interfaces. Uses module ownership, not indirect call tracing. |
| `foli::model_clock` | `architecture` | Flags direct `now` calls on `SystemTime`, Jiff and selected Chrono clocks, not clock wrappers. |
| `foli::model_async` | `pedantic` | **Warn.** Checks async functions, methods, local trait signatures and blocks; excludes external trait signatures. |
| `foli::model_free_function` | `pedantic` | **Warn.** Checks declared visibility beyond the enclosing model, including restricted visibility. Does not follow re-exports. |

## [Errors and problems](error.md)

| Rule | Group | Scope and limits |
| --- | --- | --- |
| `foli::domain_error_location` | `architecture` | Uses resolved `Error` implementations, including derives, to check declarations and handwritten conversions. Checks HTTP dependencies in domain error modules, not every domain file. |
| `foli::http_error_location` | `architecture` | Checks recognized `sebs_problem::ProblemType` enums and conversions against the destination feature’s `http/error.rs`. |
| `foli::problem_internal_variant` | `correctness` | With `anyhow` conversion or payload evidence, checks for one internal unit variant and a numeric 5xx status. Symbolic statuses rely on derive validation. |
| `foli::problem_cause` | `correctness` | Flags bare internal variants in explicit cause matches and direct formatting of private errors into public setters. Does not track intermediate values or prove redaction. |
| `foli::inline_problem_mapping` | `correctness` | Checks direct workflow result matches and `map_err` closure matches in async handlers returning the same problem contract. Misses stored results and longer chains. |
| `foli::problem_catch_all` | `correctness` | Flags wildcards and unguarded catch-all bindings in recognized local exhaustive error mappings, excluding whole-error forwarding. No general pattern analysis. |

## [Handlers](http/handler.md)

Operation checks recognize local functions through resolved Axum method registrations or Utoipa path expansions. Closures, function pointers, indirect registration and cross-crate endpoints can escape. State extraction has a different scope.

| Rule | Group | Scope and limits |
| --- | --- | --- |
| `foli::handler_location` | `architecture` | Checks the defining `http::handler` module and registering feature when known. Does not assume every infrastructure route is a feature operation. |
| `foli::http_persistence` | `architecture` | Checks feature HTTP parameters and direct SQLx and local store calls, including helpers. Limited for generic bounds, indirect calls and other databases. |
| `foli::handler_state` | `architecture` | Checks all free functions directly in modules ending in `http::handler`, even helpers. Matches Axum `State<T>` with an immediate configured aggregate through aliases, not nested types or returns. |
| `foli::handler_workflow_construction` | `architecture` | Resolves the sole compiled, non-generated struct per `workflow.rs` and checks HTTP construction via literals, constructors, inherent builders and common conversions. Skips ambiguous files; misses arbitrary factories and async builders. |
| `foli::handler_json` | `openapi` | Checks `sebs_utoipa_axum::response::Json`, visible `Json` spelling and body-last placement, including rate-limit wrappers. Only known body consumers are recognized. |
| `foli::handler_result` | `openapi` | Unwraps async outputs and aliases; rejects opaque, raw response, status and nonempty tuple successes or `Result` errors other than `sebs_problem::Problem`. Does not establish success traits. |

## [Extractors](http/extractor.md)

| Rule | Group | Scope and limits |
| --- | --- | --- |
| `foli::extractor_location` | `architecture` | Checks handwritten feature extraction, optional extraction, admission policy and extractor description implementations in `http/extractor.rs`, not shared adapters. |
| `foli::extractor_contract` | `openapi` | Asks rustc whether operation arguments implement the local `open_api::Extractor` when present. Does not verify described metadata or security. |
| `foli::extractor_state` | `architecture` | Flags feature extraction implementations specialized to configured aggregates, including aliases. Other concrete state is not banned. |
| `foli::extractor_rejection` | `correctness` | Checks associated `Rejection` for raw response, status and string types, not `Denial` or documentation of named rejections. |
| `foli::manual_admission` | `architecture` | Flags direct rate-limit `Policy::admit` calls in operations, including qualified syntax. Does not follow helpers. |

## [HTTP models](http/model.md)

| Rule | Group | Scope and limits |
| --- | --- | --- |
| `foli::http_model_location` | `architecture` | Checks local HTTP types reached through operation payloads and standard parameters. Does not assign ownership to foreign types or domain projections. |
| `foli::http_typed_input` | `openapi` | Flags JSON `Value`, common query maps and path tuples with multiple elements. Checks `DeserializeOwned` and `ToSchema` or `IntoParams` when resolvable, not custom descriptions. |
| `foli::http_typed_output` | `openapi` | Finds JSON `Value` through known wrappers, containers, fields and simple `IntoResponse` tails. Misses custom serialization and complex control flow. |
| `foli::http_write_only_input` | `correctness` | Checks explicit `Password` format, `write_only` and visible derived serialization paths. No credential registry or general leak analysis. |
| `foli::http_unknown_fields` | `correctness` | Checks reached local JSON request objects and tagged enums for `deny_unknown_fields`; checks type-level exception scope, reason and use. Cannot establish behavior with flattening or custom deserialization. |
| `foli::http_untagged_outcome` | `correctness` | Flags competing object variants in untagged responses, including simple local struct newtypes. Does not infer protocol intent or test clients. |

## [Routers](http/router.md)

Router, response and OpenAPI checks rely on recognizable Utoipa 6 path and utoipa-axum 0.3 `routes!` expansions. **Registered** means a matching call was found, not that the server mounts it.

| Rule | Group | Scope and limits |
| --- | --- | --- |
| `foli::router_registration` | `openapi` | Checks feature ownership, shared `open_api::route` identity and `OpenApiRouter` return type. Catches direct `routes!` and simple raw Axum bypasses, not adapter internals or arbitrary services. |
| `foli::router_composition` | `openapi` | Flags early splits, `into_openapi` and standard Axum conversions in non-root routers outside test builds. Does not trace custom conversions. |
| `foli::router_coverage` | `correctness` | Finds unregistered annotated handlers and conflicts across known merges and nests, normalizing captures. Follows literal prefixes, immutable locals and simple tail calls, not dynamic or conditional assembly. |
| `foli::router_state_binding` | `architecture` | Checks non-root router `with_state` calls for configured aggregates. Does not classify root-only middleware. |

## [Responses](http/response.md)

| Rule | Group | Scope and limits |
| --- | --- | --- |
| `foli::response_location` | `architecture` | Checks registered local successes and implementations in `http/response.rs`, plus direct handler cookie, redirect and header construction. Does not follow arbitrary helpers. |
| `foli::response_contract` | `openapi` | Checks registered local success types for `IntoResponse` and `IntoResponses` via rustc, including derives. Trait availability does not imply matching behavior. |
| `foli::response_typed_status` | `pedantic` | Checks selected raw 200/201/202/204 conversions and adjacent fresh status overrides in response implementations for known body shapes, not arbitrary builders. |
| `foli::response_typed_cookie` | `architecture` | With `foli_axum_cookie` present, detects direct `Set-Cookie` writes via headers, builders and tuple arrays. Dynamic keys may escape. |
| `foli::response_status_mismatch` | `correctness` | Compares inferred success statuses from known tail branches and local delegates with direct delegates, closed map extensions or literal maps. Skips dynamic declarations. |
| `foli::response_redeclared_contract` | `pedantic` | Only recognizes an inferred 204 paired with the literal 204 map using `Response::new("No Content")`. Matching status alone is insufficient. |

## [OpenAPI](open-api.md)

| Rule | Group | Scope and limits |
| --- | --- | --- |
| `foli::openapi_inferred_contract` | `openapi` | Reads direct top-level body, response, security, tag, example and prose overrides from the resolved path attribute, not generated builder defaults. |
| `foli::openapi_parameter_source` | `openapi` | Compares `IntoParams` calls with typed `Path`/`Query`; finds missing local, repeated and some unrelated or extractor-supplied parameters. Limited for inline lists and wire renames. |
| `foli::openapi_operation_docs` | `pedantic` | Requires a summary and description separated by a blank line in registered operation docs. Does not judge prose. |
| `foli::openapi_operation_patch` | `openapi` | Finds direct operation edits after literal path lookups or a same-binding literal operation-ID guard. Does not track arbitrary aliases or iterators. |
| `foli::openapi_field_docs` | `pedantic` | **Warn.** Names the reachable member and an exposing operation. Follows known wrappers, arrays, flattened fields and response delegates. Recursive generics and custom serialization or schema hooks still need review. |

Use application tests for [assembled routes](http/router.md#assembly-checks), [security and rejections](http/extractor.md#contract-tests-and-acceptance-cases), [wire responses](http/response.md#contract-tests-and-acceptance-cases) and [generated OpenAPI](open-api.md#generated-contract-checks).
