use asterdb_orm::prelude::*;
use asterdb_orm::sqlite::table;

#[table("posts")]
pub struct Posts {
    #[column(primary_key, auto_increment)]
    pub id: i64,
    #[column(not_null)]
    pub author_id: i64,
}

fn main() {
    let _bad = UnboundSelect::new((posts.author_id, count_all()))
        .from(posts)
        .having(gt(count_all(), 2_i64));
}
