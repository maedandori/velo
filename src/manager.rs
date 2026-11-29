use serde::{Deserialize, Serialize};
use std::{fs, io, path::{Path, PathBuf}, process::{Child, Command, Stdio}};
#[derive(Clone, Serialize, Deserialize)]
pub struct Module {
    pub name: String,
    pub version: String,
    pub executable: String,
    pub arguments: String,
    pub cwd: String,
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub max_size_mb: Option<u32>,
}
pub fn default_port(name: &str) -> u16 {
    match name {
        "php" => 9000,
        "nodejs" => 3000,
        "mysql" => 3306,
        "postgresql" => 5432,
        "nginx" => 80,
        "redis" => 6379,
        _ => 8080,
    }
}
pub fn default_max_size_mb(name: &str) -> Option<u32> {
    match name {
        "mysql" | "php" => Some(64),
        "redis" | "postgresql" => Some(256),
        _ => None,
    }
}
impl Module {
    fn default_for(name: &str, exe: &str, args: &str) -> Self {
        Self {
            name: name.into(),
            version: "manual".into(),
            executable: exe.into(),
            arguments: args.into(),
            cwd: ".".into(),
            port: default_port(name),
            max_size_mb: default_max_size_mb(name),
        }
    }
}
pub struct Manager {
    pub root: PathBuf,
    pub modules: Vec<Module>,
    children: Vec<Option<Child>>,
}
fn invalid(message: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidInput, message) }
fn component(s: &str) -> bool { !s.is_empty() && s != "." && s != ".." && s.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b)) }
fn contained(base: &Path, value: &str) -> io::Result<PathBuf> {
    let base = base.canonicalize()?;
    let path = base.join(value).canonicalize()?;
    if !path.starts_with(&base) { return Err(invalid("Path escapes module directory")); }
    Ok(path)
}
impl Manager {
    pub fn new(root: PathBuf) -> io::Result<Self> {
        for dir in ["runtime","config","data","logs","projects","downloads","backups"] { fs::create_dir_all(root.join(dir))?; }
        let mut modules = vec![
            Module::default_for("php","php-cgi.exe","-b\n127.0.0.1:9000"),
            Module::default_for("mysql","bin/mysqld.exe","--port=3306\n--console"),
            Module::default_for("postgresql","bin/postgres.exe","-p\n5432"),
            Module::default_for("nodejs","node.exe","-e\nrequire('http').createServer((_,r)=>r.end('VELO Node.js '+process.version)).listen(process.env.PORT||3000)"),
            Module::default_for("nginx","nginx.exe",""),
            Module::default_for("redis","redis-server.exe","--port\n6379"),
        ];
        for m in &mut modules {
            let name = m.name.clone();
            let config = root.join("config").join(format!("{name}.json"));
            fs::create_dir_all(root.join("runtime").join(&name))?;
            fs::create_dir_all(root.join("data").join(&name))?;
            if config.exists() {
                let mut loaded: Module = serde_json::from_slice(&fs::read(config)?).map_err(io::Error::other)?;
                if loaded.name != name { return Err(invalid("Module name mismatch")); }
                if loaded.port == 0 { loaded.port = default_port(&name); }
                if loaded.max_size_mb.is_none() { loaded.max_size_mb = default_max_size_mb(&name); }
                *m = loaded;
            }
        }
        let children = (0..modules.len()).map(|_| None).collect();
        Ok(Self {root, modules, children})
    }
    pub fn running(&self, i: usize) -> bool { self.children[i].is_some() }
    pub fn child_pids(&self) -> Vec<u32> {
        self.children.iter().filter_map(|c| c.as_ref().map(|p| p.id())).collect()
    }
    pub fn poll(&mut self) {
        for slot in &mut self.children {
            if let Some(child) = slot {
                if matches!(child.try_wait(), Ok(Some(_))) { *slot = None; }
            }
        }
    }
    pub fn save(&self, i: usize) -> io::Result<()> {
        let m = &self.modules[i];
        if !component(&m.version) { return Err(invalid("Invalid version")); }
        let path = self.root.join("config").join(format!("{}.json", m.name));
        fs::write(path, serde_json::to_vec_pretty(m).map_err(io::Error::other)?)
    }
    pub fn start(&mut self, i: usize) -> io::Result<()> {
        if self.running(i) { return Err(invalid("Already running")); }
        let m = &self.modules[i];
        if !component(&m.version) { return Err(invalid("Invalid version")); }
        let base = self.root.join("runtime").join(&m.name).join(&m.version);
        let exe = contained(&base, &m.executable)?;
        let cwd = contained(&base, &m.cwd)?;
        let data_dir = self.root.join("data").join(&m.name);
        fs::create_dir_all(&data_dir)?;

        let mut extra_args: Vec<String> = Vec::new();
        let port = if m.port > 0 { m.port } else { default_port(&m.name) };
        if m.name == "php" {
            if !m.arguments.contains("-b") {
                extra_args.push("-b".into());
                extra_args.push(format!("127.0.0.1:{port}"));
            }
            if let Some(mb) = m.max_size_mb.filter(|&v| v > 0) {
                if !m.arguments.contains("upload_max_filesize") {
                    extra_args.push("-d".into());
                    extra_args.push(format!("upload_max_filesize={mb}M"));
                    extra_args.push("-d".into());
                    extra_args.push(format!("post_max_size={mb}M"));
                }
            }
        } else if m.name == "nodejs" && m.arguments.trim().is_empty() {
            extra_args.push("-e".into());
            extra_args.push(format!("require('http').createServer((_,r)=>r.end('VELO Node.js '+process.version)).listen(process.env.PORT||{port})"));
        } else if m.name == "mysql" {
            let datadir_arg = format!("--datadir={}", data_dir.display());
            if !data_dir.join("mysql").exists() {
                let mut init = Command::new(&exe);
                init.current_dir(&cwd).args(["--initialize-insecure", &datadir_arg]);
                #[cfg(windows)] { use std::os::windows::process::CommandExt; init.creation_flags(0x08000000); }
                let out = init.output()?;
                if !out.status.success() {
                    let msg = String::from_utf8_lossy(&out.stderr);
                    return Err(invalid(&format!("MySQL init failed: {}", msg.lines().last().unwrap_or("unknown error"))));
                }
            }
            if !m.arguments.contains("--datadir") { extra_args.push(datadir_arg); }
            if !m.arguments.contains("--port") { extra_args.push(format!("--port={port}")); }
            if let Some(mb) = m.max_size_mb.filter(|&v| v > 0) {
                if !m.arguments.contains("max-allowed-packet") {
                    extra_args.push(format!("--max-allowed-packet={mb}M"));
                }
            }
        } else if m.name == "postgresql" {
            let data_str = data_dir.to_string_lossy().into_owned();
            if !data_dir.join("PG_VERSION").exists() {
                if data_dir.exists() {
                    let _ = fs::remove_dir_all(&data_dir);
                    fs::create_dir_all(&data_dir)?;
                }
                let initdb = contained(&base, "bin/initdb.exe")?;
                let bin_dir = initdb.parent().unwrap_or(&cwd);
                let mut init = Command::new(&initdb);
                init.current_dir(bin_dir).args(["-D", &data_str, "-U", "postgres", "-A", "trust", "--encoding=UTF8", "--locale=C"]);
                #[cfg(windows)] { use std::os::windows::process::CommandExt; init.creation_flags(0x08000000); }
                let out = init.output()?;
                let log_path = self.root.join("logs").join("postgresql.log");
                if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(log_path) {
                    use std::io::Write;
                    let _ = f.write_all(&out.stdout);
                    let _ = f.write_all(&out.stderr);
                }
                if !out.status.success() {
                    let msg = String::from_utf8_lossy(&out.stderr);
                    let detail = msg.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("check logs/postgresql.log");
                    return Err(invalid(&format!("PostgreSQL initdb failed: {detail}")));
                }
            }
            if !m.arguments.lines().any(|l| l.trim() == "-D") {
                extra_args.push("-D".into());
                extra_args.push(data_str);
            }
            if !m.arguments.lines().any(|l| l.trim() == "-p") {
                extra_args.push("-p".into());
                extra_args.push(port.to_string());
            }
            if let Some(mb) = m.max_size_mb.filter(|&v| v > 0) {
                if !m.arguments.contains("max_wal_size") {
                    extra_args.push("-c".into());
                    extra_args.push(format!("max_wal_size={mb}MB"));
                }
            }
        } else if m.name == "redis" {
            if !m.arguments.contains("--port") {
                extra_args.push("--port".into());
                extra_args.push(port.to_string());
            }
            if let Some(mb) = m.max_size_mb.filter(|&v| v > 0) {
                if !m.arguments.contains("--maxmemory") {
                    extra_args.push("--maxmemory".into());
                    extra_args.push(format!("{mb}mb"));
                }
            }
        }

        let log = fs::OpenOptions::new().create(true).append(true).open(self.root.join("logs").join(format!("{}.log",m.name)))?;
        let mut cmd = Command::new(exe);
        cmd.current_dir(cwd)
            .env("PORT", port.to_string())
            .args(m.arguments.lines().filter(|s| !s.is_empty()))
            .args(&extra_args)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log.try_clone()?))
            .stderr(Stdio::from(log));
        #[cfg(windows)] { use std::os::windows::process::CommandExt; cmd.creation_flags(0x08000000); }
        self.children[i] = Some(cmd.spawn()?);
        Ok(())
    }
    pub fn stop(&mut self, i: usize) -> io::Result<()> {
        let name = self.modules[i].name.clone();
        let version = self.modules[i].version.clone();
        let cwd_rel = self.modules[i].cwd.clone();
        let exe_rel = self.modules[i].executable.clone();
        if let Some(child) = &mut self.children[i] {
            let base = self.root.join("runtime").join(&name).join(&version);
            if name == "nginx" {
                if let (Ok(exe), Ok(cwd)) = (contained(&base, &exe_rel), contained(&base, &cwd_rel)) {
                    let mut quit = Command::new(exe);
                    quit.current_dir(cwd).args(["-s", "quit"]);
                    #[cfg(windows)] { use std::os::windows::process::CommandExt; quit.creation_flags(0x08000000); }
                    let _ = quit.status();
                }
            } else if name == "postgresql" {
                if let Ok(pg_ctl) = contained(&base, "bin/pg_ctl.exe") {
                    let data_dir = self.root.join("data").join(&name);
                    let mut stop = Command::new(pg_ctl);
                    stop.args(["-D", &data_dir.to_string_lossy(), "stop", "-m", "fast"]);
                    #[cfg(windows)] { use std::os::windows::process::CommandExt; stop.creation_flags(0x08000000); }
                    let _ = stop.status();
                }
            }
            if matches!(child.try_wait(), Ok(None)) {
                let _ = child.kill();
            }
            let _ = child.wait();
            self.children[i] = None;
        }
        Ok(())
    }
}
impl Drop for Manager { fn drop(&mut self) { for i in 0..self.children.len() { let _ = self.stop(i); } } }
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn version_validation() { assert!(component("8.4.1")); assert!(!component("../data")); assert!(!component("..")); assert!(!component("")); }
}
