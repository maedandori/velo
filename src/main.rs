#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod manager;
mod updater;
use manager::{Manager, Module};
use serde::Serialize;
use std::{collections::BTreeMap, fs, io::{Read, Seek, SeekFrom}, net::{TcpStream, SocketAddr}, sync::{Mutex, atomic::{AtomicBool, Ordering}}, time::Duration};
use tauri::State;
struct AppState { manager: Mutex<Manager>, system: Mutex<sysinfo::System>, updating: AtomicBool }
#[derive(Serialize)] struct Service { module: Module, running: bool, supported: bool }
#[derive(Serialize)] struct Snapshot { services: Vec<Service>, cpu: f32, ram_mb: u64, version: String }
#[tauri::command] fn snapshot(s: State<'_, AppState>) -> Result<Snapshot,String> {
 let mut m=s.manager.lock().map_err(err)?; m.poll();
 let services=m.modules.iter().enumerate().map(|(i,x)|Service{module:x.clone(),running:m.running(i),supported:matches!(x.name.as_str(),"php"|"nodejs")}).collect();
 let mut sys=s.system.lock().map_err(err)?; sys.refresh_cpu_usage(); sys.refresh_memory();
 Ok(Snapshot{services,cpu:sys.global_cpu_usage(),ram_mb:sys.used_memory()/1024/1024,version:env!("CARGO_PKG_VERSION").into()})
}
fn err(e: impl std::fmt::Display)->String {e.to_string()}
#[tauri::command] fn control(s: State<'_,AppState>, name:String, action:String)->Result<(),String>{
 let mut m=s.manager.lock().map_err(err)?; if s.updating.load(Ordering::SeqCst){return Err("Update in progress".into())} m.poll();
 let i=m.modules.iter().position(|x|x.name==name).ok_or("Unknown service")?;
 match action.as_str() {"start"=>m.start(i),"stop"=>m.stop(i),"restart"=>m.stop(i).and_then(|_|m.start(i)),_=>return Err("Unknown action".into())}.map_err(err)
}
#[tauri::command] fn save_service(s:State<'_,AppState>, module:Module)->Result<(),String>{
 let mut m=s.manager.lock().map_err(err)?; m.poll(); if s.updating.load(Ordering::SeqCst){return Err("Update in progress".into())}
 let i=m.modules.iter().position(|x|x.name==module.name).ok_or("Unknown service")?;
 if m.running(i){return Err("Stop service first".into())} let old=std::mem::replace(&mut m.modules[i],module);
 if let Err(e)=m.save(i){m.modules[i]=old;return Err(err(e))} Ok(())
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
#[tauri::command] fn logs(s:State<'_,AppState>)->Result<String,String>{let m=s.manager.lock().map_err(err)?;let mut result=String::new();for x in &m.modules{if let Ok(mut f)=fs::File::open(m.root.join("logs").join(format!("{}.log",x.name))){let size=f.metadata().map_err(err)?.len();f.seek(SeekFrom::Start(size.saturating_sub(4096))).map_err(err)?;let mut b=Vec::new();f.take(4096).read_to_end(&mut b).map_err(err)?;result.push_str(&format!("[{}]\n{}\n",x.name,String::from_utf8_lossy(&b)));}}Ok(result)}
#[tauri::command] async fn check_update()->Result<Option<String>,String>{tauri::async_runtime::spawn_blocking(||updater::check().map(|x|x.map(|r|r.tag_name))).await.map_err(err)?}
#[tauri::command] async fn install_update(s:State<'_,AppState>)->Result<String,String>{
 {let mut m=s.manager.lock().map_err(err)?;m.poll();if (0..m.modules.len()).any(|i|m.running(i)){return Err("Stop all managed services first".into())}if s.updating.swap(true,Ordering::SeqCst){return Err("Update already running".into())}}
 let result=tauri::async_runtime::spawn_blocking(||{let r=updater::check()?.ok_or("No update")?;updater::install(r)?;Ok::<_,String>("Installed. Close and reopen Velo.".into())}).await.map_err(err);
 s.updating.store(false,Ordering::SeqCst);result?
}
fn main(){
 let root=std::env::current_exe().expect("exe").parent().expect("parent").to_path_buf();
 tauri::Builder::default().manage(AppState{manager:Mutex::new(Manager::new(root).expect("initialize Velo")),system:Mutex::new(sysinfo::System::new_all()),updating:AtomicBool::new(false)})
 .invoke_handler(tauri::generate_handler![snapshot,control,save_service,projects,set_port,open_project,logs,check_update,install_update])
 .run(tauri::generate_context!()).expect("run Velo");
}
