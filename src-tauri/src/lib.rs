// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
use tauri::Manager;
use tauri_plugin_global_shortcut::GlobalShortcutExt;
mod asr;
mod audio_import;
mod batch;
mod ctc;
mod dataset;
mod fsops;
mod history;
mod local;
mod options;
mod paths;
mod secrets;
mod server;

/// Raccourci global par défaut : Ctrl+Maj+Espace = démarrer/arrêter la
/// transcription. Affiché dans l'interface (page Paramètres) ; presse-papiers
/// pour coller ensuite. Défini dans `options` pour rester aligné sur le défaut
/// des réglages de l'interface.
use options::DEFAULT_HOTKEY as TOGGLE_SHORTCUT;

/// Windows : précharge la `DirectML.dll` embarquée (1.15.4).
///
/// `onnxruntime.dll` (EP DirectML) *delay-importe* `DirectML.dll` : sans
/// préchargement, Windows résout la DLL système. Or ORT 1.22 exige
/// `DML_FEATURE_LEVEL_5_0` (DirectML ≥ 1.8) alors que Windows 10 fournit une
/// DLL bien plus ancienne → l'EP DirectML échoue au chargement du modèle.
///
/// Charger notre DLL par chemin absolu l'inscrit dans la liste des modules du
/// processus ; le delay-load réutilise ensuite ce module au lieu de chercher
/// `DirectML.dll` dans le système (mécanisme documenté par
/// `ort::util::preload_dylib`). Doit tourner avant tout appel à ort.
#[cfg(target_os = "windows")]
fn preload_directml(app: &tauri::AppHandle) {
    use std::path::PathBuf;

    let mut candidates: Vec<PathBuf> = Vec::new();
    // 1. À côté de la lib ORT effectivement chargée (paquet ou dev).
    if let Ok(ort_path) = std::env::var("ORT_DYLIB_PATH")
        && let Some(dir) = std::path::Path::new(&ort_path).parent()
    {
        candidates.push(dir.join("DirectML.dll"));
    }
    // 2. À côté de l'exécutable (dev / binaire direct, stagé par build.rs).
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("DirectML.dll"));
    }
    // 3. Ressource embarquée (paquet Tauri).
    if let Ok(res_dir) = app.path().resource_dir() {
        candidates.push(res_dir.join("ort-dylibs").join("DirectML.dll"));
    }

    let Some(path) = candidates.into_iter().find(|p| p.is_file()) else {
        eprintln!(
            "DirectML.dll embarquée introuvable : repli sur la DLL système (GPU DirectML probablement indisponible)"
        );
        return;
    };
    match ort::util::preload_dylib(&path) {
        Ok(()) => eprintln!("DirectML préchargée : {}", paths::display(&path)),
        Err(e) => eprintln!(
            "DirectML.dll non préchargée ({}) : {e} — repli sur la DLL système",
            paths::display(&path)
        ),
    }
}

/// Windows (release) : désactive les raccourcis du navigateur intégré
/// (Ctrl+R, F5, Ctrl+F, F12…) pour empêcher un rechargement accidentel de la
/// WebView. Ctrl+C/V/X/A/Z et la saisie ne sont pas concernés.
///
/// Wry active ces raccourcis par défaut et Tauri 2 ne les expose pas dans sa
/// configuration : on passe directement par l'API WebView2.
#[cfg(all(target_os = "windows", not(debug_assertions)))]
fn disable_browser_accelerator_keys(app: &tauri::AppHandle) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3;
    use windows_core::Interface;

    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let _ = window.with_webview(|webview| unsafe {
        let Ok(core) = webview.controller().CoreWebView2() else {
            return;
        };
        let Ok(settings) = core.Settings() else {
            return;
        };
        let Ok(settings3) = settings.cast::<ICoreWebView2Settings3>() else {
            return;
        };
        if let Err(e) = settings3.SetAreBrowserAcceleratorKeysEnabled(false) {
            eprintln!("Désactivation des raccourcis navigateur impossible : {e}");
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        // Instance unique : un 2e lancement réveille la fenêtre existante
        // (même cachée en tray) au lieu d'un 2e process.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .manage(options::AppOptions::default())
        .manage(local::LocalState::default())
        .setup(|app| {
            #[cfg(target_os = "linux")]
            {
                use webkit2gtk::{PermissionRequestExt, SettingsExt, WebViewExt};

                let window = app.get_webview_window("main").unwrap();
                window.with_webview(|webview| {
                    let wv = webview.inner();
                    if let Some(settings) = WebViewExt::settings(&wv) {
                        settings.set_enable_media_stream(true);
                    }
                    wv.connect_permission_request(|_, request| {
                        request.allow();
                        true
                    });
                })?;
            }
            // Production : bloque les raccourcis de rechargement du navigateur
            // intégré (F5, Ctrl+R, F12...). En debug, on les garde pour le dev.
            #[cfg(all(target_os = "windows", not(debug_assertions)))]
            disable_browser_accelerator_keys(app.handle());

            // Initialise l'historique
            let history_state = history::init_history(app.handle())?;
            app.manage(history_state);

            // Mode Labo : base SQLite dédiée, ouverte paresseusement au premier
            // appel `batch_*` (aucun coût au démarrage en mode normal).
            let batch_state = batch::BatchState::new(app.handle())?;
            app.manage(std::sync::Arc::new(batch_state));

            // Pointe ONNX Runtime vers la lib embarquée dans les paquets
            // (AppImage/deb/dmg/msi via bundle.resources). En dev, la lib est
            // à côté de l'exécutable (voir build.rs) et ort la trouve seul :
            // on ne touche à rien sauf si la ressource existe vraiment.
            // Doit arriver AVANT tout usage d'ort (chargement paresseux).
            if std::env::var("ORT_DYLIB_PATH")
                .unwrap_or_default()
                .is_empty()
                && let Ok(res_dir) = app.path().resource_dir()
            {
                let name = if cfg!(target_os = "windows") {
                    "onnxruntime.dll"
                } else if cfg!(target_os = "macos") {
                    "libonnxruntime.dylib"
                } else {
                    "libonnxruntime.so"
                };
                let candidate = res_dir.join("ort-dylibs").join(name);
                if candidate.exists() {
                    // Sûr ici : setup() tourne avant tout thread utilisant l'env.
                    unsafe { std::env::set_var("ORT_DYLIB_PATH", &candidate) };
                }
            }

            // Windows : la DLL DirectML de Windows 10 est trop ancienne pour
            // ORT 1.22 ; précharge celle qu'on embarque. Après ORT_DYLIB_PATH
            // pour chercher la DLL au même endroit que la lib ORT.
            #[cfg(target_os = "windows")]
            preload_directml(app.handle());

            // Raccourci global par défaut (l'interface applique ensuite les réglages
            // sauvegardés via `set_hotkey`). Échec non bloquant (Wayland, conflit...).
            if let Err(e) = app
                .global_shortcut()
                .on_shortcut(TOGGLE_SHORTCUT, |app, _shortcut, event| {
                    options::handle_toggle_shortcut(app, event.state)
                })
            {
                // L'état doit refléter la réalité : sinon `set_hotkey` croirait le
                // raccourci par défaut déjà actif et ne retenterait jamais.
                if let Ok(mut current) = app.state::<options::AppOptions>().hotkey.lock() {
                    *current = None;
                }
                eprintln!("Raccourci global '{TOGGLE_SHORTCUT}' non enregistré : {e}");
            }

            // Icône de notification : l'appli reste en fond, fermer = masquer.
            let icon_bytes = include_bytes!("../icons/32x32.png");
            let icon = tauri::image::Image::from_bytes(icon_bytes)?;
            let show = tauri::menu::MenuItem::with_id(app, "show", "Afficher", true, None::<&str>)?;
            let quit = tauri::menu::MenuItem::with_id(app, "quit", "Quitter", true, None::<&str>)?;
            let menu = tauri::menu::Menu::with_items(app, &[&show, &quit])?;
            tauri::tray::TrayIconBuilder::new()
                .icon(icon)
                .tooltip("Njū' — transcription")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let tauri::tray::TrayIconEvent::Click {
                        button: tauri::tray::MouseButton::Left,
                        button_state: tauri::tray::MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                })
                .build(app)?;

            // Fermer la fenêtre = la masquer si « rester en fond » est actif
            // (l'appli continue via le tray), sinon quitter. Réglable dans Paramètres.
            if let Some(window) = app.get_webview_window("main") {
                let w = window.clone();
                let app_handle = app.handle().clone();
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        let background = app_handle
                            .state::<options::AppOptions>()
                            .run_in_background
                            .lock()
                            .map(|v| *v)
                            .unwrap_or(true);
                        if background {
                            api.prevent_close();
                            let _ = w.hide();
                        } else {
                            app_handle.exit(0);
                        }
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            server::test_server,
            server::transcribe_server,
            local::models_dir,
            local::list_local_models,
            local::load_local_model,
            local::transcribe_local,
            local::import_local_model,
            local::remove_local_model,
            local::unload_local_model,
            local::set_local_device,
            local::set_cpu_threads,
            local::set_local_lm_params,
            local::cancel_transcription,
            history::save_transcription,
            history::list_history,
            history::get_transcription,
            history::update_transcription,
            history::delete_transcription,
            history::export_dataset_tsv,
            history::read_audio_file,
            batch::batch_list_jobs,
            batch::batch_create_job,
            batch::batch_rescan_job,
            batch::batch_get_job,
            batch::batch_list_items,
            batch::batch_next_pending,
            batch::batch_release_claims,
            batch::batch_set_result,
            batch::batch_set_correction,
            batch::batch_bulk_update,
            batch::batch_bulk_delete,
            batch::batch_clear_results,
            batch::batch_delete_job,
            batch::batch_delete_all,
            batch::batch_read_item_audio,
            batch::batch_read_item_wav16k,
            batch::batch_transcribe_local,
            batch::batch_export,
            options::set_hotkey,
            options::set_run_in_background,
            options::get_capabilities,
            secrets::load_api_keys,
            secrets::save_api_key,
            secrets::delete_api_key,
            paths::save_storage_snapshot
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
