//! Resolving passwords from the `-p/--password` flag or interactive prompts.

use anyhow::{bail, Result};

/// Resolves the password to use when creating an archive.
///
/// - `None`                -> no encryption.
/// - `Some("")` (bare -p)  -> prompt twice and require the entries to match.
/// - `Some(value)`         -> use the provided value.
pub fn resolve_for_create(flag: &Option<String>) -> Result<Option<String>> {
    match flag {
        None => Ok(None),
        Some(value) if !value.is_empty() => Ok(Some(value.clone())),
        Some(_) => {
            let first = rpassword::prompt_password("Enter password: ")?;
            if first.is_empty() {
                bail!("password must not be empty");
            }
            let second = rpassword::prompt_password("Confirm password: ")?;
            if first != second {
                bail!("passwords do not match");
            }
            Ok(Some(first))
        }
    }
}

/// Resolves the password to use when reading an archive.
///
/// - `None`                -> no password supplied.
/// - `Some("")` (bare -p)  -> prompt once.
/// - `Some(value)`         -> use the provided value.
pub fn resolve_for_read(flag: &Option<String>) -> Result<Option<String>> {
    match flag {
        None => Ok(None),
        Some(value) if !value.is_empty() => Ok(Some(value.clone())),
        Some(_) => Ok(Some(rpassword::prompt_password("Enter password: ")?)),
    }
}

/// Prompts for a password on demand (used when an archive turns out to be
/// encrypted but no `-p` was given).
pub fn prompt_once() -> Result<String> {
    Ok(rpassword::prompt_password("Enter password: ")?)
}
