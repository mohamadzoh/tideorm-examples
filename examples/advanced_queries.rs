//! Joins, grouping, subqueries, unions, window functions and CTEs.
//!
//! ```sh
//! cargo run --example advanced_queries
//! ```

use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

#[tideorm::model(table = "departments")]
pub struct Department {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub name: String,
    pub region: String,
}

#[tideorm::model(table = "employees")]
pub struct Employee {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub name: String,
    pub department_id: i64,
    pub salary: i64,
    pub manager_id: Option<i64>,
}

#[derive(Debug, serde::Deserialize)]
struct Headcount {
    department: String,
    people: i64,
    top_salary: i64,
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    TideConfig::init()
        .database(database_url())
        .models::<(Department, Employee)>()
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;

    let departments = Department::insert_all(
        [("Engineering", "EU"), ("Sales", "US"), ("Support", "EU")]
            .map(|(name, region)| Department {
                name: name.into(),
                region: region.into(),
                ..Default::default()
            })
            .to_vec(),
    )
    .await?;
    let [eng, sales, support] = [0, 1, 2].map(|i| departments[i].id);
    // (name, department, salary, index of the manager among the rows before it)
    let staff = [
        ("Ada", eng, 180_000, None),
        ("Grace", eng, 150_000, Some(0)),
        ("Linus", eng, 120_000, Some(1)),
        ("Margaret", sales, 110_000, Some(0)),
        ("Ken", sales, 90_000, Some(3)),
        ("Barbara", support, 70_000, Some(0)),
    ];
    let mut ids: Vec<i64> = Vec::new();
    for (name, department_id, salary, manager) in staff {
        let manager_id = manager.map(|i: usize| ids[i]);
        let employee = Employee {
            name: name.into(),
            department_id,
            salary,
            manager_id,
            ..Default::default()
        };
        ids.push(Employee::create(employee).await?.id);
    }

    section("Joins");
    // A typed join to another model: its columns are written with its table.
    let in_eu = Employee::query()
        .join::<Department>(JoinType::Inner, Employee::DEPARTMENT_ID, Department::ID)
        .where_eq(Department::REGION, "EU")
        .count()
        .await?;
    assert_eq!(in_eu, 4);

    // A self-join under an alias: each employee with their manager, if any.
    let rows = Employee::query()
        .left_join_as("employees", "manager", "employees.manager_id", "manager.id")
        .select_raw("employees.name AS name, manager.name AS manager")
        .order_asc(Employee::ID)
        .get_json()
        .await?;
    for row in &rows {
        println!(
            "{:9} reports to {}",
            row["name"].as_str().unwrap(),
            row["manager"]
        );
    }
    assert!(rows[0]["manager"].is_null());

    section("Grouping");
    let headcounts: Vec<Headcount> = Employee::query()
        .inner_join("departments", "employees.department_id", "departments.id")
        .select_raw("departments.name AS department, COUNT(*) AS people, MAX(employees.salary) AS top_salary")
        .group_by("departments.name")
        .having(Aggregate::count().gte(2))
        .order_asc("departments.name")
        .get_as()
        .await?;
    println!("{headcounts:?}");
    assert_eq!(headcounts.len(), 2);
    assert_eq!(
        (
            headcounts[0].department.as_str(),
            headcounts[0].people,
            headcounts[0].top_salary
        ),
        ("Engineering", 3, 180_000)
    );

    section("Subqueries");
    // A query of another model, its values still bound.
    let eu = Department::query()
        .select([Department::ID])
        .where_eq(Department::REGION, "EU");
    assert_eq!(
        Employee::query()
            .where_in_subquery(Employee::DEPARTMENT_ID, eu)
            .count()
            .await?,
        4
    );
    // Departments that pay someone over 100k: a correlated EXISTS.
    let well_paid = Employee::query()
        .where_raw("employees.department_id = departments.id")
        .where_gt(Employee::SALARY, 100_000);
    let names = Department::query()
        .where_exists(well_paid)
        .order_asc(Department::NAME)
        .pluck(Department::NAME)
        .await?;
    assert_eq!(names, ["Engineering", "Sales"]);

    section("Unions");
    let engineers = || Employee::query().where_eq(Employee::DEPARTMENT_ID, eng);
    let top_level = || Employee::query().where_null(Employee::MANAGER_ID);
    // UNION removes the duplicate (Ada is both); UNION ALL keeps every row.
    assert_eq!(engineers().union(top_level()).get().await?.len(), 3);
    assert_eq!(engineers().union_all(top_level()).get().await?.len(), 4);

    section("Window functions");
    // A computed column per row; window values are not model fields, so read JSON.
    let ranked = Employee::query()
        .row_number(
            "place",
            Employee::DEPARTMENT_ID,
            Employee::SALARY,
            Order::Desc,
        )
        .order_asc(Employee::DEPARTMENT_ID)
        .order_desc(Employee::SALARY)
        .get_json()
        .await?;
    let best_paid: Vec<_> = ranked
        .iter()
        .filter(|r| r["place"] == 1)
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    println!("best paid per department: {best_paid:?}");
    assert_eq!(best_paid, ["Ada", "Margaret", "Barbara"]);

    let payroll = Employee::query()
        .running_sum("payroll_so_far", "salary", (), "id", Order::Asc)
        .order_asc(Employee::ID)
        .get_json()
        .await?;
    // PostgreSQL and MySQL sum integers as a decimal, which a JSON row holds as a
    // string so that no digit is lost; SQLite's sum is an integer.
    let total = &payroll.last().unwrap()["payroll_so_far"];
    let total: i64 = total
        .as_i64()
        .or_else(|| total.as_str()?.parse().ok())
        .unwrap();
    assert_eq!(total, 720_000);

    section("Common table expressions");
    // A CTE from another query, joined like a table.
    let eu_departments = Department::query()
        .where_eq(Department::REGION, "EU")
        .select([Department::ID]);
    let eu_staff = Employee::query()
        .with_query("eu_departments", eu_departments)
        .inner_join(
            "eu_departments",
            "employees.department_id",
            "eu_departments.id",
        )
        .count()
        .await?;
    assert_eq!(eu_staff, 4);

    // A recursive CTE (trusted SQL): everyone two levels below the top.
    let second_line = Employee::query()
        .with_recursive_cte(
            "org_tree",
            ["id", "depth"],
            "SELECT id, 0 FROM employees WHERE manager_id IS NULL",
            "SELECT e.id, t.depth + 1 FROM employees e INNER JOIN org_tree t ON e.manager_id = t.id",
        )
        .where_raw("id IN (SELECT id FROM org_tree WHERE depth = 2)")
        .order_asc(Employee::NAME)
        .pluck(Employee::NAME)
        .await?;
    println!("two levels down: {second_line:?}");
    assert_eq!(second_line, ["Ken", "Linus"]);

    println!("\nadvanced_queries: done");
    Ok(())
}
