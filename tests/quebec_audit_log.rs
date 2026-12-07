use laravel::config::Env;
use laravel::db::{self, col, values};
use laravel::testing::prelude::*;
use laravel_rust_privacy::Subject;
use laravel_rust_quebec::{Field, ModelSpec, QuebecServiceProvider, Strategy};
use laravel_rust_quebec_audit_log::{
    AuditLog, QuebecAuditLogServiceProvider, deleted, record, updated, verify, viewed,
};

fn app() -> Application {
    Application::configure()
        .replace_env(Env::from_iter([
            ("APP_ENV", "testing"),
            (
                "APP_KEY",
                "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
            ),
            ("SESSION_DRIVER", "memory"),
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", "sqlite::memory:"),
        ]))
        .with_providers(|providers| {
            providers.add(
                QuebecServiceProvider::new().model(
                    ModelSpec::new("Customer", "customers")
                        .field(Field::new("name"))
                        .field(Field::new("email").anonymize(Strategy::Hash)),
                ),
            );
            providers.add(QuebecAuditLogServiceProvider);
        })
        .refresh_database()
        .create()
}

#[tokio::test]
async fn logs_column_names_and_detects_tampering() {
    app()
        .scope(async || {
            let ana = Subject::new("Customer", 1);
            let support = Subject::new("User", 7);

            let log = record(laravel_rust_privacy::Entry {
                actor: Some(support.clone()),
                ..viewed(&ana, "Support ticket #42", &[])?
            })
            .await?;
            assert_eq!(log.action, "viewed");
            assert_eq!(log.purpose.as_deref(), Some("Support ticket #42"));

            assert!(
                updated(&ana, &["updated_at"])?.is_none(),
                "not personal data"
            );
            let entry = updated(&ana, &["email", "updated_at"])?.expect("email is declared");
            assert_eq!(entry.columns, ["email"]);
            record(entry).await?;
            record(deleted(&ana)).await?;
            assert!(viewed(&Subject::new("Order", 1), "x", &[]).is_err());

            assert_eq!(AuditLog::query().count().await?, 3);
            assert_eq!(verify().await?, None);

            db::table("privacy_audit_logs")
                .filter(col("id").eq(2_i64))
                .update(values! { action: "viewed" })
                .await?;
            assert_eq!(verify().await?, Some(2));
            Ok::<(), laravel::Error>(())
        })
        .await
        .unwrap();
}
