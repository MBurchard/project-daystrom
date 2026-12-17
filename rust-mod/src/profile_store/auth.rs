//! The `[auth]` section of the profile file: login credentials and authentication state.
//!
//! Credential fields are declared as [`Secret`], and that declaration alone decides which PlayerPrefs values are
//! masked in log output.

use serde::{Deserialize, Serialize};

use super::PrefString;
use crate::secret::Secret;

/// The `[auth]` section: login credentials and authentication state.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct AuthSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) selected_authentication: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) master_id: Option<Secret<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) primary_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) sources_list: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) adhoc_username: Option<Secret<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) adhoc_password: Option<Secret<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) scopely_id_username: Option<Secret<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) scopely_id_password: Option<Secret<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) s_adhoc_username: Option<Secret<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) s_adhoc_password: Option<Secret<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) s_scopely_id_username: Option<Secret<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) s_scopely_id_password: Option<Secret<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) login_username: Option<Secret<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) login_password: Option<Secret<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) s_login_username: Option<Secret<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) s_login_password: Option<Secret<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) login_allow_association: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) scopely_id_allow_association: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) current_version: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) is_first_launch: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) account_service_api_version: Option<i32>,
}

impl AuthSection {
    /// Check if all fields are `None` (for `skip_serializing_if`).
    pub(super) fn is_empty(&self) -> bool {
        self.selected_authentication.is_none()
            && self.master_id.is_none()
            && self.primary_source.is_none()
            && self.sources_list.is_none()
            && self.adhoc_username.is_none()
            && self.adhoc_password.is_none()
            && self.scopely_id_username.is_none()
            && self.scopely_id_password.is_none()
            && self.s_adhoc_username.is_none()
            && self.s_adhoc_password.is_none()
            && self.s_scopely_id_username.is_none()
            && self.s_scopely_id_password.is_none()
            && self.login_username.is_none()
            && self.login_password.is_none()
            && self.s_login_username.is_none()
            && self.s_login_password.is_none()
            && self.login_allow_association.is_none()
            && self.scopely_id_allow_association.is_none()
            && self.current_version.is_none()
            && self.is_first_launch.is_none()
            && self.account_service_api_version.is_none()
    }

    /// Whether an auth field holds a credential, as declared by its type.
    pub(super) fn is_secret_field(field: &str) -> bool {
        matches!(Self::default().str_field(field), Some(AuthStr::Secret(_)))
    }

    /// Read a string field by name.
    ///
    /// Returns `None` if the field is not a string field, otherwise the stored value (`None` if never set).
    pub(super) fn get_str(&self, field: &str) -> Option<Option<PrefString>> {
        let value = match self.str_field(field)? {
            AuthStr::Plain(current) => current.clone().map(PrefString::Plain),
            AuthStr::Secret(current) => current.clone().map(PrefString::Secret),
        };
        Some(value)
    }

    /// Check whether a string field holds a value.
    ///
    /// Returns `None` if the field is not a string field.
    pub(super) fn has_str(&self, field: &str) -> Option<bool> {
        let set = match self.str_field(field)? {
            AuthStr::Plain(current) => current.is_some(),
            AuthStr::Secret(current) => current.is_some(),
        };
        Some(set)
    }

    /// Store a string field by name.
    ///
    /// Returns `None` if the field is not a string field, otherwise whether the value changed.
    pub(super) fn put_str(&mut self, field: &str, value: &str) -> Option<bool> {
        let plain = || value.to_string();
        let secret = || Secret::new(value.to_string());
        let changed = match field {
            "selected_authentication" => replace_if_changed(&mut self.selected_authentication, plain()),
            "master_id" => replace_if_changed(&mut self.master_id, secret()),
            "primary_source" => replace_if_changed(&mut self.primary_source, plain()),
            "sources_list" => replace_if_changed(&mut self.sources_list, plain()),
            "adhoc_username" => replace_if_changed(&mut self.adhoc_username, secret()),
            "adhoc_password" => replace_if_changed(&mut self.adhoc_password, secret()),
            "scopely_id_username" => replace_if_changed(&mut self.scopely_id_username, secret()),
            "scopely_id_password" => replace_if_changed(&mut self.scopely_id_password, secret()),
            "s_adhoc_username" => replace_if_changed(&mut self.s_adhoc_username, secret()),
            "s_adhoc_password" => replace_if_changed(&mut self.s_adhoc_password, secret()),
            "s_scopely_id_username" => replace_if_changed(&mut self.s_scopely_id_username, secret()),
            "s_scopely_id_password" => replace_if_changed(&mut self.s_scopely_id_password, secret()),
            "login_username" => replace_if_changed(&mut self.login_username, secret()),
            "login_password" => replace_if_changed(&mut self.login_password, secret()),
            "s_login_username" => replace_if_changed(&mut self.s_login_username, secret()),
            "s_login_password" => replace_if_changed(&mut self.s_login_password, secret()),
            _ => return None,
        };
        Some(changed)
    }

    /// Resolve a string field by name, tagged by whether it holds a credential. Returns `None` for int-only and
    /// unknown fields.
    fn str_field(&self, field: &str) -> Option<AuthStr<'_>> {
        let resolved = match field {
            "selected_authentication" => AuthStr::Plain(&self.selected_authentication),
            "master_id" => AuthStr::Secret(&self.master_id),
            "primary_source" => AuthStr::Plain(&self.primary_source),
            "sources_list" => AuthStr::Plain(&self.sources_list),
            "adhoc_username" => AuthStr::Secret(&self.adhoc_username),
            "adhoc_password" => AuthStr::Secret(&self.adhoc_password),
            "scopely_id_username" => AuthStr::Secret(&self.scopely_id_username),
            "scopely_id_password" => AuthStr::Secret(&self.scopely_id_password),
            "s_adhoc_username" => AuthStr::Secret(&self.s_adhoc_username),
            "s_adhoc_password" => AuthStr::Secret(&self.s_adhoc_password),
            "s_scopely_id_username" => AuthStr::Secret(&self.s_scopely_id_username),
            "s_scopely_id_password" => AuthStr::Secret(&self.s_scopely_id_password),
            "login_username" => AuthStr::Secret(&self.login_username),
            "login_password" => AuthStr::Secret(&self.login_password),
            "s_login_username" => AuthStr::Secret(&self.s_login_username),
            "s_login_password" => AuthStr::Secret(&self.s_login_password),
            _ => return None,
        };
        Some(resolved)
    }
}

/// Borrowed auth string field, either plain or holding a credential.
enum AuthStr<'a> {
    Plain(&'a Option<String>),
    Secret(&'a Option<Secret<String>>),
}

/// Set an optional field to `value` unless it already holds it. Returns `true` if the field changed.
fn replace_if_changed<T: PartialEq>(field: &mut Option<T>, value: T) -> bool {
    if field.as_ref() == Some(&value) {
        return false;
    }
    *field = Some(value);
    true
}
