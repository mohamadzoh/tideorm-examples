#[tideorm::model(table = "warehouse_stock")]
#[index(name = "idx_stock_location", columns = "warehouse,aisle")]
pub struct WarehouseStock {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub product_id: i64,
    pub warehouse: String,
    pub aisle: i32,
    pub quantity: i32,
}
