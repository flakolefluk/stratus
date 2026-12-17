//! Per-preview Postgres branches on the base environment's database server.
//!
//! A branch is a copied database (`{base}_pr_{number}`) created by a Kubernetes
//! Job that streams `pg_dump` into the new database. Deleting the preview drops
//! the database with another Job.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use k8s_openapi::api::batch::v1::{Job, JobSpec};
use k8s_openapi::api::core::v1::{Container, PodSpec, PodTemplateSpec};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use kube::api::{Api, Patch, PatchParams};
use serde_json::json;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchUrl {
    pub user: String,
    pub password: String,
    pub host: String,
    pub port: String,
    pub database: String,
}

impl BranchUrl {
    pub fn parse(url: &str) -> Option<Self> {
        let rest = url
            .strip_prefix("postgres://")
            .or_else(|| url.strip_prefix("postgresql://"))?;
        let (auth, rest) = rest.split_once('@')?;
        let (user, password) = auth.split_once(':').unwrap_or((auth, ""));
        let (host_port, database) = rest.rsplit_once('/')?;
        let (host, port) = host_port.split_once(':').unwrap_or((host_port, "5432"));

        Some(Self {
            user: user.to_string(),
            password: password.to_string(),
            host: host.to_string(),
            port: port.to_string(),
            database: database.split('?').next().unwrap_or(database).to_string(),
        })
    }

    pub fn with_database(&self, database: &str) -> String {
        format!(
            "postgres://{}:{}@{}:{}/{}",
            self.user, self.password, self.host, self.port, database
        )
    }
}

/// `siren_pr_7`, truncated so it fits Postgres' 63-byte identifier limit.
pub fn branch_database(base: &str, pull_request: i64) -> String {
    branch_name(base, &format!("_pr_{pull_request}"))
}

/// A new branch generation, e.g. `siren_pr_7_1796500000`.
pub fn branch_database_generation(base: &str, pull_request: i64) -> String {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();

    branch_name(base, &format!("_pr_{pull_request}_{stamp}"))
}

fn branch_name(base: &str, suffix: &str) -> String {
    let keep = 63usize.saturating_sub(suffix.len());
    let base = base.chars().take(keep).collect::<String>();

    format!("{base}{suffix}")
}

fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub struct PreviewBranches {
    client: kube::Client,
    namespace: String,
}

impl PreviewBranches {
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

    fn jobs(&self) -> Api<Job> {
        Api::namespaced(self.client.clone(), &self.namespace)
    }

    /// Copy the base database into a branch if the branch does not exist yet.
    pub async fn create(&self, preview: &str, base_url: &str, database: &str) -> Result<(), String> {
        let url = BranchUrl::parse(base_url).ok_or_else(|| "invalid base DATABASE_URL".to_string())?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let name = format!("{preview}-db-branch-{stamp}");
        let exists = quote(&format!("select 1 from pg_database where datname = '{database}'"));
        let statement = format!(
            "export PGPASSWORD={password};\n\
             if psql -h {host} -p {port} -U {user} -d postgres -tAc {exists} | grep -q 1; then\n\
               echo 'branch exists';\n\
             else\n\
               createdb -h {host} -p {port} -U {user} {database} &&\n\
               pg_dump -h {host} -p {port} -U {user} --no-owner --no-acl {base} | psql -h {host} -p {port} -U {user} -d {database};\n\
             fi",
            password = quote(&url.password),
            host = url.host,
            port = url.port,
            user = url.user,
            database = quote(database),
            base = quote(&url.database),
            exists = exists,
        );

        self.apply_job(&name, preview, statement, Some(300)).await
    }

    /// Drop a branch database after a preview is deleted.
    pub async fn drop_branch(&self, preview: &str, branch_url: &str) -> Result<(), String> {
        let url = BranchUrl::parse(branch_url).ok_or_else(|| "invalid branch DATABASE_URL".to_string())?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let name = format!("{preview}-db-drop-{stamp}");
        let statement = format!(
            "export PGPASSWORD={}; dropdb -h {} -p {} -U {} --force --if-exists {}",
            quote(&url.password),
            url.host,
            url.port,
            url.user,
            quote(&url.database),
        );

        self.apply_job(&name, preview, statement, Some(300)).await
    }

    async fn apply_job(&self, name: &str, preview: &str, statement: String, ttl: Option<i32>) -> Result<(), String> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        let job = Job {
            metadata: ObjectMeta {
                name: Some(name.to_string()),
                namespace: Some(self.namespace.clone()),
                labels: Some(BTreeMap::from([
                    ("stratus.dev/preview".to_string(), preview.to_string()),
                    ("stratus.dev/database-branch".to_string(), "true".to_string()),
                ])),
                annotations: Some(BTreeMap::from([("stratus.dev/started".to_string(), stamp.to_string())])),
                ..Default::default()
            },
            spec: Some(JobSpec {
                backoff_limit: Some(2),
                ttl_seconds_after_finished: ttl,
                template: PodTemplateSpec {
                    metadata: Some(ObjectMeta {
                        labels: Some(BTreeMap::from([(
                            "stratus.dev/preview".to_string(),
                            preview.to_string(),
                        )])),
                        ..Default::default()
                    }),
                    spec: Some(PodSpec {
                        restart_policy: Some("Never".to_string()),
                        containers: vec![Container {
                            name: "branch".to_string(),
                            image: Some("pgvector/pgvector:pg17".to_string()),
                            command: Some(vec!["sh".to_string(), "-c".to_string(), statement]),
                            ..Default::default()
                        }],
                        ..Default::default()
                    }),
                },
                ..Default::default()
            }),
            ..Default::default()
        };

        let jobs = self.jobs();

        if let Some(existing) = jobs.get_opt(name).await.map_err(|error| error.to_string())? {
            let current = existing
                .metadata
                .annotations
                .as_ref()
                .and_then(|annotations| annotations.get("stratus.dev/started"))
                .cloned();
            let desired = job
                .metadata
                .annotations
                .as_ref()
                .and_then(|annotations| annotations.get("stratus.dev/started"))
                .cloned();

            if current != desired {
                jobs.delete(name, &Default::default())
                    .await
                    .map_err(|error| error.to_string())?;
            }
        }

        jobs.patch(
            name,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(job),
        )
        .await
        .map_err(|error| error.to_string())?;

        Ok(())
    }
}

/// Resolve the base environment's `DATABASE_URL`.
///
/// Explicit `spec.env` wins over injected secrets. Otherwise follow the
/// operator's `envFrom` order (organization, attached resources, environment
/// secret — later sources override earlier ones).
pub fn resolve_database_url(explicit: Option<&str>, env_from: &[BTreeMap<String, String>]) -> Option<String> {
    let non_empty = |value: &str| {
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_string())
    };
    if let Some(url) = explicit.and_then(non_empty) {
        return Some(url);
    }

    let mut resolved = None;
    for values in env_from {
        if let Some(url) = values.get("DATABASE_URL").and_then(|value| non_empty(value)) {
            resolved = Some(url);
        }
    }
    resolved
}

/// Read the base environment's explicit variables and attached secret sources
/// in the same precedence order the operator injects them into pods.
pub async fn base_database_url(
    scope: &crate::services::clusters::ResourceScope,
    base_name: &str,
    base_spec: &serde_json::Value,
) -> Option<String> {
    let variables = crate::services::environments::variables_from_spec(base_spec);
    let explicit = variables.get("DATABASE_URL").map(String::as_str);
    if explicit.is_some_and(|url| !url.trim().is_empty()) {
        return resolve_database_url(explicit, &[]);
    }

    let secrets = scope.secrets();
    let mut sources = Vec::new();
    if let Some(organization) = base_spec
        .get("organization")
        .and_then(serde_json::Value::as_str)
        .filter(|organization| !organization.is_empty())
        && let Ok(values) = secrets
            .values_named(&crate::services::secrets::org_secret_name(organization))
            .await
    {
        sources.push(values);
    }
    if let Some(resources) = base_spec.get("resources").and_then(serde_json::Value::as_array) {
        for resource in resources.iter().filter_map(serde_json::Value::as_str) {
            if let Ok(values) = secrets.values_named(&format!("{resource}-env")).await {
                sources.push(values);
            }
        }
    }
    if let Ok(values) = secrets.values(base_name).await {
        sources.push(values);
    }

    resolve_database_url(explicit, &sources)
}

/// Whether a database name looks like a preview branch.
pub fn is_branch_database(database: &str) -> bool {
    database.contains("_pr_")
}

pub fn branch_payload(preview: &str, base: &BranchUrl, database: &str) -> serde_json::Value {
    json!({
        "preview": preview,
        "host": base.host,
        "database": database,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_postgres_urls() {
        let url = BranchUrl::parse("postgres://postgres:secret@stratus-postgres:5432/siren").unwrap();
        assert_eq!(url.host, "stratus-postgres");
        assert_eq!(url.port, "5432");
        assert_eq!(url.user, "postgres");
        assert_eq!(url.password, "secret");
        assert_eq!(url.database, "siren");
        assert_eq!(
            url.with_database("siren_pr_7"),
            "postgres://postgres:secret@stratus-postgres:5432/siren_pr_7"
        );
    }

    #[test]
    fn builds_branch_names_within_the_identifier_limit() {
        assert_eq!(branch_database("siren", 7), "siren_pr_7");
        let long = "a".repeat(80);
        assert!(branch_database(&long, 9).len() <= 63);
        assert!(branch_database(&long, 9).ends_with("_pr_9"));
    }

    #[test]
    fn resolves_database_url_from_explicit_and_injected_sources() {
        let resource = BTreeMap::from([(
            "DATABASE_URL".to_string(),
            "postgres://postgres:postgres@stratus-postgres:5432/phpe2e".to_string(),
        )]);
        let environment = BTreeMap::from([(
            "DATABASE_URL".to_string(),
            "postgres://postgres:postgres@stratus-postgres:5432/override".to_string(),
        )]);
        let blank = BTreeMap::from([("DATABASE_URL".to_string(), "   ".to_string())]);

        assert_eq!(
            resolve_database_url(Some("postgres://explicit/db"), &[resource.clone()]).as_deref(),
            Some("postgres://explicit/db")
        );
        assert_eq!(
            resolve_database_url(None, &[blank, resource.clone()]).as_deref(),
            Some("postgres://postgres:postgres@stratus-postgres:5432/phpe2e")
        );
        assert_eq!(
            resolve_database_url(None, &[resource, environment]).as_deref(),
            Some("postgres://postgres:postgres@stratus-postgres:5432/override")
        );
        assert_eq!(resolve_database_url(Some(" "), &[]), None);
    }
}
