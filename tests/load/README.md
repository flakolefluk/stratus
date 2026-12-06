# Load tests

Siren's Phase 0 numbers are the baseline:

- public page: 3,006 req/s, p95 23 ms (local)
- 10k fan-out: 91 s database / 7.9 s Redis at concurrency 8
- Reverb: 1,000 subscribers in 1.39 s

M1 adds k6 scenarios for:

- gateway throughput and wake storms
- deploy under load (zero dropped requests)
- queue drain rate
- Postgres connection pooling
