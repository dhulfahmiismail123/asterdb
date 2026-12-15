use asterdb_orm::sqlite::table;

#[table("users")]
pub struct Users {
    #[column(primary_key)]
    pub id: i64,
    #[column(not_null)]
    pub bio: Option<String>,
}

fn main() {}
