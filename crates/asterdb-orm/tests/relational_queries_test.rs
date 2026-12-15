#![allow(dead_code)]

use asterdb_orm::prelude::*;
use asterdb_orm::sqlite::table;
use serde::Deserialize;
use sqlx::sqlite::SqliteRow;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[table("users")]
pub struct Users {
    #[column(primary_key, auto_increment)]
    pub id: i64,
    #[column(not_null)]
    pub name: String,
    #[column(not_null)]
    pub password_hash: String,
}

#[table("profiles")]
pub struct Profiles {
    #[column(primary_key, auto_increment)]
    pub id: i64,
    #[column(not_null, references = Users::id, on_delete = "cascade")]
    pub user_id: i64,
    #[column(not_null)]
    pub bio: String,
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
    pub published: bool,
}

#[table("comments")]
pub struct Comments {
    #[column(primary_key, auto_increment)]
    pub id: i64,
    #[column(not_null, references = Posts::id, on_delete = "cascade")]
    pub post_id: i64,
    #[column(not_null)]
    pub body: String,
}

relations! {
    users {
        profile: One<Profiles> { from: users.id, to: profiles.user_id },
        posts: Many<Posts> { from: users.id, to: posts.author_id },
    },
    posts {
        author: One<Users> { from: posts.author_id, to: users.id },
        comments: Many<Comments> { from: posts.id, to: comments.post_id },
    }
}

struct CountingExecutor {
    inner: SqliteDb,
    query_count: Arc<AtomicUsize>,
}

impl QueryExecutor for CountingExecutor {
    async fn execute_raw(&self, compiled: CompiledQuery) -> Result<u64> {
        self.query_count.fetch_add(1, Ordering::SeqCst);
        self.inner.execute_raw(compiled).await
    }

    async fn fetch_raw_rows(&self, compiled: CompiledQuery) -> Result<Vec<SqliteRow>> {
        self.query_count.fetch_add(1, Ordering::SeqCst);
        self.inner.fetch_raw_rows(compiled).await
    }
}

#[derive(Debug, Deserialize, PartialEq)]
struct PostWithComments {
    id: i64,
    title: String,
    published: i64,
    comments: Vec<Comments>,
}

#[derive(Debug, Deserialize, PartialEq)]
struct UserTree {
    id: i64,
    name: String,
    #[serde(default)]
    password_hash: Option<String>,
    profile: Option<Profiles>,
    posts: Vec<PostWithComments>,
}

#[tokio::test]
async fn test_single_query_relational_nested_3_levels_with_filtering_and_projections() -> Result<()>
{
    let db = SqliteDb::connect("sqlite::memory:").await?;
    db.execute_ddl(&UsersTable::schema().to_create_sql::<SqliteDialect>())
        .await?;
    db.execute_ddl(&ProfilesTable::schema().to_create_sql::<SqliteDialect>())
        .await?;
    db.execute_ddl(&PostsTable::schema().to_create_sql::<SqliteDialect>())
        .await?;
    db.execute_ddl(&CommentsTable::schema().to_create_sql::<SqliteDialect>())
        .await?;

    let alice = db
        .insert(users)
        .values(NewUsers {
            name: "Alice".to_string(),
            password_hash: "secret_hash_123".to_string(),
        })
        .returning()
        .fetch_one(&db)
        .await?;

    let bob = db
        .insert(users)
        .values(NewUsers {
            name: "Bob".to_string(),
            password_hash: "secret_hash_456".to_string(),
        })
        .returning()
        .fetch_one(&db)
        .await?;

    db.insert(profiles)
        .values(NewProfiles {
            user_id: alice.id,
            bio: "Rust systems engineer".to_string(),
        })
        .execute(&db)
        .await?;

    let alice_posts = db
        .insert(posts)
        .values_many([
            NewPosts {
                author_id: alice.id,
                title: "Published Post".to_string(),
                published: true,
            },
            NewPosts {
                author_id: alice.id,
                title: "Draft Post".to_string(),
                published: false,
            },
        ])
        .returning()
        .fetch_all(&db)
        .await?;

    db.insert(comments)
        .values_many([
            NewComments {
                post_id: alice_posts[0].id,
                body: "First comment".to_string(),
            },
            NewComments {
                post_id: alice_posts[0].id,
                body: "Second comment".to_string(),
            },
            NewComments {
                post_id: alice_posts[1].id,
                body: "Draft comment".to_string(),
            },
        ])
        .execute(&db)
        .await?;

    // Verify Postgres SQL compilation parity (json_agg + json_build_object)
    let rel_query = db
        .query(users)
        .columns(exclude_cols!(users.password_hash))
        .order_by(users.id, Direction::Asc)
        .with(|r| r.profile)
        .with_filtered(
            |r| r.posts,
            |p| {
                p.columns(include_cols!(posts.id, posts.title, posts.published))
                    .where_clause(eq(posts.published, true))
                    .order_by(posts.id, Direction::Asc)
                    .with_filtered(
                        |pr| pr.comments,
                        |c| c.order_by(comments.id, Direction::Desc).limit(1),
                    )
            },
        )
        .deserialize_as::<UserTree>();

    let pg_compiled = rel_query.to_sql::<PostgresDialect>();
    assert!(pg_compiled.sql.contains("json_build_object("));
    assert!(pg_compiled.sql.contains("json_agg("));

    // Execute with atomic query counter and assert exact single-query execution (query_count == 1)
    let counter = Arc::new(AtomicUsize::new(0));
    let tracked_db = CountingExecutor {
        inner: db,
        query_count: Arc::clone(&counter),
    };

    let tree = rel_query.find_many(&tracked_db).await?;
    assert_eq!(counter.load(Ordering::SeqCst), 1);
    assert_eq!(tree.len(), 2);

    // Alice assertions: password_hash excluded, profile present, only published post included, only 1 latest comment included
    assert_eq!(tree[0].name, "Alice");
    assert_eq!(tree[0].password_hash, None);
    assert_eq!(
        tree[0].profile.as_ref().map(|p| p.bio.as_str()),
        Some("Rust systems engineer")
    );
    assert_eq!(tree[0].posts.len(), 1);
    assert_eq!(tree[0].posts[0].title, "Published Post");
    assert_eq!(tree[0].posts[0].comments.len(), 1);
    assert_eq!(tree[0].posts[0].comments[0].body, "Second comment");

    // Bob assertions: missing One<Profiles> -> None, empty Many<Posts> -> vec![] (not null)
    assert_eq!(tree[1].id, bob.id);
    assert_eq!(tree[1].name, "Bob");
    assert_eq!(tree[1].profile, None);
    assert!(tree[1].posts.is_empty());

    Ok(())
}
