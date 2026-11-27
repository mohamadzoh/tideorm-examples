//! Many-to-many through a pivot model, polymorphic relations, and trees in one table.
//!
//! ```sh
//! cargo run --example relations_advanced
//! ```

use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

#[tideorm::model(table = "articles")]
pub struct Article {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub title: String,

    // `foreign_key` is the pivot column holding this model's key, `related_key` the
    // one holding the tag's.
    #[tideorm(
        has_many_through = "Tag",
        foreign_key = "article_id",
        related_key = "tag_id"
    )]
    pub tags: HasManyThrough<Tag, ArticleTag>,
    // Images belong to articles or videos through `imageable_type`/`imageable_id`.
    #[tideorm(morph_name = "imageable")]
    pub images: MorphMany<Image>,
}

#[tideorm::model(table = "tags")]
#[unique_index("name")]
pub struct Tag {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub name: String,
}

#[tideorm::model(table = "article_tags")]
#[unique_index("article_id,tag_id")]
pub struct ArticleTag {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub article_id: i64,
    pub tag_id: i64,
}

#[tideorm::model(table = "videos")]
pub struct Video {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub url: String,

    #[tideorm(morph_name = "imageable")]
    pub thumbnail: MorphOne<Image>,
}

#[tideorm::model(table = "images")]
pub struct Image {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub path: String,
    // The owner's table name and key.
    pub imageable_type: String,
    pub imageable_id: i64,

    #[tideorm(morph_name = "imageable")]
    pub imageable: MorphTo<Article>,
}

// A hierarchy in one table: each category points at its parent.
#[tideorm::model(table = "categories")]
pub struct Category {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub name: String,
    pub parent_id: Option<i64>,

    #[tideorm(foreign_key = "parent_id")]
    pub parent: SelfRef<Category>,
    #[tideorm(foreign_key = "parent_id")]
    pub children: SelfRefMany<Category>,
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    TideConfig::init()
        .database(database_url())
        .models::<(Article, Tag, ArticleTag, Video, Image, Category)>()
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;

    section("Many-to-many");
    let tags = Tag::insert_all(
        ["rust", "databases", "async", "orm"]
            .map(|name| Tag {
                name: name.into(),
                ..Default::default()
            })
            .to_vec(),
    )
    .await?;
    let [rust, databases, asynchronous, orm] = [0, 1, 2, 3].map(|i| tags[i].id);

    let article = Article::create(Article {
        title: "Async ORMs".into(),
        ..Default::default()
    })
    .await?;
    article.tags.attach(rust).await?;
    // Attaching a pair that is already linked writes no second row.
    article.tags.attach(rust).await?;
    article.tags.attach_many([databases, asynchronous]).await?;
    assert_eq!(article.tags.count().await?, 3);

    // `sync` makes the set exactly this, in one transaction.
    article.tags.sync([rust, orm]).await?;
    let mut names: Vec<String> = article
        .tags
        .load()
        .await?
        .into_iter()
        .map(|t| t.name)
        .collect();
    names.sort();
    println!("tags after sync: {names:?}");
    assert_eq!(names, ["orm", "rust"]);
    assert_eq!(ArticleTag::count().await?, 2);

    // Eager loading reads the pivot rows, then the tags, for every article at once.
    let loaded = Article::query()
        .with(Article::relations.tags)
        .first_or_fail()
        .await?;
    assert_eq!(loaded.tags.get_cached().map(|t| t.len()), Some(2));

    assert_eq!(article.tags.detach(orm).await?, 1);
    assert_eq!(article.tags.detach_all().await?, 1);

    section("Polymorphic");
    let video = Video::create(Video {
        url: "https://example.com/intro.mp4".into(),
        ..Default::default()
    })
    .await?;
    // The type column holds the owner's table name.
    for (owner_type, owner_id, path) in [
        ("articles", article.id, "cover.png"),
        ("articles", article.id, "diagram.png"),
        ("videos", video.id, "thumb.jpg"),
    ] {
        Image::create(Image {
            path: path.into(),
            imageable_type: owner_type.into(),
            imageable_id: owner_id,
            ..Default::default()
        })
        .await?;
    }
    assert_eq!(article.images.count().await?, 2);
    let thumbnail = video
        .thumbnail
        .load()
        .await?
        .expect("the video has a thumbnail");
    assert_eq!(thumbnail.path, "thumb.jpg");

    // `MorphTo` loads the owner, whichever table it is in.
    let image = Image::query()
        .where_eq(Image::PATH, "thumb.jpg")
        .first_or_fail()
        .await?;
    assert!(image.imageable.is_type::<Video>());
    let owner = image
        .imageable
        .load_as::<Video>()
        .await?
        .expect("a video owns it");
    println!("{} belongs to the video {}", image.path, owner.url);
    // Asking for another owner type is `None`, not an error.
    assert!(image.imageable.load_as::<Article>().await?.is_none());

    section("Trees");
    let root = Category::create(Category {
        name: "Hardware".into(),
        ..Default::default()
    })
    .await?;
    let mut ids = vec![root.id];
    for (name, parent) in [
        ("Computers", 0),
        ("Laptops", 1),
        ("Gaming laptops", 2),
        ("Phones", 0),
    ] {
        let child = Category::create(Category {
            name: name.into(),
            parent_id: Some(ids[parent]),
            ..Default::default()
        })
        .await?;
        ids.push(child.id);
    }
    let laptops = Category::find_or_fail(ids[2]).await?;
    let parent = laptops.parent.load().await?.expect("laptops have a parent");
    assert_eq!(parent.name, "Computers");
    assert_eq!(root.children.count().await?, 2);

    // The whole subtree, three levels deep, in one recursive query.
    let subtree: Vec<String> = root
        .children
        .load_tree(3)
        .await?
        .into_iter()
        .map(|c| c.name)
        .collect();
    println!("under Hardware: {subtree:?}");
    assert_eq!(subtree.len(), 4);
    assert_eq!(subtree.last().map(String::as_str), Some("Gaming laptops")); // deepest last

    println!("\nrelations_advanced: done");
    Ok(())
}
