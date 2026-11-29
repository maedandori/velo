#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod manager;
mod projects;
mod updater;
use eframe::egui;
use manager::Manager;
use projects::Projects;

struct App { manager: Manager, message: String, projects: Projects, project_tab: bool, update_tab: bool, updater: updater::Updater }
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.manager.poll();
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Velo | Server Manager");
            ui.label("Local runtimes · independent configuration");
            ui.label(format!("Root: {}", self.manager.root.display()));
            ui.horizontal(|ui| {
                if ui.selectable_label(!self.project_tab && !self.update_tab, "Servers").clicked() { self.project_tab = false; self.update_tab = false; }
                if ui.selectable_label(self.project_tab && !self.update_tab, "Projects").clicked() { self.project_tab = true; self.update_tab = false; }
                if ui.selectable_label(self.update_tab, "Updates").clicked() { self.update_tab = true; }
            });
            if self.update_tab || self.updater.busy() { let idle = !(0..self.manager.modules.len()).any(|i| self.manager.running(i)); self.updater.ui(ui, idle); return; }
            if self.project_tab { self.projects.ui(ui, &self.manager.root); return; }
            egui::ScrollArea::vertical().show(ui, |ui| {
            for i in 0..self.manager.modules.len() {
                ui.separator();
                let running = self.manager.running(i);
                let m = &mut self.manager.modules[i];
                ui.horizontal(|ui| {
                    ui.strong(&m.name);
                    ui.colored_label(if running {egui::Color32::DARK_GREEN} else {egui::Color32::GRAY}, if running {"Running"} else {"Stopped"});
                });
                let mut start = false;
                let mut stop = false;
                let mut save = false;
                ui.add_enabled_ui(!running, |ui| {
                    ui.horizontal(|ui| { ui.label("Executable"); ui.text_edit_singleline(&mut m.executable); });
                    ui.horizontal(|ui| { ui.label("Version"); ui.text_edit_singleline(&mut m.version); });
                    ui.label("Arguments (one per line; no shell)");
                    ui.text_edit_multiline(&mut m.arguments);
                    ui.horizontal(|ui| { ui.label("Working directory"); ui.text_edit_singleline(&mut m.cwd); });
                });
                ui.horizontal(|ui| {
                    start = ui.add_enabled(!running, egui::Button::new("Start")).clicked();
                    stop = ui.add_enabled(running, egui::Button::new("Stop")).clicked();
                    save = ui.add_enabled(!running, egui::Button::new("Save")).clicked();
                });
                let result = if start { Some(self.manager.start(i)) } else if stop { Some(self.manager.stop(i)) } else if save { Some(self.manager.save(i)) } else { None };
                if let Some(r) = result { self.message = match r { Ok(()) => "OK".into(), Err(e) => e.to_string() }; }
            }
            ui.separator();
            ui.label(&self.message);
            ui.label("Stop requests terminate the process. Database shutdown is not enabled in this preview.");
            });
        });
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }
}
fn main() -> eframe::Result {
    let root = std::env::current_exe().expect("executable path").parent().expect("parent").to_path_buf();
    let manager = Manager::new(root).expect("initialize Velo");
    let pixels = image::load_from_memory(include_bytes!("../assets/velo.png")).expect("embedded icon").into_rgba8();
    let (width, height) = pixels.dimensions();
    let icon = egui::IconData { rgba: pixels.into_raw(), width, height };
    eframe::run_native("Velo", eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([850.0, 780.0]).with_icon(icon), ..Default::default() }, Box::new(move |_| Ok(Box::new(App { manager, message: String::new(), projects: Projects::default(), project_tab: false, update_tab: false, updater: updater::Updater::default() }))))
}
