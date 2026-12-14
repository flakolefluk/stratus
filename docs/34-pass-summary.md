# Pass summary (loops 638-731)

> One-page record of the agent-first fleet pass. Details are in `docs/07`
> (verification), `docs/08` (handoff), and `docs/18` (release notes).

## Shipped

- Agent tokens and the server-side effect gate; scopes, budgets, rate limits.
- Deployment and action approvals: digest/body-bound, expiring, single-use,
  signed no-login links, human-only decisions, bulk/per-row inbox, reminders.
- Usage attribution per token/client/actor/environment; series, spikes, cost,
  CSV, dashboard card/selects, CLI `usage-api*`/`fleet`, MCP resources/prompts.
- Retrying signed webhooks (approvals, reminders, budgets, spikes, expiry,
  audit), per-org secrets, cross-application delivery inspection.
- Client/IP pins, rotation overlap, token updates, expiry alerts.
- MCP profiles, resources, prompts, remote HTTP, client setup.
- New docs: fleet runbook, interface/env references, architecture/threat model,
  testing guide, release notes, changelog, verification index, cookbook,
  glossary, launch checklist, security/retention/upgrade/troubleshooting/
  support/roadmap/metrics/decision docs.

## Verified

- `make ci` and `make doctor` green on the final head.
- Health/`/llms.txt`/MCP 200; 6 pods; deployment 249 succeeded; 0 Jobs/
  approvals/queued; 7 tokens none expiring; disk ~3 GB.
- 309 control-plane + 31 operator (460) tests; MCP 7; CLI 5; client 5.
- 360 REST operations, 290 MCP tools, 13 resources, 11 prompts, 261 schemas,
  306 CLI commands.

## Open

- v1.0 blockers: published images, real host, keyless cosign, HA, real DNS-01.
  (Local-image harness now covers CNPG, Zot in 737, and BuildKit in 738.)
- Dashboard presentation is complete (usage filters in loop 705, per-delivery
  retry UI in loop 735); further fleet cards are optional.
- Runtime breadth (PHP/Laravel next) after the Rust install is proven.

## Resume

Read `docs/08-current-state.md` (resume prompt), run the restart recipe and
live checks, then pick from its candidate list.
