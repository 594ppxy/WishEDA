use super::*;
use std::process::Command;
use std::sync::{Barrier, Mutex, OnceLock};
use std::time::Instant;

const BOARD: &str = r#"
const doc=await eda.dmt_SelectControl.getCurrentDocumentInfo();
if(!doc) throw Error("Open a PCB first");
const parts=await eda.pcb_PrimitiveComponent.getAll();
return {doc,parts:parts.map(p=>({ref:p.getState_Designator(),x:p.getState_X(),y:p.getState_Y()}))};
"#;
const DRC: &str = "return await eda.pcb_Drc.check(true,false,true);";

fn cli(args: &[&str]) -> Result<Value> {
    let bin = env::var("EDA_CLI").unwrap_or_else(|_| "lceda-pro".into());
    let out = Command::new(bin)
        .env_remove("PCB_API_KEY")
        .args(args)
        .output()
        .map_err(|e| format!("EDA_CLI: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned().into());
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
        let (slot, code) = match kind {
            "board" => (&self.board, BOARD),
            "drc" => (&self.drc, DRC),
            _ => return Err("unknown tool".into()),
        };
        let session = env::var("PCB_SESSION")?;
        let result = slot.get_or_init(|| {
            let _guard = self.gate.lock().unwrap();
            invoke(&session, code).map_err(|e| e.to_string())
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
