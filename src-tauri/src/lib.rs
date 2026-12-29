mod api;
mod auth;
mod crypto;
mod db;
mod engine;
mod files;
#[cfg(test)]
mod integration_tests;
mod model;
mod providers;
mod scheduler;

use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    Manager,
};

pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--run-job") {
        let code = match (args.get(2), engine::StateData::open()) {
            (Some(id), Ok(state)) => {
                let rt = tokio::runtime::Runtime::new().expect("Could not start worker");
                match rt.block_on(engine::backup(&state, id, |_| {})) {
                    Ok(_) => 0,
                    Err(_) => 1,
                }
            }
            _ => 2,
        };
        std::process::exit(code);
    }
    let state = engine::StateData::open().expect("Could not open CloudVault storage");
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .setup(|app| {
            let open = MenuItem::with_id(app, "open", "Open CloudVault", true, None::<&str>)?;
            let start = MenuItem::with_id(app, "start", "Start latest backup", true, None::<&str>)?;
            let pause = MenuItem::with_id(app, "pause", "Pause transfers", true, None::<&str>)?;
            let resume = MenuItem::with_id(app, "resume", "Resume transfers", true, None::<&str>)?;
            let exit = MenuItem::with_id(app, "exit", "Exit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &start, &pause, &resume, &exit])?;
            TrayIconBuilder::with_id("main")
                .tooltip("CloudVault • Ready")
                .menu(&menu)
                .on_menu_event(|app, event| {
                    let state = app.state::<engine::StateData>();
                    match event.id.as_ref() {
                        "open" => {
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.show();
                                let _ = w.set_focus();
                            }
                        }
                        "start" => {
                            if let Ok(jobs) = state.db.list::<model::Job>("job") {
                                if let Some(job) = jobs.first() {
                                    let mut controls = state.controls.lock().unwrap();
                                    if !controls.contains_key(&job.id) {
                                        controls.insert(
                                            job.id.clone(),
                                            std::sync::Arc::new(std::sync::atomic::AtomicU8::new(
                                                0,
                                            )),
                                        );
                                        drop(controls);
                                        api::launch(
                                            app.clone(),
                                            (*state).clone(),
                                            job.id.clone(),
                                            false,
                                        );
                                    }
                                }
                            }
                        }
                        "pause" | "resume" => {
                            let value = if event.id.as_ref() == "pause" { 1 } else { 0 };
                            for c in state.controls.lock().unwrap().values() {
                                c.store(value, std::sync::atomic::Ordering::Release);
                            }
                        }
                        "exit" => app.exit(0),
                        _ => {}
                    }
                })
                .build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            api::bootstrap,
            api::connect_account,
            api::refresh_account,
            api::disconnect_account,
            api::save_job,
            api::delete_job,
            api::start_backup,
            api::control_backup,
            api::manifest,
            api::discover_backups,
            api::restore_backup,
            api::cleanup_candidates,
            api::recycle_files,
            api::export_recovery,
            api::import_recovery,
            api::remote_list,
            api::download_remote,
            api::analyze_storage,
            api::export_report,
            api::export_config
        ])
        .run(tauri::generate_context!())
        .expect("CloudVault could not start");
}
