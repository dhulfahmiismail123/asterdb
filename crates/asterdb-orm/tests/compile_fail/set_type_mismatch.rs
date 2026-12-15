use asterdb_orm::prelude::*;
use asterdb_orm::sqlite::table;

#[table("users")]
pub struct Users {
    #[column(primary_key, auto_increment)]
    pub id: i64,
    #[column(not_null)]
    pub age: i32,
}

fn main() {
    let _bad = UpdateBuilder::<UsersTable>::new().set(users.age, "wrong_type");
}
