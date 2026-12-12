mod eda;
mod job;
mod optimize;
mod provider;
mod review;
use serde_json::{json, Value};
use std::{env, fs, thread, time::Duration};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

struct Model {
    provider: Option<provider::Provider>,
    http: ureq::Agent,
    url: String,
    name: String,
    key: String,
}
impl Model {
    fn new() -> Result<Self> {
        let provider = provider::selected()?;
        Ok(Self {
            provider,
            http: ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(90)))
                .build()
                .into(),
            url: if provider.is_some() {
                String::new()
            } else {
                env::var("PCB_URL")?
            },
            name: if provider.is_some() {
                env::var("PCB_MODEL").unwrap_or_default()
            } else {
                env::var("PCB_MODEL")?
            },
            key: env::var("PCB_API_KEY").unwrap_or_default(),
        })
    }
    fn parallelism(&self) -> Result<usize> {
        Ok(env::var("PCB_JOBS")
            .unwrap_or_else(|_| {
                if self.provider.is_some() {
                    "1".into()
                } else {
                    "3".into()
                }
            })
            .parse::<usize>()?
            .clamp(1, 8))
    }
    fn ask(&self, system: &str, data: Value) -> Result<String> {
        if let Some(provider) = self.provider {
            return provider.ask(&self.name, system, data);
        }
        let mut req = self.http.post(&self.url);
        if !self.key.is_empty() {
            req = req.header("Authorization", format!("Bearer {}", self.key));
        }
        let reply:Value=req.send_json(json!({"model":self.name,"messages":[{"role":"system","content":system},{"role":"user","content":data.to_string()}],"max_tokens":1600}))?.body_mut().read_json()?;
        Ok(reply["choices"][0]["message"]["content"]
            .as_str()
            .ok_or("missing model content")?
            .to_owned())
    }
}
fn docs(query: &str) -> Result<Value> {
    if query.trim().is_empty() {
        return Err("empty query".into());
    }
    let mut hits = Vec::new();
    let mut files = fs::read_dir(env::var("PCB_DOCS")?)?.collect::<std::io::Result<Vec<_>>>()?;
    files.sort_by_key(|file| file.file_name());
    let query = query.to_lowercase();
    for file in files {
        if !file.file_type()?.is_file()
            || !matches!(
                file.path().extension().and_then(|s| s.to_str()),
                Some("txt" | "md")
            )
            || file.metadata()?.len() > 4_000_000
        {
            continue;
        }
        for (i, line) in fs::read_to_string(file.path())?.lines().enumerate() {
            if line.to_lowercase().contains(&query) {
                hits.push(json!({"file":file.file_name().to_string_lossy(),"line":i+1,"text":line.chars().take(500).collect::<String>()}));
                if hits.len() == 12 {
                    return Ok(json!(hits));
                }
            }
        }
    }
    Ok(json!(hits))
}
fn worker(model: &Model, broker: &eda::Broker, task: &Value) -> Result<Value> {
    let query = task["query"].as_str().unwrap_or("");
    let evidence = match task["tool"].as_str().ok_or("missing tool")? {
        "docs" => docs(query)?,
        "reason" => Value::Null,
        "board" | "drc" => {
            let data = broker.read(task["tool"].as_str().unwrap())?;
            if data.to_string().len() > 32000 {
                return Err("EDA response exceeds context budget".into());
            }
            data.clone()
        }
        _ => return Err("unsupported tool".into()),
    };
    let answer = model.ask(
        include_str!("../prompts/worker.md"),
        json!({"task":task,"data":evidence}),
    )?;
    Ok(serde_json::from_str(&answer)?)
}
fn run(goal: String) -> Result<()> {
    let model = Model::new()?;
    let mut tools = vec!["reason"];
    if env::var("PCB_DOCS").is_ok() {
        tools.push("docs")
    }
    if env::var("PCB_SESSION").is_ok() {
        tools.extend(["board", "drc"])
    }
    let plan: Value = serde_json::from_str(&model.ask(
        include_str!("../prompts/plan.md"),
        json!({"goal":goal,"tools":tools}),
    )?)?;
    let tasks = plan["tasks"]
        .as_array()
        .filter(|t| (1..=8).contains(&t.len()))
        .ok_or("expected 1..8 tasks")?;
    let broker = eda::Broker::default();
    let mut reports = vec![];
    let limit = model.parallelism()?;
    for group in tasks.chunks(limit) {
        thread::scope(|s| {
            let jobs: Vec<_> = group
                .iter()
                .map(|task| {
                    eprintln!("→ {task}");
                    s.spawn(|| worker(&model, &broker, task))
                })
                .collect();
            for (task, job) in group.iter().zip(jobs) {
                let result = job
                    .join()
                    .unwrap()
                    .unwrap_or_else(|e| json!({"error":e.to_string()}));
                reports.push(json!({"task":task,"result":result}));
            }
        });
    }
    eprintln!("{}", json!(reports));
    println!(
        "{}",
        model.ask(
            include_str!("../prompts/merge.md"),
            json!({"goal":goal,"reports":reports})
        )?
    );
    Ok(())
}
fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("login")=>provider::Provider::parse(&args.next().ok_or("login gpt|claude|dsh")?)?.login(&args.collect::<Vec<_>>())?,
        Some("review") => review::run(args.collect())?,
        Some("ask") => run(args.next().ok_or("missing goal")?)?,
        Some("optimize")=>println!("{}",optimize::run(args.collect())?),
        Some(action @ ("layout"|"route"|"status")) => job::execute(action,args.collect())?,
        Some("move")=>println!("{}",eda::move_part(args.collect())?),
        Some("audit")=>println!("{}",eda::pcb("audit",Value::Null)?),
        Some("probe") => eda::probe()?,
        Some("sessions") => println!("{}", eda::sessions()?),
        Some(kind @ ("board" | "drc")) => println!("{}", eda::Broker::default().read(kind)?),
        _ => println!("pcb-agent login gpt|claude|dsh | ask '需求' | review [--snapshot AUDIT.json] '需求' | sessions | board | drc | audit | optimize TAB ID TARGET_X TARGET_Y STEP | layout TAB | route TAB | status TAB JOB_ID | move TAB ID X Y TO_X TO_Y | probe"),
    }
    Ok(())
}
