use math_bank_render::{PrintLayoutSpec, measured_group_trials};
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args()
        .skip(1)
        .map(|s| s.parse::<f64>())
        .collect::<Result<Vec<_>, _>>()?;
    let result = match args.as_slice() {
        [] => json!(PrintLayoutSpec::standard_a4()),
        &[height, remaining, group, picture, spacing, line]
            if args.iter().all(|v| v.is_finite() && *v >= 0.) =>
        {
            json!(measured_group_trials(
                height, remaining, group, picture, spacing, line
            ))
        }
        _ => {
            return Err(
                "expected millimetres: body-height remaining group picture spacing line-saving"
                    .into(),
            );
        }
    };
    println!("{result}");
    Ok(())
}
