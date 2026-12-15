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
    #[column(not_null)]
    pub title: String,
}

fn main() {
    let text_subquery = UnboundSelect::new((posts.title,)).from(posts);
    let _bad = UnboundSelect::new((users.id,))
        .from(users)
        .where_clause(in_subquery(users.id, text_subquery));
}
