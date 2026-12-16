use crate::{config::Config, process_tree::ProcessTree};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    env,
    io::{BufRead, BufReader},
    process::{Command, Stdio},
    sync::{Arc, Condvar, Mutex},
    thread,
    time::{Duration, Instant},
};

const MAX_EVENTS: usize = 4000;

struct State {
    id: u64,
    config: Option<Config>,
    phase: &'static str,
    message: String,
    sequence: u64,
    events: VecDeque<Value>,
    cancelled: bool,
    failed: bool,
}

impl Default for State {
    fn default() -> Self {
        Self { id: 0, config: None, phase: "idle", message: "Pronto".into(),
            sequence: 0, events: VecDeque::new(), cancelled: false, failed: false }
    }
}

#[derive(Clone, Default)]
pub struct Jobs(Arc<(Mutex<State>, Condvar)>);

impl Jobs {
    pub fn start(&self, config: Config) -> Result<u64> {
        let mut state = self.0.0.lock().unwrap();
        if state.phase == "running" {
            bail!("Un test è già in corso");
        }
        let folder = tempfile::tempdir()?;
        let mut command = Command::new(env::current_exe()?);
        command.arg("--worker").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .env("TOOLKIT_WORKER_TMP", folder.path());
        let (mut child, tree) = ProcessTree::spawn(&mut command)?;
        let mut stdin = child.stdin.take().context("Canale di configurazione non disponibile")?;
        // The worker starts from the embedded catalog: hand it the active entry of the driver.
        let mut input = serde_json::to_value(config.effective())?;
        input["catalog_entry"] = config.driver();
        if let Err(error) = serde_json::to_writer(&mut stdin, &input) {
            tree.terminate();
            let _ = child.wait();
            return Err(error.into());
        }
        drop(stdin);

        let budget = Duration::from_secs(config.budget_s);
        let id = state.id + 1;
        *state = State { id, config: Some(config), phase: "running", message: "Test in corso".into(), ..State::default() };
        drop(state);
        let stdout = child.stdout.take().expect("stdout del worker");
        let stderr = child.stderr.take().expect("stderr del worker");
        // Worker events are JSON lines; any other output, including panics, becomes a log entry.
        let readers = [Box::new(stdout) as Box<dyn std::io::Read + Send>, Box::new(stderr)].map(|stream| {
            let jobs = self.clone();
            thread::spawn(move || {
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    let event = serde_json::from_str::<Value>(&line).ok().filter(Value::is_object).unwrap_or_else(|| json!({
                        "kind":"log","message":line.chars().take(1000).collect::<String>()
                    }));
                    jobs.event(event);
                }
            })
        });

        let jobs = self.clone();
        thread::spawn(move || {
            let deadline = Instant::now() + budget;
            let (mut timed_out, mut stopped) = (false, false);
            let status = loop {
                match child.try_wait() {
                    Ok(Some(status)) => break Ok(status),
                    Ok(None) => (),
                    Err(error) => {
                        tree.terminate();
                        let _ = child.wait();
                        break Err(error);
                    }
                }
                let state = jobs.0.0.lock().unwrap();
                stopped = state.cancelled;
                timed_out = Instant::now() >= deadline;
                if stopped || timed_out {
                    drop(state);
                    tree.terminate();
                    break child.wait();
                }
                let interval = deadline.saturating_duration_since(Instant::now()).min(Duration::from_millis(25));
                drop(jobs.0.1.wait_timeout(state, interval));
            };
            drop(tree);
            for reader in readers {
                let _ = reader.join();
            }
            drop(folder);
            let mut state = jobs.0.0.lock().unwrap();
            let (phase, message) = if stopped || state.cancelled {
                ("cancelled", "Test interrotto; porta rilasciata")
            } else if timed_out {
                ("timeout", "Tempo massimo raggiunto; porta rilasciata. Dati parziali conservati.")
            } else if state.failed || !status.is_ok_and(|status| status.success()) {
                ("error", "Test terminato con errori; consultare risultati e log")
            } else {
                ("done", "Test completato; porta rilasciata")
            };
            state.phase = phase;
            state.message = message.into();
            jobs.0.1.notify_all();
        });
        Ok(id)
    }

    fn event(&self, mut event: Value) {
        let mut state = self.0.0.lock().unwrap();
        state.sequence += 1;
        event["seq"] = json!(state.sequence);
        if event["kind"] == "error" || event["error"].as_str().is_some_and(|message| !message.is_empty()) {
            state.failed = true;
        }
        if state.events.len() == MAX_EVENTS {
            state.events.pop_front();
        }
        state.events.push_back(event);
    }

    pub fn stop(&self) {
        let mut state = self.0.0.lock().unwrap();
        if state.phase == "running" {
            state.cancelled = true;
            self.0.1.notify_all();
        }
    }

    pub fn wait(&self) {
        let state = self.0.0.lock().unwrap();
        drop(self.0.1.wait_while(state, |state| state.phase == "running"));
    }

    pub fn snapshot(&self, cursor: u64) -> Value {
        let state = self.0.0.lock().unwrap();
        let events: Vec<_> = state.events.iter().filter(|event| event["seq"].as_u64().unwrap() > cursor).take(200).collect();
        let truncated = cursor > 0 && state.events.front().is_some_and(|event| event["seq"].as_u64().unwrap() > cursor.saturating_add(1));
        json!({"job":state.id,"config":state.config,"state":state.phase,"message":state.message,
            "events":events,"cursor":state.sequence,"truncated":truncated})
    }

    pub fn events(&self) -> Vec<Value> {
        self.0.0.lock().unwrap().events.iter().cloned().collect()
    }
}
