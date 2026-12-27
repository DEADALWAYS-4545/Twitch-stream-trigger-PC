mod models;
mod state;
mod store;
mod twitch;
mod updater;

use models::{next_id, AppSettings, AppSnapshot, QueueEntry, StreamKind};
use state::{AppManager, MAIN_WINDOW_LABEL};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, State, WindowEvent};

#[tauri::command]
async fn get_snapshot(app: AppHandle, mgr: State<'_, AppManager>) -> Result<AppSnapshot, String> {
    Ok(mgr.snapshot(&app).await)
}

#[tauri::command]
async fn update_settings(
    app: AppHandle,
    mgr: State<'_, AppManager>,
    settings: AppSettings,
) -> Result<(), String> {
    {
        let mut st = mgr.inner.lock().await;
        st.settings = AppSettings {
            default_duration_minutes: settings.default_duration_minutes.clamp(1, 240),
            polling_interval_seconds: settings.polling_interval_seconds.clamp(30, 300),
            ..settings
        };
    }
    mgr.persist().await;
    mgr.emit_state(&app).await;
    Ok(())
}

#[tauri::command]
async fn set_monitoring(
    app: AppHandle,
    mgr: State<'_, AppManager>,
    enabled: bool,
) -> Result<(), String> {
    {
        let mut st = mgr.inner.lock().await;
        st.monitoring = enabled;
        if enabled {
            st.last_poll_epoch_secs = 0; // trigger immediate poll
        }
    }
    mgr.persist().await;
    if enabled {
        mgr.refresh_live_statuses(&app).await;
    } else {
        mgr.emit_state(&app).await;
    }
    Ok(())
}

#[tauri::command]
async fn start_redirect_login(app: AppHandle, mgr: State<'_, AppManager>) -> Result<(), String> {
    mgr.start_redirect_login(&app).await;
    Ok(())
}

#[tauri::command]
async fn start_device_login(app: AppHandle, mgr: State<'_, AppManager>) -> Result<(), String> {
    mgr.start_device_login(&app).await;
    Ok(())
}

#[tauri::command]
async fn cancel_device_login(app: AppHandle, mgr: State<'_, AppManager>) -> Result<(), String> {
    mgr.cancel_login(&app).await;
    Ok(())
}

#[tauri::command]
async fn open_external_url(url: String) -> Result<(), String> {
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
async fn close_twitch_viewer(app: AppHandle, mgr: State<'_, AppManager>) -> Result<(), String> {
    mgr.shut_down_viewer(&app).await;
    Ok(())
}

#[tauri::command]
async fn set_webview_bounds(
    app: AppHandle,
    label: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    visible: bool,
) -> Result<(), String> {
    AppManager::set_embedded_bounds(&app, &label, x, y, width, height, visible);
    Ok(())
}

#[tauri::command]
async fn toggle_timer(app: AppHandle, mgr: State<'_, AppManager>) -> Result<(), String> {
    {
        let mut st = mgr.inner.lock().await;
        if st.active.is_some() {
            st.timer_running = !st.timer_running;
        }
    }
    mgr.emit_state(&app).await;
    Ok(())
}

#[tauri::command]
async fn skip_session(app: AppHandle, mgr: State<'_, AppManager>) -> Result<(), String> {
    mgr.complete_session(&app, "USER_SKIPPED").await;
    Ok(())
}

#[tauri::command]
async fn stop_session(app: AppHandle, mgr: State<'_, AppManager>) -> Result<(), String> {
    mgr.complete_session(&app, "USER_STOPPED").await;
    Ok(())
}

#[tauri::command]
async fn minimize_to_background(app: AppHandle) -> Result<(), String> {
    AppManager::minimize_main_window(&app);
    Ok(())
}

#[tauri::command]
async fn skip_vod_item(
    app: AppHandle,
    mgr: State<'_, AppManager>,
    id: String,
) -> Result<(), String> {
    {
        let mut st = mgr.inner.lock().await;
        if let Some(pos) = st.vod_queue.iter().position(|x| x.id == id) {
            let removed = st.vod_queue.remove(pos);
            st.dismiss_source(&removed.source_id);
            st.push_history(&removed, "USER_SKIPPED");
            st.status_msg = format!("Skipped VOD '{}'.", removed.title);
        }
    }
    mgr.persist().await;
    mgr.emit_state(&app).await;
    Ok(())
}

#[tauri::command]
async fn clear_dismissed(app: AppHandle, mgr: State<'_, AppManager>) -> Result<(), String> {
    {
        let mut st = mgr.inner.lock().await;
        st.dismissed_source_ids.clear();
        st.seen_broadcast_ids.clear();
        st.status_msg = "Cleared skipped/stopped stream list.".into();
    }
    mgr.persist().await;
    mgr.emit_state(&app).await;
    Ok(())
}

#[tauri::command]
async fn start_queue(app: AppHandle, mgr: State<'_, AppManager>) -> Result<(), String> {
    let next = {
        let mut st = mgr.inner.lock().await;
        if !st.live_queue.is_empty() {
            Some(st.live_queue.remove(0))
        } else if !st.vod_queue.is_empty() {
            Some(st.vod_queue.remove(0))
        } else {
            None
        }
    };
    if let Some(entry) = next {
        mgr.launch_entry(&app, entry, true).await;
    }
    Ok(())
}

#[tauri::command]
async fn launch_queue_item(
    app: AppHandle,
    mgr: State<'_, AppManager>,
    id: String,
    source: String,
) -> Result<(), String> {
    let entry = {
        let mut st = mgr.inner.lock().await;
        if source == "live" {
            st.live_queue
                .iter()
                .position(|x| x.id == id)
                .map(|idx| st.live_queue.remove(idx))
        } else {
            st.vod_queue
                .iter()
                .position(|x| x.id == id)
                .map(|idx| st.vod_queue.remove(idx))
        }
    };
    if let Some(e) = entry {
        mgr.launch_entry(&app, e, true).await;
    }
    Ok(())
}

#[tauri::command]
async fn remove_queue_item(
    app: AppHandle,
    mgr: State<'_, AppManager>,
    id: String,
    source: String,
) -> Result<(), String> {
    {
        let mut st = mgr.inner.lock().await;
        if source == "live" {
            st.live_queue.retain(|x| x.id != id);
        } else {
            st.vod_queue.retain(|x| x.id != id);
        }
    }
    mgr.emit_state(&app).await;
    Ok(())
}

#[tauri::command]
async fn add_channel(
    app: AppHandle,
    mgr: State<'_, AppManager>,
    input: String,
) -> Result<(), String> {
    mgr.add_channel(&app, input).await;
    Ok(())
}

#[tauri::command]
async fn watch_channel(
    app: AppHandle,
    mgr: State<'_, AppManager>,
    id: String,
) -> Result<(), String> {
    let entry = {
        let st = mgr.inner.lock().await;
        st.channels.iter().find(|c| c.id == id).map(|c| QueueEntry {
            id: next_id("mc"),
            kind: StreamKind::Live,
            broadcaster_id: c.broadcaster_id.clone(),
            broadcaster_name: c.display_name.clone(),
            broadcaster_login: c.login_name.clone(),
            title: c.stream_title.clone().unwrap_or_else(|| "Live Stream".into()),
            url: format!("https://www.twitch.tv/{}", c.login_name),
            duration_minutes: c
                .duration_override_minutes
                .unwrap_or(st.settings.default_duration_minutes),
            source_id: c.stream_id.clone().unwrap_or_else(|| c.broadcaster_id.clone()),
        })
    };
    if let Some(e) = entry {
        mgr.launch_entry(&app, e, true).await;
    }
    Ok(())
}

#[tauri::command]
async fn watch_vod(
    app: AppHandle,
    mgr: State<'_, AppManager>,
    vod_id: String,
) -> Result<(), String> {
    let entry = {
        let st = mgr.inner.lock().await;
        st.vods.iter().find(|v| v.id == vod_id).map(|v| QueueEntry {
            id: next_id("mv"),
            kind: StreamKind::Vod,
            broadcaster_id: v.broadcaster_id.clone(),
            broadcaster_name: v.broadcaster_name.clone(),
            broadcaster_login: v.broadcaster_login.clone(),
            title: v.title.clone(),
            url: v.url.clone(),
            duration_minutes: st.settings.default_duration_minutes,
            source_id: v.id.clone(),
        })
    };
    if let Some(e) = entry {
        mgr.launch_entry(&app, e, true).await;
    }
    Ok(())
}

#[tauri::command]
async fn remove_channel(
    app: AppHandle,
    mgr: State<'_, AppManager>,
    id: String,
) -> Result<(), String> {
    {
        let mut st = mgr.inner.lock().await;
        st.channels.retain(|c| c.id != id);
    }
    mgr.persist().await;
    mgr.emit_state(&app).await;
    Ok(())
}

#[tauri::command]
async fn import_followed(app: AppHandle, mgr: State<'_, AppManager>) -> Result<(), String> {
    mgr.import_followed(&app).await;
    Ok(())
}

#[tauri::command]
async fn refresh_live_statuses(app: AppHandle, mgr: State<'_, AppManager>) -> Result<(), String> {
    mgr.refresh_live_statuses(&app).await;
    Ok(())
}

#[tauri::command]
async fn load_channel_vods(
    app: AppHandle,
    mgr: State<'_, AppManager>,
    channel_id: String,
) -> Result<bool, String> {
    Ok(mgr.load_channel_vods(&app, channel_id).await)
}

#[tauri::command]
async fn queue_vod(
    app: AppHandle,
    mgr: State<'_, AppManager>,
    vod_id: String,
) -> Result<(), String> {
    {
        let mut st = mgr.inner.lock().await;
        let Some(v) = st.vods.iter().find(|x| x.id == vod_id).cloned() else {
            return Ok(());
        };
        let duration = st.settings.default_duration_minutes;
        st.vod_queue.push(QueueEntry {
            id: next_id("vq"),
            kind: StreamKind::Vod,
            broadcaster_id: v.broadcaster_id,
            broadcaster_name: v.broadcaster_name,
            broadcaster_login: v.broadcaster_login,
            title: v.title,
            url: v.url,
            duration_minutes: duration,
            source_id: v.id,
        });
        st.status_msg = "Added VOD to watch list.".into();
    }
    mgr.persist().await;
    mgr.emit_state(&app).await;
    Ok(())
}

#[tauri::command]
async fn save_bookmark(
    app: AppHandle,
    mgr: State<'_, AppManager>,
    kind: StreamKind,
    broadcaster_id: String,
    broadcaster_name: String,
    broadcaster_login: String,
    title: String,
    url: String,
) -> Result<(), String> {
    mgr.save_bookmark(
        &app,
        kind,
        broadcaster_id,
        broadcaster_name,
        broadcaster_login,
        title,
        url,
    )
    .await;
    Ok(())
}

#[tauri::command]
async fn remove_saved_stream(
    app: AppHandle,
    mgr: State<'_, AppManager>,
    id: String,
) -> Result<(), String> {
    {
        let mut st = mgr.inner.lock().await;
        st.saved_streams.retain(|s| s.id != id);
    }
    mgr.persist().await;
    mgr.emit_state(&app).await;
    Ok(())
}

#[tauri::command]
async fn open_saved_stream(
    app: AppHandle,
    mgr: State<'_, AppManager>,
    id: String,
) -> Result<(), String> {
    let entry = {
        let st = mgr.inner.lock().await;
        st.saved_streams.iter().find(|s| s.id == id).map(|s| QueueEntry {
            id: next_id("sq"),
            kind: s.kind,
            broadcaster_id: s.broadcaster_id.clone(),
            broadcaster_name: s.broadcaster_name.clone(),
            broadcaster_login: s.broadcaster_login.clone(),
            title: s.title.clone(),
            url: s.url.clone(),
            duration_minutes: st.settings.default_duration_minutes,
            source_id: s.id.clone(),
        })
    };
    if let Some(e) = entry {
        mgr.launch_entry(&app, e, true).await;
    }
    Ok(())
}

#[tauri::command]
async fn check_for_updates(app: AppHandle, mgr: State<'_, AppManager>) -> Result<(), String> {
    mgr.check_updates(&app).await;
    Ok(())
}

#[tauri::command]
async fn apply_update(app: AppHandle, mgr: State<'_, AppManager>) -> Result<(), String> {
    mgr.apply_update(&app).await;
    Ok(())
}

#[tauri::command]
async fn disconnect_twitch(app: AppHandle, mgr: State<'_, AppManager>) -> Result<(), String> {
    mgr.disconnect_twitch(&app).await;
    Ok(())
}

#[tauri::command]
async fn clear_all_data(app: AppHandle, mgr: State<'_, AppManager>) -> Result<(), String> {
    mgr.clear_all_data(&app).await;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let manager = AppManager::new();
    let close_flag_mgr = manager.clone();
    let bg_manager = manager.clone();
    let tray_manager = manager.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(manager)
        .on_window_event(move |window, event| {
            if window.label() == MAIN_WINDOW_LABEL {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let should_hide = close_flag_mgr
                        .inner
                        .try_lock()
                        .map(|st| st.settings.close_to_tray)
                        .unwrap_or(true);
                    if should_hide {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .setup(move |app| {
            let handle = app.handle().clone();

            let open_item = MenuItem::with_id(app, "open", "Open", true, None::<&str>)?;
            let check_item = MenuItem::with_id(app, "check_live", "Check Live Now", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open_item, &check_item, &quit_item])?;

            let mut tray = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("Twitch Stream Queue PC")
                .show_menu_on_left_click(false)
                .on_menu_event({
                    let mgr = tray_manager.clone();
                    move |app, ev| match ev.id().as_ref() {
                        "open" => AppManager::bring_main_window_to_front(app),
                        "check_live" => {
                            let mgr_c = mgr.clone();
                            let app_c = app.clone();
                            tauri::async_runtime::spawn(async move {
                                mgr_c.refresh_live_statuses(&app_c).await;
                            });
                        }
                        "quit" => {
                            AppManager::destroy_login_window(app);
                            AppManager::destroy_viewer_window(app);
                            app.exit(0);
                        }
                        _ => {}
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        AppManager::bring_main_window_to_front(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            let _ = tray.build(app)?;

            bg_manager.spawn_background_loop(handle);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            update_settings,
            set_monitoring,
            start_redirect_login,
            start_device_login,
            cancel_device_login,
            open_external_url,
            close_twitch_viewer,
            set_webview_bounds,
            toggle_timer,
            skip_session,
            stop_session,
            minimize_to_background,
            skip_vod_item,
            clear_dismissed,
            start_queue,
            launch_queue_item,
            remove_queue_item,
            add_channel,
            watch_channel,
            watch_vod,
            remove_channel,
            import_followed,
            refresh_live_statuses,
            load_channel_vods,
            queue_vod,
            save_bookmark,
            remove_saved_stream,
            open_saved_stream,
            check_for_updates,
            apply_update,
            disconnect_twitch,
            clear_all_data
        ])
        .run(tauri::generate_context!())
        .expect("error while running Twitch Stream Queue PC");
}
