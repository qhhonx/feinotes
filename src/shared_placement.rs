//! Placement values in the account's private catalogue.
pub(crate) const KEY: &str = "shared-personal-folders";

#[derive(Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Placement {
    pub(crate) title: Option<String>,
    pub(crate) parent: Option<String>,
}
