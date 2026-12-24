# laravel-cascade-soft-deletes

Soft deletes with cascading delete, restore and force delete for [Laravel Rust](https://laravel.com/rust)
(`laravel-rust` 0.5). Delete a user, and their posts, comments, likes, images and pivot rows go with them, in
one transaction. Restore the user, and exactly the rows that cascade trashed come back.

Community port of [dyrynda/laravel-cascade-soft-deletes](https://github.com/michaeldyrynda/laravel-cascade-soft-deletes)
by Michael Dyrynda, with the features of [askedio/laravel-soft-cascade](https://github.com/askedio/laravel-soft-cascade)
and [shiftonelabs/laravel-cascade-deletes](https://github.com/shiftonelabs/laravel-cascade-deletes) merged in.
Not affiliated with them or with Laravel. It shares no code with them; see [Credits](#credits).

```rust
let cascade = Cascade::new()
    .table(Table::new("posts").has_many("comments", "post_id").pivot("post_tag", "post_id"))
    .table(Table::new("comments")).table(Table::new("post_tag").hard().keyless());
let report = cascade.delete("posts", 42_i64).await?;   // posts + comments trashed, pivot rows detached
cascade.restore("posts", 42_i64).await?;               // back, except comments trashed before
```

## Why

Laravel Rust 0.5 has a `table.soft_deletes()` column helper, but no soft-delete model behaviour: no trash, no
restore, no force delete, and no cascade. Database `ON DELETE CASCADE` doesn't fire for an `UPDATE ... SET deleted_at`.
This crate gives you all of it, for any tables, with or without `#[model]` structs.

## Install

```sh
cargo add laravel-cascade-soft-deletes
```

Register the provider in `src/app.rs` with your graph; handlers then take `Inject<Cascade>`:

```rust
use laravel_cascade_soft_deletes::{Cascade, CascadeServiceProvider, Table};

Application::configure()
    .with_providers(|providers| {
        providers.add(CascadeServiceProvider::new(
            Cascade::new()
                .table(Table::new("users").has_many("posts", "user_id").restrict("invoices", "user_id"))
                .table(Table::new("posts").has_many("comments", "post_id"))
                .table(Table::new("comments"))
                .table(Table::new("invoices")),
        ));
    })
```

```rust
async fn destroy(Params(id): Params<i64>, cascade: Inject<Cascade>) -> laravel::Result<Json<Report>> {
    Ok(Json(cascade.acting_as(format!("user:{id}")).delete("users", id).await?))
}
```

Add `table.soft_deletes()` to each soft-deletable table's migration.

## Declaring the graph

| Builder | Meaning |
|---|---|
| `Table::new("posts")` | soft-deletable, `id` integer key, `deleted_at` column |
| `Table::model::<Post>()` | the model's table and key column |
| `.hard()` | no soft-delete column; rows are deleted for good |
| `.deleted_at("removed_at")`, `.key("uuid", KeyKind::Uuid)`, `.keyless()` | other columns / key types (`Int`, `Text`, `Uuid`) |
| `.has_many(child, fk)`, `.has_one(child, fk)` | children cascade (soft if their table is soft, hard otherwise) |
| `.morph_many(child, type_col, id_col, "post")` | polymorphic children |
| `.pivot("post_tag", "post_id")` | belongs-to-many: detach the pivot rows, never touch the related models |
| `.restrict(child, fk)` | refuse while live child rows exist |
| `.nullify(child, fk)` | set the child's foreign key to `NULL` |
| `.relation(Relation::new(..).named("..").morph(..))` | anything else |

## Operations

| Call | Does |
|---|---|
| `cascade.delete(table, target)` | soft delete; already-trashed rows are skipped and keep their own time |
| `cascade.restore(table, target)` | restore; by default only rows trashed by the same cascade (`RestoreMode::Matched`), or every trashed child (`RestoreMode::All`) |
| `cascade.force_delete(table, target)` | hard delete, trashed or not, children first so foreign keys hold |
| `cascade.plan(Operation::Delete, table, target)` | **dry run**: per-table counts and restrict blocks, writes nothing |
| `model.soft_delete(&cascade)`, `.restore`, `.force_delete`, `.plan_cascade` | the same on any `#[model]` (trait `SoftDeletes`) |

A target is keys (`42_i64`, `vec![1, 2]`, `"slug"`, a `Uuid`, `Keys`) or a condition (`col("user_id").eq(7)`).
Filters for your own queries: `without_trashed()`, `only_trashed()`.

Every operation runs in one transaction (a savepoint inside yours): it reads the whole plan first, checks every
restrict relation, then writes in key chunks. Any error rolls everything back. Reads page by key and writes use
`IN (..)` lists of `chunk_size`, so a cascade over millions of rows stays under the database's bind limit.
A cycle guard (each row is visited once) and `max_depth` stop cyclic or runaway graphs.

## Events and audit

After the transaction commits, each operation dispatches `CascadeDeleted`, `CascadeRestored` or
`CascadeForceDeleted`, and `CascadeAudited` (the full `Report` with `actor` and time). A rolled-back cascade
dispatches nothing. Turn them off with `CASCADE_EVENTS=false`.

## Config

| Variable | Default | |
|---|---|---|
| `CASCADE_CHUNK_SIZE` | `500` | keys per page and per `IN (..)` |
| `CASCADE_MAX_DEPTH` | `64` | deepest level |
| `CASCADE_RESTORE` | `matched` | or `all` |
| `CASCADE_EVENTS` | `true` | |
| `CASCADE_CONNECTION` | default connection | |

The section is `CascadeConfig`; change it in `with_config` with `config.section_mut::<CascadeConfig>()`, or pass
`Options` with `Cascade::with_options`.

## Testing helpers

```rust
use laravel_cascade_soft_deletes::testing::{assert_trashed, assert_not_trashed, assert_missing, assert_touched};

let report = cascade.delete("posts", 10_i64).await?;
assert_touched(&report, "comments", Action::SoftDelete, 3);
assert_trashed(&cascade, "comments", vec![100_i64, 101, 102]).await?;
```

## How it compares

| | dyrynda | askedio | shiftonelabs | **this crate** |
|---|---|---|---|---|
| Platform | Laravel PHP | Laravel PHP | Laravel PHP | **Laravel Rust** |
| Cascade soft delete | yes | yes | yes | yes |
| Cascade restore | no | yes (all children) | no | yes, only rows the cascade trashed (or all) |
| Deep / nested | yes | yes | yes | yes |
| Pivot (belongs-to-many) | no | yes | no | yes |
| Morph relations | via relation | yes | yes | yes |
| One transaction | no | manual | yes | yes |
| Force-delete cascade | no | no | yes | yes, children first |
| Restrict | no | yes | no | yes, plus nullify |
| Chunked | yes | no | no | yes, keyset pages + chunked writes |
| Dry run | no | no | no | yes |
| Audit event | no | no | no | yes |
| Cycle guard | no | no | no | yes |
| Typed config / test helpers | no | no | no | yes |

Tested on SQLite, PostgreSQL and MySQL, and in a fresh `laravel/rust` app built from the packaged crate.

## For AI coding agents

[`llms.txt`](llms.txt) has the API in one page.

## Credits

The idea and the public API shape come from
[dyrynda/laravel-cascade-soft-deletes](https://github.com/michaeldyrynda/laravel-cascade-soft-deletes)
(MIT, Copyright (c) Michael Dyrynda), [askedio/laravel-soft-cascade](https://github.com/askedio/laravel-soft-cascade)
(MIT, Askedio) and [shiftonelabs/laravel-cascade-deletes](https://github.com/shiftonelabs/laravel-cascade-deletes)
(MIT, Patrick Carlo-Hickman). This is a new Rust implementation; their licence notices are kept in [LICENSE](LICENSE).
dyrynda's package is Treeware: if this crate reaches your production, consider [buying the world a tree](https://plant.treeware.earth/michaeldyrynda/laravel-cascade-soft-deletes).

## Licence

MIT.

### Custom Development
[Hire me on Upwork](https://www.upwork.com/freelancers/amjadkhatri) for:
- Package integration
- Custom feature development
- Technical consultation
- Project implementation

### Community Support
- [Discord Community](https://discord.com/channels/1352854772859932702/1352854916690874388)
- [Documentation](https://docs.rs/laravel-cascade-soft-deletes)
- [GitHub Issues](https://github.com/amjadiqbal/laravel-cascade-soft-deletes/issues)

For priority support and enterprise solutions, please reach out via Upwork for direct assistance.
