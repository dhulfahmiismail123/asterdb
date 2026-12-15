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
    #[column(not_null)]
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
    #[column(not_null)]
    pub views: i32,
}

async fn setup_db() -> Result<SqliteDb> {
    let db = SqliteDb::connect("sqlite::memory:").await?;
    db.execute_ddl(&UsersTable::schema().to_create_sql::<SqliteDialect>())
        .await?;
    db.execute_ddl(&PostsTable::schema().to_create_sql::<SqliteDialect>())
        .await?;
    Ok(db)
}

#[test]
fn test_sql_macro_safety_and_aggregates_cte_compilation() {
    let malicious = "'; DROP TABLE users; --";
    let frag = sql!({ users.name } = { malicious });
    let compiled = frag.to_sql::<SqliteDialect>();
    assert_eq!(compiled.sql, "\"name\" = ?1");
    assert_eq!(compiled.params, vec![SqlValue::Text(malicious.to_string())]);

    let min_posts = 2_i64;
    let agg_q = UnboundSelect::new((
        posts.author_id,
        count_all(),
        count(posts.id),
        sum(posts.views),
        avg(posts.views),
        min(posts.views),
        max(posts.views),
    ))
    .from(posts)
    .group_by(posts.author_id)
    .having(gt(count_all(), min_posts));

    let pg_compiled = agg_q.to_sql::<PostgresDialect, _>();
    assert!(pg_compiled.sql.contains("COUNT(*) AS \"__c1\""));
    assert!(pg_compiled.sql.contains("COUNT(\"id\") AS \"__c2\""));
    assert!(pg_compiled.sql.contains("SUM(\"views\") AS \"__c3\""));
    assert!(pg_compiled.sql.contains("AVG(\"views\") AS \"__c4\""));
    assert!(pg_compiled.sql.contains("MIN(\"views\") AS \"__c5\""));
    assert!(pg_compiled.sql.contains("MAX(\"views\") AS \"__c6\""));
    assert!(
        pg_compiled
            .sql
            .ends_with("GROUP BY \"author_id\" HAVING COUNT(*) > $1")
    );
    assert_eq!(pg_compiled.params, vec![SqlValue::Int64(2)]);
}

#[tokio::test]
async fn test_prepared_queries_aggregates_ctes_and_subqueries() -> Result<()> {
    let db = setup_db().await?;

    // Empty table sum() -> None
    let empty_sum: Vec<(Option<i32>,)> = db
        .select((sum(posts.views),))
        .from(posts)
        .fetch_all(&db)
        .await?;
    assert_eq!(empty_sum, vec![(None,)]);

    let created = db
        .insert(users)
        .values_many([
            NewUsers {
                name: "Alice".to_string(),
                email: "alice@example.com".to_string(),
                age: 30,
            },
            NewUsers {
                name: "Bob".to_string(),
                email: "bob@example.com".to_string(),
                age: 16,
            },
            NewUsers {
                name: "Charlie".to_string(),
                email: "charlie@example.com".to_string(),
                age: 25,
            },
        ])
        .returning()
        .fetch_all(&db)
        .await?;

    let alice_id = created[0].id;
    let bob_id = created[1].id;
    let charlie_id = created[2].id;

    db.insert(posts)
        .values_many([
            NewPosts {
                author_id: alice_id,
                title: "Post 1".to_string(),
                views: 100,
            },
            NewPosts {
                author_id: alice_id,
                title: "Post 2".to_string(),
                views: 200,
            },
            NewPosts {
                author_id: bob_id,
                title: "Bob Post".to_string(),
                views: 50,
            },
        ])
        .execute(&db)
        .await?;

    // Prepared query executed 10 times
    let stmt = db
        .select((users.name,))
        .from(users)
        .where_clause(gte(users.age, 18))
        .order_by(users.id, Direction::Asc)
        .prepare();

    for _ in 0..10 {
        let rows = stmt.fetch_all(&db).await?;
        assert_eq!(rows, vec![("Alice".to_string(),), ("Charlie".to_string(),)]);
    }

    // GROUP BY + HAVING
    let prolific: Vec<(i64, i64, Option<i32>)> = db
        .select((posts.author_id, count_all(), sum(posts.views)))
        .from(posts)
        .group_by(posts.author_id)
        .having(gte(count_all(), 2_i64))
        .fetch_all(&db)
        .await?;
    assert_eq!(prolific, vec![(alice_id, 2, Some(300))]);

    // Chained CTEs with sequential parameter indexing
    let adults_cte = db.cte(
        "adult_users",
        db.select(all())
            .from(users)
            .where_clause(gte(users.age, 18)),
    );
    let popular_posts_cte = db.cte(
        "popular_posts",
        db.select(all())
            .from(posts)
            .where_clause(gte(posts.views, 100)),
    );

    let cte_q = db
        .with_cte(&adults_cte)
        .with_cte(&popular_posts_cte)
        .select((users.name,))
        .from_cte(&adults_cte)
        .where_clause(gte(users.age, 26));

    let cte_sql = cte_q.to_sql::<PostgresDialect, _>();
    assert!(cte_sql.sql.starts_with("WITH \"adult_users\" AS ("));
    assert!(cte_sql.sql.contains("$1"));
    assert!(cte_sql.sql.contains("$2"));
    assert!(cte_sql.sql.contains("$3"));

    let cte_rows = cte_q.fetch_all(&db).await?;
    assert_eq!(cte_rows, vec![("Alice".to_string(),)]);

    // in_subquery & exists
    let active_author_subq = db
        .select((posts.author_id,))
        .from(posts)
        .where_clause(gte(posts.views, 150));

    let matched_authors: Vec<(i64, String)> = db
        .select((users.id, users.name))
        .from(users)
        .where_clause(and(
            in_subquery(users.id, active_author_subq),
            exists(
                db.select((posts.id,))
                    .from(posts)
                    .where_clause(eq(posts.title, "Post 2")),
            ),
        ))
        .fetch_all(&db)
        .await?;
    assert_eq!(matched_authors, vec![(alice_id, "Alice".to_string())]);
    assert_ne!(charlie_id, alice_id);

    Ok(())
}

#[tokio::test]
async fn test_acid_transactions_commit_and_rollback() -> Result<()> {
    let db = setup_db().await?;

    // Commit path
    db.transaction(|tx| async move {
        let u = tx
            .insert(users)
            .values(NewUsers {
                name: "TxUser".to_string(),
                email: "tx@example.com".to_string(),
                age: 22,
            })
            .returning()
            .fetch_one(&tx)
            .await?;

        tx.insert(posts)
            .values(NewPosts {
                author_id: u.id,
                title: "Committed Post".to_string(),
                views: 10,
            })
            .execute(&tx)
            .await?;
        Ok(())
    })
    .await?;

    let committed_users = db.select(all()).from(users).fetch_all(&db).await?;
    assert_eq!(committed_users.len(), 1);

    // Rollback path on error
    let res: Result<()> = db
        .transaction(|tx| async move {
            tx.update(users)
                .set(users.age, 99)
                .where_clause(eq(users.email, "tx@example.com"))
                .execute(&tx)
                .await?;

            tx.insert(posts)
                .values(NewPosts {
                    author_id: committed_users[0].id,
                    title: "Should Rollback".to_string(),
                    views: 500,
                })
                .execute(&tx)
                .await?;

            Err(Error::InvalidParameter("simulated failure".to_string()))
        })
        .await;
    assert!(res.is_err());

    let after_rollback = db
        .select(all())
        .from(users)
        .where_clause(eq(users.email, "tx@example.com"))
        .fetch_one(&db)
        .await?;
    assert_eq!(after_rollback.age, 22);

    let all_posts = db.select(all()).from(posts).fetch_all(&db).await?;
    assert_eq!(all_posts.len(), 1);

    Ok(())
}
