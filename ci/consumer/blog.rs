// Routes added to a fresh laravel/rust skeleton app by ci/consumer/setup.sh.
use laravel::prelude::*;
use laravel_cascade_soft_deletes::{Cascade, Operation, Report, Table};

pub fn graph() -> Cascade {
    Cascade::new().table(Table::new("posts").has_many("comments", "post_id")).table(Table::new("comments"))
}

pub fn routes(route: &mut Router) {
    route.delete("/posts/{id}", destroy);
    route.post("/posts/{id}/restore", restore);
    route.get("/posts/{id}/plan", plan);
}

async fn destroy(Params(id): Params<i64>, cascade: Inject<Cascade>) -> laravel::Result<Json<Report>> {
    Ok(Json(cascade.delete("posts", id).await?))
}

async fn restore(Params(id): Params<i64>, cascade: Inject<Cascade>) -> laravel::Result<Json<Report>> {
    Ok(Json(cascade.restore("posts", id).await?))
}

async fn plan(Params(id): Params<i64>, cascade: Inject<Cascade>) -> laravel::Result<Json<Report>> {
    Ok(Json(cascade.plan(Operation::Delete, "posts", id).await?))
}
