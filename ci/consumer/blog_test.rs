// A fresh app's test of the packaged crate, through HTTP routes and the container.
use laravel::db::{self, Values, col};
use laravel::testing::prelude::*;
use laravel_cascade_soft_deletes::{Cascade, without_trashed};

async fn seed() -> laravel::Result<i64> {
    db::table("posts").insert(Values::new().set("id", 7_i64).set("title", "Hello")).await?;
    db::table("comments")
        .insert(vec![
            Values::new().set("id", 70_i64).set("post_id", 7_i64),
            Values::new().set("id", 71_i64).set("post_id", 7_i64),
        ])
        .await?;
    Ok(7)
}

#[laravel::test]
async fn deleting_a_post_trashes_its_comments_and_restore_brings_them_back(app: Application) -> laravel::Result<()> {
    let id = seed().await?;

    app.get(&format!("/api/posts/{id}/plan")).await.assert_ok();
    app.delete(&format!("/api/posts/{id}")).await.assert_ok();
    let live = db::table("comments").filter(col("post_id").eq(id)).filter(without_trashed()).count().await?;
    assert_eq!(live, 0);

    app.post(&format!("/api/posts/{id}/restore")).await.assert_ok();
    let live = db::table("comments").filter(col("post_id").eq(id)).filter(without_trashed()).count().await?;
    assert_eq!(live, 2);

    let cascade = app.resolve::<Cascade>().await;
    assert_eq!(cascade.options().chunk_size, 500);
    Ok(())
}
