//! On-demand Postgres backups as Kubernetes Jobs.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use k8s_openapi::api::batch::v1::{CronJob, Job, JobSpec};
use k8s_openapi::api::core::v1::{
    Container, EmptyDirVolumeSource, EnvVar, EnvVarSource, PersistentVolumeClaim, PersistentVolumeClaimSpec,
    PersistentVolumeClaimVolumeSource, Pod, PodSecurityContext, PodSpec, PodTemplateSpec, SecretKeySelector, Volume,
    VolumeMount, VolumeResourceRequirements,
};
use k8s_openapi::apimachinery::pkg::api::resource::Quantity;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use kube::api::{Api, AttachParams, DeleteParams, ListParams, LogParams, Patch, PatchParams};
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::io::AsyncReadExt;

use crate::models::{Application, Organization};
use crate::services::audit;
use crate::services::resources::ResourceTarget;

pub struct BackupTarget {
    client: kube::Client,
    namespace: String,
}

fn mysql_image() -> String {
    std::env::var("STRATUS_MYSQL_IMAGE").unwrap_or_else(|_| "mysql:8.4".to_string())
}

/// MySQL needs both the app and root passwords for dump/restore/verify.
fn mysql_credentials(database: &str) -> Vec<EnvVar> {
    let secret = format!("{database}-credentials");
    ["MYSQL_PASSWORD", "MYSQL_ROOT_PASSWORD"]
        .into_iter()
        .map(|name| EnvVar {
            name: name.to_string(),
            value_from: Some(EnvVarSource {
                secret_key_ref: Some(SecretKeySelector {
                    key: "password".to_string(),
                    name: secret.clone(),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        })
        .collect()
}

impl BackupTarget {
    async fn engine(&self, database: &str) -> Result<String, String> {
        let resources = ResourceTarget::with_client(self.client.clone(), self.namespace.clone());

        Ok(resources
            .get("Database", "databases", database)
            .await?
            .and_then(|object| {
                object
                    .pointer("/spec/engine")
                    .and_then(|engine| engine.as_str())
                    .map(ToString::to_string)
            })
            .unwrap_or_else(|| "postgres".to_string()))
    }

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

    /// Deleting a Job normally removes its pods, but background propagation
    /// can leave completed pods behind; remove them by their `job-name` label.
    async fn delete_job_pods(&self, job: &str) {
        let pods: Api<Pod> = Api::namespaced(self.client.clone(), &self.namespace);
        let Ok(list) = pods
            .list(&ListParams::default().labels(&format!("job-name={job}")))
            .await
        else {
            return;
        };

        for pod in list.items {
            if let Some(name) = pod.metadata.name {
                let _ = pods.delete(&name, &DeleteParams::default()).await;
            }
        }
    }

    fn storage(&self) -> PersistentVolumeClaim {
        PersistentVolumeClaim {
            metadata: ObjectMeta {
                name: Some("stratus-backups".to_string()),
                namespace: Some(self.namespace.clone()),
                ..Default::default()
            },
            spec: Some(PersistentVolumeClaimSpec {
                access_modes: Some(vec!["ReadWriteOnce".to_string()]),
                resources: Some(VolumeResourceRequirements {
                    requests: Some(BTreeMap::from([("storage".to_string(), Quantity("5Gi".to_string()))])),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    pub async fn create(&self, database: &str) -> Result<String, String> {
        let pvcs: Api<PersistentVolumeClaim> = Api::namespaced(self.client.clone(), &self.namespace);
        pvcs.patch(
            "stratus-backups",
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(self.storage()),
        )
        .await
        .map_err(|error| error.to_string())?;

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let name = format!("{database}-backup-{stamp}");
        let mysql = self.engine(database).await?.eq_ignore_ascii_case("mysql");

        let job = Job {
            metadata: ObjectMeta {
                name: Some(name.clone()),
                namespace: Some(self.namespace.clone()),
                labels: Some(BTreeMap::from([
                    ("stratus.dev/backup".to_string(), database.to_string()),
                    ("stratus.dev/database".to_string(), database.to_string()),
                ])),
                ..Default::default()
            },
            spec: Some(JobSpec {
                backoff_limit: Some(0),
                template: PodTemplateSpec {
                    metadata: Some(ObjectMeta {
                        labels: Some(BTreeMap::from([(
                            "stratus.dev/backup".to_string(),
                            database.to_string(),
                        )])),
                        ..Default::default()
                    }),
                    spec: Some(PodSpec {
                        restart_policy: Some("Never".to_string()),
                        containers: vec![if mysql {
                            Container {
                                name: "mysql-dump".to_string(),
                                image: Some(mysql_image()),
                                command: Some(vec![
                                    "sh".to_string(),
                                    "-c".to_string(),
                                    format!(
                                        "MYSQL_PWD=\"$MYSQL_PASSWORD\" exec mysqldump -h {database} -ustratus --single-transaction --no-tablespaces --routines --triggers stratus > /backups/{name}.sql"
                                    ),
                                ]),
                                env: Some(mysql_credentials(database)),
                                volume_mounts: Some(vec![VolumeMount {
                                    name: "backups".to_string(),
                                    mount_path: "/backups".to_string(),
                                    ..Default::default()
                                }]),
                                ..Default::default()
                            }
                        } else {
                            Container {
                                name: "pg-dump".to_string(),
                                image: Some("pgvector/pgvector:pg17".to_string()),
                                command: Some(vec![
                                    "sh".to_string(),
                                    "-c".to_string(),
                                    format!("pg_dump -h {database} -U stratus -d stratus -f /backups/{name}.sql"),
                                ]),
                                env: Some(vec![
                                    EnvVar {
                                        name: "PGPASSWORD".to_string(),
                                        value_from: Some(EnvVarSource {
                                            secret_key_ref: Some(SecretKeySelector {
                                                key: "password".to_string(),
                                                name: format!("{database}-credentials"),
                                                ..Default::default()
                                            }),
                                            ..Default::default()
                                        }),
                                        ..Default::default()
                                    },
                                    EnvVar {
                                        name: "PGDATABASE".to_string(),
                                        value: Some("stratus".to_string()),
                                        ..Default::default()
                                    },
                                    EnvVar {
                                        name: "PGUSER".to_string(),
                                        value: Some("stratus".to_string()),
                                        ..Default::default()
                                    },
                                ]),
                                volume_mounts: Some(vec![VolumeMount {
                                    name: "backups".to_string(),
                                    mount_path: "/backups".to_string(),
                                    ..Default::default()
                                }]),
                                ..Default::default()
                            }
                        }],
                        volumes: Some(vec![Volume {
                            name: "backups".to_string(),
                            persistent_volume_claim: Some(PersistentVolumeClaimVolumeSource {
                                claim_name: "stratus-backups".to_string(),
                                ..Default::default()
                            }),
                            ..Default::default()
                        }]),
                        ..Default::default()
                    }),
                },
                ..Default::default()
            }),
            ..Default::default()
        };

        let jobs: Api<Job> = Api::namespaced(self.client.clone(), &self.namespace);
        jobs.patch(
            &name,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(job),
        )
        .await
        .map_err(|error| error.to_string())?;

        let _ = self.cleanup(database).await;

        audit::record("backup.created", "database", database, json!({ "backup": name })).await;

        Ok(name)
    }

    pub async fn cleanup(&self, database: &str) -> Result<usize, String> {
        let mut configured = None;

        if let Ok(resources) = crate::services::resources::ResourceTarget::connect(self.namespace.clone()).await
            && let Ok(Some(database)) = resources.get("Database", "databases", database).await
        {
            configured = database
                .pointer("/spec/retention")
                .and_then(Value::as_u64)
                .map(|retention| retention as usize);
        }

        let retention = configured
            .or_else(|| {
                std::env::var("STRATUS_BACKUP_RETENTION")
                    .ok()
                    .and_then(|value| value.parse::<usize>().ok())
            })
            .unwrap_or(5)
            .clamp(1, 100);

        let jobs: Api<Job> = Api::namespaced(self.client.clone(), &self.namespace);
        let selector = format!("stratus.dev/backup={database}");
        let list = jobs
            .list(&ListParams::default().labels(&selector))
            .await
            .map_err(|error| error.to_string())?;

        let mut names = list
            .items
            .into_iter()
            .filter_map(|job| job.metadata.name)
            .collect::<Vec<_>>();
        names.sort_by(|left, right| right.cmp(left));

        let mut deleted = 0;
        for name in names.into_iter().skip(retention) {
            self.delete(&name).await?;
            deleted += 1;
        }

        Ok(deleted)
    }

    pub async fn delete_for_database(&self, database: &str) -> Result<usize, String> {
        let jobs: Api<Job> = Api::namespaced(self.client.clone(), &self.namespace);
        let selector = format!("stratus.dev/database={database}");
        let list = jobs
            .list(&ListParams::default().labels(&selector))
            .await
            .map_err(|error| error.to_string())?;

        let mut deleted = 0;
        for job in list.items {
            let Some(name) = job.metadata.name else {
                continue;
            };
            let backup = job
                .metadata
                .labels
                .as_ref()
                .and_then(|labels| labels.get("stratus.dev/backup"))
                .is_some();

            if backup {
                self.delete(&name).await?;
            } else {
                jobs.delete(&name, &Default::default())
                    .await
                    .map_err(|error| error.to_string())?;
                self.delete_job_pods(&name).await;
            }
            deleted += 1;
        }

        Ok(deleted)
    }

    pub async fn schedule(&self, database: &str) -> Result<Option<Value>, String> {
        let cronjobs: Api<CronJob> = Api::namespaced(self.client.clone(), &self.namespace);
        let name = format!("{database}-backups");

        let Some(cronjob) = cronjobs.get_opt(&name).await.map_err(|error| error.to_string())? else {
            return Ok(None);
        };

        let spec = cronjob.spec.unwrap_or_default();
        let status = cronjob.status.unwrap_or_default();

        Ok(Some(json!({
            "database": database,
            "schedule": spec.schedule,
            "suspended": spec.suspend.unwrap_or(false),
            "last_schedule_time": status.last_schedule_time,
            "last_successful_time": status.last_successful_time,
            "active": status.active.map(|active| active.into_iter().filter_map(|reference| reference.name).collect::<Vec<_>>()).unwrap_or_default(),
        })))
    }

    pub async fn download(&self, database: &str, backup: &str) -> Result<Vec<u8>, String> {
        let jobs: Api<Job> = Api::namespaced(self.client.clone(), &self.namespace);
        let job = jobs
            .get_opt(backup)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("backup {backup} not found"))?;

        let owner = job
            .metadata
            .labels
            .as_ref()
            .and_then(|labels| labels.get("stratus.dev/database"))
            .map(String::as_str)
            .unwrap_or_default();

        if owner != database {
            return Err(format!("backup {backup} does not belong to database {database}"));
        }

        let pvcs: Api<PersistentVolumeClaim> = Api::namespaced(self.client.clone(), &self.namespace);
        pvcs.patch(
            "stratus-backups",
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(self.storage()),
        )
        .await
        .map_err(|error| error.to_string())?;

        let pods: Api<Pod> = Api::namespaced(self.client.clone(), &self.namespace);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
            % 1_000_000;
        let base = if backup.len() > 45 { &backup[..45] } else { backup };
        let pod_name = format!("{base}-reader-{stamp}");

        let pod = Pod {
            metadata: ObjectMeta {
                name: Some(pod_name.clone()),
                namespace: Some(self.namespace.clone()),
                labels: Some(BTreeMap::from([(
                    "stratus.dev/backup-reader".to_string(),
                    backup.to_string(),
                )])),
                ..Default::default()
            },
            spec: Some(PodSpec {
                restart_policy: Some("Never".to_string()),
                containers: vec![Container {
                    name: "reader".to_string(),
                    image: Some("pgvector/pgvector:pg17".to_string()),
                    command: Some(vec!["sleep".to_string(), "600".to_string()]),
                    volume_mounts: Some(vec![VolumeMount {
                        name: "backups".to_string(),
                        mount_path: "/backups".to_string(),
                        ..Default::default()
                    }]),
                    ..Default::default()
                }],
                volumes: Some(vec![Volume {
                    name: "backups".to_string(),
                    persistent_volume_claim: Some(PersistentVolumeClaimVolumeSource {
                        claim_name: "stratus-backups".to_string(),
                        ..Default::default()
                    }),
                    ..Default::default()
                }]),
                ..Default::default()
            }),
            ..Default::default()
        };

        pods.create(&Default::default(), &pod)
            .await
            .map_err(|error| error.to_string())?;

        let mut running = false;
        for _ in 0..60 {
            if let Ok(Some(pod)) = pods.get_opt(&pod_name).await
                && pod.status.as_ref().and_then(|status| status.phase.as_deref()) == Some("Running")
            {
                running = true;
                break;
            }

            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }

        if !running {
            let _ = pods.delete(&pod_name, &Default::default()).await;
            return Err("backup reader pod did not start".to_string());
        }

        let path = format!("/backups/{backup}.sql");
        let mut attached = pods
            .exec(
                &pod_name,
                ["cat", path.as_str()],
                &AttachParams {
                    container: Some("reader".to_string()),
                    stdout: true,
                    stderr: false,
                    ..Default::default()
                },
            )
            .await
            .map_err(|error| error.to_string())?;

        let mut stdout = attached
            .stdout()
            .ok_or_else(|| "reader produced no stdout".to_string())?;
        let mut bytes = Vec::new();
        stdout
            .read_to_end(&mut bytes)
            .await
            .map_err(|error| error.to_string())?;
        let _ = attached.join().await;

        let _ = pods.delete(&pod_name, &Default::default()).await;

        if bytes.is_empty() {
            return Err(format!("backup file for {backup} is empty"));
        }

        Ok(bytes)
    }

    /// Recover a copy of the database as of `to_time` using a base backup and
    /// the archived WAL, then dump it into `target` on the live server.
    pub async fn restore_to_time(
        &self,
        database: &str,
        target: &str,
        to_time: String,
        epoch: i64,
    ) -> Result<String, String> {
        if self.engine(database).await?.eq_ignore_ascii_case("mysql") {
            return Err("point-in-time restore is not available for bundled MySQL".to_string());
        }

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let name = format!("{database}-pitr-{stamp}");

        let script = format!(
            r#"set -e
DB={database}
BASE=""
for d in $(ls -1d /archive/base/"$DB"/* 2>/dev/null | sort -n); do
  n=$(basename "$d")
  case "$n" in ''|*[!0-9]*) continue;; esac
  if [ "$n" -le "$EPOCH" ]; then BASE="$d"; fi
done
[ -n "$BASE" ] || {{ echo "no base backup at or before $TARGET_TIME"; exit 1; }}
echo "using base $BASE"
TARGET_TS=$(date -u -d "@$EPOCH" '+%Y-%m-%d %H:%M:%S+00')
D=/scratch/pgdata
mkdir -p "$D"
tar -xzf "$BASE/base.tar.gz" -C "$D"
mkdir -p "$D/pg_wal"
tar -xzf "$BASE/pg_wal.tar.gz" -C "$D/pg_wal"
{{
  echo "restore_command = 'cp /archive/wal/$DB/%f %p'"
  echo "recovery_target_time = '$TARGET_TS'"
  echo "recovery_target_action = 'promote'"
}} >> "$D/postgresql.auto.conf"
touch "$D/recovery.signal"
chmod 700 "$D"
pg_ctl -D "$D" -o "-p 5433 -c listen_addresses=127.0.0.1 -c unix_socket_directories=/scratch" -w start
state=""
for i in $(seq 1 180); do
  state=$(psql -h 127.0.0.1 -p 5433 -U stratus -d stratus -tAc 'select pg_is_in_recovery()' 2>/dev/null || true)
  [ "$state" = "f" ] && break
  sleep 1
done
[ "$state" = "f" ] || {{ echo "recovery did not promote"; exit 1; }}
createdb -h "$DB" -U stratus "$TARGET_DB"
pg_dump -h 127.0.0.1 -p 5433 -U stratus -d stratus | psql -q -h "$DB" -U stratus -d "$TARGET_DB"
pg_ctl -D "$D" -m immediate stop || true
echo "restored into $TARGET_DB"
"#
        );

        let job = Job {
            metadata: ObjectMeta {
                name: Some(name.clone()),
                namespace: Some(self.namespace.clone()),
                labels: Some(BTreeMap::from([("stratus.dev/pitr".to_string(), database.to_string())])),
                ..Default::default()
            },
            spec: Some(JobSpec {
                backoff_limit: Some(0),
                template: PodTemplateSpec {
                    metadata: Some(ObjectMeta {
                        labels: Some(BTreeMap::from([("stratus.dev/pitr".to_string(), database.to_string())])),
                        ..Default::default()
                    }),
                    spec: Some(PodSpec {
                        restart_policy: Some("Never".to_string()),
                        automount_service_account_token: Some(false),
                        security_context: Some(PodSecurityContext {
                            run_as_user: Some(999),
                            run_as_group: Some(999),
                            fs_group: Some(999),
                            ..Default::default()
                        }),
                        containers: vec![Container {
                            name: "pitr".to_string(),
                            image: Some("pgvector/pgvector:pg17".to_string()),
                            command: Some(vec!["sh".to_string(), "-c".to_string(), script]),
                            env: Some(vec![
                                EnvVar {
                                    name: "PGPASSWORD".to_string(),
                                    value_from: Some(EnvVarSource {
                                        secret_key_ref: Some(SecretKeySelector {
                                            key: "password".to_string(),
                                            name: format!("{database}-credentials"),
                                            ..Default::default()
                                        }),
                                        ..Default::default()
                                    }),
                                    ..Default::default()
                                },
                                EnvVar {
                                    name: "DB".to_string(),
                                    value: Some(database.to_string()),
                                    ..Default::default()
                                },
                                EnvVar {
                                    name: "TARGET_DB".to_string(),
                                    value: Some(target.to_string()),
                                    ..Default::default()
                                },
                                EnvVar {
                                    name: "TARGET_TIME".to_string(),
                                    value: Some(to_time),
                                    ..Default::default()
                                },
                                EnvVar {
                                    name: "EPOCH".to_string(),
                                    value: Some(epoch.to_string()),
                                    ..Default::default()
                                },
                            ]),
                            volume_mounts: Some(vec![
                                VolumeMount {
                                    name: "archive".to_string(),
                                    mount_path: "/archive".to_string(),
                                    read_only: Some(true),
                                    ..Default::default()
                                },
                                VolumeMount {
                                    name: "scratch".to_string(),
                                    mount_path: "/scratch".to_string(),
                                    ..Default::default()
                                },
                            ]),
                            ..Default::default()
                        }],
                        volumes: Some(vec![
                            Volume {
                                name: "archive".to_string(),
                                persistent_volume_claim: Some(PersistentVolumeClaimVolumeSource {
                                    claim_name: format!("{database}-wal"),
                                    ..Default::default()
                                }),
                                ..Default::default()
                            },
                            Volume {
                                name: "scratch".to_string(),
                                empty_dir: Some(EmptyDirVolumeSource::default()),
                                ..Default::default()
                            },
                        ]),
                        ..Default::default()
                    }),
                },
                ..Default::default()
            }),
            ..Default::default()
        };

        let jobs: Api<Job> = Api::namespaced(self.client.clone(), &self.namespace);
        jobs.patch(
            &name,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(job),
        )
        .await
        .map_err(|error| error.to_string())?;

        audit::record(
            "database.restored_to_time",
            "database",
            database,
            json!({ "restore": name, "target": target }),
        )
        .await;

        Ok(name)
    }

    /// Restore a dump into a scratch database, count its tables, and drop it.
    pub async fn verify(&self, database: &str, backup: &str) -> Result<Value, String> {
        let pvcs: Api<PersistentVolumeClaim> = Api::namespaced(self.client.clone(), &self.namespace);
        pvcs.patch(
            "stratus-backups",
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(self.storage()),
        )
        .await
        .map_err(|error| error.to_string())?;

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let name = format!("{backup}-verify-{stamp}");
        let drill = format!("drill_{stamp}");
        let mysql = self.engine(database).await?.eq_ignore_ascii_case("mysql");
        let script = if mysql {
            format!(
                "set -e\ntrap 'MYSQL_PWD=\"$MYSQL_ROOT_PASSWORD\" mysql -h {database} -uroot -e \"DROP DATABASE IF EXISTS {drill}\" || true' EXIT\n\
                 MYSQL_PWD=\"$MYSQL_ROOT_PASSWORD\" mysql -h {database} -uroot -e \"CREATE DATABASE {drill}\"\n\
                 MYSQL_PWD=\"$MYSQL_ROOT_PASSWORD\" mysql -h {database} -uroot {drill} < /backups/{backup}.sql\n\
                 echo STRATUS_DRILL_TABLES=$(MYSQL_PWD=\"$MYSQL_ROOT_PASSWORD\" mysql -h {database} -uroot -N -e \"select count(*) from information_schema.tables where table_schema='{drill}'\")"
            )
        } else {
            format!(
                "set -e\ntrap 'dropdb -h {database} -U stratus {drill} || true' EXIT\n\
                 createdb -h {database} -U stratus {drill}\n\
                 psql -v ON_ERROR_STOP=1 -h {database} -U stratus -d {drill} -f /backups/{backup}.sql\n\
                 echo STRATUS_DRILL_TABLES=$(psql -h {database} -U stratus -d {drill} -tAc \"select count(*) from information_schema.tables where table_schema='public'\")"
            )
        };
        let verify_container = if mysql { "mysql-verify" } else { "psql-verify" };
        let verify_image = if mysql {
            mysql_image()
        } else {
            "pgvector/pgvector:pg17".to_string()
        };
        let verify_env = if mysql {
            mysql_credentials(database)
        } else {
            vec![EnvVar {
                name: "PGPASSWORD".to_string(),
                value_from: Some(EnvVarSource {
                    secret_key_ref: Some(SecretKeySelector {
                        key: "password".to_string(),
                        name: format!("{database}-credentials"),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }]
        };

        let job = Job {
            metadata: ObjectMeta {
                name: Some(name.clone()),
                namespace: Some(self.namespace.clone()),
                labels: Some(BTreeMap::from([
                    ("stratus.dev/verify".to_string(), database.to_string()),
                    ("stratus.dev/database".to_string(), database.to_string()),
                ])),
                ..Default::default()
            },
            spec: Some(JobSpec {
                backoff_limit: Some(0),
                template: PodTemplateSpec {
                    metadata: Some(ObjectMeta {
                        labels: Some(BTreeMap::from([(
                            "stratus.dev/verify".to_string(),
                            database.to_string(),
                        )])),
                        ..Default::default()
                    }),
                    spec: Some(PodSpec {
                        restart_policy: Some("Never".to_string()),
                        containers: vec![Container {
                            name: verify_container.to_string(),
                            image: Some(verify_image),
                            command: Some(vec!["sh".to_string(), "-c".to_string(), script]),
                            env: Some(verify_env),
                            volume_mounts: Some(vec![VolumeMount {
                                name: "backups".to_string(),
                                mount_path: "/backups".to_string(),
                                ..Default::default()
                            }]),
                            ..Default::default()
                        }],
                        volumes: Some(vec![Volume {
                            name: "backups".to_string(),
                            persistent_volume_claim: Some(PersistentVolumeClaimVolumeSource {
                                claim_name: "stratus-backups".to_string(),
                                ..Default::default()
                            }),
                            ..Default::default()
                        }]),
                        ..Default::default()
                    }),
                },
                ..Default::default()
            }),
            ..Default::default()
        };

        let jobs: Api<Job> = Api::namespaced(self.client.clone(), &self.namespace);
        jobs.patch(
            &name,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(job),
        )
        .await
        .map_err(|error| error.to_string())?;

        let mut finished = false;
        for _ in 0..90 {
            if let Ok(Some(job)) = jobs.get_opt(&name).await {
                let status = job.status.unwrap_or_default();
                if status.succeeded.unwrap_or(0) > 0 {
                    finished = true;
                    break;
                }
                if status.failed.unwrap_or(0) > 0 {
                    let logs = self.job_logs(&name, verify_container).await.unwrap_or_default();
                    let _ = jobs.delete(&name, &DeleteParams::background()).await;
                    self.delete_job_pods(&name).await;
                    return Err(format!("backup verification failed: {logs}"));
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }

        if !finished {
            let _ = jobs.delete(&name, &DeleteParams::background()).await;
            self.delete_job_pods(&name).await;
            return Err("backup verification timed out".to_string());
        }

        let logs = self.job_logs(&name, verify_container).await.unwrap_or_default();
        let tables = logs
            .lines()
            .find_map(|line| line.trim().strip_prefix("STRATUS_DRILL_TABLES="))
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or(0);
        let _ = jobs.delete(&name, &DeleteParams::background()).await;
        self.delete_job_pods(&name).await;

        audit::record(
            "backup.verified",
            "database",
            database,
            json!({ "backup": backup, "tables": tables }),
        )
        .await;

        Ok(json!({ "backup": backup, "verified": true, "tables": tables }))
    }

    async fn job_logs(&self, job: &str, container: &str) -> Result<String, String> {
        let pods: Api<Pod> = Api::namespaced(self.client.clone(), &self.namespace);
        let list = pods
            .list(&ListParams::default().labels(&format!("job-name={job}")))
            .await
            .map_err(|error| error.to_string())?;
        let Some(pod) = list.items.first() else {
            return Ok(String::new());
        };
        let Some(name) = pod.metadata.name.clone() else {
            return Ok(String::new());
        };

        pods.logs(
            &name,
            &LogParams {
                container: Some(container.to_string()),
                ..Default::default()
            },
        )
        .await
        .map_err(|error| error.to_string())
    }

    pub async fn restore(&self, database: &str, backup: &str, target: Option<&str>) -> Result<String, String> {
        let connection = target.unwrap_or(database);
        let pvcs: Api<PersistentVolumeClaim> = Api::namespaced(self.client.clone(), &self.namespace);
        pvcs.patch(
            "stratus-backups",
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(self.storage()),
        )
        .await
        .map_err(|error| error.to_string())?;

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let name = format!("{backup}-restore-{stamp}");
        let mysql = self.engine(database).await?.eq_ignore_ascii_case("mysql");

        let container = if mysql {
            Container {
                name: "mysql-restore".to_string(),
                image: Some(mysql_image()),
                command: Some(vec![
                    "sh".to_string(),
                    "-c".to_string(),
                    format!(
                        "until MYSQL_PWD=\"$MYSQL_PASSWORD\" mysqladmin ping -h {connection} -ustratus --silent; do \
                           echo waiting for {connection}; sleep 2; \
                         done \
                         && MYSQL_PWD=\"$MYSQL_ROOT_PASSWORD\" mysql -h {connection} -uroot -e 'DROP DATABASE IF EXISTS stratus; CREATE DATABASE stratus;' \
                         && MYSQL_PWD=\"$MYSQL_ROOT_PASSWORD\" mysql -h {connection} -uroot stratus < /backups/{backup}.sql"
                    ),
                ]),
                env: Some(mysql_credentials(connection)),
                volume_mounts: Some(vec![VolumeMount {
                    name: "backups".to_string(),
                    mount_path: "/backups".to_string(),
                    ..Default::default()
                }]),
                ..Default::default()
            }
        } else {
            Container {
                name: "psql-restore".to_string(),
                image: Some("pgvector/pgvector:pg17".to_string()),
                command: Some(vec![
                    "sh".to_string(),
                    "-c".to_string(),
                    format!(
                        "until pg_isready -h {connection} -p 5432 -U stratus; do \
                           echo waiting for {connection}; sleep 2; \
                         done \
                         && psql -h {connection} -U stratus -d stratus -c 'DROP SCHEMA IF EXISTS public CASCADE; CREATE SCHEMA public;' \
                         && psql -v ON_ERROR_STOP=1 -h {connection} -U stratus -d stratus -f /backups/{backup}.sql"
                    ),
                ]),
                env: Some(vec![EnvVar {
                    name: "PGPASSWORD".to_string(),
                    value_from: Some(EnvVarSource {
                        secret_key_ref: Some(SecretKeySelector {
                            key: "password".to_string(),
                            name: format!("{connection}-credentials"),
                            ..Default::default()
                        }),
                        ..Default::default()
                    }),
                    ..Default::default()
                }]),
                volume_mounts: Some(vec![VolumeMount {
                    name: "backups".to_string(),
                    mount_path: "/backups".to_string(),
                    ..Default::default()
                }]),
                ..Default::default()
            }
        };

        let job = Job {
            metadata: ObjectMeta {
                name: Some(name.clone()),
                namespace: Some(self.namespace.clone()),
                labels: Some(BTreeMap::from([
                    ("stratus.dev/restore".to_string(), database.to_string()),
                    ("stratus.dev/database".to_string(), database.to_string()),
                    ("stratus.dev/restore-target".to_string(), connection.to_string()),
                ])),
                ..Default::default()
            },
            spec: Some(JobSpec {
                backoff_limit: Some(0),
                template: PodTemplateSpec {
                    metadata: Some(ObjectMeta {
                        labels: Some(BTreeMap::from([(
                            "stratus.dev/restore".to_string(),
                            database.to_string(),
                        )])),
                        ..Default::default()
                    }),
                    spec: Some(PodSpec {
                        restart_policy: Some("Never".to_string()),
                        containers: vec![container],
                        volumes: Some(vec![Volume {
                            name: "backups".to_string(),
                            persistent_volume_claim: Some(PersistentVolumeClaimVolumeSource {
                                claim_name: "stratus-backups".to_string(),
                                ..Default::default()
                            }),
                            ..Default::default()
                        }]),
                        ..Default::default()
                    }),
                },
                ..Default::default()
            }),
            ..Default::default()
        };

        let jobs: Api<Job> = Api::namespaced(self.client.clone(), &self.namespace);
        jobs.patch(
            &name,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(job),
        )
        .await
        .map_err(|error| error.to_string())?;

        audit::record(
            "backup.restored",
            "database",
            database,
            json!({ "backup": backup, "restore": name, "target": connection }),
        )
        .await;

        Ok(name)
    }

    /// Fail unless the backup Job finished successfully.
    pub async fn ready(&self, backup: &str) -> Result<(), String> {
        let jobs: Api<Job> = Api::namespaced(self.client.clone(), &self.namespace);
        let Some(job) = jobs.get_opt(backup).await.map_err(|error| error.to_string())? else {
            return Err(format!("backup {backup} not found"));
        };
        let status = job.status.unwrap_or_default();

        if status.succeeded.unwrap_or(0) > 0 {
            return Ok(());
        }
        if status.failed.unwrap_or(0) > 0 {
            return Err(format!("backup {backup} failed; create a new backup"));
        }

        Err(format!("backup {backup} has not finished yet"))
    }

    /// Copy a finished dump to an attached S3 bucket as
    /// `backups/<database>/<backup>.sql`.
    pub async fn upload(&self, database: &str, backup: &str, bucket: &str) -> Result<String, String> {
        let jobs: Api<Job> = Api::namespaced(self.client.clone(), &self.namespace);
        let Some(job) = jobs.get_opt(backup).await.map_err(|error| error.to_string())? else {
            return Err(format!("backup {backup} not found"));
        };
        let status = job.status.unwrap_or_default();
        if status.succeeded.unwrap_or(0) == 0 {
            return Err(if status.failed.unwrap_or(0) > 0 {
                format!("backup {backup} failed; create a new backup")
            } else {
                format!("backup {backup} has not finished yet")
            });
        }

        let bytes = self.download(database, backup).await?;
        let target = crate::services::s3::S3Target::connect(&self.namespace, bucket).await?;
        let key = format!("backups/{database}/{backup}.sql");

        target.put(&key, bytes, "application/sql").await?;

        crate::services::audit::record(
            "backup.uploaded",
            "database",
            database,
            serde_json::json!({ "backup": backup, "bucket": bucket, "key": key }),
        )
        .await;

        Ok(key)
    }

    pub async fn list(&self, database: &str) -> Result<Vec<Value>, String> {
        let jobs: Api<Job> = Api::namespaced(self.client.clone(), &self.namespace);
        let selector = format!("stratus.dev/backup={database}");
        let list = jobs
            .list(&ListParams::default().labels(&selector))
            .await
            .map_err(|error| error.to_string())?;

        let mut backups = list
            .items
            .into_iter()
            .map(|job| {
                let name = job.metadata.name.unwrap_or_default();
                let status = job.status.unwrap_or_default();
                let state = if status.succeeded.unwrap_or(0) > 0 {
                    "succeeded"
                } else if status.failed.unwrap_or(0) > 0 {
                    "failed"
                } else {
                    "running"
                };

                json!({
                    "name": name,
                    "status": state,
                    "started_at": job.metadata.creation_timestamp.map(|time| time.0.to_rfc3339()),
                })
            })
            .collect::<Vec<_>>();

        backups.sort_by(|left, right| {
            right["name"]
                .as_str()
                .unwrap_or("")
                .cmp(left["name"].as_str().unwrap_or(""))
        });

        Ok(backups)
    }

    pub async fn delete(&self, name: &str) -> Result<(), String> {
        let jobs: Api<Job> = Api::namespaced(self.client.clone(), &self.namespace);

        if jobs.get_opt(name).await.map_err(|error| error.to_string())?.is_none() {
            return Ok(());
        }

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let cleanup_name = format!("{name}-cleanup-{stamp}");

        let cleanup = Job {
            metadata: ObjectMeta {
                name: Some(cleanup_name.clone()),
                namespace: Some(self.namespace.clone()),
                labels: Some(BTreeMap::from([("stratus.dev/cleanup".to_string(), name.to_string())])),
                ..Default::default()
            },
            spec: Some(JobSpec {
                backoff_limit: Some(0),
                ttl_seconds_after_finished: Some(60),
                template: PodTemplateSpec {
                    spec: Some(PodSpec {
                        restart_policy: Some("Never".to_string()),
                        containers: vec![Container {
                            name: "cleanup".to_string(),
                            image: Some("pgvector/pgvector:pg17".to_string()),
                            command: Some(vec![
                                "sh".to_string(),
                                "-c".to_string(),
                                format!("rm -f /backups/{name}.sql"),
                            ]),
                            volume_mounts: Some(vec![VolumeMount {
                                name: "backups".to_string(),
                                mount_path: "/backups".to_string(),
                                ..Default::default()
                            }]),
                            ..Default::default()
                        }],
                        volumes: Some(vec![Volume {
                            name: "backups".to_string(),
                            persistent_volume_claim: Some(PersistentVolumeClaimVolumeSource {
                                claim_name: "stratus-backups".to_string(),
                                ..Default::default()
                            }),
                            ..Default::default()
                        }]),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                ..Default::default()
            }),
            ..Default::default()
        };

        jobs.patch(
            &cleanup_name,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(cleanup),
        )
        .await
        .map_err(|error| error.to_string())?;

        jobs.delete(name, &Default::default())
            .await
            .map_err(|error| error.to_string())?;
        self.delete_job_pods(name).await;

        audit::record("backup.deleted", "backup", name, json!({})).await;

        Ok(())
    }
}

/// Describe why a database's most recent backup needs attention.
///
/// Returns `None` while the latest backup is still running, when no backup
/// exists, or when the latest success is within `stale_hours`.
pub fn backup_alert(database: &str, backups: &[Value], now: OffsetDateTime, stale_hours: i64) -> Option<Value> {
    let latest = backups.first()?;
    let name = latest.get("name").and_then(Value::as_str).unwrap_or_default();

    match latest.get("status").and_then(Value::as_str).unwrap_or_default() {
        "failed" => Some(json!({
            "database": database,
            "state": "failed",
            "backup": name,
            "message": "the most recent backup failed",
        })),
        "succeeded" => {
            let started = latest.get("started_at").and_then(Value::as_str)?;
            let started = OffsetDateTime::parse(started, &Rfc3339).ok()?;
            let age_hours = (now - started).whole_hours();

            (age_hours >= stale_hours).then(|| {
                json!({
                    "database": database,
                    "state": "stale",
                    "backup": name,
                    "age_hours": age_hours,
                    "message": format!("the most recent backup is {age_hours}h old"),
                })
            })
        }
        _ => None,
    }
}

/// Email organizations whose databases have failed or stale backups.
pub async fn send_alerts() -> Result<usize, String> {
    let namespace = std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string());
    let resources = ResourceTarget::connect(namespace.clone())
        .await
        .map_err(|error| error.to_string())?;
    let backups = BackupTarget::connect(namespace)
        .await
        .map_err(|error| error.to_string())?;
    let stale_hours = std::env::var("STRATUS_BACKUP_STALE_HOURS")
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(48);
    let applications = Application::query().get().await.map_err(|error| error.to_string())?;
    let organizations = Organization::query().get().await.map_err(|error| error.to_string())?;
    let now = OffsetDateTime::now_utc();
    let mut grouped: BTreeMap<String, (String, String, Vec<Value>)> = BTreeMap::new();

    for database in resources.list_all("Database", "databases").await? {
        let Some(name) = database.get("name").and_then(Value::as_str) else {
            continue;
        };
        let Some(slug) = database.pointer("/spec/application").and_then(Value::as_str) else {
            continue;
        };
        let Some(application) = applications.iter().find(|application| application.slug == slug) else {
            continue;
        };
        let Some(organization) = organizations
            .iter()
            .find(|organization| organization.id == application.organization_id)
        else {
            continue;
        };
        let Some(email) = organization.notification_email.clone() else {
            continue;
        };

        let listed = backups.list(name).await.unwrap_or_default();
        let Some(alert) = backup_alert(name, &listed, now, stale_hours) else {
            continue;
        };

        grouped
            .entry(email)
            .or_insert_with(|| (organization.name.clone(), organization.slug.clone(), Vec::new()))
            .2
            .push(alert);
    }

    let mut sent = 0;
    for (email, (organization, slug, alerts)) in grouped {
        match laravel::mail::to(&email)
            .send(crate::mail::BackupAlertMail {
                organization,
                alerts: alerts.clone(),
            })
            .await
        {
            Ok(_) => {
                sent += 1;
                audit::record(
                    "backup.alert_sent",
                    "organization",
                    &slug,
                    json!({ "alerts": alerts.len() }),
                )
                .await;
            }
            Err(error) => {
                tracing::warn!(%error, organization = %slug, "backup alert failed");
            }
        }
    }

    Ok(sent)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn backup(status: &str, started_at: Option<&str>) -> Value {
        json!({
            "name": "siren-db-backup-1765000000",
            "status": status,
            "started_at": started_at,
        })
    }

    #[test]
    fn flags_failed_latest_backup() {
        let now = OffsetDateTime::now_utc();
        let alert = backup_alert("siren-db", &[backup("failed", None)], now, 48).expect("alert");

        assert_eq!(alert["state"], "failed");
        assert_eq!(alert["database"], "siren-db");
    }

    #[test]
    fn flags_stale_success_but_not_fresh_or_running() {
        let now = OffsetDateTime::now_utc();
        let fresh = (now - time::Duration::hours(2)).format(&Rfc3339).unwrap();
        let old = (now - time::Duration::hours(72)).format(&Rfc3339).unwrap();

        assert!(backup_alert("db", &[backup("succeeded", Some(&fresh))], now, 48).is_none());
        assert!(backup_alert("db", &[backup("running", Some(&old))], now, 48).is_none());
        assert!(backup_alert("db", &[], now, 48).is_none());

        let alert = backup_alert("db", &[backup("succeeded", Some(&old))], now, 48).expect("alert");
        assert_eq!(alert["state"], "stale");
        assert_eq!(alert["age_hours"], 72);
    }
}
