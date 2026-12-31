# Rule coverage

Find the `foli::` name from your diagnostic below. **Select the rule to see how to fix it.** The tables describe what the linter can detect and where you still need a test or a code review.

The three source checks and the 55 compiler lints report errors, except for the four lints marked **Warn**. Test builds aren’t linted. You can refer to a compiler group such as `foli::pedantic` in a [guarded lint attribute](architecture.md#stable-rust-and-exceptions). The `structure` group isn’t a compiler lint group, and `foli::store_query_model` belongs to no group because it accepts no override.

The [compiler checks](architecture.md#what-each-pass-sees) see one crate at a time. If compilation fails, fix the Rust errors and rerun the command. For state checks, [list your application state types](index.md#configure-your-application) first.

## Structure and workflows

These checks read the files in `src/`, including code behind disabled `cfg` flags. They don’t expand macros or `include!`.

| Rule | Group | What it checks |
| --- | --- | --- |
| [`foli::project_structure`](structure.md) | `structure` | Checks entry points, features and subfeatures, SQL paths, exceptions, and module ownership. Requires handlers and routers in pairs. Rejects production modules under `workflow/` or `store/`, symlinks, and most path redirects. |
| [`foli::multiple_workflows`](workflow.md#one-struct-per-workflow) | `structure` | Reports each struct after the first in `workflow.rs`, including local and nested declarations. You can’t suppress this check. Old `struct_in_workflow` markers are unused exceptions. |
| [`foli::missing_workflow`](workflow.md#when-theres-no-workflow-struct) | `structure` | Reports a `workflow.rs` without a struct. Checks the exception on the parent’s `mod workflow;` and reports it once the file has a struct. |

## Stores

| Rule | Group | What it checks |
| --- | --- | --- |
| [`foli::store_borrowed_db`](store.md#borrow-the-callers-connection) | `architecture` | Looks for one private mutable borrow. Recognizes SQLx handles, trait bounds, accessor returns, and some forwarding. Wrappers and associated types can hide the handle. |
| [`foli::store_accessor`](store.md#follow-the-feature-path) | `architecture` | Checks the store, extension trait, and mutable accessors against the feature path. Catches shortcuts. Doesn’t prove that a child operation is available only in a transaction. |
| [`foli::store_transaction_boundary`](store.md#borrow-the-callers-connection) | `architecture` | Flags direct SQLx calls to acquire, begin, commit, or roll back, including qualified calls. Doesn’t follow wrappers or function pointers. |
| [`foli::store_query_file`](store.md#put-the-query-in-a-file) | `architecture` | Checks recognized SQLx macros and literal paths against the feature’s `sql/`. Flags direct query functions and string execution. Can’t trace dynamic SQL or recover every macro call. |
| [`foli::store_query_model`](store.md#choose-the-result-type) | None | Checks `query_file_as!` result types against the feature’s `model/mod.rs`. Reports a legacy `model.rs` once per feature. Requires SQLx to establish zero or one output column for `query_file_scalar!`. Accepts no `allow` or `expect`. |
| [`foli::store_method`](store.md#when-the-store-grows) | `architecture` | **Warn.** Checks async methods on the store for `&mut self`. Flags visible free functions that build or execute queries directly. Doesn’t follow helpers. |

For scalar queries, the driver recognizes the constructors SQLx 0.9 generates: `query_with_result` for no output columns and `query_scalar_with_result` for one. It doesn’t count rows or read database metadata independently.

## Domain models

The driver looks for SQLx result types that also appear in JSON successes from async handlers, including some collections and local wrappers. A shared type doesn’t prove that a particular query supplies a particular endpoint.

| Rule | Group | What it checks |
| --- | --- | --- |
| [`foli::model_serde_implementation`](model.md#handwritten-trait-implementations) | `architecture` | Checks handwritten `Serialize` and `Deserialize` implementations in `model/serde.rs`. Finds local callbacks when the derive preserves their source locations, but not chains of helpers. |
| [`foli::model_sqlx_implementation`](model.md#handwritten-trait-implementations) | `architecture` | Checks handwritten `Type`, `Encode`, `Decode`, and `FromRow` implementations in `model/sqlx.rs`, not arbitrary helpers. |
| [`foli::model_utoipa_implementation`](model.md#handwritten-trait-implementations) | `architecture` | Checks `ToSchema` and `PartialSchema` implementations in `model/utoipa.rs`. Detecting `schema_with` depends on the source locations the macro preserves. |
| [`foli::split_query_response_model`](model.md#return-the-row-you-selected) | `pedantic` | Finds a response literal that copies every field from one row variable, including some timestamp conversions. Misses destructuring and multistep mappings. Doesn’t distinguish generic instances. |
| [`foli::model_explicit_projection`](model.md#select-only-public-fields) | `pedantic` | Looks for output wildcards in SQL for shared rows, including `RETURNING` and expanded file queries. Doesn’t fully parse SQL or inspect dynamic statements. |
| [`foli::model_hidden_fields`](model.md#select-only-public-fields) | `pedantic` | Flags Serde `skip` and `skip_serializing` on shared rows. Custom response types can hide that a row is shared. |
| [`foli::model_database_access`](model.md#write-methods-you-can-test-with-ordinary-values) | `architecture` | Recognizes SQLx handles, executors, queries, and known store calls. Can miss access through generic types or wrappers. |
| [`foli::model_orchestration`](model.md#write-methods-you-can-test-with-ordinary-values) | `architecture` | Flags types and calls from workflow modules, references to async handlers, HTTP payloads, and common HTTP interfaces. Doesn’t trace indirect calls. |
| [`foli::model_clock`](model.md#write-methods-you-can-test-with-ordinary-values) | `architecture` | Finds direct `now` calls on `SystemTime`, Jiff, and selected Chrono clocks. Doesn’t follow clock wrappers. |
| [`foli::model_async`](model.md#write-methods-you-can-test-with-ordinary-values) | `pedantic` | **Warn.** Checks async functions, methods, local trait signatures, and blocks. Excludes signatures required by external traits. |
| [`foli::model_free_function`](model.md#write-methods-you-can-test-with-ordinary-values) | `pedantic` | **Warn.** Checks whether a function’s declared visibility extends beyond the model module. Doesn’t follow re-exports. |

## Errors and problems

| Rule | Group | What it checks |
| --- | --- | --- |
| [`foli::domain_error_location`](error.md#describe-the-failure-in-the-domain) | `architecture` | Uses `Error` implementations, including derives, to locate error declarations and handwritten conversions. Checks for HTTP dependencies in domain error modules, not every domain file. |
| [`foli::http_error_location`](error.md#choose-a-public-response-for-each-failure) | `architecture` | Looks for `sebs_problem::ProblemType` enums and conversions in the destination feature’s `http/error.rs`. |
| [`foli::problem_internal_variant`](error.md#keep-private-causes-private) | `correctness` | When a conversion or payload uses `anyhow`, checks for one internal unit variant with a numeric 5xx status. Relies on the derive to validate symbolic statuses. |
| [`foli::problem_cause`](error.md#keep-private-causes-private) | `correctness` | Flags matches that discard a private cause and code that directly formats errors into public fields. Doesn’t track intermediate values or prove that text is safe to disclose. |
| [`foli::inline_problem_mapping`](error.md#propagate-errors-from-the-handler) | `correctness` | Finds direct matches on workflow results and matches inside `map_err` in async handlers returning the same problem type. Can miss saved results and longer call chains. |
| [`foli::problem_catch_all`](error.md#choose-a-public-response-for-each-failure) | `correctness` | Flags wildcards and unguarded catch-all bindings in mappings from local exhaustive error enums. Allows forwarding the whole error. Doesn’t analyze every pattern. |

## Handlers

The driver recognizes local operations through Axum method registration or Utoipa path macros. It can miss closures, function pointers, indirect registrations, and endpoints in other crates. The state check also covers helpers.

| Rule | Group | What it checks |
| --- | --- | --- |
| [`foli::handler_location`](http/handler.md) | `architecture` | Checks that an operation lives in `http::handler` and, when known, belongs to the feature that registers it. Doesn’t treat every infrastructure route as a feature operation. |
| [`foli::http_persistence`](http/handler.md#keep-database-work-out-of-http) | `architecture` | Checks HTTP parameters, direct SQLx calls, and local store calls, including in helpers. Can miss generic bounds, indirect calls, and other database APIs. |
| [`foli::handler_state`](http/handler.md#extract-the-workflow) | `architecture` | Checks free functions directly in `http::handler` modules for `State<T>` where `T` is a configured aggregate. Resolves aliases but doesn’t inspect nested types or return values. |
| [`foli::handler_workflow_construction`](http/handler.md#extract-the-workflow) | `architecture` | Identifies the single compiled, non-generated struct in `workflow.rs`. Flags literals, constructors, inherent builders, and common conversions in HTTP code. Skips ambiguous files and can miss factories or async builders. |
| [`foli::handler_json`](http/handler.md#read-the-body-last) | `openapi` | Checks the JSON wrapper, the visible name `Json`, and the position of known body extractors, including rate-limit wrappers. |
| [`foli::handler_result`](http/handler.md#name-the-response) | `openapi` | Resolves aliases and async results. Flags opaque successes, raw responses, statuses, nonempty tuples, and errors other than `sebs_problem::Problem`. Doesn’t check success traits. |

## Extractors

| Rule | Group | What it checks |
| --- | --- | --- |
| [`foli::extractor_location`](http/extractor.md#where-to-put-the-code) | `architecture` | Checks handwritten extraction, optional extraction, admission policies, and extractor descriptions in `http/extractor.rs`. Excludes shared adapters. |
| [`foli::extractor_contract`](http/extractor.md#describe-the-argument-the-handler-receives) | `openapi` | If the app defines `open_api::Extractor`, asks rustc whether each operation argument implements it. Doesn’t verify the metadata or security requirements it describes. |
| [`foli::extractor_state`](http/extractor.md#ask-for-one-dependency) | `architecture` | Flags implementations tied to a configured aggregate, including aliases. Doesn’t ban every concrete state type. |
| [`foli::extractor_rejection`](http/extractor.md#explain-a-rejection) | `correctness` | Flags a raw response, status, or string as `Rejection`. Doesn’t check policy `Denial` types or the documentation for named rejections. |
| [`foli::manual_admission`](http/extractor.md#apply-a-rate-limit-before-the-handler) | `architecture` | Finds direct rate-limit `Policy::admit` calls in operations, including qualified calls. Doesn’t follow helpers. |

## HTTP models

| Rule | Group | What it checks |
| --- | --- | --- |
| [`foli::http_model_location`](http/model.md) | `architecture` | Checks local HTTP types used in payloads and standard parameters. Excludes external types and domain projections. |
| [`foli::http_typed_input`](http/model.md#define-the-request) | `openapi` | Flags JSON `Value`, common query maps, and multi-element path tuples. Checks `DeserializeOwned`, `ToSchema`, or `IntoParams` where possible, not custom descriptions. |
| [`foli::http_typed_output`](http/model.md#show-clients-what-comes-back) | `openapi` | Finds JSON `Value` in known wrappers, containers, fields, and simple return expressions in `IntoResponse`. Can miss custom serialization and complex branches. |
| [`foli::http_write_only_input`](http/model.md#mark-input-only-credentials) | `correctness` | Checks explicit `Password` format, `write_only`, and some derived serialization paths. Doesn’t detect every credential or leak. |
| [`foli::http_unknown_fields`](http/model.md#define-the-request) | `correctness` | Checks local JSON request objects and tagged enums for `deny_unknown_fields`. Validates the scope, reason, and use of exceptions. Can’t verify flattening or custom deserialization. |
| [`foli::http_untagged_outcome`](http/model.md#show-clients-what-comes-back) | `correctness` | Finds competing object variants in untagged responses, including some variants wrapping a local struct. Doesn’t infer protocol requirements or test clients. |

## Routers

Router, response, and OpenAPI checks recognize patterns in code generated by Utoipa 6 and utoipa-axum 0.3. **Registered** means the driver found a registration, not that the running app serves the route.

| Rule | Group | What it checks |
| --- | --- | --- |
| [`foli::router_registration`](http/router.md#register-an-operation) | `openapi` | Checks the registering feature, shared `open_api::route` macro, and `OpenApiRouter` return type. Finds direct `routes!` and simple Axum bypasses, not arbitrary adapters or services. |
| [`foli::router_composition`](http/router.md#merge-routes-before-splitting-them) | `openapi` | Flags early splits, `into_openapi`, and standard Axum conversions in non-root routers. Doesn’t trace custom conversions. |
| [`foli::router_coverage`](http/router.md#find-a-missing-or-duplicate-route) | `correctness` | Finds unregistered annotated handlers and conflicts across merges and nests. Accounts for capture names, literal prefixes, immutable locals, and simple return expressions. Can miss conditional or dynamic assembly. |
| [`foli::router_state_binding`](http/router.md#bind-shared-state-at-the-root) | `architecture` | Checks `with_state` calls outside the root router for configured aggregates. Doesn’t classify middleware. |

## Responses

| Rule | Group | What it checks |
| --- | --- | --- |
| [`foli::response_location`](http/response.md#when-a-status-and-body-arent-enough) | `architecture` | Checks where local success types and their implementations live. Finds direct cookie, redirect, and header construction in handlers but doesn’t follow arbitrary helpers. |
| [`foli::response_contract`](http/response.md#when-a-status-and-body-arent-enough) | `openapi` | Asks rustc whether local success types implement `IntoResponse` and `IntoResponses`, including derives. Doesn’t prove they agree. |
| [`foli::response_typed_status`](http/response.md#choose-a-status-that-fits-the-body) | `pedantic` | Flags some raw 200, 201, 202, and 204 conversions and immediate status overrides in response implementations. Doesn’t recognize every builder or body type. |
| [`foli::response_typed_cookie`](http/response.md#set-and-clear-cookies) | `architecture` | With `foli_axum_cookie` present, finds direct `Set-Cookie` writes in headers, builders, and tuple arrays. Can miss dynamic header names. |
| [`foli::response_status_mismatch`](http/response.md#document-every-success-status) | `correctness` | Compares statuses from known return branches and local delegates with delegated descriptions or statically known maps. Skips dynamic declarations. |
| [`foli::response_redeclared_contract`](http/response.md#reuse-an-existing-description) | `pedantic` | Recognizes only a 204 response paired with a literal 204 map built using `Response::new("No Content")`. A matching status alone isn’t enough. |

## OpenAPI

| Rule | Group | What it checks |
| --- | --- | --- |
| [`foli::openapi_inferred_contract`](open-api.md#where-to-fix-missing-information) | `openapi` | Finds explicit body, response, security, tag, example, or prose overrides in the path attribute. Ignores generated defaults. |
| [`foli::openapi_parameter_source`](open-api.md#path-and-query-parameters) | `openapi` | Compares `IntoParams` calls with typed `Path` and `Query` arguments. Finds missing, repeated, and some unrelated or extractor-supplied parameters. Can miss inline lists and renames. |
| [`foli::openapi_operation_docs`](open-api.md#write-for-the-caller) | `pedantic` | Requires a summary and description separated by a blank line on registered operations. Doesn’t judge the writing. |
| [`foli::openapi_operation_patch`](open-api.md#dont-patch-individual-operations) | `openapi` | Finds direct edits after a literal path lookup or a literal operation ID check on the same variable. Doesn’t follow arbitrary aliases or iterators. |
| [`foli::openapi_field_docs`](open-api.md#document-fields-and-variants) | `pedantic` | **Warn.** Names the undocumented member and an operation that exposes it. Follows known wrappers, arrays, flattened fields, and response delegates. Review recursive generics, custom serialization, and schema overrides separately. |

Use application tests for [assembled routes](http/router.md#assembly-checks), [security and rejections](http/extractor.md#test-what-clients-see), [responses](http/response.md#test-each-branch), and [generated OpenAPI](open-api.md#generated-contract-checks).
