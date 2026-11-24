//! Wrapper for sensitive values that keeps them out of log and debug output.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Placeholder printed instead of a wrapped value.
const MASK: &str = "********";

/// Sensitive value that `Display` and `Debug` always print as [`MASK`].
///
/// Serialization writes the raw value, because profile files must persist credentials for the next game start.
/// Use [`Secret::unwrap`] to read the value where it is genuinely needed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Secret<T>(T);

impl<T> Secret<T> {
    /// Wrap a sensitive value.
    pub(crate) fn new(value: T) -> Self {
        Self(value)
    }

    /// Borrow the raw value. Use deliberately and sparingly.
    pub(crate) fn unwrap(&self) -> &T {
        &self.0
    }
}

impl<T> fmt::Display for Secret<T> {
    /// Print the mask instead of the wrapped value.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(MASK)
    }
}

impl<T> fmt::Debug for Secret<T> {
    /// Print the mask instead of the wrapped value.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(MASK)
    }
}

// ---- Tests ----------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_and_debug_are_masked() {
        let secret = Secret::new("hunter2".to_string());
        assert_eq!(secret.to_string(), MASK);
        assert_eq!(format!("{secret:?}"), MASK);
        assert!(!format!("{:?}", Some(&secret)).contains("hunter2"));
    }

    #[test]
    fn unwrap_returns_raw_value() {
        let secret = Secret::new("hunter2".to_string());
        assert_eq!(secret.unwrap(), "hunter2");
    }

    #[test]
    fn serializes_raw_value() {
        #[derive(Serialize, Deserialize)]
        struct Holder {
            password: Secret<String>,
        }

        let serialized = toml::to_string(&Holder {
            password: Secret::new("hunter2".to_string()),
        })
        .unwrap();
        assert!(serialized.contains("hunter2"));

        let parsed: Holder = toml::from_str(&serialized).unwrap();
        assert_eq!(parsed.password.unwrap(), "hunter2");
    }
}
