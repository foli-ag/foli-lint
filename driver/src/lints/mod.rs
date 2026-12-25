//! Typed lint registration. The launcher owns the on-disk checks.

mod error;
mod groups;
mod model;
mod open_api;
mod resolve;
mod store;
mod http {
    pub mod extractor;
    pub mod handler;
    pub mod model;
    pub mod response;
    pub mod router;
    pub mod state;
}

use groups::Group;
use http::state::HandlerState;
use rustc_lint::LintStore;

pub(super) fn register(store: &mut LintStore, aggregates: &str) {
    // The source checker validates omissions and diagnoses obsolete markers.
    // Recognize only these exact names, leaving unknown_lints active for typos.
    store.register_ignored("foli::struct_in_workflow");
    store.register_ignored("foli::missing_workflow");

    store.register_lints(&HandlerState::lint_vec());
    error::register(store);
    model::register(store);
    open_api::register(store);
    store::register(store);
    http::extractor::register(store);
    http::handler::register(store);
    http::response::register(store);
    http::router::register(store);
    Group::register(store);

    if !aggregates.is_empty() {
        let aggregates = aggregates.to_owned();
        store.register_late_lint_pass(Box::new(move |_| Box::new(HandlerState::new(&aggregates))));
    }
}
