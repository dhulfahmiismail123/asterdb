#![allow(dead_code)]

use asterdb_orm::prelude::*;
use asterdb_orm::sqlite::table;

#[table("users")]
#[unique_index(name = "uq_users_email", columns = ["email"])]
pub struct Users {
    #[column(primary_key, auto_increment)]
    pub id: i64,
    #[column(not_null)]
    pub name: String,
    #[column(not_null)]
    pub email: String,
    #[column(default = 18)]
    pub age: i32,
}

#[table("posts")]
pub struct Posts {
    #[column(primary_key, auto_increment)]
    pub id: i64,
    #[column(not_null, references = Users::id, on_delete = "cascade")]
    pub author_id: i64,
    #[column(not_null)]
    pub title: String,
    pub published: bool,
}

async fn setup_db() -> Result<SqliteDb> {
    let db = SqliteDb::connect("sqlite::memory:").await?;
    sqlx::query("PRAGMA foreign_keys = ON;")
        .execute(db.pool())
        .await
        .map_err(|e| Error::Database(e.to_string()))?;
    db.execute_ddl(&UsersTable::schema().to_create_sql::<SqliteDialect>())
        .await?;
    db.execute_ddl(&PostsTable::schema().to_create_sql::<SqliteDialect>())
        .await?;
    Ok(db)
}

#[tokio::test]
async fn test_sqlite_crud_bulk_insert_and_upsert() -> Result<()> {
    let db = setup_db().await?;

    let empty_count = db
        .insert(users)
        .values_many(Vec::<NewUsers>::new())
        .execute(&db)
        .await?;
    assert_eq!(empty_count, 0);

    let empty_ret = db
        .insert(users)
        .values_many(Vec::<NewUsers>::new())
        .returning()
        .fetch_all(&db)
        .await?;
    assert!(empty_ret.is_empty());

    let alice = db
        .insert(users)
        .values(NewUsers {
            name: "Alice".to_string(),
            email: "alice@example.com".to_string(),
            age: Some(28),
        })
        .returning()
        .fetch_one(&db)
        .await?;
    assert_eq!(alice.id, 1);
    assert_eq!(alice.age, 28);

    let batch: Vec<NewUsers> = (1..=100)
        .map(|i| NewUsers {
            name: format!("User {i}"),
            email: format!("user{i}@example.com"),
            age: Some(20 + (i % 30)),
        })
        .collect();
    let bulk_count = db.insert(users).values_many(batch).execute(&db).await?;
    assert_eq!(bulk_count, 100);

    let top_two = db
        .select(all())
        .from(users)
        .where_clause(gte(users.age, 45))
        .order_by(users.age, Direction::Desc)
        .order_by(users.id, Direction::Asc)
        .limit(2)
        .offset(0)
        .fetch_all(&db)
        .await?;
    assert_eq!(top_two.len(), 2);
    assert_eq!(top_two[0].age, 49);

    let opt_missing = db
        .select(all())
        .from(users)
        .where_clause(eq(users.email, "missing@example.com"))
        .fetch_optional(&db)
        .await?;
    assert!(opt_missing.is_none());

    let one_missing = db
        .select(all())
        .from(users)
        .where_clause(eq(users.email, "missing@example.com"))
        .fetch_one(&db)
        .await;
    assert!(matches!(one_missing, Err(Error::RowNotFound)));

    let dup_err = db
        .insert(users)
        .values(NewUsers {
            name: "Dup".to_string(),
            email: "alice@example.com".to_string(),
            age: Some(40),
        })
        .execute(&db)
        .await;
    assert!(matches!(dup_err, Err(Error::UniqueViolation(_))));

    let ignored = db
        .insert(users)
        .values(NewUsers {
            name: "Ignored".to_string(),
            email: "alice@example.com".to_string(),
            age: Some(99),
        })
        .on_conflict_do_nothing(users.email)
        .execute(&db)
        .await?;
    assert_eq!(ignored, 0);

    let upserted = db
        .insert(users)
        .values(NewUsers {
            name: "Alice Initial".to_string(),
            email: "alice@example.com".to_string(),
            age: Some(30),
        })
        .on_conflict_do_update(users.email, set!(users.name => "Alice B.", users.age => 31))
        .returning()
        .fetch_one(&db)
        .await?;
    assert_eq!(upserted.name, "Alice B.");
    assert_eq!(upserted.age, 31);

    let updated = db
        .update(users)
        .set(users.age, 55)
        .where_clause(eq(users.email, "user1@example.com"))
        .returning()
        .fetch_one(&db)
        .await?;
    assert_eq!(updated.age, 55);

    let deleted = db
        .delete(users)
        .where_clause(eq(users.email, "user2@example.com"))
        .execute(&db)
        .await?;
    assert_eq!(deleted, 1);

    Ok(())
}

#[tokio::test]
async fn test_sqlite_inner_and_left_joins_with_collision_free_tuples() -> Result<()> {
    let db = setup_db().await?;

    let created_users = db
        .insert(users)
        .values_many([
            NewUsers {
                name: "Author One".to_string(),
                email: "a1@example.com".to_string(),
                age: Some(31),
            },
            NewUsers {
                name: "Author Two".to_string(),
                email: "a2@example.com".to_string(),
                age: Some(27),
            },
        ])
        .returning()
        .fetch_all(&db)
        .await?;

    let u1_id = created_users[0].id;
    let u2_id = created_users[1].id;

    db.insert(posts)
        .values_many([
            NewPosts {
                author_id: u1_id,
                title: "Rust ORM Guide".to_string(),
                published: true,
            },
            NewPosts {
                author_id: u1_id,
                title: "Draft Post".to_string(),
                published: false,
            },
        ])
        .execute(&db)
        .await?;

    let q = db
        .select((users.id, posts.id, posts.title))
        .from(users)
        .inner_join(posts, on_eq(users.id, posts.author_id))
        .where_clause(and(gte(users.age, 18), like(posts.title, "%Rust%")))
        .order_by(posts.id, Direction::Desc);

    let compiled = q.to_sql::<SqliteDialect, _>();
    assert!(compiled.sql.contains("AS \"__c0\""));
    assert!(compiled.sql.contains("AS \"__c1\""));
    assert!(compiled.sql.contains("AS \"__c2\""));

    let inner_rows: Vec<(i64, i64, String)> = q.fetch_all(&db).await?;
    assert_eq!(inner_rows.len(), 1);
    assert_eq!(inner_rows[0], (u1_id, 1, "Rust ORM Guide".to_string()));

    let left_rows: Vec<(i64, Option<i64>, Option<String>)> = db
        .select((users.id, posts.id.nullable(), posts.title.nullable()))
        .from(users)
        .left_join(posts, on_eq(users.id, posts.author_id))
        .order_by(users.id, Direction::Asc)
        .order_by(posts.id, Direction::Asc)
        .fetch_all(&db)
        .await?;

    assert_eq!(left_rows.len(), 3);
    assert_eq!(
        left_rows[0],
        (u1_id, Some(1), Some("Rust ORM Guide".to_string()))
    );
    assert_eq!(
        left_rows[1],
        (u1_id, Some(2), Some("Draft Post".to_string()))
    );
    assert_eq!(left_rows[2], (u2_id, None, None));

    Ok(())
}
