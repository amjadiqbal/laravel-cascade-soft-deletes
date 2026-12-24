#![allow(missing_docs)]
//! Integration tests. SQLite in memory by default; set DATABASE_URL to run on PostgreSQL or MySQL
//! (then run with `--test-threads=1`, since the tests share one database).

use laravel::config::database::ConnectionConfig;
use laravel::db::{self, Values, col};
use laravel::event;
use laravel::model::model;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_cascade_soft_deletes::events::{CascadeAudited, CascadeDeleted};
use laravel_cascade_soft_deletes::testing::{
    assert_missing, assert_not_trashed, assert_touched, assert_trashed,
};
use laravel_cascade_soft_deletes::{
    Action, Cascade, CascadeError, Operation, Options, RestoreMode, SoftDeletes, Table,
    without_trashed,
};

fn app() -> Application {
    let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite::memory:".into());
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_config(move |config, _| {
            config.database.default = "app".into();
            config
                .database
                .add_connection("app", ConnectionConfig::new(url.clone()));
        })
        .create()
}

#[model]
pub struct Post {
    pub id: i64,
    pub user_id: i64,
    pub deleted_at: Option<Timestamp>,
}

const TABLES: [&str; 10] = [
    "likes",
    "comments",
    "images",
    "post_tag",
    "invoices",
    "orders",
    "categories",
    "posts",
    "users",
    "coupons",
];

async fn schema() -> laravel::Result<()> {
    let connection = db::default_connection()?;
    let schema = || connection.schema();
    for table in TABLES {
        schema().drop_if_exists(table).await?;
    }
    for name in ["users", "coupons"] {
        schema()
            .create(name, |t| {
                t.id();
                t.soft_deletes();
            })
            .await?;
    }
    schema()
        .create("posts", |t| {
            t.id();
            t.big_integer("user_id");
            t.soft_deletes();
        })
        .await?;
    schema()
        .create("comments", |t| {
            t.id();
            t.big_integer("post_id");
            t.soft_deletes();
        })
        .await?;
    schema()
        .create("likes", |t| {
            t.id();
            t.big_integer("comment_id");
            t.soft_deletes();
        })
        .await?;
    schema()
        .create("images", |t| {
            t.id();
            t.string("imageable_type");
            t.big_integer("imageable_id");
            t.soft_deletes();
        })
        .await?;
    schema()
        .create("post_tag", |t| {
            t.big_integer("post_id");
            t.big_integer("tag_id");
        })
        .await?;
    schema()
        .create("invoices", |t| {
            t.id();
            t.big_integer("user_id");
            t.soft_deletes();
        })
        .await?;
    schema()
        .create("orders", |t| {
            t.id();
            t.big_integer("coupon_id").nullable();
        })
        .await?;
    schema()
        .create("categories", |t| {
            t.id();
            t.big_integer("parent_id").nullable();
            t.soft_deletes();
        })
        .await?;
    Ok(())
}

async fn insert(table: &str, rows: Vec<Values>) -> laravel::Result<()> {
    db::table(table.to_string()).insert(rows).await?;
    Ok(())
}

fn row(pairs: &[(&str, i64)]) -> Values {
    pairs.iter().fold(Values::new(), |v, (c, x)| v.set(*c, *x))
}

/// users 1, 2; posts 10, 11 (user 1), 12 (user 2); comments 100-102 on post 10, 103 on 12;
/// likes 1000, 1001 on comment 100; post_tag for 10 and 12; images on post 10 and on user 1.
async fn seed() -> laravel::Result<()> {
    schema().await?;
    insert("users", vec![row(&[("id", 1)]), row(&[("id", 2)])]).await?;
    insert(
        "posts",
        vec![
            row(&[("id", 10), ("user_id", 1)]),
            row(&[("id", 11), ("user_id", 1)]),
            row(&[("id", 12), ("user_id", 2)]),
        ],
    )
    .await?;
    insert(
        "comments",
        vec![
            row(&[("id", 100), ("post_id", 10)]),
            row(&[("id", 101), ("post_id", 10)]),
            row(&[("id", 102), ("post_id", 10)]),
            row(&[("id", 103), ("post_id", 12)]),
        ],
    )
    .await?;
    insert(
        "likes",
        vec![
            row(&[("id", 1000), ("comment_id", 100)]),
            row(&[("id", 1001), ("comment_id", 100)]),
        ],
    )
    .await?;
    insert(
        "post_tag",
        vec![
            row(&[("post_id", 10), ("tag_id", 1)]),
            row(&[("post_id", 10), ("tag_id", 2)]),
            row(&[("post_id", 12), ("tag_id", 1)]),
        ],
    )
    .await?;
    insert(
        "images",
        vec![
            row(&[("id", 1), ("imageable_id", 10)]).set("imageable_type", "post"),
            row(&[("id", 2), ("imageable_id", 1)]).set("imageable_type", "user"),
            row(&[("id", 3), ("imageable_id", 1)]).set("imageable_type", "post"),
        ],
    )
    .await?;
    Ok(())
}

fn graph() -> Cascade {
    Cascade::new()
        .table(Table::new("users").has_many("posts", "user_id").morph_many(
            "images",
            "imageable_type",
            "imageable_id",
            "user",
        ))
        .table(
            Table::model::<Post>()
                .has_many("comments", "post_id")
                .pivot("post_tag", "post_id")
                .morph_many("images", "imageable_type", "imageable_id", "post"),
        )
        .table(Table::new("comments").has_many("likes", "comment_id"))
        .table(Table::new("likes"))
        .table(Table::new("images"))
        .table(Table::new("post_tag").hard().keyless())
}

async fn count(table: &str) -> laravel::Result<u64> {
    db::table(table.to_string()).count().await
}

#[laravel::test(app = app)]
async fn soft_delete_cascades_deep_with_pivots_and_morphs(app: Application) -> laravel::Result<()> {
    app.scope(async || {
        seed().await?;
        let cascade = graph();
        let report = cascade.delete("users", 1_i64).await?;

        assert_touched(&report, "users", Action::SoftDelete, 1);
        assert_touched(&report, "posts", Action::SoftDelete, 2);
        assert_touched(&report, "comments", Action::SoftDelete, 3);
        assert_touched(&report, "likes", Action::SoftDelete, 2);
        assert_touched(&report, "post_tag", Action::Delete, 2);
        assert_touched(&report, "images", Action::SoftDelete, 2);
        assert_eq!(report.total(), 12);
        assert!(report.stamp.is_some());

        assert_trashed(&cascade, "users", 1_i64).await?;
        assert_trashed(&cascade, "posts", vec![10_i64, 11]).await?;
        assert_trashed(&cascade, "comments", vec![100_i64, 101, 102]).await?;
        assert_trashed(&cascade, "likes", vec![1000_i64, 1001]).await?;
        assert_trashed(&cascade, "images", vec![1_i64, 2]).await?;
        // Untouched: user 2's tree, and the image of type "post" whose id collides with user 1.
        assert_not_trashed(&cascade, "posts", 12_i64).await?;
        assert_not_trashed(&cascade, "comments", 103_i64).await?;
        assert_not_trashed(&cascade, "images", 3_i64).await?;
        assert_eq!(count("post_tag").await?, 1);
        Ok(())
    })
    .await
}

#[laravel::test(app = app)]
async fn matched_restore_keeps_rows_deleted_earlier(app: Application) -> laravel::Result<()> {
    app.scope(async || {
        seed().await?;
        let cascade = graph();
        cascade.delete("comments", 101_i64).await?;
        // Make sure the two cascades write different times, whatever the column precision.
        db::table("comments")
            .filter(col("id").eq(101))
            .update(Values::new().set("deleted_at", Timestamp::UNIX_EPOCH))
            .await?;

        cascade.delete("posts", 10_i64).await?;
        let report = cascade.restore("posts", 10_i64).await?;

        assert_touched(&report, "posts", Action::Restore, 1);
        assert_touched(&report, "comments", Action::Restore, 2);
        assert_touched(&report, "likes", Action::Restore, 2);
        assert_not_trashed(&cascade, "comments", vec![100_i64, 102]).await?;
        assert_trashed(&cascade, "comments", 101_i64).await?;
        assert_not_trashed(&cascade, "likes", vec![1000_i64, 1001]).await?;
        assert_not_trashed(&cascade, "images", 1_i64).await?;
        Ok(())
    })
    .await
}

#[laravel::test(app = app)]
async fn restore_all_brings_back_every_trashed_child(app: Application) -> laravel::Result<()> {
    app.scope(async || {
        seed().await?;
        let cascade = graph().with_options(Options {
            restore: RestoreMode::All,
            ..Options::default()
        });
        cascade.delete("comments", 101_i64).await?;
        cascade.delete("posts", 10_i64).await?;
        cascade.restore("posts", 10_i64).await?;
        assert_not_trashed(&cascade, "comments", vec![100_i64, 101, 102]).await?;
        Ok(())
    })
    .await
}

#[laravel::test(app = app)]
async fn restrict_stops_everything_and_plans_show_it(app: Application) -> laravel::Result<()> {
    app.scope(async || {
        seed().await?;
        insert("invoices", vec![row(&[("id", 1), ("user_id", 1)])]).await?;
        let cascade = graph()
            .table(
                Table::new("users")
                    .has_many("posts", "user_id")
                    .restrict("invoices", "user_id"),
            )
            .table(Table::new("invoices"));

        let plan = cascade.plan(Operation::Delete, "users", 1_i64).await?;
        assert!(!plan.is_allowed());
        assert_eq!(plan.blocked[0].child, "invoices");
        assert!(plan.dry_run);

        let error = cascade.delete("users", 1_i64).await.unwrap_err();
        assert!(matches!(
            error.downcast_ref::<CascadeError>(),
            Some(CascadeError::Restricted(_))
        ));
        assert_not_trashed(&cascade, "users", 1_i64).await?;
        assert_not_trashed(&cascade, "posts", vec![10_i64, 11]).await?;

        // A trashed invoice doesn't block a soft delete.
        db::table("invoices")
            .update(Values::new().set("deleted_at", Timestamp::now()))
            .await?;
        cascade.delete("users", 1_i64).await?;
        assert_trashed(&cascade, "posts", vec![10_i64, 11]).await?;
        Ok(())
    })
    .await
}

#[laravel::test(app = app)]
async fn dry_run_writes_nothing(app: Application) -> laravel::Result<()> {
    app.scope(async || {
        seed().await?;
        let cascade = graph();
        let plan = cascade.plan(Operation::Delete, "users", 1_i64).await?;
        assert_eq!(plan.total(), 12);
        assert_touched(&plan, "likes", Action::SoftDelete, 2);
        assert_not_trashed(&cascade, "users", 1_i64).await?;
        assert_not_trashed(&cascade, "likes", vec![1000_i64, 1001]).await?;
        assert_eq!(count("post_tag").await?, 3);
        Ok(())
    })
    .await
}

#[laravel::test(app = app)]
async fn force_delete_removes_trashed_and_live_children_first(
    app: Application,
) -> laravel::Result<()> {
    app.scope(async || {
        seed().await?;
        let cascade = graph();
        cascade.delete("comments", 101_i64).await?;
        let report = cascade.force_delete("posts", 10_i64).await?;
        assert_touched(&report, "comments", Action::Delete, 3);
        assert_touched(&report, "likes", Action::Delete, 2);
        assert_missing(&cascade, "posts", 10_i64).await?;
        assert_missing(&cascade, "comments", vec![100_i64, 101, 102]).await?;
        assert_missing(&cascade, "likes", vec![1000_i64, 1001]).await?;
        assert_not_trashed(&cascade, "comments", 103_i64).await?;
        assert_eq!(count("post_tag").await?, 1);
        Ok(())
    })
    .await
}

#[laravel::test(app = app)]
async fn nullify_clears_foreign_keys(app: Application) -> laravel::Result<()> {
    app.scope(async || {
        schema().await?;
        insert("coupons", vec![row(&[("id", 5)])]).await?;
        insert(
            "orders",
            vec![
                row(&[("id", 1), ("coupon_id", 5)]),
                row(&[("id", 2), ("coupon_id", 5)]),
            ],
        )
        .await?;
        let cascade = Cascade::new()
            .table(Table::new("coupons").nullify("orders", "coupon_id"))
            .table(Table::new("orders").hard());
        let report = cascade.delete("coupons", 5_i64).await?;
        assert_touched(&report, "orders", Action::Nullify, 2);
        let left = db::table("orders")
            .filter(col("coupon_id").is_null())
            .count()
            .await?;
        assert_eq!(left, 2);
        Ok(())
    })
    .await
}

#[laravel::test(app = app)]
async fn cycles_terminate_and_depth_is_capped(app: Application) -> laravel::Result<()> {
    app.scope(async || {
        schema().await?;
        // 1 -> 2 -> 3 -> 1: a cycle through parent_id.
        insert(
            "categories",
            vec![
                row(&[("id", 1), ("parent_id", 3)]),
                row(&[("id", 2), ("parent_id", 1)]),
                row(&[("id", 3), ("parent_id", 2)]),
            ],
        )
        .await?;
        let cascade =
            Cascade::new().table(Table::new("categories").has_many("categories", "parent_id"));
        let plan = cascade
            .plan(Operation::ForceDelete, "categories", 1_i64)
            .await?;
        assert_eq!(plan.rows("categories"), 3);
        let report = cascade.delete("categories", 1_i64).await?;
        assert_eq!(report.rows("categories"), 3);

        let shallow = cascade.clone().with_options(Options {
            max_depth: 1,
            ..Options::default()
        });
        let error = shallow.force_delete("categories", 1_i64).await.unwrap_err();
        assert!(matches!(
            error.downcast_ref::<CascadeError>(),
            Some(CascadeError::TooDeep { .. })
        ));
        Ok(())
    })
    .await
}

#[laravel::test(app = app)]
async fn small_chunks_still_cover_everything(app: Application) -> laravel::Result<()> {
    app.scope(async || {
        schema().await?;
        insert("users", vec![row(&[("id", 1)])]).await?;
        insert(
            "posts",
            (1..=7).map(|i| row(&[("id", i), ("user_id", 1)])).collect(),
        )
        .await?;
        insert(
            "comments",
            (1..=15)
                .map(|i| row(&[("id", i), ("post_id", (i % 7) + 1)]))
                .collect(),
        )
        .await?;
        let cascade = graph().with_options(Options {
            chunk_size: 2,
            ..Options::default()
        });
        let report = cascade.delete("users", 1_i64).await?;
        assert_eq!(report.rows("posts"), 7);
        assert_eq!(report.rows("comments"), 15);
        let live = db::table("comments")
            .filter(without_trashed())
            .count()
            .await?;
        assert_eq!(live, 0);
        cascade.restore("users", 1_i64).await?;
        let live = db::table("comments")
            .filter(without_trashed())
            .count()
            .await?;
        assert_eq!(live, 15);
        Ok(())
    })
    .await
}

#[laravel::test(app = app)]
async fn filters_and_models_work_as_targets(app: Application) -> laravel::Result<()> {
    app.scope(async || {
        seed().await?;
        let cascade = graph();
        let report = cascade.delete("posts", col("user_id").eq(1)).await?;
        assert_eq!(report.rows_by("posts", Action::SoftDelete), 2);

        let post = Post::find(12).await?.expect("post 12");
        post.soft_delete(&cascade).await?;
        assert_trashed(&cascade, "comments", 103_i64).await?;
        post.restore(&cascade).await?;
        assert_not_trashed(&cascade, "comments", 103_i64).await?;
        let plan = post.plan_cascade(&cascade, Operation::ForceDelete).await?;
        assert_eq!(plan.rows("comments"), 1);
        Ok(())
    })
    .await
}

#[laravel::test(app = app)]
async fn events_fire_with_the_report(app: Application) -> laravel::Result<()> {
    app.scope(async || {
        seed().await?;
        let events = event::fake();
        graph().acting_as("user:9").delete("posts", 11_i64).await?;
        events.assert_dispatched_where::<CascadeDeleted>(|e| e.report.rows("posts") == 1);
        events.assert_dispatched_where::<CascadeAudited>(|e| {
            e.report.actor.as_deref() == Some("user:9")
        });

        let quiet = graph().with_options(Options {
            events: false,
            ..Options::default()
        });
        quiet.delete("posts", 12_i64).await?;
        events.assert_dispatched_times::<CascadeDeleted>(1);
        Ok(())
    })
    .await
}

#[laravel::test]
fn validation_catches_unknown_tables() {
    let cascade = Cascade::new().table(Table::new("posts").has_many("comments", "post_id"));
    assert_eq!(
        cascade.validate(),
        Err(CascadeError::UnknownTable("comments".into()))
    );
    let keyless = Cascade::new()
        .table(Table::new("pivot").keyless().has_many("x", "y"))
        .table(Table::new("x"));
    assert_eq!(
        keyless.validate(),
        Err(CascadeError::KeylessParent("pivot".into()))
    );
}
