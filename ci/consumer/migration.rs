use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("posts", |table| {
            table.id();
            table.string("title");
            table.soft_deletes();
        })
        .await?;
    tx.schema()
        .create("comments", |table| {
            table.id();
            table.big_integer("post_id");
            table.soft_deletes();
        })
        .await
}
