use crate::{eda, Result};
use serde_json::{json, Value};
use std::{thread, time::Duration};

fn status(tab: &str, id: &str) -> Result<Value> {
    eda::pcb("status", json!({"tab":tab,"id":id}))
}

pub fn execute(action: &str, args: Vec<String>) -> Result<()> {
    let (tab, id, start) = match (action, args.as_slice()) {
        ("status", [tab, id]) => (tab, id.to_string(), Value::Null),
        ("layout" | "route", [tab]) => {
            let start = eda::pcb(action, json!({"tab":tab}))?;
            let id = start["jobId"].as_str().ok_or("Missing job ID")?.to_owned();
            eprintln!("Resume: pcb-agent status {tab} {id}");
            (tab, id, start)
        }
        _ => return Err("Expected layout TAB | route TAB | status TAB JOB_ID".into()),
    };
    for poll in 0..=10 {
        let report = status(tab, &id)?;
        let state = report["job"]["state"].as_str().ok_or("Missing job state")?;
        match state {
            "queued" | "running" if action != "status" && poll < 10 => {
                thread::sleep(Duration::from_secs(1));
            }
            "completed" | "canceled" | "failed" | "queued" | "running" => {
                println!("{}", json!({"submission":start,"result":report}));
                if matches!(state, "failed" | "canceled") {
                    return Err(format!("Job {state}").into());
                }
                if state != "completed" && action != "status" {
                    return Err("Still active. Resume with status".into());
                }
                return Ok(());
            }
            _ => return Err(format!("Unexpected job state {state}").into()),
        }
    }
    unreachable!()
}
