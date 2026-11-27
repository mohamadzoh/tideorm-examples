//! One-to-one, one-to-many and belongs-to relations: lazy loads, eager loads
//! without N+1 queries, filtering by related rows, and nested saves.
//!
//! ```sh
//! cargo run --example relations
//! ```

use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

// A relation is a field, not a column. Keys are never guessed: name them.
#[tideorm::model(table = "authors")]
pub struct Author {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub name: String,

    #[tideorm(has_one = "Profile", foreign_key = "author_id")]
    pub profile: HasOne<Profile>,
    #[tideorm(has_many = "Post", foreign_key = "author_id")]
    pub posts: HasMany<Post>,
}

#[tideorm::model(table = "profiles")]
pub struct Profile {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub author_id: i64,
    pub bio: String,
}

#[tideorm::model(table = "posts")]
pub struct Post {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub author_id: i64,
    pub title: String,
    pub published: bool,

    #[tideorm(belongs_to = "Author", foreign_key = "author_id")]
    pub author: BelongsTo<Author>,
    #[tideorm(has_many = "Comment", foreign_key = "post_id")]
    pub comments: HasMany<Comment>,
}

#[tideorm::model(table = "comments")]
pub struct Comment {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub post_id: i64,
    pub body: String,
}

fn post(title: &str, published: bool) -> Post {
    Post {
        title: title.into(),
        published,
        ..Default::default()
    }
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    TideConfig::init()
        .database(database_url())
        .models::<(Author, Profile, Post, Comment)>()
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;

    section("Nested save");
    // The parent is saved first and each child's foreign key set to its key, in one
    // transaction: a child that fails rolls the parent back too.
    let ada = Author {
        name: "Ada".into(),
        ..Default::default()
    };
    let posts = vec![post("Notes on the Engine", true), post("Draft", false)];
    let (ada, posts) = ada.save_with_many(posts, Post::AUTHOR_ID).await?;
    assert!(posts.iter().all(|post| post.author_id == ada.id));

    let profile = Profile {
        bio: "Mathematician".into(),
        ..Default::default()
    };
    let (ada, _profile) = ada.save_with_one(profile, Profile::AUTHOR_ID).await?;

    let (grace, _) = Author {
        name: "Grace".into(),
        ..Default::default()
    }
    .save_with_many(vec![post("COBOL", true)], Post::AUTHOR_ID)
    .await?;
    Author::create(Author {
        name: "Alan".into(),
        ..Default::default()
    })
    .await?;

    for (post, body) in [
        (&posts[0], "Brilliant"),
        (&posts[0], "Ahead of its time"),
        (&posts[1], "Finish it!"),
    ] {
        Comment::create(Comment {
            post_id: post.id,
            body: body.into(),
            ..Default::default()
        })
        .await?;
    }

    section("Lazy loading");
    // Each wrapper queries when asked; a loaded model's relations are ready to use.
    let ada = Author::find_or_fail(ada.id).await?;
    let bio = ada.profile.load().await?.map(|profile| profile.bio);
    println!("{}: {bio:?}, {} posts", ada.name, ada.posts.count().await?);
    assert_eq!(bio.as_deref(), Some("Mathematician"));

    // `load_with` shapes the relation's query.
    let published = ada
        .posts
        .load_with(|q| q.where_eq(Post::PUBLISHED, true).order_asc(Post::TITLE))
        .await?;
    assert_eq!(published.len(), 1);

    let first_post = Post::find_or_fail(posts[0].id).await?;
    let author = first_post
        .author
        .load()
        .await?
        .expect("the post has an author");
    assert_eq!(author.name, "Ada");

    section("Eager loading");
    // Two extra queries load every author's posts and every post's comments,
    // however many authors there are. Typed relations are checked as they compile.
    // Filters and ordering come before `with`.
    let authors = Author::query()
        .order_asc(Author::ID)
        .with(Author::relations.profile)
        .with(Author::relations.posts.then(Post::relations.comments))
        .get()
        .await?;
    for author in &authors {
        // `get_cached` reads what the eager load put there, without a query.
        let posts = author.posts.get_cached().unwrap_or_default();
        let comments: usize = posts
            .iter()
            .map(|post| post.comments.get_cached().map_or(0, |c| c.len()))
            .sum();
        println!(
            "{}: {} posts, {} comments",
            author.name,
            posts.len(),
            comments
        );
    }
    let alan = &authors[2];
    // Loaded and empty is not the same as never loaded.
    assert!(alan.posts.is_loaded() && alan.posts.get_cached().unwrap_or_default().is_empty());
    assert_eq!(authors[0].posts.get_cached().map(|p| p.len()), Some(2));

    // A relation name as text works too, checked when the query runs.
    let commented = Post::query()
        .where_eq(Post::PUBLISHED, true)
        .with("comments")
        .get()
        .await?;
    assert_eq!(commented.len(), 2);

    section("Filtering by related rows");
    // Authors with a published post: a correlated EXISTS, no join duplicates.
    let publishing = Author::query()
        .where_has::<Post>(Post::AUTHOR_ID, Author::ID, |posts| {
            posts.where_eq(Post::PUBLISHED, true)
        })
        .order_asc(Author::NAME)
        .pluck(Author::NAME)
        .await?;
    assert_eq!(publishing, ["Ada", "Grace"]);

    let silent = Author::query()
        .where_doesnt_have::<Post>(Post::AUTHOR_ID, Author::ID, |posts| posts)
        .pluck(Author::NAME)
        .await?;
    assert_eq!(silent, ["Alan"]);

    section("Rendering a loaded relation");
    // `to_json` writes cached relations inline.
    let grace = Author::query()
        .with(Author::POSTS)
        .find_or_fail(grace.id)
        .await?;
    let json = grace.try_to_json(None)?;
    println!("{json}");
    assert_eq!(json["posts"][0]["title"], "COBOL");

    println!("\nrelations: done");
    Ok(())
}
