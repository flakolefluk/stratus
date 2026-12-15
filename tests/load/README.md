# Load tests

## Fleet rehearsal (implemented)

`scripts/fleet-rehearsal.py` is the repeatable fleet load rehearsal for a live
control plane. It creates throwaway scoped tokens and exercises the agent
surface end to end:

1. **Concurrent fleet reads** — `--fleet-size` agent tokens send
   `--fleet-requests` reads at `--concurrency`, reporting status counts,
   requests/second, and p50/p95/p99 latency. Every token's `budget_used`,
   `last_used_client`, and per-client usage attribution are checked.
2. **Concurrent budget exhaustion** — a budgeted token fires
   `budget_limit + 2` requests at once; exactly `budget_limit` are admitted
   with decreasing budget headers and the rest get `429 budget_exhausted`.
3. **Approval storm** — `--storm-size` agent tokens with `require_approval`
   concurrently request destructive deletes. A human approves one and bulk
   rejects the rest; the agent is refused deciding its own approval, the
   approved action runs exactly once, reuse gets `approval_consumed`, and a
   rejected approval gets `approval_not_approved`.

Run it against the dev kind stack:

```sh
export STRATUS_TOKEN=$(cat /tmp/stratus-token)
python3 scripts/fleet-rehearsal.py --base-url http://127.0.0.1:8000 \
  --report /tmp/fleet-rehearsal-report.json
# or: make load-fleet
```

Probe tokens are deleted and pending approvals are rejected on exit (also on
failure). Decided probe approvals and usage buckets remain as report history;
remove them with SQL if a clean dev database is required. Offline contract
tests run in `make ci` (`scripts/test-fleet-rehearsal.py`).

Baseline on the single-node dev kind cluster (loop 763, 8 tokens / 48 requests
/ concurrency 12): **1,476 req/s**, p50 **7.3 ms**, p95 **8.6 ms**, p99
**8.8 ms**, all 48 `200`; budget 3 admitted / 2 denied; 6 approval requests
with 1 approved, 5 rejected, agent decision blocked, and single-use enforced.
Latency moves with machine load, but the assertions are the contract.

The rehearsal exposed a real concurrency bug fixed in the same loop: token
budget/rate counters and API usage buckets used read-modify-write updates, so
concurrent requests for one token lost increments and could over-admit.
Admission now locks the token row in a transaction and usage buckets upsert on
a unique `(token_id, client, period_start)` index.

## Future gateway scenarios

Siren's Phase 0 numbers are the baseline:

- public page: 3,006 req/s, p95 23 ms (local)
- 10k fan-out: 91 s database / 7.9 s Redis at concurrency 8
- Reverb: 1,000 subscribers in 1.39 s

Still planned as k6 scenarios:

- gateway throughput and wake storms
- deploy under load (zero dropped requests)
- queue drain rate
- Postgres connection pooling
