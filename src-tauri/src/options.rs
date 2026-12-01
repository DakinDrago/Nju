//! Options applicatives modifiables depuis les Paramètres :
//! raccourci global (hotkey) et comportement à la fermeture (rester en fond ou quitter).

use std::sync::Mutex;
#[cfg(target_os = "windows")]
use std::sync::OnceLock;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

#[cfg(any(target_os = "linux", target_os = "macos"))]
use ort::ep::ExecutionProvider;

/// Raccourci global par défaut, aussi utilisé par `lib.rs` au démarrage.
pub const DEFAULT_HOTKEY: &str = "Ctrl+Shift+Space";

pub struct AppOptions {
    pub run_in_background: Mutex<bool>,
    /// Raccourci actuellement enregistré (None = aucun).
    pub hotkey: Mutex<Option<String>>,
}

impl Default for AppOptions {
    fn default() -> Self {
        Self {
            run_in_background: Mutex::new(true),
            hotkey: Mutex::new(Some(DEFAULT_HOTKEY.to_string())),
        }
    }
}

/// Comportement commun des raccourcis : ramène la fenêtre au premier plan puis
/// bascule l'enregistrement. L'écoute réelle de `toggle-recording` vit dans le
/// layout de l'interface (pour fonctionner depuis n'importe quelle page).
pub fn handle_toggle_shortcut(app: &AppHandle, state: ShortcutState) {
    if state != ShortcutState::Pressed {
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
    let _ = app.emit("toggle-recording", ());
}

/// (Ré)enregistre le raccourci global. `enabled = false` = aucun raccourci actif.
/// Le format attendu est celui de global-shortcut, ex. "Ctrl+Shift+Space".
///
/// Le nouveau raccourci est enregistré AVANT de libérer l'ancien : si le
/// système le refuse (conflit, format invalide), l'ancien reste actif.
#[tauri::command]
pub async fn set_hotkey(
    app: AppHandle,
    state: State<'_, AppOptions>,
    enabled: bool,
    shortcut: String,
) -> Result<(), String> {
    let desired = if enabled {
        let trimmed = shortcut.trim().to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    } else {
        None
    };

    let current = state
        .hotkey
        .lock()
        .map_err(|_| "Verrou des options indisponible".to_string())?
        .clone();
    // Idempotent : l'interface réapplique les mêmes réglages à chaque démarrage.
    if current == desired {
        return Ok(());
    }

    let global = app.global_shortcut();
    if let Some(new_shortcut) = &desired {
        global
            .on_shortcut(new_shortcut.as_str(), |app, _shortcut, event| {
                handle_toggle_shortcut(app, event.state);
            })
            .map_err(|e| format!("Raccourci « {new_shortcut} » refusé : {e}"))?;
    }
    if let Some(old_shortcut) = &current {
        // Échec non bloquant : le nouveau raccourci est déjà actif.
        let _ = global.unregister(old_shortcut.as_str());
    }
    *state
        .hotkey
        .lock()
        .map_err(|_| "Verrou des options indisponible".to_string())? = desired;
    Ok(())
}

/// Choisit le comportement à la fermeture de la fenêtre :
/// `true` = masquer en fond (tray), `false` = quitter l'application.
#[tauri::command]
pub async fn set_run_in_background(
    state: State<'_, AppOptions>,
    enabled: bool,
) -> Result<(), String> {
    *state
        .run_in_background
        .lock()
        .map_err(|_| "Verrou des options indisponible".to_string())? = enabled;
    Ok(())
}

/// Ce que ce binaire peut réellement utiliser : l'interface propose
/// GPU quand l'accélération native de l'OS est disponible, sinon CPU.
/// Chaque OS embarque son EP natif.
///
/// Le flag est une SONDE RUNTIME (et non un `cfg!` de compilation) :
/// le feature Cargo seul ne suffit pas, car la lib ONNX Runtime chargée
/// dynamiquement peut ne pas contenir l'EP — ex. lib officielle Microsoft
/// sans EP natif (erreur « not supported in this build ») alors que le
/// code Rust est compilé avec le feature. Sans lib ORT trouvable,
/// tout est à `false` (le moteur local est de toute façon indisponible).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    pub gpu: bool,
    /// Raison lisible quand `gpu == false` (affichée par l'interface).
    pub gpu_reason: Option<String>,
    /// Windows : index de l'adaptateur DirectML retenu par la sonde.
    pub gpu_adapter: Option<i32>,
    pub platform: String,
}

/// Nombre d'adaptateurs DirectX essayés par la sonde. Un portable hybride
/// en expose deux (iGPU + dGPU) ; on garde de la marge.
#[cfg(target_os = "windows")]
const DML_ADAPTERS: i32 = 4;

/// Windows : enregistrer l'EP DirectML est une sonde complète.
///
/// `is_available()` ne vérifie que la présence de l'API DML dans la lib ORT
/// chargée : il renvoie `true` même si `DirectML.dll` est absente/trop
/// ancienne ou si aucun GPU DirectX 12 n'est utilisable. L'enregistrement,
/// lui, force ORT à créer l'adaptateur DXCore, le device D3D12 puis le
/// device DirectML (`DMLCreateDevice1`, feature level 5.0).
///
/// Les adaptateurs sont essayés un par un : sur un portable hybride, celui
/// choisi par défaut peut être une carte sans Shader Model 6.0 (DirectML
/// refuse alors avec `DXGI_ERROR_UNSUPPORTED`) alors que l'autre carte
/// fonctionne. Le premier qui démarre servira aussi aux sessions
/// d'inférence (`local::make_session`), pour ne pas retomber sur CPU.
#[cfg(target_os = "windows")]
fn probe_directml() -> Result<i32, String> {
    let mut first_err: Option<String> = None;
    for device_id in 0..DML_ADAPTERS {
        let builder = ort::session::Session::builder()
            .map_err(|e| format!("ONNX Runtime indisponible : {e}"))?;
        let attempt = builder.with_execution_providers([ort::ep::DirectML::default()
            .with_device_id(device_id)
            .build()
            .error_on_failure()]);
        match attempt {
            Ok(_) => return Ok(device_id),
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(e.to_string());
                }
            }
        }
    }
    Err(first_err.unwrap_or_else(|| "Aucun adaptateur DirectML n'a démarré.".to_string()))
}

/// Sonde exécutée une seule fois par lancement : les créations de device
/// DirectML sont coûteuses et échouent bruyamment sur les cartes refusées.
#[cfg(target_os = "windows")]
fn directml_probe() -> &'static Result<i32, String> {
    static PROBE: OnceLock<Result<i32, String>> = OnceLock::new();
    PROBE.get_or_init(probe_directml)
}

/// Index de l'adaptateur DirectML retenu, utilisé par `local::make_session`.
#[cfg(target_os = "windows")]
pub fn directml_device_id() -> Option<i32> {
    directml_probe().as_ref().ok().copied()
}

#[cfg(target_os = "windows")]
fn directml_reason(detail: &str) -> String {
    let m = detail.to_lowercase();
    let hint = if m.contains("specified module")
        || m.contains("specified procedure")
        || m.contains("0x8007007e")
        || m.contains("0x8007007f")
    {
        "DirectML.dll est introuvable ou incompatible : réinstalle l'application."
    } else if m.contains("no gpu")
        || m.contains("no devices detected")
        || m.contains("dxcore")
        || m.contains("887a0004")
    {
        "Aucun GPU compatible DirectX 12 utilisable n'a été détecté."
    } else if m.contains("feature") || m.contains("e_nointerface") || m.contains("0x80004002") {
        "Le pilote graphique ne prend pas en charge DirectML 5.0 (DirectX 12)."
    } else {
        "DirectML n'a pas pu démarrer sur cet ordinateur."
    };
    let why: String = detail.chars().take(420).collect();
    format!("{hint} Détail : {why}")
}

#[tauri::command]
pub async fn get_capabilities() -> Result<Capabilities, String> {
    let mut caps = Capabilities {
        gpu: false,
        gpu_reason: None,
        gpu_adapter: None,
        platform: std::env::consts::OS.to_string(),
    };

    // Garde-fou : sans lib ORT, toute sonde ferait paniquer l'init d'ort.
    if let Err(e) = crate::local::ort_library_path() {
        caps.gpu_reason = Some(e);
        return Ok(caps);
    }

    // EP natif par OS : le `cfg` garde la compilation par target, la sonde
    // vérifie la lib réellement chargée (et, pour DirectML, le GPU).
    #[cfg(target_os = "windows")]
    match directml_probe() {
        Ok(device_id) => {
            caps.gpu = true;
            caps.gpu_adapter = Some(*device_id);
        }
        Err(reason) => caps.gpu_reason = Some(directml_reason(reason)),
    }
    #[cfg(target_os = "linux")]
    if ort::ep::WebGPU::default().is_available().unwrap_or(false) {
        caps.gpu = true;
    } else {
        caps.gpu_reason = Some(
            "WebGPU n'est pas disponible (build ONNX Runtime ou pilote Vulkan incompatible)."
                .to_string(),
        );
    }
    #[cfg(target_os = "macos")]
    if ort::ep::CoreML::default().is_available().unwrap_or(false) {
        caps.gpu = true;
    } else {
        caps.gpu_reason = Some("CoreML n'est pas disponible sur cet ordinateur.".to_string());
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        caps.gpu_reason = Some("Accélération GPU non prise en charge sur cet OS.".to_string());
    }

    Ok(caps)
}
