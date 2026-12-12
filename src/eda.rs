use super::*;
use std::process::Command;
use std::sync::{Barrier, Mutex, OnceLock};
use std::time::Instant;

const PCB: &str = include_str!("pcb.js");

pub fn move_part(args: Vec<String>) -> Result<Value> {
    if args.len() != 6 {
        return Err("move TAB ID X Y TO_X TO_Y".into());
    }
    let coords = args[2..]
        .iter()
        .map(|n| n.parse::<f64>())
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if !coords.iter().all(|n| n.is_finite()) {
        return Err("Expected finite coordinates".into());
    }
    let plan = json!({"tab":args[0],"id":args[1],"x":coords[0],"y":coords[1],"toX":coords[2],"toY":coords[3]});
    pcb("move", plan)
}

pub fn pcb(action: &str, plan: Value) -> Result<Value> {
    cli(&[
        "invoke",
        "--session",
        &env::var("PCB_SESSION")?,
        "--timeout",
        "60000",
        "--args",
        &json!({"action":action,"plan":plan}).to_string(),
        "--code",
        PCB,
    ])
}

fn cli(args: &[&str]) -> Result<Value> {
    let bin = env::var("EDA_CLI").unwrap_or_else(|_| "lceda-pro".into());
    let out = Command::new(bin)
        .env_remove("PCB_API_KEY")
        .args(args)
        .output()
        .map_err(|e| format!("EDA_CLI: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
        .into());
    }
    let v: Value = serde_json::from_slice(&out.stdout)?;
    if v["ok"] != true || v.get("value").is_none() {
        return Err(format!("CLI: {v}").into());
    }
    Ok(v["value"].clone())
}
pub fn sessions() -> Result<Value> {
    cli(&["session", "list"])
}
fn invoke(session: &str, code: &str) -> Result<Value> {
    cli(&[
        "invoke",
        "--session",
        session,
        "--timeout",
        "60000",
        "--code",
        code,
    ])
}

#[derive(Default)]
pub struct Broker {
    gate: Mutex<()>,
    board: OnceLock<std::result::Result<Value, String>>,
    drc: OnceLock<std::result::Result<Value, String>>,
}
impl Broker {
    pub fn read(&self, kind: &str) -> Result<&Value> {
        let slot = match kind {
            "board" => &self.board,
            "drc" => &self.drc,
            _ => return Err("unknown tool".into()),
        };
        let result = slot.get_or_init(|| {
            let _guard = self.gate.lock().unwrap();
            pcb(kind, Value::Null).map_err(|e| e.to_string())
        });
        result.as_ref().map_err(|e| e.clone().into())
    }
}

// Deliberately bypass the normal gate for this read-only diagnostic.
pub fn probe() -> Result<()> {
    let session = env::var("PCB_SESSION")?;
    for n in [1, 2, 4, 8] {
        let barrier = Barrier::new(n);
        let start = Instant::now();
        let results = std::thread::scope(|s| {
            let jobs:Vec<_>=(0..n).map(|id|s.spawn({
 let session=&session;
 let barrier=&barrier;
 move||{
 let code=format!("const start=Date.now(); await new Promise(r=>setTimeout(r,200)); return {{id:{id},start,end:Date.now(),version:await eda.sys_Environment.getEditorCurrentVersion()}};");
 barrier.wait();
 match invoke(session,&code){
 Ok(v) if v["id"]==id=>v,
 Ok(v)=>json!({"unexpected":v}),
 Err(e)=>json!({"error":e.to_string()})
 }
 }
 })).collect();
            jobs.into_iter()
                .map(|j| j.join().unwrap())
                .collect::<Vec<_>>()
        });
        println!(
            "{}",
            json!({"requests":n,"elapsed_ms":start.elapsed().as_millis(),"results":results})
        );
    }
    Ok(())
}
