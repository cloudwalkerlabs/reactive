use std::path::{Path, PathBuf};

use reactive::prelude::SetupContext;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};

use crate::jmap::Error;

const APP_ID: &str = "io.cloudwalkerlabs.reactive.jmap";
static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!();

#[derive(Clone, sqlx::FromRow)]
pub struct ConnectionConfig {
    pub session_url: String,
    pub api_token: String,
}

#[derive(Clone)]
pub struct Store(SqlitePool);

impl Store {
    pub async fn open(directory: &Path) -> Result<Self, Error> {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(directory).map_err(|_| Error::Storage)?;
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(directory.join("settings.sqlite3"))
                    .create_if_missing(true),
            )
            .await
            .map_err(|_| Error::Storage)?;
        MIGRATOR.run(&pool).await.map_err(|_| Error::Storage)?;
        Ok(Self(pool))
    }

    pub async fn load(&self) -> Result<Option<ConnectionConfig>, Error> {
        sqlx::query_as("SELECT session_url, api_token FROM connection_config WHERE id = 1")
            .fetch_optional(&self.0)
            .await
            .map_err(|_| Error::Storage)
    }

    pub async fn save(&self, config: &ConnectionConfig) -> Result<(), Error> {
        sqlx::query(
            "INSERT INTO connection_config (id, session_url, api_token) VALUES (1, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                session_url = excluded.session_url, api_token = excluded.api_token",
        )
        .bind(&config.session_url)
        .bind(&config.api_token)
        .execute(&self.0)
        .await
        .map_err(|_| Error::Storage)?;
        Ok(())
    }

    pub async fn clear(&self) -> Result<(), Error> {
        sqlx::query("DELETE FROM connection_config WHERE id = 1")
            .execute(&self.0)
            .await
            .map_err(|_| Error::Storage)?;
        Ok(())
    }
}

pub fn directory(ctx: &SetupContext) -> Result<PathBuf, Error> {
    platform_directory(ctx)
        .map(|path| path.join(APP_ID))
        .ok_or(Error::Storage)
}

#[cfg(target_os = "android")]
fn platform_directory(ctx: &SetupContext) -> Option<PathBuf> {
    use reactive::platform::android::ACTIVITY;

    let activity = ctx.use_context(&ACTIVITY)?.read();
    let directory = activity.call_object("getNoBackupFilesDir", "()Ljava/io/File;", &[])?;
    directory
        .try_call_string("getAbsolutePath")
        .ok()?
        .map(PathBuf::from)
}

#[cfg(target_os = "ios")]
fn platform_directory(_: &SetupContext) -> Option<PathBuf> {
    Some(
        PathBuf::from(objc2_foundation::NSHomeDirectory().to_string())
            .join("Library/Application Support"),
    )
}

#[cfg(target_os = "macos")]
fn platform_directory(_: &SetupContext) -> Option<PathBuf> {
    Some(std::env::home_dir()?.join("Library/Application Support"))
}

#[cfg(target_os = "linux")]
fn platform_directory(_: &SetupContext) -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(std::env::home_dir()?.join(".local/share")))
}

#[cfg(target_os = "windows")]
fn platform_directory(_: &SetupContext) -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn migration_round_trip_replaces_and_forgets_the_singleton() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path()).await.unwrap();
        assert!(store.load().await.unwrap().is_none());
        let mut config = ConnectionConfig {
            session_url: "https://mail.example.test/jmap".into(),
            api_token: "fake-test-token".into(),
        };
        store.save(&config).await.unwrap();
        assert_eq!(
            store.load().await.unwrap().unwrap().session_url,
            config.session_url
        );
        config.api_token = "another-fake-token".into();
        store.save(&config).await.unwrap();
        store.0.close().await;

        let store = Store::open(directory.path()).await.unwrap();
        assert_eq!(
            store.load().await.unwrap().unwrap().api_token,
            config.api_token
        );
        store.clear().await.unwrap();
        store.clear().await.unwrap();
        assert!(store.load().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn directory_open_failure_is_reported_as_storage_error() {
        let file = tempfile::NamedTempFile::new().unwrap();
        assert!(matches!(
            Store::open(file.path()).await,
            Err(Error::Storage)
        ));
    }
}
