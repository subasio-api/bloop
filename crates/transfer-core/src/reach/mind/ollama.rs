//! The program that runs the model: Ollama, on this computer and nowhere else. Bloop
//! neither installs nor starts it, and asks it only once the person wanted a model.
use super::*;
use serde_json::json;

/// Where Ollama answers, unless a test has one of its own.
pub(super) const HERE: &str = "http://127.0.0.1:11434";
/// It answers at once, or it is not there.
const SOON: Duration = Duration::from_secs(4);
/// Loading a model takes a while the first time. After that something comes all the
/// time.
const SILENT: Duration = Duration::from_secs(240);
/// The longest line of an answer. A model writes no more at once.
const LINE: usize = 4 * 1024 * 1024;

#[derive(Clone)]
pub(super) struct Ollama {
    at: String,
    client: reqwest::Client,
}
/// A model that is on this computer.
pub(super) struct There {
    pub name: String,
    pub size: u64,
    pub thinks: bool,
}
/// What the model wants to use.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Call {
    pub name: String,
    pub args: Value,
}
#[derive(Default)]
pub(super) struct Reply {
    pub text: String,
    pub calls: Vec<Call>,
}

impl Ollama {
    pub fn new(at: &str) -> Result<Ollama> {
        let tls = iroh::tls::CaTlsConfig::default().client_config(iroh::tls::default_provider())?;
        Ok(Ollama {
            at: at.into(),
            client: reqwest::Client::builder()
                .tls_backend_preconfigured(tls)
                // Whatever this computer uses for the internet, this stays here.
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(SOON)
                .build()?,
        })
    }
    async fn ask(&self, path: &str, body: Option<Value>) -> Result<reqwest::Response> {
        let url = format!("{}{path}", self.at);
        let ask = match body {
            Some(body) => (self.client.post(url))
                .header("content-type", "application/json")
                .body(body.to_string()),
            None => self.client.get(url),
        };
        let mut r = ask.send().await?;
        if !r.status().is_success() {
            let mut said = vec![];
            while said.len() < 4096
                && let Some(more) = timeout(SOON, r.chunk()).await??
            {
                said.extend(more);
            }
            let said = serde_json::from_slice::<Value>(&said).unwrap_or_default();
            anyhow::bail!(
                "{}",
                plain(said["error"].as_str().unwrap_or("refused"), 200)
            );
        }
        Ok(r)
    }
    /// The models here that can use tools. One that runs on somebody else's computer
    /// is never among them, although Ollama lists it like any other.
    pub async fn there(&self) -> Result<Vec<There>> {
        let read = async {
            let mut r = self.ask("/api/tags", None).await?;
            let mut all = vec![];
            while let Some(more) = r.chunk().await? {
                ensure!(all.len() < LINE, "Too much at once");
                all.extend(more);
            }
            Ok::<Value, anyhow::Error>(serde_json::from_slice(&all)?)
        };
        let all = timeout(SOON, read).await??;
        let models = all["models"].as_array().cloned().unwrap_or_default();
        let far = |m: &Value| {
            let named = |k: &str| m[k].as_str().is_some_and(|s| !s.is_empty());
            let name = m["name"].as_str().unwrap_or_default();
            named("remote_host") || named("remote_model") || name.ends_with("cloud")
        };
        let can = |m: &Value, what: &str| {
            (m["capabilities"].as_array()).is_some_and(|c| c.iter().any(|c| c == what))
        };
        Ok((models.iter())
            .filter(|m| !far(m) && can(m, "tools"))
            .filter_map(|m| {
                Some(There {
                    name: m["name"].as_str()?.into(),
                    size: m["size"].as_u64().unwrap_or(0),
                    thinks: can(m, "thinking"),
                })
            })
            .collect())
    }
    /// Fetches a model, telling how far it is. Dropping this ends it, and Ollama goes
    /// on from there the next time.
    pub async fn get(&self, name: &str, mut got: impl FnMut(u64, u64)) -> Result<()> {
        let r = self.ask("/api/pull", Some(json!({"model": name}))).await?;
        // It comes in parts, each with a size of its own.
        let mut parts: HashMap<String, (u64, u64)> = HashMap::new();
        let mut done = false;
        lines(r, |v| {
            if let Some(e) = v["error"].as_str() {
                anyhow::bail!("{}", plain(e, 200));
            }
            if let (Some(part), Some(all)) = (v["digest"].as_str(), v["total"].as_u64()) {
                parts.insert(part.into(), (v["completed"].as_u64().unwrap_or(0), all));
                let sum = parts.values().fold((0, 0), |a, p| (a.0 + p.0, a.1 + p.1));
                got(sum.0, sum.1);
            }
            done |= v["status"] == "success";
            Ok(())
        })
        .await?;
        ensure!(done, "It ended early");
        Ok(())
    }
    /// Loads a model as [`Ollama::chat`] will use it. An error only if it cannot be:
    /// a large one may take longer than anybody waits here.
    pub async fn start(&self, model: &str, context: u32) -> Result<()> {
        let body = json!({
            "model": model,
            "stream": false,
            "keep_alive": "10m",
            "options": {"num_ctx": context},
        });
        match timeout(SOON * 5, self.ask("/api/generate", Some(body))).await {
            Ok(started) => started.map(|_| ()),
            Err(_) => Ok(()),
        }
    }
    pub async fn remove(&self, name: &str) -> Result<()> {
        let url = format!("{}/api/delete", self.at);
        let body = json!({"model": name}).to_string();
        let ask = self.client.delete(url).body(body).send();
        let r = timeout(SOON * 5, ask).await??;
        ensure!(r.status().is_success() || r.status() == 404, "Not removed");
        Ok(())
    }
    /// One turn of the model. `on` gets its words as they come.
    pub async fn chat(
        &self,
        model: &str,
        context: u32,
        thinks: bool,
        messages: &[Value],
        tools: &Value,
        mut on: impl FnMut(&str),
    ) -> Result<Reply> {
        let mut body = json!({
            "model": model,
            "messages": messages,
            "tools": tools,
            "stream": true,
            "keep_alive": "10m",
            "options": {"num_ctx": context, "temperature": 0.2, "num_predict": 4096},
        });
        if thinks {
            // Short jobs, done at once, matter more here than long thought.
            body["think"] = json!(false);
        }
        let r = self.ask("/api/chat", Some(body)).await?;
        let mut reply = Reply::default();
        lines(r, |v| {
            if let Some(e) = v["error"].as_str() {
                anyhow::bail!("{}", plain(e, 200));
            }
            if let Some(text) = v["message"]["content"].as_str().filter(|t| !t.is_empty()) {
                reply.text.push_str(text);
                on(text);
            }
            for call in (v["message"]["tool_calls"].as_array())
                .into_iter()
                .flatten()
            {
                let f = &call["function"];
                // Some write them as text once more.
                let args = match &f["arguments"] {
                    Value::String(s) => serde_json::from_str(s).unwrap_or_default(),
                    args => args.clone(),
                };
                reply.calls.push(Call {
                    name: f["name"].as_str().unwrap_or_default().into(),
                    args,
                });
            }
            Ok(())
        })
        .await?;
        Ok(reply)
    }
}
/// Reads one JSON after another, each on a line of its own.
async fn lines(mut r: reqwest::Response, mut each: impl FnMut(Value) -> Result<()>) -> Result<()> {
    let mut left: Vec<u8> = vec![];
    while let Some(more) = timeout(SILENT, r.chunk()).await.context("No answer")?? {
        left.extend(more);
        while let Some(end) = left.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = left.drain(..=end).collect();
            if !line.trim_ascii().is_empty() {
                each(serde_json::from_slice(&line)?)?;
            }
        }
        ensure!(left.len() < LINE, "Too much at once");
    }
    match left.trim_ascii() {
        [] => Ok(()),
        last => each(serde_json::from_slice(last)?),
    }
}
