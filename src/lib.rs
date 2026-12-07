//! Quebec Law 25 audit trail (accountability, s. 3.1) for Laravel for Rust: who viewed, changed, deleted or
//! anonymized personal data. Column names only, never values; append-only and hash-chained, so
//! `quebec:audit-verify` finds an entry altered, removed from the middle or inserted.
//!
//! Anonymizations (DSAR erasure, retention) are logged by the privacy engine on its own. Rust
//! has no model events to hook: call [`updated`], [`deleted`] and [`viewed`] where it happens.

use laravel::config::{Config, Env};
use laravel::console::clap;
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel_rust_privacy::{PrivacyConfig, Subject, audit};

pub use laravel_rust_privacy::{AuditLog, Entry};

fn declared(model: &str) -> laravel::Result<Vec<String>> {
    let config = laravel::config::config().section::<PrivacyConfig>().clone();
    Ok(config
        .model(model)?
        .fields
        .iter()
        .map(|field| field.column.clone())
        .collect())
}

fn entry(action: &str, subject: &Subject, columns: Vec<String>) -> Entry {
    Entry {
        subject: Some(subject.clone()),
        columns,
        ..Entry::new(action)
    }
}

/// `viewed`: the subject's data was shown, for `purpose`. Empty `columns` = every declared column.
/// Set `actor` and [`Entry::request`] on the result before [`record`].
///
/// # Errors
///
/// When the subject's kind isn't a registered privacy model.
pub fn viewed(subject: &Subject, purpose: &str, columns: &[&str]) -> laravel::Result<Entry> {
    let columns = if columns.is_empty() {
        declared(&subject.kind)?
    } else {
        columns.iter().map(|&column| column.to_owned()).collect()
    };
    Ok(Entry {
        purpose: Some(purpose.to_owned()),
        ..entry("viewed", subject, columns)
    })
}

/// `updated`: of the `changed` columns, only declared personal data counts. `None` when none
/// of them is personal data (nothing to log).
///
/// # Errors
///
/// When the subject's kind isn't a registered privacy model.
pub fn updated(subject: &Subject, changed: &[&str]) -> laravel::Result<Option<Entry>> {
    let columns: Vec<String> = declared(&subject.kind)?
        .into_iter()
        .filter(|column| changed.contains(&column.as_str()))
        .collect();
    Ok((!columns.is_empty()).then(|| entry("updated", subject, columns)))
}

/// `deleted`: the subject's record was deleted.
#[must_use]
pub fn deleted(subject: &Subject) -> Entry {
    entry("deleted", subject, Vec::new())
}

/// Append an entry to the chain (any action: `exported`, `shared`...).
///
/// # Errors
///
/// Without a hash key (`QUEBEC_HASH_KEY` / `APP_KEY`) or when the insert fails.
pub async fn record(entry: Entry) -> laravel::Result<AuditLog> {
    audit::record(entry).await
}

/// The id of the first entry where the chain breaks, `None` when intact.
///
/// # Errors
///
/// Without a hash key or when the query fails.
pub async fn verify() -> laravel::Result<Option<i64>> {
    audit::verify().await
}

/// `quebec:audit-verify`: fails when the chain is broken.
#[derive(clap::Parser)]
#[command(
    name = "quebec:audit-verify",
    about = "Check that the Law 25 audit log hash chain is intact"
)]
pub struct VerifyCommand;

#[laravel::console::command]
impl VerifyCommand {
    async fn handle(self) -> laravel::Result<()> {
        match verify().await? {
            None => {
                println!("The audit log is intact.");
                Ok(())
            }
            Some(id) => Err(laravel::Error::msg(format!(
                "The audit log chain breaks at entry #{id}: it or the entry before it was altered, removed or inserted."
            ))),
        }
    }
}

/// Registers `quebec:audit-verify`.
pub struct QuebecAuditLogServiceProvider;

impl ServiceProvider for QuebecAuditLogServiceProvider {
    fn config(&self, _config: &mut Config, _env: &Env) {}

    fn register(&self, app: &mut Registrar) {
        app.commands().add::<VerifyCommand>();
    }
}
