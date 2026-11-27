use crate::config::{ExtraFolder, FolderMode, OwnFolderMode, Profile, ProfileStore};
use crate::{sandboxie, shortcut};
use eframe::egui;
use std::path::Path;

pub struct IsoExecApp {
    profile: Profile,
    store: ProfileStore,
    status_msg: Option<(String, bool)>,
    focus_shortcut: bool,
}

impl IsoExecApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        profile: Profile,
        store: ProfileStore,
        focus_shortcut: bool,
    ) -> Self {
        setup_cyrillic_font(&cc.egui_ctx);
        Self {
            profile,
            store,
            status_msg: None,
            focus_shortcut,
        }
    }

    fn save_profile(&mut self) -> Result<(), String> {
        self.store.upsert(self.profile.clone());
        self.store.save()
    }
}

fn setup_cyrillic_font(ctx: &egui::Context) {
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "segoe_ui".to_owned(),
            egui::FontData::from_owned(bytes).into(),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe_ui".to_owned());
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .push("segoe_ui".to_owned());
        ctx.set_fonts(fonts);
    }
}

impl eframe::App for IsoExecApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading(format!("Изолированный запуск: {}", self.profile.name));
            ui.label(
                egui::RichText::new(&self.profile.target_path)
                    .small()
                    .color(egui::Color32::GRAY),
            );
            ui.add_space(10.0);

            // Own folder mode
            ui.group(|ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new("Папка самой программы").strong());
                ui.radio_value(
                    &mut self.profile.own_folder_mode,
                    OwnFolderMode::Sandbox,
                    "Сохранять изменения в песочницу (безопасно, оригинал не меняется)",
                );
                ui.radio_value(
                    &mut self.profile.own_folder_mode,
                    OwnFolderMode::DirectWrite,
                    "Писать прямо в папку программы (удобно для сохранений)",
                );
            });

            ui.add_space(8.0);

            // Network & Auto-delete
            ui.group(|ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new("Сеть и поведение").strong());
                ui.checkbox(
                    &mut self.profile.internet_allowed,
                    "Разрешить доступ в Интернет (по умолчанию заблокирован)",
                );
                ui.checkbox(
                    &mut self.profile.auto_delete,
                    "Одноразовый запуск (удалять всё содержимое песочницы после выхода)",
                );
            });

            ui.add_space(8.0);

            // CLI arguments
            ui.group(|ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new("Аргументы запуска (опционально)").strong());
                ui.add(
                    egui::TextEdit::singleline(&mut self.profile.args)
                        .hint_text("Например: -dx11 -windowed")
                        .desired_width(f32::INFINITY),
                );
            });

            ui.add_space(8.0);

            // Extra folders
            ui.group(|ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Дополнительные папки").strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("+ Добавить папку...").clicked() {
                            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                let path_str = folder.to_string_lossy().to_string();
                                if !self.profile.extra_folders.iter().any(|f| f.path.eq_ignore_ascii_case(&path_str)) {
                                    self.profile.extra_folders.push(ExtraFolder {
                                        path: path_str,
                                        mode: FolderMode::ReadOnly,
                                    });
                                }
                            }
                        }
                    });
                });

                if self.profile.extra_folders.is_empty() {
                    ui.label(
                        egui::RichText::new("Все остальные папки и диски заблокированы.")
                            .small()
                            .color(egui::Color32::GRAY),
                    );
                } else {
                    let mut remove_idx = None;
                    egui::ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                        for (idx, ef) in self.profile.extra_folders.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(&ef.path);
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.button("✕").clicked() {
                                        remove_idx = Some(idx);
                                    }
                                    let label = match ef.mode {
                                        FolderMode::ReadOnly => "Только чтение",
                                        FolderMode::ReadWrite => "Чтение и запись",
                                    };
                                    if ui.button(label).clicked() {
                                        ef.mode = match ef.mode {
                                            FolderMode::ReadOnly => FolderMode::ReadWrite,
                                            FolderMode::ReadWrite => FolderMode::ReadOnly,
                                        };
                                    }
                                });
                            });
                        }
                    });
                    if let Some(idx) = remove_idx {
                        self.profile.extra_folders.remove(idx);
                    }
                }
            });

            ui.add_space(8.0);

            // Sandbox maintenance
            ui.horizontal(|ui| {
                if ui.button("Открыть папку песочницы").clicked() {
                    sandboxie::open_sandbox_folder(&self.profile);
                }
                if ui.button("Сбросить песочницу").clicked() {
                    match sandboxie::clear_sandbox(&self.profile) {
                        Ok(()) => self.status_msg = Some(("Песочница очищена.".into(), false)),
                        Err(e) => self.status_msg = Some((e, true)),
                    }
                }
            });

            if let Some((msg, is_err)) = &self.status_msg {
                ui.add_space(6.0);
                let color = if *is_err {
                    egui::Color32::LIGHT_RED
                } else {
                    egui::Color32::LIGHT_GREEN
                };
                ui.label(egui::RichText::new(msg).color(color));
            }

            ui.add_space(12.0);

            // Primary action buttons
            ui.horizontal(|ui| {
                let run_btn = egui::Button::new("  Сохранить и запустить  ")
                    .min_size(egui::vec2(180.0, 34.0));
                let shortcut_btn = egui::Button::new("  Создать ярлык (.lnk)...  ")
                    .min_size(egui::vec2(180.0, 34.0));

                if self.focus_shortcut {
                    if ui.add(shortcut_btn).clicked() {
                        self.handle_create_shortcut();
                    }
                    if ui.add(run_btn).clicked() {
                        self.handle_save_and_run(ctx);
                    }
                } else {
                    if ui.add(run_btn).clicked() {
                        self.handle_save_and_run(ctx);
                    }
                    if ui.add(shortcut_btn).clicked() {
                        self.handle_create_shortcut();
                    }
                }
            });
        });
    }
}

impl IsoExecApp {
    fn handle_save_and_run(&mut self, ctx: &egui::Context) {
        if let Err(e) = self.save_profile() {
            self.status_msg = Some((e, true));
            return;
        }
        match sandboxie::launch_profile(&self.profile, None) {
            Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(e) => self.status_msg = Some((e, true)),
        }
    }

    fn handle_create_shortcut(&mut self) {
        if let Err(e) = self.save_profile() {
            self.status_msg = Some((e, true));
            return;
        }
        if let Err(e) = sandboxie::sync_box(&self.profile) {
            self.status_msg = Some((e, true));
            return;
        }

        let stem = Path::new(&self.profile.target_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("App");
        let default_name = format!("{stem} (Изолированно).lnk");

        let desktop = std::env::var("USERPROFILE")
            .map(|u| Path::new(&u).join("Desktop"))
            .unwrap_or_else(|_| Path::new(r"C:\").to_path_buf());

        if let Some(dest) = rfd::FileDialog::new()
            .set_directory(desktop)
            .set_file_name(&default_name)
            .add_filter("Ярлык Windows", &["lnk"])
            .save_file()
        {
            match shortcut::create_shortcut(&self.profile, &dest) {
                Ok(()) => {
                    self.status_msg = Some((
                        format!("Ярлык создан: {}", dest.display()),
                        false,
                    ));
                }
                Err(e) => self.status_msg = Some((e, true)),
            }
        }
    }
}

pub fn run_gui(profile: Profile, store: ProfileStore, focus_shortcut: bool) -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([560.0, 500.0])
            .with_min_inner_size([480.0, 440.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Isolated Execution",
        options,
        Box::new(move |cc| Ok(Box::new(IsoExecApp::new(cc, profile, store, focus_shortcut)))),
    )
    .map_err(|e| format!("Ошибка GUI: {e}"))
}
