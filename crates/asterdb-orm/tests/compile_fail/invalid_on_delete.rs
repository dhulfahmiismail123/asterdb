use asterdb_orm::sqlite::table;

#[table("users")]
pub struct Users {
    #[column(primary_key)]
    pub id: i64,
}

#[table("posts")]
pub struct Posts {
    #[column(primary_key)]
    pub id: i64,
    #[column(references = Users::id, on_delete = "drop")]
    pub author_id: i64,
}

fn main() {}
