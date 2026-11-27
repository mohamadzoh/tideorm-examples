//! The entity manager: an identity map, aggregate saves and a unit of work.
//!
//! ```sh
//! cargo run --example entity_manager
//! ```

use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

#[tideorm::model(table = "em_customers")]
pub struct Customer {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub name: String,

    #[tideorm(has_many = "Order", foreign_key = "customer_id")]
    pub orders: HasMany<Order>,
}

#[tideorm::model(table = "em_orders")]
pub struct Order {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub customer_id: i64,
    pub reference: String,
    pub total_cents: i64,
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    TideConfig::init()
        .database(database_url())
        .models::<(Customer, Order)>()
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;
    let customer = Customer::create(Customer {
        name: "Ada".into(),
        ..Default::default()
    })
    .await?;
    Order::create(Order {
        customer_id: customer.id,
        reference: "A-1".into(),
        total_cents: 1_200,
        ..Default::default()
    })
    .await?;
    Order::create(Order {
        customer_id: customer.id,
        reference: "A-2".into(),
        total_cents: 800,
        ..Default::default()
    })
    .await?;

    // One manager is one persistence context: give each request or job its own.
    let em = EntityManager::new(require_db()?);

    section("Identity map");
    let mut ada = em
        .find::<Customer>(customer.id)
        .await?
        .expect("the customer exists");
    let again = em
        .find::<Customer>(customer.id)
        .await?
        .expect("the customer exists");
    assert_eq!(again.name, ada.name); // served from the map, no second query

    section("Aggregate save");
    // Load a relation inside the context, then change it as a plain Vec.
    em.load(&mut ada.orders).await?;
    let orders = ada.orders.as_mut().expect("the orders are loaded");
    orders.retain(|order| order.reference != "A-2"); // removed: deleted on save
    orders[0].total_cents = 1_500; // changed: updated
    orders.push(Order {
        reference: "A-3".into(),
        total_cents: 300,
        ..Default::default()
    }); // new: inserted
    ada.name = "Ada Lovelace".into();

    // The root and every loaded relation, in one transaction; the new order gets its key.
    let saved = em.save(&ada).await?;
    let references: Vec<_> = saved
        .orders
        .get_cached()
        .unwrap()
        .iter()
        .map(|o| o.reference.clone())
        .collect();
    println!("orders after save: {references:?}");
    assert_eq!(
        Order::query()
            .where_eq(Order::CUSTOMER_ID, customer.id)
            .count()
            .await?,
        2
    );
    let total: i64 = Order::query().sum(Order::TOTAL_CENTS).await?;
    assert_eq!(total, 1_800);

    section("Unit of work");
    // Managed handles: edits are recorded, and one flush writes them all.
    let managed = em
        .find_managed::<Customer>(customer.id)
        .await?
        .expect("the customer exists");
    managed.edit(|c| c.name = "Countess Lovelace".into());
    let grace = em.persist(Customer {
        name: "Grace".into(),
        ..Default::default()
    });
    let draft = em.persist(Order {
        customer_id: customer.id,
        reference: "A-4".into(),
        ..Default::default()
    });
    println!(
        "states before flush: {:?}, {:?}",
        managed.state(),
        grace.state()
    );
    assert_eq!(grace.state(), EntityState::New);

    em.flush().await?; // inserts, then updates, then deletes, in one transaction
    assert!(grace.get().id > 0);
    assert_eq!(
        Customer::find_or_fail(customer.id).await?.name,
        "Countess Lovelace"
    );

    em.remove(&draft);
    em.flush().await?;
    assert!(
        Order::query()
            .where_eq(Order::REFERENCE, "A-4")
            .first()
            .await?
            .is_none()
    );

    // A detached entity is no longer written.
    em.detach(&grace);
    grace.edit(|c| c.name = "Not saved".into());
    em.flush().await?;
    assert_eq!(Customer::find_or_fail(grace.get().id).await?.name, "Grace");

    println!("\nentity_manager: done");
    Ok(())
}
