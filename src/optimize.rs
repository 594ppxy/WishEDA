use crate::{eda, Result};
use serde_json::{json, Value};

fn candidates(x: f64, y: f64, step: f64, origin: (f64, f64)) -> Vec<Value> {
    let mut points = Vec::new();
    let baseline = (origin.0 - x).hypot(origin.1 - y);
    for dx in -2..=2 {
        for dy in -2..=2 {
            let px = x + step * f64::from(dx);
            let py = y + step * f64::from(dy);
            let distance = (px - x).hypot(py - y);
            if px.is_finite() && py.is_finite() && distance < baseline {
                points.push((distance, px, py));
            }
        }
    }
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points
        .into_iter()
        .take(9)
        .map(|(distance, x, y)| json!({"x":x,"y":y,"distance":distance}))
        .collect()
}

pub fn run(args: Vec<String>) -> Result<Value> {
    let [tab, id, x, y, step] = args.as_slice() else {
        return Err("optimize TAB ID TARGET_X TARGET_Y STEP".into());
    };
    let (x, y, step) = (x.parse::<f64>()?, y.parse::<f64>()?, step.parse::<f64>()?);
    if ![x, y, step].iter().all(|n| n.is_finite()) || step <= 0.0 {
        return Err("Expected finite coordinates and positive step".into());
    }
    let snapshot = eda::pcb("board", Value::Null)?;
    if snapshot["doc"]["tabId"] != tab.as_str() {
        return Err("Wrong PCB".into());
    }
    let part = snapshot["parts"]
        .as_array()
        .ok_or("Missing parts")?
        .iter()
        .find(|p| p["id"] == id.as_str())
        .ok_or("Unknown part")?;
    if part["locked"] != false {
        return Err("Locked part".into());
    }
    let origin = (
        part["x"].as_f64().ok_or("Missing X")?,
        part["y"].as_f64().ok_or("Missing Y")?,
    );
    let points = candidates(x, y, step, origin);
    eda::pcb(
        "optimize",
        json!({"tab":tab,"id":id,"original":part,"target":{"x":x,"y":y},"points":points}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_strict_improvements_nearest_first() {
        let points = candidates(0., 0., 10., (11., 0.));
        assert_eq!(points.len(), 5);
        assert_eq!(points[0]["distance"], 0.);
        assert!(candidates(0., 0., 10., (0., 0.)).is_empty());
        assert_eq!(candidates(0., 0., 10., (100., 0.)).len(), 9);
    }
}
