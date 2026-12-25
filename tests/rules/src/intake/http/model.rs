use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Deserialize, IntoParams)]
pub(crate) struct Filter {
    /// Text to look for.
    pub text: String,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct Open {
    //~^ http_unknown_fields
    /// Text to save.
    pub text: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SignIn {
    /// Secret chosen by the caller.
    #[schema(format = Password)]
    pub password: String, //~ http_write_only_input
}

#[derive(Serialize, ToSchema)]
pub(crate) struct Account {
    /// Recovery code.
    #[schema(write_only)]
    #[serde(skip_serializing_if = "Option::is_none")] // still sent when present
    pub code: Option<String>, //~ http_write_only_input
}

#[derive(Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum Outcome {
    //~^ http_untagged_outcome
    /// The caller is signed in.
    Done {
        /// Account number.
        id: i64,
    },
    /// The caller must confirm.
    Pending {
        /// Challenge number.
        challenge: i64,
    },
}
