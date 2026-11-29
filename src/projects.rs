use eframe::egui;
use std::{collections::BTreeMap, fs, io, path::Path, net::{Ipv4Addr, SocketAddrV4, TcpStream}, time::Duration};
#[derive(Default)]
pub struct Projects {
    ports: BTreeMap<String, u16>,
    names: Vec<String>,
    editing: Option<String>,
    draft: String,
    loaded: bool,
    message: String,
}
impl Projects {
    fn refresh(&mut self, root: &Path) -> io::Result<()> {
        let mut names = Vec::new();
        for entry in fs::read_dir(root.join("projects"))? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                if let Ok(name) = entry.file_name().into_string() { names.push(name); }
            }
        }
        names.sort();
        let path = root.join("config/projects.json");
        let ports = if path.exists() { serde_json::from_slice(&fs::read(path)?).map_err(io::Error::other)? } else { BTreeMap::new() };
        self.names = names;
        self.ports = ports;
        self.loaded = true;
        Ok(())
    }
    fn save(&mut self, root: &Path, name: &str) -> io::Result<()> {
        let port = self.draft.trim().parse::<u16>().ok().filter(|p| *p > 0)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Port must be 1–65535"))?;
        if self.ports.iter().any(|(n,p)| n != name && *p == port && self.names.contains(n)) {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, "Port already assigned to another project"));
        }
        let mut next = self.ports.clone();
        next.insert(name.to_owned(), port);
        fs::write(root.join("config/projects.json"), serde_json::to_vec_pretty(&next).map_err(io::Error::other)?)?;
        self.ports = next;
        self.editing = None;
        Ok(())
    }
    pub fn ui(&mut self, ui: &mut egui::Ui, root: &Path) {
        ui.heading("Projects");
        ui.label(root.join("projects").display().to_string());
        ui.label("Ports are saved per project. Start your web server on the assigned port separately.");
        let refresh = ui.button("Refresh folders").clicked();
        if refresh || !self.loaded {
            if let Err(e) = self.refresh(root) { self.message = e.to_string(); self.loaded = true; }
        }
        if self.names.is_empty() { ui.label("Create a folder inside projects, then refresh."); }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for name in self.names.clone() {
                let port = self.ports.get(&name).copied();
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.strong(&name);
                    ui.label(port.map(|p| format!("http://127.0.0.1:{p}")).unwrap_or_else(|| "Port not configured".into()));
                    if ui.button("Port settings").clicked() {
                        self.editing = Some(name.clone());
                        self.draft = port.map(|p| p.to_string()).unwrap_or_else(|| "8080".into());
                    }
                    if ui.add_enabled(port.is_some(), egui::Button::new("Open website")).clicked() {
                        if let Some(p) = port {
                            let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, p);
                            if TcpStream::connect_timeout(&addr.into(), Duration::from_millis(150)).is_ok() {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(format!("http://127.0.0.1:{p}/")));
                                self.message = "Opening configured local port (service identity not verified).".into();
                            } else { self.message = format!("No server listening on port {p}. Start your project first."); }
                        }
                    }
                });
                if self.editing.as_deref() == Some(name.as_str()) {
                    ui.horizontal(|ui| {
                        ui.label("Port");
                        ui.text_edit_singleline(&mut self.draft);
                        if ui.button("Save").clicked() {
                            self.message = match self.save(root, &name) { Ok(()) => "Port saved".into(), Err(e) => e.to_string() };
                        }
                        if ui.button("Cancel").clicked() { self.editing = None; }
                    });
                }
            }
        });
        ui.label(&self.message);
    }
}
