use serde::{Deserialize, Serialize};
use std::{fs, io, path::{Path, PathBuf}, process::{Child, Command, Stdio}};
#[derive(Clone, Serialize, Deserialize)]
pub struct Module {
    pub name: String,
    pub version: String,
    pub executable: String,
    pub arguments: String,
    pub cwd: String,
}
impl Module {
    fn default_for(name: &str, exe: &str, args: &str) -> Self {
        Self { name: name.into(), version: "manual".into(), executable: exe.into(), arguments: args.into(), cwd: ".".into() }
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
            Module::default_for("mysql","bin/mysqld.exe",""),
            Module::default_for("postgresql","bin/postgres.exe",""),
            Module::default_for("nodejs","node.exe",""),
            Module::default_for("nginx","nginx.exe",""),
            Module::default_for("redis","redis-server.exe",""),
        ];
        for m in &mut modules {
            let name = m.name.clone();
            let config = root.join("config").join(format!("{name}.json"));
            fs::create_dir_all(root.join("runtime").join(&name))?;
            fs::create_dir_all(root.join("data").join(&name))?;
            if config.exists() {
                let loaded: Module = serde_json::from_slice(&fs::read(config)?).map_err(io::Error::other)?;
                if loaded.name != name { return Err(invalid("Module name mismatch")); }
                *m = loaded;
            }
        }
        let children = (0..modules.len()).map(|_| None).collect();
        Ok(Self {root, modules, children})
    }
    pub fn running(&self, i: usize) -> bool { self.children[i].is_some() }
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
        if ["mysql","postgresql","nginx","redis"].contains(&m.name.as_str()) { return Err(invalid("Service adapter not implemented in preview")); }
        let base = self.root.join("runtime").join(&m.name).join(&m.version);
        let exe = contained(&base, &m.executable)?;
        let cwd = contained(&base, &m.cwd)?;
        let log = fs::OpenOptions::new().create(true).append(true).open(self.root.join("logs").join(format!("{}.log",m.name)))?;
        let mut cmd = Command::new(exe);
        cmd.current_dir(cwd).args(m.arguments.lines().filter(|s| !s.is_empty())).stdin(Stdio::null()).stdout(Stdio::from(log.try_clone()?)).stderr(Stdio::from(log));
        #[cfg(windows)] { use std::os::windows::process::CommandExt; cmd.creation_flags(0x08000000); }
        self.children[i] = Some(cmd.spawn()?);
        Ok(())
    }
    pub fn stop(&mut self, i: usize) -> io::Result<()> {
        if let Some(child) = &mut self.children[i] { child.kill()?; child.wait()?; self.children[i] = None; }
        Ok(())
    }
}
impl Drop for Manager { fn drop(&mut self) { for i in 0..self.children.len() { let _ = self.stop(i); } } }
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn version_validation() { assert!(component("8.4.1")); assert!(!component("../data")); assert!(!component("..")); assert!(!component("")); }
}
