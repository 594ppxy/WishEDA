use super::*;
use std::io::Read;

const SNAPSHOT_MAX: u64 = 512_000;
const AUDIT_CONTEXT_MAX: usize = 32_000;

struct Capture {
    evidence: Value,
    available: bool,
}

fn audit(path: Option<&str>) -> Result<Value> {
    let v = match path {
        Some(path) => {
            let mut bytes = vec![];
            fs::File::open(path)?
                .take(SNAPSHOT_MAX + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() as u64 > SNAPSHOT_MAX {
                return Err("snapshot exceeds 512000 bytes".into());
            }
            serde_json::from_slice(&bytes)?
        }
        None => eda::pcb("audit", Value::Null)?,
    };
    if v["board"]["doc"]["tabId"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .is_none()
        || !v["board"]["parts"].is_array()
        || !v["drc"].is_array()
    {
        return Err("invalid audit: expected board.doc.tabId, board.parts and drc".into());
    }
    Ok(v)
}

fn capture(path: Option<&str>) -> Capture {
    let source = if path.is_some() {
        "snapshot"
    } else {
        "live_eda"
    };
    match audit(path) {
        Ok(v) => Capture {
            available: true,
            evidence: json!({"status":"ok","source":source,"data":v}),
        },
        Err(e) => Capture {
            available: false,
            evidence: json!({"status":"unavailable","source":source,"error":e.to_string()}),
        },
    }
}

fn task_list(plan: &Value, tools: &[&str]) -> Result<Vec<Value>> {
    let tasks = plan["tasks"]
        .as_array()
        .filter(|t| (1..=8).contains(&t.len()))
        .ok_or("expected 1..8 review tasks")?;
    tasks
        .iter()
        .map(|task| {
            let tool = task["tool"]
                .as_str()
                .filter(|tool| tools.contains(tool))
                .ok_or("review planner chose an unavailable tool")?;
            let goal = task["goal"]
                .as_str()
                .filter(|goal| !goal.trim().is_empty() && goal.len() <= 1500)
                .ok_or("missing or oversized review task goal")?;
            if tool == "docs" {
                let query = task["query"]
                    .as_str()
                    .filter(|query| !query.trim().is_empty() && query.len() <= 200)
                    .ok_or("missing or oversized document query")?;
                Ok(json!({"tool":tool,"goal":goal,"query":query.trim()}))
            } else {
                Ok(json!({"tool":tool,"goal":goal}))
            }
        })
        .collect()
}

fn run_task(model: &Model, capture: &Capture, task: &Value) -> Value {
    let tool = task["tool"].as_str().unwrap_or_default();
    let data = match tool {
        "docs" => docs(task["query"].as_str().unwrap_or_default()),
        "board" | "drc" => {
            let v = &capture.evidence["data"][tool];
            if v.to_string().len() > AUDIT_CONTEXT_MAX {
                Err("audit evidence exceeds model context budget; retained in report".into())
            } else {
                Ok(v.clone())
            }
        }
        "reason" => Ok(Value::Null),
        _ => Err("unsupported review tool".into()),
    };
    let data = match data {
        Ok(data) => data,
        Err(e) => return json!({"task":task,"status":"failed","error":e.to_string()}),
    };
    let result = model
        .ask(
            include_str!("../prompts/worker.md"),
            json!({"task":task,"data":data,"evidence_source":capture.evidence["source"]}),
        )
        .and_then(|answer| Ok(serde_json::from_str::<Value>(&answer)?))
        .and_then(|answer| {
            if ["findings", "evidence", "unknowns"]
                .iter()
                .all(|k| answer[*k].is_array())
            {
                Ok(answer)
            } else {
                Err("worker returned invalid review schema".into())
            }
        });
    let missing_docs = tool == "docs" && data.as_array().is_some_and(Vec::is_empty);
    let sources = if tool == "docs" { data } else { Value::Null };
    match result {
        Ok(output) => json!({
            "task":task,"status":if missing_docs {"no_hits"} else {"ok"},
            "document_hits":sources,"model_output":output
        }),
        Err(e) => json!({
            "task":task,"status":"failed","document_hits":sources,"error":e.to_string()
        }),
    }
}

pub fn run(args: Vec<String>) -> Result<()> {
    let (path, goal) = match args.as_slice() {
        [goal] if !goal.starts_with("--") => (None, goal.as_str()),
        [flag, path, goal] if flag == "--snapshot" => (Some(path.as_str()), goal.as_str()),
        _ => return Err("review [--snapshot AUDIT.json] '需求'".into()),
    };
    if goal.trim().is_empty() || goal.len() > 8000 {
        return Err("review requires a goal of 1..8000 bytes".into());
    }
    let model = Model::new()?;
    let limit = model.parallelism()?;
    let capture = capture(path);
    let mut tools = vec!["reason"];
    if env::var("PCB_DOCS").is_ok() {
        tools.push("docs");
    }
    if capture.available {
        tools.extend(["board", "drc"]);
    }
    let planned = model
        .ask(
            include_str!("../prompts/plan.md"),
            json!({"goal":goal,"tools":tools}),
        )
        .and_then(|answer| task_list(&serde_json::from_str(&answer)?, &tools));
    let mut reports = vec![];
    let mut issues = vec![];
    if !capture.available {
        issues.push("没有取得有效的板数据及 DRC，不能判断当前板是否通过检查。".to_owned());
    }
    match planned {
        Ok(tasks) => {
            for group in tasks.chunks(limit) {
                thread::scope(|s| {
                    let jobs: Vec<_> = group
                        .iter()
                        .map(|task| {
                            let (model, capture) = (&model, &capture);
                            s.spawn(move || run_task(model, capture, task))
                        })
                        .collect();
                    for (task, job) in group.iter().zip(jobs) {
                        reports.push(job.join().unwrap_or_else(
                            |_| json!({"task":task,"status":"failed","error":"worker panicked"}),
                        ));
                    }
                });
            }
        }
        Err(e) => issues.push(format!("无法生成研究计划：{e}")),
    }
    if reports.iter().any(|r| r["status"] != "ok") {
        issues.push("部分研究任务失败或没有匹配资料，请查看 tasks。".into());
    }
    let summary = if reports.is_empty() {
        None
    } else {
        let baseline = if capture.available {
            json!({
                "source":capture.evidence["source"],
                "part_count":capture.evidence["data"]["board"]["parts"].as_array().map(Vec::len),
                "drc_item_count":capture.evidence["data"]["drc"].as_array().map(Vec::len)
            })
        } else {
            json!({"status":"unavailable"})
        };
        // Raw tool results and provider errors stay in the local report, not this model request.
        let findings: Vec<Value> = reports
            .iter()
            .map(
                |r| json!({"task":r["task"],"status":r["status"],"model_output":r["model_output"]}),
            )
            .collect();
        match model.ask(
            include_str!("../prompts/review.md"),
            json!({"goal":goal,"baseline":baseline,"reports":findings}),
        ) {
            Ok(text) if !text.trim().is_empty() => Some(text),
            Ok(_) => {
                issues.push("模型返回了空白审查摘要。".into());
                None
            }
            Err(_) => {
                issues.push("未能生成模型审查摘要；原始证据仍保留。".into());
                None
            }
        }
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "schema_version":1,
            "mode":if path.is_some() {"snapshot"} else {"live_eda"},
            "status":if issues.is_empty() {"collected"} else {"partial"},
            "goal":goal,"audit":capture.evidence,"tasks":reports,
            "model_summary":summary,"limitations":issues
        }))?
    );
    Ok(())
}
