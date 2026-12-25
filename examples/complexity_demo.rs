//! Three functions of growing complexity, to see what pmat measures:
//!
//! ```bash
//! cargo run --example complexity_demo
//! pmat analyze complexity --path examples/complexity_demo.rs --format json
//! ```

/// One path through the function.
fn total(quantity: u32) -> u32 {
    quantity * 500
}

/// Several paths, but flat. That is easy to read, so it counts little as cognitive complexity.
fn shipping_days(customer: &str) -> u32 {
    match customer {
        "premium" => 1,
        "regular" => 3,
        "guest" => 7,
        _ => 14,
    }
}

/// Nested paths. Every level is harder to read, so cognitive complexity grows faster here.
fn price(quantity: u32, premium: bool, coupon: Option<&str>) -> u32 {
    let mut cents = total(quantity);
    for step in [10, 50, 100] {
        if quantity >= step {
            if premium {
                cents -= step * 20;
            } else if step > 10 {
                cents -= step * 10;
            }
        }
    }
    if coupon == Some("WELCOME") && cents > 300 {
        cents -= 300;
    }
    cents
}

fn main() {
    for (customer, quantity, coupon) in [("guest", 1, None), ("premium", 60, Some("WELCOME"))] {
        let cents = price(quantity, customer == "premium", coupon);
        let days = shipping_days(customer);
        println!("{customer}: {quantity} pieces cost {cents} cents and arrive in {days} days");
    }
}
