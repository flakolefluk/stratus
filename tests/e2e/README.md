# E2E tests

The M1 acceptance scenario is **deploy Siren** (`../../laravel-rust/siren`) to a
k3s cluster and verify:

1. `GET /up` → 200
2. `GET /siren` → 200, `ETag` present, `If-None-Match` → 304
3. `GET /api/version` → 200
4. `./siren migrate --force` ran exactly once
5. A worker processed a fan-out job
6. Reverb delivered `IncidentUpdated` on a public channel
7. pgvector search returns results
8. A no-op redeploy drops zero requests
9. Web scale-to-zero wakes within the published SLO
10. Rollback restores the previous release

See `docs/05-dogfood-siren.md` for the full contract.

The harness is intentionally not written yet: M0 has no running data plane.
