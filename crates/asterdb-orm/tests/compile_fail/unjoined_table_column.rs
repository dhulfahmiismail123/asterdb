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
    let _bad = UnboundSelect::new((users.id,))
        .from(users)
        .where_clause(eq(posts.title, "unjoined"));
}
