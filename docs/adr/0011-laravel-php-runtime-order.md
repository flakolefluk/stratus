# ADR-0011: Laravel PHP is the v0.3 second runtime; development enabled ahead of real-host install

- Status: Accepted
- Date: 2026-12-16
- Deciders: project owner

## Context

v0.1 is deliberately Laravel Rust only (`docs/05`, ADR-0005), and the roadmap
(`docs/31`) normally waits for the prior runtime path to survive a stranger's
real-host install before starting a new runtime. The owner has decided to
enable Laravel PHP development now so the v0.3 second runtime can progress in
parallel with the blocked v0.1 launch items (registry publishing, real host,
DNS-01 credentials, keyless cosign, multi-node HA, Actions billing).

`docs/37-laravel-php-runtime-plan.md` defines the compatibility contract,
runtime spec, base images, build pipeline, container model, doctor rules,
fixtures, and work breakdown. PHP support windows (2026-12-16): 8.5 and 8.6
are actively supported, 8.4 active support ends 2026-12-31, 8.3 is
security-only, and 8.2 reaches EOL at the end of 2026. `laravel-rust-reverb`
0.4.0 is still single-process in-memory, so shared Reverb presence remains
unavailable (ADR-0006 unchanged).

## Decision

1. **Laravel PHP is the v0.3 second runtime**, implemented through the
   existing runtime-spec approach (ADR-0002) and control plane, operator,
   gateway, CLI, API, and MCP surfaces — no control-plane fork.
2. **Development is enabled immediately**, starting at `docs/37` §8 Phase 0
   (runtime spec, `php-laravel` runtime value/detection/validation/dispatch,
   doctor dispatch, tests). The earlier real-host-install gate does not block
   PHP work.
3. **v0.1 remains Laravel Rust only.** The v0.1 launch checklist, Siren
   acceptance, and existing Rust scope are unchanged; PHP is not added to the
   v0.1 acceptance criteria.
4. **First implementation scope:** PHP **8.5** (default) and **8.6** in the
   same base-image matrix; standard Nginx + PHP-FPM first; Octane/FrankenPHP,
   Horizon, and legacy 8.3/8.4 tags are later phases.
5. **Security and isolation are unchanged:** tenant PHP builds/commands run
   only in isolated Jobs (ADR-0003); runtime-specific behavior belongs in
   runtime specs, base images, and the runtime container, not handlers.

## Consequences

- Ralph/loop work may pick PHP development slices from `docs/37` while the
  v0.1 blocked items stay decision/host-bound.
- `docs/30` marks PHP/Laravel as in development; `docs/31` and `docs/37`
  record the owner override; `docs/08` hands off Phase 0 as the next
  candidate.
- Other runtimes (Node, Python, Ruby, Go) still wait; second-runtime order is
  settled as Laravel PHP.
- Base-image publishing for PHP uses the same local Zot/dev path first and
  remains subject to the registry/Actions-publishing blockers in `docs/23`.
- Revisit this ADR after the PHP E2E fixture is green on kind; update the
  support matrix, roadmap, and release notes at each PHP milestone.
