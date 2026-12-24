# Changelog

## 0.1.0 (2026-12-24)

First release, for `laravel-rust` 0.5.

- Cascade graph: soft and hard tables, integer/text/UUID/keyless keys, has-many/has-one, morph, pivot, restrict, nullify.
- `delete`, `restore` (matched or all), `force_delete` (children first), `plan` (dry run), on tables, filters and models.
- One transaction per operation, keyset paging and chunked writes, cycle guard, max depth.
- Events `CascadeDeleted`, `CascadeRestored`, `CascadeForceDeleted`, `CascadeAudited`, after commit.
- `CascadeConfig` section, `CascadeServiceProvider`, test assertions.
