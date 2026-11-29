#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod manager;
mod runtime;
mod updater;
use manager::{Manager, Module};
use runtime::{DownloadProgress, RuntimeVersion};
use serde::Serialize;
use std::{collections::BTreeMap, fs, io::{Read, Seek, SeekFrom}, net::{TcpStream, SocketAddr}, process::Command, sync::{Mutex, atomic::{AtomicBool, Ordering}}, time::Duration};
use tauri::{Emitter, State};
struct AppState { manager: Mutex<Manager>, system: Mutex<sysinfo::System>, updating: AtomicBool }
#[derive(Serialize)] struct Service { module: Module, running: bool, supported: bool, installed: bool, available_versions: Vec<RuntimeVersion> }
#[derive(Serialize)] struct Snapshot { services: Vec<Service>, cpu: f32, ram_mb: u64, version: String }
#[tauri::command] fn snapshot(s: State<'_, AppState>) -> Result<Snapshot,String> {
 let mut m=s.manager.lock().map_err(err)?; m.poll();
 let services=m.modules.iter().enumerate().map(|(i,x)|{
  let installed = runtime::is_installed(&m.root, &x.name, &x.version, &x.executable);
  let available_versions = runtime::available_versions(&m.root, &x.name, &x.executable);
  Service{module:x.clone(),running:m.running(i),supported:true,installed,available_versions}
 }).collect();
 let mut pids: Vec<sysinfo::Pid> = m.child_pids().into_iter().map(sysinfo::Pid::from_u32).collect();
 pids.push(sysinfo::Pid::from_u32(std::process::id()));
 let mut sys=s.system.lock().map_err(err)?;
 sys.refresh_cpu_usage();
 sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&pids), true);
 let ram_bytes: u64 = pids.iter().filter_map(|pid| sys.process(*pid).map(|p| p.memory())).sum();
 Ok(Snapshot{services,cpu:sys.global_cpu_usage(),ram_mb:ram_bytes/1024/1024,version:env!("CARGO_PKG_VERSION").into()})
}
fn err(e: impl std::fmt::Display)->String {e.to_string()}
#[tauri::command] fn control(s: State<'_,AppState>, name:String, action:String)->Result<(),String>{
 let mut m=s.manager.lock().map_err(err)?; if s.updating.load(Ordering::SeqCst){return Err("Update in progress".into())} m.poll();
 let i=m.modules.iter().position(|x|x.name==name).ok_or("Unknown service")?;
 match action.as_str() {"start"=>m.start(i),"stop"=>m.stop(i),"restart"=>m.stop(i).and_then(|_|m.start(i)),_=>return Err("Unknown action".into())}.map_err(err)
}
fn sync_port_in_args(m: &mut Module) {
 let lines: Vec<String> = m.arguments.lines().map(|l| l.to_string()).collect();
 let mut out = Vec::with_capacity(lines.len());
 let mut i = 0;
 while i < lines.len() {
  let l = &lines[i];
  if m.name == "php" && l.starts_with("127.0.0.1:") {
   out.push(format!("127.0.0.1:{}", m.port));
  } else if m.name == "mysql" && l.starts_with("--port=") {
   out.push(format!("--port={}", m.port));
  } else if ((m.name == "postgresql" && l.trim() == "-p") || (m.name == "redis" && l.trim() == "--port")) && i + 1 < lines.len() {
   out.push(l.clone());
   out.push(m.port.to_string());
   i += 2;
   continue;
  } else {
   out.push(l.clone());
  }
  i += 1;
 }
 m.arguments = out.join("\n");
}
#[tauri::command] fn save_service(s:State<'_,AppState>, mut module:Module)->Result<(),String>{
 let mut m=s.manager.lock().map_err(err)?; m.poll(); if s.updating.load(Ordering::SeqCst){return Err("Update in progress".into())}
 if module.port == 0 { return Err("Invalid port".into()); }
 let i=m.modules.iter().position(|x|x.name==module.name).ok_or("Unknown service")?;
 if m.running(i){return Err("Stop service first".into())}
 sync_port_in_args(&mut module);
 let old=std::mem::replace(&mut m.modules[i],module);
 if let Err(e)=m.save(i){m.modules[i]=old;return Err(err(e))} Ok(())
}
#[tauri::command] fn select_version(s:State<'_,AppState>, name:String, version:String)->Result<(),String>{
 let mut m=s.manager.lock().map_err(err)?; m.poll(); if s.updating.load(Ordering::SeqCst){return Err("Update in progress".into())}
 let i=m.modules.iter().position(|x|x.name==name).ok_or("Unknown service")?;
 if m.running(i){return Err("Stop service first".into())}
 if !runtime::is_installed(&m.root, &name, &version, &m.modules[i].executable){
  return Err(format!("Version {version} is not downloaded yet"))
 }
 let old=m.modules[i].version.clone();
 m.modules[i].version=version;
 if let Err(e)=m.save(i){m.modules[i].version=old;return Err(err(e))}
 Ok(())
}
#[tauri::command] async fn download_runtime(app:tauri::AppHandle, s:State<'_,AppState>, name:String, version:String, replace_old:Option<bool>)->Result<String,String>{
 let (root, executable, old_ver) = {
  let mut m=s.manager.lock().map_err(err)?; m.poll();
  if s.updating.load(Ordering::SeqCst){return Err("Update in progress".into())}
  let i=m.modules.iter().position(|x|x.name==name).ok_or("Unknown service")?;
  if m.running(i){return Err("Stop service first".into())}
  (m.root.clone(), m.modules[i].executable.clone(), m.modules[i].version.clone())
 };
 let svc = name.clone();
 let ver = version.clone();
 let root_for_dl = root.clone();
 let app_handle = app.clone();
 tauri::async_runtime::spawn_blocking(move || {
  let svc_evt = svc.clone();
  let ver_evt = ver.clone();
  runtime::download_and_install(&root_for_dl, &svc, &ver, &executable, move |downloaded, total| {
   let percent = total.and_then(|t| if t > 0 { Some(((downloaded.saturating_mul(100)) / t).min(100) as u8) } else { None });
   let _ = app_handle.emit("download-progress", DownloadProgress {
    service: svc_evt.clone(),
    version: ver_evt.clone(),
    downloaded,
    total,
    percent,
   });
  })
 }).await.map_err(err)??;
 {
  let mut m=s.manager.lock().map_err(err)?;
  if let Some(i)=m.modules.iter().position(|x|x.name==name){
   let prev=m.modules[i].version.clone();
   m.modules[i].version=version.clone();
   if let Err(e)=m.save(i){m.modules[i].version=prev;return Err(err(e))}
  }
 }
 if replace_old.unwrap_or(false) && old_ver != version && old_ver != "manual" {
  let _ = runtime::remove_version(&root, &name, &old_ver);
  return Ok(format!("Updated {name} to {version} (removed {old_ver})"));
 }
 Ok(format!("Downloaded {name} {version}"))
}
#[tauri::command] fn remove_runtime(s:State<'_,AppState>, name:String, version:String)->Result<String,String>{
 let mut m=s.manager.lock().map_err(err)?; m.poll(); if s.updating.load(Ordering::SeqCst){return Err("Update in progress".into())}
 let i=m.modules.iter().position(|x|x.name==name).ok_or("Unknown service")?;
 if m.running(i){return Err("Stop service first".into())}
 let root = m.root.clone();
 let exe = m.modules[i].executable.clone();
 runtime::remove_version(&root, &name, &version)?;
 if m.modules[i].version == version {
  let remaining = runtime::installed_versions(&root, &name, &exe);
  let old = m.modules[i].version.clone();
  m.modules[i].version = remaining.into_iter().next().unwrap_or_else(|| "manual".into());
  if let Err(e)=m.save(i){m.modules[i].version=old;return Err(err(e))}
 }
 Ok(format!("Removed {name} {version}"))
}
#[derive(Serialize)] struct Project {name:String,port:Option<u16>}
fn project_data(m:&Manager)->Result<(Vec<String>,BTreeMap<String,u16>),String>{
 let mut names=Vec::new(); for entry in fs::read_dir(m.root.join("projects")).map_err(err)? {let e=entry.map_err(err)?;if e.file_type().map_err(err)?.is_dir(){if let Ok(n)=e.file_name().into_string(){names.push(n)}}}
 names.sort(); let p=m.root.join("config/projects.json");let ports=if p.exists(){serde_json::from_slice(&fs::read(p).map_err(err)?).map_err(err)?}else{BTreeMap::new()};Ok((names,ports))
}
#[tauri::command] fn projects(s:State<'_,AppState>)->Result<Vec<Project>,String>{let m=s.manager.lock().map_err(err)?;let (names,ports)=project_data(&m)?;Ok(names.into_iter().map(|name|Project{port:ports.get(&name).copied(),name}).collect())}
#[tauri::command] fn set_port(s:State<'_,AppState>,name:String,port:u16)->Result<(),String>{
 let m=s.manager.lock().map_err(err)?;let (names,mut ports)=project_data(&m)?;
 if port==0||!names.contains(&name){return Err("Invalid project or port".into())}
 if ports.iter().any(|(n,p)|n!=&name&&*p==port&&names.contains(n)){return Err("Port already assigned".into())}
 ports.insert(name,port);fs::write(m.root.join("config/projects.json"),serde_json::to_vec_pretty(&ports).map_err(err)?).map_err(err)
}
#[tauri::command] fn open_project(s:State<'_,AppState>,name:String)->Result<(),String>{let m=s.manager.lock().map_err(err)?;let (names,ports)=project_data(&m)?;if !names.contains(&name){return Err("Unknown project".into())}let port=*ports.get(&name).ok_or("Set port first")?;let addr=SocketAddr::from(([127,0,0,1],port));TcpStream::connect_timeout(&addr,Duration::from_millis(150)).map_err(|_|"No server listening on configured port".to_string())?;open::that(format!("http://127.0.0.1:{port}/")).map_err(err)}
#[tauri::command] fn logs(s:State<'_,AppState>, service:Option<String>)->Result<String,String>{
 let m=s.manager.lock().map_err(err)?;
 let mut result=String::new();
 for x in &m.modules{
  if let Some(ref filter) = service { if !filter.is_empty() && filter != &x.name { continue; } }
  if let Ok(mut f)=fs::File::open(m.root.join("logs").join(format!("{}.log",x.name))){
   let size=f.metadata().map_err(err)?.len();
   f.seek(SeekFrom::Start(size.saturating_sub(4096))).map_err(err)?;
   let mut b=Vec::new();
   f.take(4096).read_to_end(&mut b).map_err(err)?;
   result.push_str(&format!("[{}]\n{}\n",x.name,String::from_utf8_lossy(&b)));
  }
 }
 Ok(result)
}
#[tauri::command] fn clear_logs(s:State<'_,AppState>, service:Option<String>)->Result<(),String>{
 let m=s.manager.lock().map_err(err)?;
 for x in &m.modules{
  if let Some(ref filter) = service { if !filter.is_empty() && filter != &x.name { continue; } }
  let p = m.root.join("logs").join(format!("{}.log", x.name));
  if p.exists() { fs::write(p, b"").map_err(err)?; }
 }
 Ok(())
}
fn valid_db_name(s: &str) -> bool {
 !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
fn db_client_cmd(m: &Manager, engine: &str) -> Result<(std::path::PathBuf, u16), String> {
 let idx = m.modules.iter().position(|x| x.name == engine).ok_or("Unknown database engine")?;
 let mod_cfg = &m.modules[idx];
 if !runtime::is_installed(&m.root, &mod_cfg.name, &mod_cfg.version, &mod_cfg.executable) {
  return Err(format!("{engine} is not installed"));
 }
 if !m.running(idx) {
  return Err(format!("{engine} is not running"));
 }
 let base = m.root.join("runtime").join(&mod_cfg.name).join(&mod_cfg.version);
 let rel = match engine {
  "mysql" => "bin/mysql.exe",
  "postgresql" => "bin/psql.exe",
  "redis" => "redis-cli.exe",
  _ => return Err("Unsupported database engine".into()),
 };
 let exe = base.join(rel);
 if !exe.is_file() { return Err(format!("Client binary not found: {rel}")); }
 let port = if mod_cfg.port > 0 { mod_cfg.port } else { manager::default_port(engine) };
 Ok((exe, port))
}
fn run_db_cli(exe: &std::path::Path, args: &[&str]) -> Result<String, String> {
 let mut cmd = Command::new(exe);
 if let Some(dir) = exe.parent() { cmd.current_dir(dir); }
 cmd.args(args);
 #[cfg(windows)] { use std::os::windows::process::CommandExt; cmd.creation_flags(0x08000000); }
 let out = cmd.output().map_err(err)?;
 if !out.status.success() {
  let err_msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
  return Err(if err_msg.is_empty() { "Database command failed".into() } else { err_msg });
 }
 Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
#[tauri::command] fn db_list(s:State<'_,AppState>, engine:String)->Result<Vec<String>,String>{
 let (exe, port) = {
  let mut m=s.manager.lock().map_err(err)?; m.poll();
  db_client_cmd(&m, &engine)?
 };
 let p = port.to_string();
 let out = match engine.as_str() {
  "mysql" => run_db_cli(&exe, &["-h", "127.0.0.1", "-P", &p, "-u", "root", "-N", "-e", "SHOW DATABASES;"])?,
  "postgresql" => run_db_cli(&exe, &["-h", "127.0.0.1", "-p", &p, "-U", "postgres", "-t", "-A", "-c", "SELECT datname FROM pg_database WHERE datistemplate = false ORDER BY datname;"])?,
  "redis" => run_db_cli(&exe, &["-h", "127.0.0.1", "-p", &p, "KEYS", "*"])?,
  _ => return Err("Unsupported database engine".into()),
 };
 Ok(out.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).take(200).collect())
}
#[tauri::command] fn db_create(s:State<'_,AppState>, engine:String, name:String)->Result<String,String>{
 if !valid_db_name(&name) { return Err("Invalid database name (use letters, numbers, _ or -)".into()); }
 let (exe, port) = {
  let mut m=s.manager.lock().map_err(err)?; m.poll();
  db_client_cmd(&m, &engine)?
 };
 let p = port.to_string();
 match engine.as_str() {
  "mysql" => {
   let sql = format!("CREATE DATABASE `{name}`;");
   run_db_cli(&exe, &["-h", "127.0.0.1", "-P", &p, "-u", "root", "-e", &sql])?;
  }
  "postgresql" => {
   let sql = format!("CREATE DATABASE \"{name}\";");
   run_db_cli(&exe, &["-h", "127.0.0.1", "-p", &p, "-U", "postgres", "-c", &sql])?;
  }
  _ => return Err("Create database is only supported for MySQL and PostgreSQL".into()),
 }
 Ok(format!("Created database '{name}'"))
}
#[tauri::command] fn db_drop(s:State<'_,AppState>, engine:String, name:String)->Result<String,String>{
 let (exe, port) = {
  let mut m=s.manager.lock().map_err(err)?; m.poll();
  db_client_cmd(&m, &engine)?
 };
 let p = port.to_string();
 match engine.as_str() {
  "mysql" => {
   if !valid_db_name(&name) { return Err("Invalid database name".into()); }
   if ["information_schema", "mysql", "performance_schema", "sys"].contains(&name.as_str()) {
    return Err("Cannot drop system database".into());
   }
   let sql = format!("DROP DATABASE `{name}`;");
   run_db_cli(&exe, &["-h", "127.0.0.1", "-P", &p, "-u", "root", "-e", &sql])?;
  }
  "postgresql" => {
   if !valid_db_name(&name) { return Err("Invalid database name".into()); }
   if name == "postgres" { return Err("Cannot drop default postgres database".into()); }
   let sql = format!("DROP DATABASE \"{name}\";");
   run_db_cli(&exe, &["-h", "127.0.0.1", "-p", &p, "-U", "postgres", "-c", &sql])?;
  }
  "redis" => {
   if name == "__FLUSHDB__" {
    run_db_cli(&exe, &["-h", "127.0.0.1", "-p", &p, "FLUSHDB"])?;
    return Ok("Flushed Redis database".into());
   }
   run_db_cli(&exe, &["-h", "127.0.0.1", "-p", &p, "DEL", &name])?;
   return Ok(format!("Deleted key '{name}'"));
  }
  _ => return Err("Unsupported database engine".into()),
 }
 Ok(format!("Dropped database '{name}'"))
}
#[tauri::command] fn open_cli(s:State<'_,AppState>, name:String)->Result<(),String>{
 let m=s.manager.lock().map_err(err)?;
 let x=m.modules.iter().find(|x|x.name==name).ok_or("Unknown service")?;
 if !runtime::is_installed(&m.root, &x.name, &x.version, &x.executable){
  return Err(format!("{name} is not installed yet"))
 }
 let base = m.root.join("runtime").join(&x.name).join(&x.version);
 let bin = base.join("bin");
 let mut paths = vec![base.to_string_lossy().into_owned()];
 if bin.is_dir() { paths.push(bin.to_string_lossy().into_owned()); }
 if let Ok(existing) = std::env::var("PATH") { paths.push(existing); }
 let new_path = paths.join(";");
 let projects_dir = m.root.join("projects");
 Command::new("cmd.exe")
  .args(["/k", &format!("title VELO CLI - {} {}", x.name, x.version)])
  .env("PATH", new_path)
  .current_dir(projects_dir)
  .spawn()
  .map_err(err)?;
 Ok(())
}
 let m=s.manager.lock().map_err(err)?;
 let x=m.modules.iter().find(|x|x.name==name).ok_or("Unknown service")?;
 if !runtime::is_installed(&m.root, &x.name, &x.version, &x.executable){
  return Err(format!("{name} is not installed yet"))
 }
 let base = m.root.join("runtime").join(&x.name).join(&x.version);
 let bin = base.join("bin");
 let mut paths = vec![base.to_string_lossy().into_owned()];
 if bin.is_dir() { paths.push(bin.to_string_lossy().into_owned()); }
 if let Ok(existing) = std::env::var("PATH") { paths.push(existing); }
 let new_path = paths.join(";");
 let projects_dir = m.root.join("projects");
 Command::new("cmd.exe")
  .args(["/k", &format!("title VELO CLI - {} {}", x.name, x.version)])
  .env("PATH", new_path)
  .current_dir(projects_dir)
  .spawn()
  .map_err(err)?;
 Ok(())
}
#[tauri::command] async fn check_update()->Result<Option<String>,String>{tauri::async_runtime::spawn_blocking(||updater::check().map(|x|x.map(|r|r.tag_name))).await.map_err(err)?}
#[tauri::command] async fn install_update(s:State<'_,AppState>)->Result<String,String>{
 {let mut m=s.manager.lock().map_err(err)?;m.poll();if (0..m.modules.len()).any(|i|m.running(i)){return Err("Stop all managed services first".into())}if s.updating.swap(true,Ordering::SeqCst){return Err("Update already running".into())}}
 let result=tauri::async_runtime::spawn_blocking(||{let r=updater::check()?.ok_or("No update")?;updater::install(r)?;Ok::<_,String>("Installed. Close and reopen Velo.".into())}).await.map_err(err);
 s.updating.store(false,Ordering::SeqCst);result?
}
fn main(){
 let root=std::env::current_exe().expect("exe").parent().expect("parent").to_path_buf();
 tauri::Builder::default().manage(AppState{manager:Mutex::new(Manager::new(root).expect("initialize Velo")),system:Mutex::new(sysinfo::System::new_all()),updating:AtomicBool::new(false)})
 .invoke_handler(tauri::generate_handler![snapshot,control,save_service,select_version,download_runtime,remove_runtime,projects,set_port,open_project,logs,clear_logs,open_cli,db_list,db_create,db_drop,check_update,install_update])
 .run(tauri::generate_context!()).expect("run Velo");
}
