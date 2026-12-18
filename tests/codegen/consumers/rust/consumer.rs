use physure_core::{PhysureError, PhysureResult, Quantity};
use serde_json::{json, Value};
use std::error::Error;
use std::io;
use std::rc::Rc;

pub fn run(
    arity: usize,
    calculate: impl Fn(&[Rc<Quantity>]) -> PhysureResult<Quantity>,
) -> Result<(), Box<dyn Error>> {
    let variants: Vec<Vec<Value>> = serde_json::from_reader(io::stdin().lock())?;
    let mut observations = Vec::new();
    for variant in variants {
        if variant.len() != arity {
            return Err("wrong argument count".into());
        }
        let mut inputs: Vec<Rc<Quantity>> = Vec::new();
        for item in variant {
            let value = if let Some(index) = item.as_u64() {
                // Reuse the same measurement object, even across two argument slots.
                inputs
                    .get(usize::try_from(index)?)
                    .ok_or("bad alias")?
                    .clone()
            } else {
                let [value, unit, uncertainty]: [String; 3] = serde_json::from_value(item)?;
                Rc::new(Quantity::with_uncertainty(
                    value.parse()?,
                    uncertainty.parse()?,
                    &unit,
                )?)
            };
            inputs.push(value);
        }
        let observation = match calculate(&inputs) {
            Ok(value) => {
                let (mean, sigma, unit) = value.display_parts();
                json!({"value": mean.to_string(), "unit": unit, "uncertainty": sigma.to_string()})
            }
            Err(PhysureError::UnitMismatch { .. }) => json!({"error": "unit_mismatch"}),
            Err(PhysureError::AssertionFailed {
                kind: "assert",
                message,
            }) if message == "runtime-sentinel" => json!({"error": "assertion_failed"}),
            Err(error) => return Err(error.into()),
        };
        observations.push(observation);
    }
    println!("{}", json!({"observations": observations}));
    Ok(())
}
