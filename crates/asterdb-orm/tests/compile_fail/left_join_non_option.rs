use asterdb_orm::prelude::*;
use asterdb_orm::sqlite::table;

#[table("users")]
pub struct Users {
    #[column(primary_key, auto_increment)]
    pub id: i64,
}

#[table("posts")]
pub struct Posts {
    #[column(primary_key, auto_increment)]
    pub id: i64,
    #[column(not_null, references = Users::id)]
    pub author_id: i64,
    #[column(not_null)]
    pub title: String,
}

fn main() {
    let q = UnboundSelect::new((users.id, posts.title))
        .from(users)
        .left_join(posts, on_eq(users.id, posts.author_id));
    let _sql = q.to_sql::<SqliteDialect, _>();
}
