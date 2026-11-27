use tideorm::prelude::*;

#[tideorm::model(table = "catalog_products")]
#[index("category")]
#[unique_index("sku")]
pub struct CatalogProduct {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub sku: String,
    pub name: String,
    pub category: String,
    pub price_cents: i64,
    // `default` is the column's DEFAULT in the table sync creates.
    #[tideorm(default = "true")]
    pub listed: bool,
    pub description: Option<String>,
    pub created_at: DateTime<Utc>,
}
