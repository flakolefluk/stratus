# Operator

Rust Kubernetes operator (`kube-rs`).

- `src/crd.rs` — CRDs: `App`, `Environment`, `Release`, `Domain`, `Database`,
  `Cache`, `Queue`, `Preview`, `Reverb`.
- `src/resources.rs` — pure builders for Deployments, Services,
  PersistentVolumeClaims, Secrets, and preview-derived environments.
- `src/reconciler.rs` — controllers for Environment, Reverb, Database, Cache,
  and Preview.
- `src/main.rs` — controller wiring.

M1 reconciles `Environment` into Deployments/Services, injects env, and reports
status. M2 adds resource CRDs (CNPG, Valkey) and backups.

Build (when dependencies are available):

```sh
cargo run --manifest-path services/operator/Cargo.toml
```
