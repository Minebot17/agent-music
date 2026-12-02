//! agent-music: a headless pattern-based DAW for agents.
//!
//!   agent-music                      MCP server on stdio
//!   agent-music run calls.json       run a list of tool calls ([{tool, args}, ...]) and print results
//!   agent-music render song.amusic out.wav
//!   --threads N                      render threads (default: all cores; env AGENT_MUSIC_THREADS)

#![recursion_limit = "512"]

mod analyze;
mod conv;
mod dsp;
mod fx;
mod fx2;
mod inst;
mod modify;
mod notation;
mod params;
mod project;
mod midi;
mod render;
mod samples;
mod schema;
mod tools;
mod wav;

use project::Project;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::sync::atomic::Ordering;
use std::sync::{mpsc, LazyLock, Mutex};
use std::thread::JoinHandle;
use tools::{Args, State};

enum Reply {
    Rpc(Value),
    Chan(mpsc::Sender<Result<Value, String>>),
}

struct Job {
    tool: String,
    args: Args,
    reply: Reply,
}

struct Entry {
    tx: mpsc::Sender<Job>,
    name: String,
}

#[derive(Default)]
struct Registry {
    projects: BTreeMap<String, Entry>,
    active: Option<String>,
    next: u32,
    workers: Vec<JoinHandle<()>>,
    batches: Vec<JoinHandle<()>>,
}

static REG: LazyLock<Mutex<Registry>> = LazyLock::new(|| Mutex::new(Registry::default()));
static OUT: Mutex<()> = Mutex::new(());

fn write_line(v: &Value) {
    let _g = OUT.lock().unwrap();
    let mut o = std::io::stdout().lock();
    let _ = serde_json::to_writer(&mut o, v);
    let _ = o.write_all(b"\n");
    let _ = o.flush();
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

fn to_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

fn send_reply(reply: Reply, res: Result<Value, String>) {
    match reply {
        Reply::Chan(tx) => {
            let _ = tx.send(res);
        }
        Reply::Rpc(id) => {
            let (mut content, is_err) = match res {
                Ok(mut v) => {
                    let mut blocks = Vec::new();
                    let img = v.as_object_mut().and_then(|o| o.remove("_image_path"));
                    blocks.push(json!({"type": "text", "text": to_text(&v)}));
                    if let Some(Value::String(path)) = img {
                        if let Ok(bytes) = std::fs::read(&path) {
                            blocks.push(json!({"type": "image", "data": base64(&bytes), "mimeType": "image/png"}));
                        }
                    }
                    (blocks, false)
                }
                Err(e) => (vec![json!({"type": "text", "text": format!("ERROR: {}", e)})], true),
            };
            write_line(&json!({"jsonrpc": "2.0", "id": id, "result": {"content": std::mem::take(&mut content), "isError": is_err}}));
        }
    }
}

fn spawn_project(proj: Project, path: Option<String>) -> String {
    let (tx, rx) = mpsc::channel::<Job>();
    let mut reg = REG.lock().unwrap();
    reg.next += 1;
    let id = format!("p{}", reg.next);
    let name = proj.name.clone();
    let wid = id.clone();
    let handle = std::thread::Builder::new()
        .name(format!("project-{}", id))
        .stack_size(1024 * 1024)
        .spawn(move || {
            let mut st = State::new(wid.clone(), proj, path);
            for job in rx {
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tools::handle(&mut st, &job.tool, &job.args)))
                    .unwrap_or_else(|_| Err("internal error (the call was rolled back); please report the arguments that caused it".into()));
                if let Some(e) = REG.lock().unwrap().projects.get_mut(&wid) {
                    e.name = st.proj.name.clone();
                }
                let closed = st.closed;
                if closed {
                    let mut reg = REG.lock().unwrap();
                    reg.projects.remove(&wid);
                    if reg.active.as_deref() == Some(wid.as_str()) {
                        reg.active = reg.projects.keys().next_back().cloned();
                    }
                }
                send_reply(job.reply, res);
                if closed {
                    break;
                }
            }
        })
        .expect("spawn project worker");
    reg.projects.insert(id.clone(), Entry { tx, name });
    reg.active = Some(id.clone());
    reg.workers.push(handle);
    id
}

/// Calls that do not belong to an existing project. Returns None if the call must go to a worker.
fn global_call(tool: &str, args: &Args) -> Option<Result<Value, String>> {
    let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("");
    match (tool, action) {
        ("music_theory", _) => Some(tools::theory_tool(args)),
        ("music_channel", "catalog") => Some(tools::instrument_catalog(args)),
        ("music_mixer", "catalog") => Some(tools::fx_catalog(args)),
        ("music_project", "create") => Some((|| {
            let mut p = Project::new(args.get("name").and_then(|v| v.as_str()).unwrap_or("untitled"));
            tools::apply_settings(&mut p, args)?;
            let (bpm, sig) = (p.bpm, format!("{}/{}", p.sig_num, p.sig_den));
            let id = spawn_project(p, None);
            Ok(json!({"project_id": id, "bpm": bpm, "time_signature": sig, "next": "add channels (music_channel), write patterns (music_pattern), arrange (music_song), then music_analyze / music_render"}))
        })()),
        ("music_project", "open") => Some((|| {
            let path = args.get("path").and_then(|v| v.as_str()).ok_or("open needs `path`")?;
            let txt = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {}", path, e))?;
            let p: Project = serde_json::from_str(&txt).map_err(|e| format!("{} is not an agent-music project: {}", path, e))?;
            let summary = format!("{} channels, {} patterns, {} clips", p.channels.len(), p.patterns.len(), p.clips.len());
            let id = spawn_project(p, Some(path.to_string()));
            Ok(json!({"project_id": id, "opened": tools::abs_path(path), "contents": summary}))
        })()),
        ("music_project", "import_midi") => Some((|| {
            let path = args.get("path").and_then(|v| v.as_str()).ok_or("import_midi needs `path` (.mid file)")?;
            let split = args.get("split_bars").and_then(|v| v.as_f64()).unwrap_or(8.0).clamp(0.0, 512.0) as u32;
            let have_sf = inst::soundfont::resolve_path(None).is_ok();
            let mut imp = midi::import(path, split, have_sf)?;
            if let Some(n) = args.get("name").and_then(|v| v.as_str()) {
                imp.project.name = n.to_string();
            }
            let p = &imp.project;
            let summary = json!({
                "bpm": p.bpm,
                "tempo_changes": p.tempo.len(),
                "time_signature": format!("{}/{}", p.sig_num, p.sig_den),
                "meter_changes": p.meter.len(),
                "bars": (p.beat_to_bar(p.song_beats()) * 100.0).round() / 100.0,
                "patterns": p.patterns.len(),
                "channels": imp.report,
                "sounds": if have_sf { "every track plays its General MIDI program from the SoundFont bank; replace the important ones with sfz libraries (music_channel set)" } else { "no SoundFont bank found: tracks play placeholder synth sounds; assign instruments with music_channel set" },
            });
            let id = spawn_project(imp.project, None);
            let mut out = summary;
            out["project_id"] = json!(id);
            Ok(out)
        })()),
        ("music_project", "list") => {
            let reg = REG.lock().unwrap();
            Some(Ok(json!({
                "active": reg.active,
                "projects": reg.projects.iter().map(|(id, e)| format!("{}: {}", id, e.name)).collect::<Vec<_>>(),
            })))
        }
        _ => None,
    }
}

fn dispatch(tool: String, args: Args, reply: Reply) {
    if tool == "music_batch" {
        // a batch may create a project and then use it, so it runs on its own thread
        let h = std::thread::spawn(move || {
            let res = run_batch(&args);
            send_reply(reply, res);
        });
        let mut reg = REG.lock().unwrap();
        reg.batches.retain(|b| !b.is_finished());
        reg.batches.push(h);
        return;
    }
    if let Some(res) = global_call(&tool, &args) {
        return send_reply(reply, res);
    }
    let target = {
        let reg = REG.lock().unwrap();
        let pid = args.get("project_id").and_then(|v| v.as_str()).map(|s| s.to_string()).or_else(|| reg.active.clone());
        match pid {
            None => Err("no project is open: call music_project(action='create') first".to_string()),
            Some(pid) => match reg.projects.get(&pid) {
                Some(e) => Ok(e.tx.clone()),
                None => Err(format!("no project '{}'. Open projects: {}", pid, reg.projects.keys().cloned().collect::<Vec<_>>().join(", "))),
            },
        }
    };
    match target {
        Err(e) => send_reply(reply, Err(e)),
        Ok(tx) => {
            if let Err(mpsc::SendError(job)) = tx.send(Job { tool, args, reply }) {
                send_reply(job.reply, Err("the project was closed".into()));
            }
        }
    }
}

fn call_sync(tool: &str, args: Args) -> Result<Value, String> {
    let (tx, rx) = mpsc::channel();
    dispatch(tool.to_string(), args, Reply::Chan(tx));
    rx.recv().unwrap_or_else(|_| Err("the project worker stopped".into()))
}

fn run_batch(args: &Args) -> Result<Value, String> {
    let calls = args.get("calls").and_then(|v| v.as_array()).ok_or("music_batch needs `calls`: [{tool, args}, ...]")?;
    let mut current: Option<String> = args.get("project_id").and_then(|v| v.as_str()).map(|s| s.to_string());
    let mut results = Vec::new();
    for (i, c) in calls.iter().enumerate() {
        let o = c.as_object().ok_or_else(|| format!("call #{} must be an object {{tool, args}}", i + 1))?;
        if !o.contains_key("tool") && o.contains_key("_") {
            continue; // {"_": "comment"}
        }
        let tool = o.get("tool").and_then(|v| v.as_str()).ok_or_else(|| format!("call #{} has no `tool`", i + 1))?;
        if tool == "music_batch" {
            return Err("music_batch cannot be nested".into());
        }
        let mut cargs: Args = match o.get("args") {
            Some(Value::Object(m)) => m.clone(),
            _ => o.iter().filter(|(k, _)| k.as_str() != "tool").map(|(k, v)| (k.clone(), v.clone())).collect(),
        };
        if !cargs.contains_key("project_id") {
            if let Some(pid) = &current {
                cargs.insert("project_id".into(), json!(pid));
            }
        }
        let label = format!("#{} {}{}", i + 1, tool, cargs.get("action").and_then(|v| v.as_str()).map(|a| format!(".{}", a)).unwrap_or_default());
        match call_sync(tool, cargs) {
            Ok(mut v) => {
                if let Some(pid) = v.get("project_id").and_then(|x| x.as_str()) {
                    current = Some(pid.to_string());
                }
                if let Some(o) = v.as_object_mut() {
                    o.remove("_image_path");
                }
                results.push(json!({"call": label, "result": v}));
            }
            Err(e) => {
                return Err(format!(
                    "batch stopped at call {}: {}\n{} earlier call(s) were applied: {}",
                    label,
                    e,
                    results.len(),
                    serde_json::to_string(&results).unwrap_or_default()
                ));
            }
        }
    }
    Ok(json!({"project_id": current, "results": results}))
}

fn shutdown() {
    // batches feed the project workers, so they finish first; then the workers drain their queues
    let batches = std::mem::take(&mut REG.lock().unwrap().batches);
    for h in batches {
        let _ = h.join();
    }
    let workers = {
        let mut reg = REG.lock().unwrap();
        reg.projects.clear();
        std::mem::take(&mut reg.workers)
    };
    for h in workers {
        let _ = h.join();
    }
}

fn serve() {
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => {
                write_line(&json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("parse error: {}", e)}}));
                continue;
            }
        };
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let Some(id) = id else { continue }; // notification
        match method {
            "initialize" => {
                let ver = msg.pointer("/params/protocolVersion").and_then(|v| v.as_str()).unwrap_or("2025-06-18");
                write_line(&json!({"jsonrpc": "2.0", "id": id, "result": {
                    "protocolVersion": ver,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "agent-music", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": schema::INSTRUCTIONS,
                }}));
            }
            "ping" => write_line(&json!({"jsonrpc": "2.0", "id": id, "result": {}})),
            "tools/list" => write_line(&json!({"jsonrpc": "2.0", "id": id, "result": {"tools": schema::tools()}})),
            "resources/list" => write_line(&json!({"jsonrpc": "2.0", "id": id, "result": {"resources": []}})),
            "prompts/list" => write_line(&json!({"jsonrpc": "2.0", "id": id, "result": {"prompts": []}})),
            "tools/call" => {
                let name = msg.pointer("/params/name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let args = msg.pointer("/params/arguments").and_then(|v| v.as_object()).cloned().unwrap_or_default();
                if !schema::tools().as_array().unwrap().iter().any(|t| t["name"] == name.as_str()) {
                    write_line(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32602, "message": format!("unknown tool: {}", name)}}));
                    continue;
                }
                dispatch(name, args, Reply::Rpc(id));
            }
            other => write_line(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("method not found: {}", other)}})),
        }
    }
    shutdown();
}

fn run_script(path: &str) -> i32 {
    let txt = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("cannot read {}: {}", path, e);
            return 2;
        }
    };
    let v: Value = match serde_json::from_str(&txt) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{}: {}", path, e);
            return 2;
        }
    };
    let mut m = Map::new();
    m.insert("calls".into(), if v.is_array() { v } else { v.get("calls").cloned().unwrap_or(Value::Null) });
    let code = match run_batch(&m) {
        Ok(v) => {
            for r in v["results"].as_array().into_iter().flatten() {
                println!("{}\n  {}", r["call"].as_str().unwrap_or(""), to_text(&r["result"]).replace('\n', "\n  "));
            }
            0
        }
        Err(e) => {
            eprintln!("{}", e);
            1
        }
    };
    shutdown();
    code
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if let Ok(n) = std::env::var("AGENT_MUSIC_THREADS") {
        if let Ok(n) = n.parse::<usize>() {
            render::THREADS.store(n, Ordering::Relaxed);
        }
    }
    if let Some(i) = args.iter().position(|a| a == "--threads") {
        if let Some(n) = args.get(i + 1).and_then(|n| n.parse::<usize>().ok()) {
            render::THREADS.store(n, Ordering::Relaxed);
            args.drain(i..i + 2);
        } else {
            eprintln!("--threads needs a number");
            std::process::exit(2);
        }
    }
    match args.first().map(|s| s.as_str()) {
        None | Some("serve") => serve(),
        Some("--version") | Some("-V") => println!("agent-music {}", env!("CARGO_PKG_VERSION")),
        Some("run") if args.len() == 2 => std::process::exit(run_script(&args[1])),
        Some("render") if args.len() == 3 => {
            let mut o = Map::new();
            o.insert("action".into(), json!("open"));
            o.insert("path".into(), json!(args[1]));
            let res = call_sync("music_project", o).and_then(|_| {
                let mut r = Map::new();
                r.insert("path".into(), json!(args[2]));
                call_sync("music_render", r)
            });
            let code = match res {
                Ok(v) => {
                    println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
                    0
                }
                Err(e) => {
                    eprintln!("{}", e);
                    1
                }
            };
            shutdown();
            std::process::exit(code);
        }
        Some("tools") => println!("{}", serde_json::to_string_pretty(&schema::tools()).unwrap_or_default()),
        _ => {
            eprintln!("usage:\n  agent-music [--threads N]                 MCP server on stdio\n  agent-music run calls.json                run [{{tool, args}}, ...] and print results\n  agent-music render song.amusic out.wav    render a saved project\n  agent-music tools                         print the tool schemas");
            std::process::exit(2);
        }
    }
}
