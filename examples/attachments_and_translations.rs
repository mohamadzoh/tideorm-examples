//! File attachments and translated fields, each kept in one JSON column of the model.
//!
//! ```sh
//! cargo run --example attachments_and_translations
//! ```

use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

#[tideorm::model(
    table = "listings",
    has_one_files = "cover",
    has_many_files = "photos",
    translatable = "title,summary",
    languages = "en,fr,ar",
    fallback_language = "en"
)]
pub struct Listing {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    // The default-language values.
    pub title: String,
    pub summary: String,
    pub price_cents: i64,
    pub files: Option<JsonValue>,
    pub translations: Option<JsonValue>,
}

// The derive records the slots and fields; these impls say which column holds them.
impl HasAttachments for Listing {
    fn has_one_files() -> Vec<&'static str> {
        vec!["cover"]
    }
    fn has_many_files() -> Vec<&'static str> {
        vec!["photos"]
    }
    fn get_files_data(&self) -> Result<FilesData, AttachmentError> {
        Ok(self
            .files
            .as_ref()
            .map(FilesData::from_json)
            .unwrap_or_default())
    }
    fn set_files_data(&mut self, data: FilesData) -> Result<(), AttachmentError> {
        self.files = Some(data.to_json());
        Ok(())
    }
}

impl HasTranslations for Listing {
    fn translatable_fields() -> Vec<&'static str> {
        vec!["title", "summary"]
    }
    // One language policy: the model's own attributes.
    fn allowed_languages() -> Vec<String> {
        <Self as ModelMeta>::allowed_languages()
    }
    fn fallback_language() -> String {
        <Self as ModelMeta>::fallback_language()
    }
    fn get_translations_data(&self) -> Result<TranslationsData, TranslationError> {
        Ok(self
            .translations
            .as_ref()
            .map(TranslationsData::from_json)
            .unwrap_or_default())
    }
    fn set_translations_data(&mut self, data: TranslationsData) -> Result<(), TranslationError> {
        self.translations = Some(data.to_json());
        Ok(())
    }
    fn get_default_value(&self, field: &str) -> Result<JsonValue, TranslationError> {
        match field {
            "title" => Ok(json!(self.title)),
            "summary" => Ok(json!(self.summary)),
            _ => Err(TranslationError::InvalidField(field.to_string())),
        }
    }
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    TideConfig::init()
        .database(database_url())
        .models::<Listing>()
        .sync(true)
        .force_sync(true)
        // `to_json()` turns each stored key into a URL.
        .file_base_url("https://cdn.example.com/uploads")
        .connect()
        .await?;

    let mut listing = Listing::create(Listing {
        title: "Sunny flat".into(),
        summary: "Two rooms near the park".into(),
        price_cents: 120_000,
        ..Default::default()
    })
    .await?;

    section("Attachments");
    // Every method changes the model in memory; save it to store the change.
    listing.attach("cover", "listings/1/cover.jpg")?; // a has-one slot: replaces
    listing.attach_many(
        "photos",
        ["listings/1/kitchen.jpg", "listings/1/garden.jpg"],
    )?; // has-many: appends
    let upload = FileAttachment::with_metadata(
        "listings/1/bedroom.jpg",
        Some("IMG_0042.jpg"),
        Some(48_213),
        Some("image/jpeg"),
    )
    .add_metadata("width", 1920);
    listing.attach_with_metadata("photos", upload)?;
    listing.detach("photos", Some("listings/1/garden.jpg"))?;
    // Read back what was stored.
    let mut listing = Listing::find_or_fail(listing.update().await?.id).await?;
    let cover = listing.get_file("cover")?.expect("the cover was attached");
    println!("cover: {} ({})", cover.key, cover.filename);
    for photo in listing.get_files("photos")? {
        println!(
            "photo: {} {:?} {:?}",
            photo.filename, photo.mime_type, photo.size
        );
    }
    assert_eq!(listing.count_files("photos")?, 2);

    section("Translations");
    listing.set_translations(
        "title",
        [("fr", "Appartement ensoleillé"), ("ar", "شقة مشمسة")],
    )?;
    // A request payload shaped {"field": {"lang": "value"}}; checked as a whole.
    let body = json!({ "summary": { "fr": "Deux pièces près du parc" } });
    listing.apply_translations(TranslationInput::from_json(&body)?)?;
    // A language the model does not allow is refused.
    assert!(
        listing
            .set_translation("title", "de", "Sonnige Wohnung")
            .is_err()
    );
    let listing = Listing::find_or_fail(listing.update().await?.id).await?;
    assert_eq!(
        listing.get_translated("title", "fr")?,
        json!("Appartement ensoleillé")
    );
    // No Arabic summary: the fallback language's, then the model's own value.
    assert_eq!(
        listing.get_translated("summary", "ar")?,
        json!("Two rooms near the park")
    );
    println!("title in: {:?}", listing.available_languages("title")?);

    section("JSON output");
    // Translated fields in one language, attachments as URLs, raw columns left out.
    let body = listing.to_json_in("fr");
    println!("{}", serde_json::to_string_pretty(&body)?);
    assert_eq!(body["title"], "Appartement ensoleillé");
    assert_eq!(
        body["cover"]["url"],
        "https://cdn.example.com/uploads/listings/1/cover.jpg"
    );
    assert!(body.get("translations").is_none() && body.get("files").is_none());

    println!("\nattachments_and_translations: done");
    Ok(())
}
