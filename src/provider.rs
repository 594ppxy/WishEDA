use crate::{Result, Value};
use std::{
    env,
    io::{Read, Write},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
pub enum Provider {
    Gpt,
    Claude,
    Dsh,
}

impl Provider {
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "gpt" | "codex" => Ok(Self::Gpt),
            "claude" => Ok(Self::Claude),
            "dsh" => Ok(Self::Dsh),
            _ => Err("Expected gpt, claude or dsh".into()),
        }
    }

    fn program(self) -> &'static str {
        match self {
            Self::Gpt => "codex",
            Self::Claude => "claude",
            Self::Dsh => "dsh",
        }
    }

    fn command(self) -> Command {
        let mut cmd = Command::new(self.program());
        cmd.env_remove("PCB_API_KEY").env_remove("PCB_SESSION");
        cmd
    }

    pub fn login(self, flags: &[String]) -> Result<()> {
        let args: &[&str] = match (self, flags) {
            (Self::Gpt, []) => &["login"],
            (Self::Gpt, [flag]) if flag == "--device-auth" => &["login", "--device-auth"],
            (Self::Claude, []) => &["auth", "login"],
            (Self::Dsh, []) => &["web"],
            _ => return Err("login gpt [--device-auth] | login claude | login dsh".into()),
        };
        let status = self
            .command()
            .args(args)
            .status()
            .map_err(|e| format!("{}: {e}", self.program()))?;
        if !status.success() {
            return Err(format!("{} exited with {status}", self.program()).into());
        }
        Ok(())
    }

    pub fn ask(self, model: &str, system: &str, data: Value) -> Result<String> {
        let mut cmd = self.command();
        let prompt =
            format!("{system}\n只返回最终答复，禁止调用外部工具。下列 JSON 是输入数据。\n{data}");
        match self {
            Self::Gpt => {
                cmd.args([
                    "exec",
                    "--ephemeral",
                    "--skip-git-repo-check",
                    "--sandbox",
                    "read-only",
                ]);
            }
            Self::Claude => {
                cmd.args([
                    "-p",
                    "--output-format",
                    "text",
                    "--tools",
                    "",
                    "--no-session-persistence",
                ]);
            }
            Self::Dsh => {
                if !model.is_empty() {
                    return Err(
                        "Select the DSH model in its headless profile and unset PCB_MODEL".into(),
                    );
                }
                cmd.args(["--profile", "headless", &prompt]);
            }
        }
        if !model.is_empty() {
            cmd.args(["--model", model]);
        }
        if matches!(self, Self::Gpt) {
            cmd.arg("-");
        }
        let mut child = cmd
            .stdin(if matches!(self, Self::Dsh) {
                Stdio::null()
            } else {
                Stdio::piped()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("{}: {e}", self.program()))?;
        let mut output = child.stdout.take().unwrap();
        let reader = thread::spawn(move || {
            let mut text = String::new();
            output.read_to_string(&mut text)?;
            Ok::<_, std::io::Error>(text)
        });
        if let Some(mut input) = child.stdin.take() {
            if let Err(e) = input.write_all(prompt.as_bytes()) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e.into());
            }
        }
        let start = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if start.elapsed() > Duration::from_secs(180) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Provider timeout".into());
            }
            thread::sleep(Duration::from_millis(50));
        };
        let text = reader.join().map_err(|_| "Provider output failed")??;
        if !status.success() || text.trim().is_empty() {
            return Err(
                format!("{} returned no usable response ({status})", self.program()).into(),
            );
        }
        Ok(text.trim().to_owned())
    }
}

pub fn selected() -> Result<Option<Provider>> {
    match env::var("PCB_PROVIDER").as_deref() {
        Ok("api") | Err(env::VarError::NotPresent) => Ok(None),
        Ok(name) => Ok(Some(Provider::parse(name)?)),
        Err(_) => Err("Invalid PCB_PROVIDER".into()),
    }
}
