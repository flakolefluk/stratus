//! Extra database roles with their own credentials.
//!
//! Roles live in PostgreSQL; credentials live in `<database>-user-<name>`
//! Secrets. Statements run through `psql` in the database pod over the local
//! socket, so the owner password never leaves the pod.

use std::collections::BTreeMap;
use tokio::io::AsyncReadExt;

use k8s_openapi::ByteString;
use k8s_openapi::api::core::v1::{Pod, Secret};
use kube::api::{Api, AttachParams, DeleteParams, ListParams, Patch, PatchParams};
use rand::Rng;
use serde_json::{Value, json};

use crate::services::audit;

pub struct DatabaseUsers {
    client: kube::Client,
    namespace: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Privileges {
    ReadOnly,
    ReadWrite,
}

impl Privileges {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "read-only" | "read_only" | "readonly" => Some(Self::ReadOnly),
            "read-write" | "read_write" | "readwrite" => Some(Self::ReadWrite),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::ReadWrite => "read-write",
        }
    }
}

/// SQL that creates or updates a login role with table/schema grants.
pub fn role_sql(name: &str, password: &str, privileges: Privileges) -> String {
    let quoted = quote_ident(name);
    let literal = name.replace('\'', "''");
    let mut sql = format!(
        "DO $$ BEGIN IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = '{literal}') \
         THEN CREATE ROLE {quoted} LOGIN PASSWORD '{password}'; END IF; END $$;\n\
         ALTER ROLE {quoted} WITH LOGIN PASSWORD '{password}';\n\
         GRANT CONNECT ON DATABASE stratus TO {quoted};\n\
         GRANT USAGE ON SCHEMA public TO {quoted};\n"
    );

    if privileges == Privileges::ReadWrite {
        sql.push_str(&format!(
            "GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO {quoted};\n\
             GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO {quoted};\n\
             ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO {quoted};\n\
             ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT USAGE, SELECT ON SEQUENCES TO {quoted};\n"
        ));
    } else {
        sql.push_str(&format!(
            "GRANT SELECT ON ALL TABLES IN SCHEMA public TO {quoted};\n\
             ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT SELECT ON TABLES TO {quoted};\n"
        ));
    }

    sql
}

/// Change a role's password without touching its grants.
pub fn rotation_sql(name: &str, password: &str) -> String {
    format!("ALTER ROLE {} WITH LOGIN PASSWORD '{password}';", quote_ident(name))
}

fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_')
}

fn random_password() -> String {
    rand::rng()
        .sample_iter(&rand::distr::Alphanumeric)
        .take(32)
        .map(char::from)
        .collect()
}

impl DatabaseUsers {
    pub async fn connect(namespace: impl Into<String>) -> Result<Self, kube::Error> {
        Ok(Self {
            client: kube::Client::try_default().await?,
            namespace: namespace.into(),
        })
    }

    /// Use an already-resolved client and namespace (multi-cluster routing).
    pub fn with_client(client: kube::Client, namespace: impl Into<String>) -> Self {
        Self {
            client,
            namespace: namespace.into(),
        }
    }

    fn secret_name(database: &str, name: &str) -> String {
        // Role names may contain underscores, but Secret names must be RFC 1123.
        format!("{database}-user-{}", name.replace('_', "-"))
    }

    async fn pod(&self, database: &str) -> Result<(Api<Pod>, String), String> {
        let pods: Api<Pod> = Api::namespaced(self.client.clone(), &self.namespace);
        let list = pods
            .list(&ListParams::default().labels(&format!("stratus.dev/database={database}")))
            .await
            .map_err(|error| error.to_string())?;

        let pod = list
            .items
            .into_iter()
            .find(|pod| pod.status.as_ref().and_then(|status| status.phase.as_deref()) == Some("Running"))
            .and_then(|pod| pod.metadata.name)
            .ok_or_else(|| format!("database {database} has no running pod"))?;

        Ok((pods, pod))
    }

    async fn exec(&self, database: &str, sql: &str) -> Result<String, String> {
        let (pods, pod) = self.pod(database).await?;
        let mut attached = pods
            .exec(
                &pod,
                [
                    "psql",
                    "-U",
                    "stratus",
                    "-d",
                    "stratus",
                    "-v",
                    "ON_ERROR_STOP=1",
                    "-tAc",
                    sql,
                ],
                &AttachParams {
                    container: Some("postgres".to_string()),
                    stdout: true,
                    stderr: true,
                    ..Default::default()
                },
            )
            .await
            .map_err(|error| error.to_string())?;

        let status = attached.take_status();
        let mut stdout = String::new();
        if let Some(mut reader) = attached.stdout() {
            reader
                .read_to_string(&mut stdout)
                .await
                .map_err(|error| error.to_string())?;
        }
        let mut stderr = String::new();
        if let Some(mut reader) = attached.stderr() {
            reader
                .read_to_string(&mut stderr)
                .await
                .map_err(|error| error.to_string())?;
        }
        let exit = match status {
            Some(status) => status
                .await
                .and_then(|status| status.status)
                .unwrap_or_else(|| "Success".to_string()),
            None => "Success".to_string(),
        };
        attached.join().await.map_err(|error| error.to_string())?;

        if exit != "Success" {
            return Err(format!("psql failed: {stderr}"));
        }

        Ok(stdout.trim().to_string())
    }

    pub async fn list(&self, database: &str) -> Result<Vec<Value>, String> {
        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &self.namespace);
        let list = secrets
            .list(&ListParams::default().labels(&format!(
                "stratus.dev/database={database},stratus.dev/component=database-user"
            )))
            .await
            .map_err(|error| error.to_string())?;

        Ok(list
            .items
            .into_iter()
            .map(|secret| {
                let name = secret
                    .metadata
                    .labels
                    .as_ref()
                    .and_then(|labels| labels.get("stratus.dev/database-user"))
                    .cloned()
                    .unwrap_or_default();
                let data = secret.data.unwrap_or_default();
                let value = |key: &str| {
                    data.get(key)
                        .map(|ByteString(bytes)| String::from_utf8_lossy(bytes).to_string())
                        .unwrap_or_default()
                };
                let privileges = secret
                    .metadata
                    .annotations
                    .and_then(|annotations| annotations.get("stratus.dev/privileges").cloned())
                    .unwrap_or_else(|| "read-only".to_string());

                json!({
                    "name": name,
                    "privileges": privileges,
                    "url": value("url"),
                    "created_at": secret.metadata.creation_timestamp.map(|time| time.0.to_string()),
                })
            })
            .collect())
    }

    pub async fn create(&self, database: &str, name: &str, privileges: Privileges) -> Result<Value, String> {
        let password = random_password();
        let sql = role_sql(name, &password, privileges);
        self.exec(database, &sql).await?;

        let namespace = self.namespace.clone();
        let url = format!("postgres://{name}:{password}@{database}.{namespace}.svc.cluster.local:5432/stratus");
        let secret = Secret {
            metadata: k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta {
                name: Some(Self::secret_name(database, name)),
                namespace: Some(namespace),
                labels: Some(BTreeMap::from([
                    ("stratus.dev/database".to_string(), database.to_string()),
                    ("stratus.dev/component".to_string(), "database-user".to_string()),
                    ("stratus.dev/database-user".to_string(), name.to_string()),
                ])),
                annotations: Some(BTreeMap::from([(
                    "stratus.dev/privileges".to_string(),
                    privileges.as_str().to_string(),
                )])),
                ..Default::default()
            },
            string_data: Some(BTreeMap::from([
                ("username".to_string(), name.to_string()),
                ("password".to_string(), password.clone()),
                ("url".to_string(), url.clone()),
            ])),
            type_: Some("Opaque".to_string()),
            ..Default::default()
        };

        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &self.namespace);
        secrets
            .patch(
                &Self::secret_name(database, name),
                &PatchParams::apply("stratus-control-plane").force(),
                &Patch::Apply(secret),
            )
            .await
            .map_err(|error| error.to_string())?;

        audit::record(
            "database_user.created",
            "database",
            database,
            json!({ "user": name, "privileges": privileges.as_str() }),
        )
        .await;

        Ok(json!({
            "name": name,
            "privileges": privileges.as_str(),
            "url": url,
        }))
    }

    pub async fn rotate(&self, database: &str, name: &str) -> Result<Value, String> {
        if !valid_name(name) {
            return Err("invalid database user name".to_string());
        }

        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &self.namespace);
        let secret_name = Self::secret_name(database, name);
        let secret = secrets
            .get(&secret_name)
            .await
            .map_err(|_| format!("database user {name} was not found"))?;
        let privileges = secret
            .metadata
            .annotations
            .as_ref()
            .and_then(|annotations| annotations.get("stratus.dev/privileges"))
            .and_then(|value| Privileges::parse(value))
            .unwrap_or(Privileges::ReadOnly);

        let password = random_password();
        self.exec(database, &rotation_sql(name, &password)).await?;

        let namespace = self.namespace.clone();
        let url = format!("postgres://{name}:{password}@{database}.{namespace}.svc.cluster.local:5432/stratus");
        secrets
            .patch(
                &secret_name,
                &PatchParams::default(),
                &Patch::Merge(json!({
                    "stringData": {
                        "password": password,
                        "url": url,
                    }
                })),
            )
            .await
            .map_err(|error| error.to_string())?;

        audit::record(
            "database_user.rotated",
            "database",
            database,
            json!({ "user": name, "privileges": privileges.as_str() }),
        )
        .await;

        Ok(json!({
            "name": name,
            "privileges": privileges.as_str(),
            "url": url,
        }))
    }

    pub async fn delete(&self, database: &str, name: &str) -> Result<(), String> {
        let quoted = quote_ident(name);
        self.exec(
            database,
            &format!("DROP OWNED BY {quoted}; DROP ROLE IF EXISTS {quoted}"),
        )
        .await?;

        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &self.namespace);
        let _ = secrets
            .delete(&Self::secret_name(database, name), &DeleteParams::default())
            .await;

        audit::record("database_user.deleted", "database", database, json!({ "user": name })).await;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_role_sql_with_the_right_grants() {
        let read = role_sql("reader", "secret", Privileges::ReadOnly);
        assert!(read.contains("GRANT SELECT ON ALL TABLES"));
        assert!(!read.contains("INSERT"));

        let write = role_sql("writer", "secret", Privileges::ReadWrite);
        assert!(write.contains("INSERT, UPDATE, DELETE"));
        assert!(write.contains("ALL SEQUENCES"));
    }

    #[test]
    fn makes_valid_secret_names_from_role_names() {
        assert_eq!(
            DatabaseUsers::secret_name("rotate-lab", "lab_user"),
            "rotate-lab-user-lab-user"
        );
        assert_eq!(DatabaseUsers::secret_name("db", "reader"), "db-user-reader");
    }

    #[test]
    fn rotates_role_passwords_in_place() {
        let sql = rotation_sql("reader", "NewPass123");

        assert!(sql.starts_with("ALTER ROLE \"reader\""));
        assert!(sql.contains("PASSWORD 'NewPass123'"));
        assert!(!sql.contains("CREATE ROLE"));
    }

    #[test]
    fn validates_names_and_privileges() {
        assert!(valid_name("reader_1"));
        assert!(!valid_name("Reader"));
        assert!(!valid_name("drop;"));
        assert_eq!(Privileges::parse("read-only"), Some(Privileges::ReadOnly));
        assert_eq!(Privileges::parse("read-write"), Some(Privileges::ReadWrite));
        assert_eq!(Privileges::parse("admin"), None);
    }
}
