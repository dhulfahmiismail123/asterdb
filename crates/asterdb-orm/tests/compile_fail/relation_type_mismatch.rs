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
    pub author_code: String,
}

relations! {
    users {
        posts: Many<Posts> { from: users.id, to: posts.author_code },
    }
}

fn main() {}
