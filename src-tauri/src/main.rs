//! Troko Desk — punto de entrada de la aplicación de escritorio (Tauri v2 + Rust).
//!
//! La ventana principal y la isla dinámica (ventana nativa) viven en `island`.
//! El núcleo de datos está en `db` y `store` (SQLite); el motor de IA local
//! está en `ai`; los comandos IPC que usa el frontend están en `commands`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod chat;
mod commands;
mod db;
mod island;
mod license;
mod mail;
mod mailnet;
mod pc;
mod scheduler;
mod secrets;
mod settings;
mod store;
mod tasks;
mod voice;

use std::sync::{Arc, Mutex};

use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            use tauri::Manager;
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
            if let Some(island) = app.get_webview_window("island") {
                let _ = island.hide();
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
            let _ = rayon::ThreadPoolBuilder::new()
                .num_threads(cores.saturating_sub(1).max(1))
                .build_global();
            let handle = app.handle().clone();
            let (pool, models_dir) = tauri::async_runtime::block_on(db::init(&handle))
                .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            let sched = Arc::new(scheduler::Scheduler::default());
            app.manage(db::AppState {
                pool,
                models_dir,
                ai: Arc::new(Mutex::new(ai::AiEngine::default())),
                sched: sched.clone(),
                pc: pc::PcState::default(),
                voice: voice::VoiceState::default(),
                dock: Mutex::new(island::DockState::default()),
            });
            scheduler::start(handle.clone(), sched);
            island::start_dock_watch(handle);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            island::show_island,
            island::show_main,
            island::quit_app,
            island::dock_apply,
            commands::state_load,
            commands::state_seed,
            commands::ui_state_save,
            commands::app_shutdown,
            ai::ai_status,
            ai::ai_list_models,
            ai::ai_load_model,
            ai::ai_check_integrity,
            ai::ai_check_updates,
            ai::ai_autoload,
            ai::ai_download_model,
            ai::ai_chat,
            ai::ai_chat_stream,
            tasks::task_list,
            tasks::task_create,
            tasks::task_set_state,
            tasks::task_delete,
            tasks::task_clear_completed,
            scheduler::habits_list,
            scheduler::habit_create,
            scheduler::habit_log,
            scheduler::habit_delete,
            scheduler::habit_snooze,
            scheduler::focus_status,
            scheduler::focus_start,
            scheduler::focus_pause,
            scheduler::focus_resume,
            scheduler::focus_reset,
            pc::pc_metrics,
            secrets::secret_set,
            secrets::secret_get,
            secrets::secret_delete,
            secrets::config_secret_set,
            secrets::config_secret_get,
            chat::chat_list,
            chat::chat_append,
            chat::chat_clear,
            chat::conversations_state,
            chat::conversation_create,
            chat::conversation_select,
            chat::conversation_archive,
            mail::mail_state,
            mail::mail_update,
            mail::mail_delete,
            mail::mail_mark_all_read,
            mail::mail_save,
            mail::account_save,
            settings::config_get,
            settings::config_set,
            settings::autostart_get,
            settings::autostart_set,
            settings::open_path,
            settings::open_task_manager,
            settings::pin_set,
            settings::pin_status,
            settings::pin_check,
            mailnet::mail_account_save,
            mailnet::mail_account_test,
            mailnet::mail_sync,
            mailnet::mail_send,
            mailnet::mail_summarize,
            license::gate_status,
            license::license_activate,
            license::eula_accept,
            voice::voice_status,
            voice::voice_inputs,
            voice::voice_record_start,
            voice::voice_record_stop,
            voice::voice_speak,
        ])
        .on_window_event(island::handle_window_event)
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
