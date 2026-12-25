//! Rule groups for lint attributes such as `allow(foli::pedantic)`.
//! The launcher reports the source-only structure group.
use rustc_lint::{Lint, LintId, LintStore};

use super::{error, http, model, open_api, store};

pub(super) struct Group {
    name: &'static str,
    lints: &'static [&'static Lint],
}

impl Group {
    const ALL: &[Self] = &[
        Self {
            name: "correctness",
            lints: &[
                error::PROBLEM_INTERNAL_VARIANT,
                error::PROBLEM_CAUSE,
                error::INLINE_PROBLEM_MAPPING,
                error::PROBLEM_CATCH_ALL,
                http::extractor::EXTRACTOR_REJECTION,
                http::model::HTTP_WRITE_ONLY_INPUT,
                http::model::HTTP_UNKNOWN_FIELDS,
                http::model::HTTP_UNTAGGED_OUTCOME,
                http::router::ROUTER_COVERAGE,
                http::response::RESPONSE_STATUS_MISMATCH,
            ],
        },
        Self {
            name: "architecture",
            lints: &[
                store::STORE_BORROWED_DB,
                store::STORE_ACCESSOR,
                store::STORE_TRANSACTION_BOUNDARY,
                store::STORE_QUERY_FILE,
                store::STORE_METHOD,
                model::MODEL_SERDE_IMPLEMENTATION,
                model::MODEL_SQLX_IMPLEMENTATION,
                model::MODEL_UTOIPA_IMPLEMENTATION,
                model::MODEL_DATABASE_ACCESS,
                model::MODEL_ORCHESTRATION,
                model::MODEL_CLOCK,
                error::DOMAIN_ERROR_LOCATION,
                error::HTTP_ERROR_LOCATION,
                http::handler::HANDLER_LOCATION,
                http::handler::HTTP_PERSISTENCE,
                http::state::HANDLER_STATE,
                http::handler::HANDLER_WORKFLOW_CONSTRUCTION,
                http::extractor::EXTRACTOR_LOCATION,
                http::extractor::EXTRACTOR_STATE,
                http::extractor::MANUAL_ADMISSION,
                http::model::HTTP_MODEL_LOCATION,
                http::router::ROUTER_STATE_BINDING,
                http::response::RESPONSE_LOCATION,
                http::response::RESPONSE_TYPED_COOKIE,
            ],
        },
        Self {
            name: "openapi",
            lints: &[
                http::handler::HANDLER_JSON,
                http::handler::HANDLER_RESULT,
                http::extractor::EXTRACTOR_CONTRACT,
                http::model::HTTP_TYPED_INPUT,
                http::model::HTTP_TYPED_OUTPUT,
                http::router::ROUTER_REGISTRATION,
                http::router::ROUTER_COMPOSITION,
                http::response::RESPONSE_CONTRACT,
                open_api::OPENAPI_INFERRED_CONTRACT,
                open_api::OPENAPI_PARAMETER_SOURCE,
                open_api::OPENAPI_OPERATION_PATCH,
            ],
        },
        Self {
            name: "pedantic",
            lints: &[
                model::SPLIT_QUERY_RESPONSE_MODEL,
                model::MODEL_EXPLICIT_PROJECTION,
                model::MODEL_HIDDEN_FIELDS,
                model::MODEL_ASYNC,
                model::MODEL_FREE_FUNCTION,
                http::response::RESPONSE_TYPED_STATUS,
                http::response::RESPONSE_REDECLARED_CONTRACT,
                open_api::OPENAPI_OPERATION_DOCS,
                open_api::OPENAPI_FIELD_DOCS,
            ],
        },
    ];

    fn ids(&self) -> impl Iterator<Item = LintId> {
        self.lints.iter().copied().map(LintId::of)
    }

    pub(super) fn register(store: &mut LintStore) {
        for group in Self::ALL {
            store.register_group(
                true,
                &format!("foli::{}", group.name),
                None,
                group.ids().collect(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustc_lint::Level;
    use std::collections::BTreeSet;

    #[test]
    fn every_lint_that_accepts_an_override_has_one_group() {
        rustc_span::create_default_session_globals_then(|| {
            let mut store = LintStore::new();
            crate::lints::register(&mut store, "");
            let mut ungrouped: BTreeSet<_> = store
                .get_lints()
                .iter()
                .map(|lint| lint.name_lower())
                .collect();
            assert_eq!(ungrouped.len(), 55);
            for (group, ids, _) in store.get_lint_groups() {
                assert!(!ids.is_empty(), "empty group {group}");
                for id in ids {
                    let name = id.lint.name_lower();
                    assert!(
                        ungrouped.remove(&name),
                        "duplicate or unknown {name} in {group}"
                    );
                }
            }
            // Forbid rejects a direct override; staying out of the groups stops an indirect one.
            let forbidden = crate::lints::store::STORE_QUERY_MODEL;
            assert_eq!(forbidden.default_level, Level::Forbid);
            assert_eq!(ungrouped, BTreeSet::from([forbidden.name_lower()]));
        });
    }
}
