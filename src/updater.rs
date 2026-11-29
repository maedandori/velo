use eframe::egui;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{io::{Read, Write}, sync::mpsc::{self, Receiver}, time::Duration};
const REPO: &str = "https://github.com/maedandori/velo/releases/download/";
const MAX_EXE: u64 = 150 * 1024 * 1024;
#[derive(Clone, Deserialize)]
struct Release { tag_name: String, draft: bool, assets: Vec<Asset> }
#[derive(Clone, Deserialize)]
struct Asset { name: String, browser_download_url: String }
enum Event { Checked(Option<Release>), Installed, Error(String) }
#[derive(Default)]
pub struct Updater { release: Option<Release>, rx: Option<Receiver<Event>>, message: String, installed: bool }
fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder().user_agent("Velo-Updater").timeout(Duration::from_secs(120))
        .redirect(reqwest::redirect::Policy::limited(5)).build().map_err(|e| e.to_string())
}
fn version(tag: &str) -> Option<semver::Version> {
    let s = tag.strip_prefix('v')?.strip_suffix("-preview").unwrap_or(tag.strip_prefix('v')?);
    let v = semver::Version::parse(s).ok()?;
    if !v.pre.is_empty() || !v.build.is_empty() { return None; }
    Some(v)
}
fn asset(r: &Release, name: &str) -> Result<String, String> {
    let expected = format!("{REPO}{}/{name}", r.tag_name);
    r.assets.iter().find(|a| a.name == name && a.browser_download_url == expected)
        .map(|a| a.browser_download_url.clone()).ok_or_else(|| format!("Missing trusted asset {name}"))
}
fn check() -> Result<Option<Release>, String> {
    let releases: Vec<Release> = client()?.get("https://api.github.com/repos/maedandori/velo/releases?per_page=30").send().and_then(|r| r.error_for_status()).and_then(|r| r.json()).map_err(|e| e.to_string())?;
    let current = semver::Version::parse(env!("CARGO_PKG_VERSION")).map_err(|e| e.to_string())?;
    Ok(releases.into_iter().filter(|r| !r.draft && version(&r.tag_name).is_some_and(|v| v > current) && asset(r,"velo.exe").is_ok() && asset(r,"velo.exe.sha256").is_ok()).max_by_key(|r| version(&r.tag_name)))
}
fn download(c: &reqwest::blocking::Client, url: String, max: u64) -> Result<Vec<u8>, String> {
    let response = c.get(url).send().and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    response.take(max+1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > max { return Err("Download exceeds size limit".into()); }
    Ok(bytes)
}
fn install(r: Release) -> Result<(), String> {
    let c = client()?;
    let checksum = download(&c, asset(&r,"velo.exe.sha256")?, 1024)?;
    let checksum = std::str::from_utf8(&checksum).map_err(|e| e.to_string())?;
    let expected = checksum.split_whitespace().next().ok_or("Missing checksum")?;
    let bytes = download(&c, asset(&r,"velo.exe")?, MAX_EXE)?;
    if !bytes.starts_with(b"MZ") || format!("{:x}", Sha256::digest(&bytes)) != expected.to_ascii_lowercase() { return Err("Invalid executable or SHA-256 mismatch".into()); }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("Executable directory missing")?;
    let mut staged = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    staged.write_all(&bytes).and_then(|_| staged.as_file().sync_all()).map_err(|e| e.to_string())?;
    let path = staged.into_temp_path();
    self_replace::self_replace(&path).map_err(|e| e.to_string())?;
    Ok(())
}
impl Updater {
    pub fn busy(&self) -> bool { self.rx.is_some() }
    pub fn ui(&mut self, ui: &mut egui::Ui, idle: bool) {
        ui.heading("Updates");
        ui.label(format!("Installed version: v{}", env!("CARGO_PKG_VERSION")));
        ui.label("Preview channel · official Velo GitHub releases · SHA-256 verification");
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(event) => {
                    self.rx = None;
                    match event {
                        Event::Checked(r) => { self.message = if r.is_some() {"Update available".into()} else {"No newer compatible release".into()}; self.release = r; }
                        Event::Installed => { self.installed = true; self.message = "Update installed. Close and reopen Velo to use the new version.".into(); }
                        Event::Error(e) => { self.message = e; }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => { self.rx = None; self.message = "Update worker stopped unexpectedly".into(); }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if ui.add_enabled(!self.busy() && !self.installed, egui::Button::new("Check for updates")).clicked() {
            let (tx, rx) = mpsc::channel();
            self.rx = Some(rx); self.message = "Checking...".into();
            std::thread::spawn(move || { let _ = tx.send(match check() { Ok(r) => Event::Checked(r), Err(e) => Event::Error(e) }); });
        }
        if let Some(r) = self.release.clone() {
            ui.label(format!("Available: {}", r.tag_name));
            if !idle { ui.label("Stop all managed servers before updating."); }
            if ui.add_enabled(idle && !self.busy() && !self.installed, egui::Button::new("Download and install")).clicked() {
                let (tx, rx) = mpsc::channel();
                self.rx = Some(rx); self.message = "Downloading and verifying...".into();
                std::thread::spawn(move || { let _ = tx.send(match install(r) { Ok(()) => Event::Installed, Err(e) => Event::Error(e) }); });
            }
        }
        ui.label(&self.message);
        if self.installed && ui.button("Close Velo").clicked() { ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close); }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn tags() { assert_eq!(version("v0.1.2-preview"), Some(semver::Version::new(0,1,2))); assert!(version("v../evil").is_none()); assert!(version("v0.1.2+test").is_none()); }
}
