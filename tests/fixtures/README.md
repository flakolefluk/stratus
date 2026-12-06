# Fixtures

v0.1 uses **Siren** as its only fixture:

```
../../laravel-rust/siren
```

It is a real Laravel Rust application (status pages, incidents, Postgres +
pgvector, Redis, Reverb, durable workflows) and is the M1 acceptance target.

Do not copy it into this repository. The E2E harness clones or mounts it from
the sibling checkout so the platform is always tested against the real app.
