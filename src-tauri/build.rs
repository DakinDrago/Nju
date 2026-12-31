use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
};

fn main() {
    // D'abord la lib ORT (pour que `bundle.resources` la trouve), puis Tauri.
    if let Err(e) = ensure_ort_dylib() {
        // Ne jamais casser le build (ex. hors-ligne) : l'absence de la lib
        // donne une erreur propre côté Rust au chargement du modèle.
        println!("cargo:warning=ONNX Runtime dylib not staged: {e}");
    }
    println!("cargo:rerun-if-changed=build.rs");
    tauri_build::build()
}

/// (URL archive, sha256, format, filtre de sous-dossier) par target rustc.
/// Plusieurs archives possibles (ex. Linux : base CPU + overlay WebGPU).
/// - Windows : NuGet MS DirectML (EP natif inclus) + `DirectML.dll` 1.15.4
///   (la DLL système de Windows 10 est trop ancienne pour ORT 1.22) ;
/// - Linux : tgz MS officiel (base CPU, repli) + overlay pyke +webgpu : le .so
///   officiel MS ne contient PAS l'EP WebGPU, on relinke donc un .so partagé
///   depuis le `libonnxruntime.a` statique de l'overlay (EP compilé dedans) ;
/// - macOS : tgz MS officiel (EP natif déjà inclus, vérifié dans la dylib).
///
/// Windows : le `.nupkg` DirectML est servi par NuGet (flat container) ;
/// l'ancienne URL GitHub des releases répond 404, ce qui laissait le build
/// sans DLL et rendait le moteur local indisponible.
///
/// Chaque OS embarque son EP natif.
type OrtDist = (
    &'static str,         // URL de l'archive
    &'static str,         // sha256 attendu
    &'static str,         // format (nupkg, tgz…)
    Option<&'static str>, // sous-dossier à extraire
);

fn ort_dists() -> Option<Vec<OrtDist>> {
    let target = env::var("TARGET").unwrap_or_default();
    match target.as_str() {
        // Windows x64 : ONNX Runtime DirectML (EP natif + providers_shared) et
        // DirectML.dll 1.15.4, dépendance déclarée par ORT 1.22. Le paquet ORT
        // ne l'embarque pas et la DLL système de Windows 10 est trop ancienne
        // (ORT exige DML_FEATURE_LEVEL_5_0, apparu dans DirectML 1.8).
        "x86_64-pc-windows-msvc" => Some(vec![
            (
                "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime.directml/1.22.0/microsoft.ml.onnxruntime.directml.1.22.0.nupkg",
                "29f9872d786236b79aa83f94482f3a17c14297e4833768d6d0ed4883ee732e60",
                "zip",
                Some("runtimes/win-x64/"),
            ),
            (
                "https://api.nuget.org/v3-flatcontainer/microsoft.ai.directml/1.15.4/microsoft.ai.directml.1.15.4.nupkg",
                "4e7cb7ddce8cf837a7a75dc029209b520ca0101470fcdf275c1f49736a3615b9",
                "zip",
                Some("bin/x64-win/"),
            ),
        ]),
        "aarch64-pc-windows-msvc" => Some(vec![
            (
                "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime.directml/1.22.0/microsoft.ml.onnxruntime.directml.1.22.0.nupkg",
                "29f9872d786236b79aa83f94482f3a17c14297e4833768d6d0ed4883ee732e60",
                "zip",
                Some("runtimes/win-arm64/"),
            ),
            (
                "https://api.nuget.org/v3-flatcontainer/microsoft.ai.directml/1.15.4/microsoft.ai.directml.1.15.4.nupkg",
                "4e7cb7ddce8cf837a7a75dc029209b520ca0101470fcdf275c1f49736a3615b9",
                "zip",
                Some("bin/arm64-win/"),
            ),
        ]),
        // Linux x64 : base MS officielle (repli CPU) + overlay pyke +webgpu.
        // L'overlay contient `libwebgpu_dawn.so` ET `libonnxruntime.a` statique
        // (EP natif compilé dedans, vérifié : symboles onnxruntime::webgpu).
        // Le .so MS n'a pas l'EP : relink_webgpu_if_available() reconstruit un
        // `libonnxruntime.so` partagé depuis le .a (voir plus bas).
        "x86_64-unknown-linux-gnu" => Some(vec![
            (
                "https://github.com/microsoft/onnxruntime/releases/download/v1.22.0/onnxruntime-linux-x64-1.22.0.tgz",
                "8344d55f93d5bc5021ce342db50f62079daf39aaafb5d311a451846228be49b3",
                "tgz",
                None,
            ),
            (
                "https://cdn.pyke.io/0/pyke:ort-rs/ms@1.28.0/x86_64-unknown-linux-gnu+webgpu.tar.lzma2",
                "68406bc32de516ee8baeaa4c5f2de2bb0031269f19ce8b76d64988c0498b93be",
                "tar.lzma2",
                None,
            ),
        ]),
        // macOS ARM64 : tgz MS officiel (EP natif présent dans
        // la dylib, vérifié par inspection binaire).
        "aarch64-apple-darwin" => Some(vec![(
            "https://github.com/microsoft/onnxruntime/releases/download/v1.22.0/onnxruntime-osx-arm64-1.22.0.tgz",
            "cab6dcbd77e7ec775390e7b73a8939d45fec3379b017c7cb74f5b204c1a1cc07",
            "tgz",
            None,
        )]),
        // Intel Mac : même pattern (EP natif présent aussi dans la dylib x86_64).
        "x86_64-apple-darwin" => Some(vec![(
            "https://github.com/microsoft/onnxruntime/releases/download/v1.22.0/onnxruntime-osx-x86_64-1.22.0.tgz",
            "e4ec94a7696de74fb1b12846569aa94e499958af6ff7a186022cfde16c9d617f0",
            "tgz",
            None,
        )]),
        _ => None,
    }
}

/// Noms de libs attendus après staging, selon le TARGET (pas le HOST :
/// `cfg!` refléterait la machine qui compile, faux en cross-compilation).
/// Utilisé pour le court-circuit : si tout est déjà en place, on ne retélécharge rien.
fn ort_lib_names() -> Vec<&'static str> {
    let target = env::var("TARGET").unwrap_or_default();
    if target.contains("windows") {
        vec![
            "onnxruntime.dll",
            "onnxruntime_providers_shared.dll",
            "DirectML.dll",
        ]
    } else if target.contains("apple-darwin") || target.contains("macos") {
        vec!["libonnxruntime.dylib"]
    } else {
        // Linux : .so relinké (EP natif) + Dawn.
        vec!["libonnxruntime.so", "libwebgpu_dawn.so"]
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

fn is_lib_name(name: &str) -> bool {
    // TensorRT exclu : requiert un TRT système, jamais activé (voir ort_lib_names).
    // DirectML.Debug.dll : couche de debug, jamais utilisée à l'exécution.
    if name.contains("tensorrt") || name.contains("DirectML.Debug") {
        return false;
    }
    name.contains(".dll")
        || name.contains(".so")
        || name.contains(".dylib")
        // Archive statique : seul le .a ORT nous intéresse (voir relink).
        || name == WEBGPU_STATIC_LIB
}

/// Archive statique de l'overlay pyke +webgpu : ORT complet AVEC l'EP WebGPU.
/// Le filtre `is_lib_name` la conserve (les autres .a éventuels sont ignorés).
const WEBGPU_STATIC_LIB: &str = "libonnxruntime.a";

/// Recette de staging : invalide le cache quand la TRANSFORMATION change à
/// dists identiques (ex. .so relinké depuis le .a au lieu du .so MS).
fn staging_recipe() -> &'static str {
    let target = env::var("TARGET").unwrap_or_default();
    match target.as_str() {
        // v3 : pile non exécutable garantie (-z noexecstack + patch ELF PF_X).
        "x86_64-unknown-linux-gnu" => "relink-webgpu-v3",
        // v2 : nupkg ORT servi par NuGet (l'URL GitHub répond 404).
        "x86_64-pc-windows-msvc" | "aarch64-pc-windows-msvc" => "v2-nuget",
        _ => "v0",
    }
}

/// Linux + WebGPU : reconstruit un `libonnxruntime.so` partagé AVEC l'EP WebGPU
/// depuis le `libonnxruntime.a` statique de l'overlay pyke (+ Dawn).
/// Contexte : le .so officiel MS ne contient pas l'EP (« not supported in this
/// build ») ; l'édition de lien est SÉLECTIVE (comme en statique, sans
/// --whole-archive) : les doublons same-name/contenu-différent (kernels par EP)
/// se résolvent en first-wins, comme le ferait l'éditeur statique d'ort-sys.
/// Dawn est liée en NEEDED + rpath $ORIGIN : elle doit rester À CÔTÉ du .so
/// (c'est le cas aux deux endroits stagés : profil/ et ort-dylibs/).
/// Échec (pas de compilo…) = Err → l'appelant replie sur le .so MS (sonde
/// runtime à false, l'UI masque le GPU). Ne casse jamais le build.
fn relink_webgpu_if_available(
    files: &mut Vec<(String, Vec<u8>)>,
    scratch: &Path,
) -> Result<bool, String> {
    if env::var("TARGET").unwrap_or_default() != "x86_64-unknown-linux-gnu" {
        return Ok(false);
    }
    let a_pos = files.iter().position(|(n, _)| n == WEBGPU_STATIC_LIB);
    let d_pos = files.iter().position(|(n, _)| n == "libwebgpu_dawn.so");
    let (Some(a_pos), Some(d_pos)) = (a_pos, d_pos) else {
        return Ok(false);
    };
    let relinked = relink_shared(&files[a_pos].1, &files[d_pos].1, scratch);
    // Le .a ne part JAMAIS dans les paquets (122 Mo) : succès → remplacé par
    // le .so relinké ; échec → abandonné (repli .so MS).
    files.retain(|(n, _)| n != WEBGPU_STATIC_LIB);
    let relinked = relinked?;
    // Le .so relinké remplace toutes les variantes MS (ort charge par chemin
    // explicite, cf. ort_library_path : pas de SONAME requis).
    files.retain(|(n, _)| !n.starts_with("libonnxruntime.so"));
    files.push(("libonnxruntime.so".to_string(), relinked));
    Ok(true)
}

/// Édition de lien `libonnxruntime.a` (+ Dawn) → octets du .so partagé.
/// Nettoie le répertoire de travail dans tous les cas.
fn relink_shared(a_bytes: &[u8], dawn_bytes: &[u8], scratch: &Path) -> Result<Vec<u8>, String> {
    let dir = scratch.join("nju-ort-relink");
    // Reprise propre si un build précédent a été interrompu.
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let run = relink_shared_inner(a_bytes, dawn_bytes, &dir);
    let _ = fs::remove_dir_all(&dir);
    run
}

fn relink_shared_inner(a_bytes: &[u8], dawn_bytes: &[u8], dir: &Path) -> Result<Vec<u8>, String> {
    use std::process::Command;
    fs::write(dir.join("libonnxruntime.a"), a_bytes).map_err(|e| e.to_string())?;
    fs::write(dir.join("libwebgpu_dawn.so"), dawn_bytes).map_err(|e| e.to_string())?;
    // Ancre : même point d'entrée de résolution qu'en édition statique
    // (l'éditeur ne retient que les objets atteignables, comme ort-sys).
    fs::write(
        dir.join("anchor.c"),
        "typedef struct OrtApiBase OrtApiBase;\n\
         extern const OrtApiBase* OrtGetApiBase(void);\n\
         const void* nju_anchor_refs[] = { (const void*)OrtGetApiBase };\n",
    )
    .map_err(|e| e.to_string())?;
    let cc = env::var("CC").unwrap_or_else(|_| "cc".to_string());
    let cxx = env::var("CXX")
        .or_else(|_| env::var("CC"))
        .unwrap_or_else(|_| "c++".to_string());
    let status = Command::new(&cc)
        .arg("-c")
        .arg("anchor.c")
        .arg("-o")
        .arg("anchor.o")
        .current_dir(dir)
        .status()
        .map_err(|e| format!("compilateur C introuvable ({cc}) : {e}"))?;
    if !status.success() {
        return Err("échec compilation anchor.c (relink WebGPU)".into());
    }
    let status = Command::new(&cxx)
        .arg("-shared")
        .arg("-o")
        .arg("libonnxruntime.so")
        .arg("anchor.o")
        .arg("libonnxruntime.a")
        .arg(dir.join("libwebgpu_dawn.so"))
        .arg("-Wl,-rpath,$ORIGIN")
        // Pile NON exécutable : sans ce drapeau, certains linkers (CI) marquent
        // PT_GNU_STACK RWE, et les noyaux récents (Ubuntu ≥ 24.10) refusent le
        // dlopen (« can't enable executable stack ») → crash au démarrage.
        .arg("-Wl,-z,noexecstack")
        .args(["-lpthread", "-ldl", "-lm"])
        .current_dir(dir)
        .status()
        .map_err(|e| format!("compilateur C++ introuvable ({cxx}) : {e}"))?;
    if !status.success() {
        return Err("échec édition de lien partagée ORT+WebGPU".into());
    }
    fs::read(dir.join("libonnxruntime.so")).map_err(|e| e.to_string())
}

/// Pile NON exécutable garantie sur les `.so` Linux stagés.
///
/// Les noyaux récents (Ubuntu ≥ 24.10, binfmt_elf) refusent de charger un
/// objet partagé dont `PT_GNU_STACK` porte le bit exécutable (PF_X) :
/// dlopen échoue avec EINVAL (« can't enable executable stack ») et, avec
/// `panic = "abort"` en release, l'app meurt dès le chargement du modèle.
/// Certains toolchains/linkers (builds CI) émettent RWE sans qu'aucun objet
/// ne le demande : on force RW sur tout ELF 64 bits little-endian (Linux
/// x86_64) ; les .dll/.dylib ne portent pas de GNU_STACK, appel sans effet.
fn clear_exec_stack(bytes: &mut [u8]) {
    // \x7fELF + EI_CLASS=ELFCLASS64 (2) + EI_DATA=ELFDATA2LSB (1).
    if bytes.len() < 64 || !bytes.starts_with(b"\x7fELF") || bytes[4] != 2 || bytes[5] != 1 {
        return;
    }
    let rd16 = |o: usize| u16::from_le_bytes([bytes[o], bytes[o + 1]]);
    let rd64 = |o: usize| {
        let mut a = [0u8; 8];
        a.copy_from_slice(&bytes[o..o + 8]);
        u64::from_le_bytes(a)
    };
    let phoff = rd64(32) as usize; // e_phoff (ELF64, offset 32)
    let phentsize = rd16(54) as usize; // e_phentsize (ELF64 = 56)
    let phnum = rd16(56) as usize; // e_phnum
    for i in 0..phnum {
        let at = phoff + i * phentsize;
        if at + phentsize > bytes.len() {
            break;
        }
        // p_type == PT_GNU_STACK (0x6474e551, little-endian) ; p_flags à +4,
        // son octet de poids faible porte PF_X (0x1).
        if bytes[at] == 0x51
            && bytes[at + 1] == 0xe5
            && bytes[at + 2] == 0x74
            && bytes[at + 3] == 0x64
        {
            bytes[at + 4] &= !0x1;
        }
    }
}

/// Télécharge (cache persisté) + extrait les libs partagées, puis les place :
/// - à côté de l'exécutable (dev / binaire direct : ort la trouve seul), et
/// - dans `ort-dylibs/` (embarquée via `bundle.resources` pour les paquets).
fn ensure_ort_dylib() -> Result<(), String> {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(|e| e.to_string())?);

    let dists = ort_dists().ok_or_else(|| {
        format!(
            "no prebuilt ONNX Runtime archive pinned for target {}",
            env::var("TARGET").unwrap_or_default()
        )
    })?;

    // OUT_DIR = <target>/<profile>/build/<pkg>-<hash>/out → remonte au dossier du profil (à côté de l'exe).
    let out_dir = PathBuf::from(env::var("OUT_DIR").map_err(|e| e.to_string())?);
    let profile_dir = out_dir
        .ancestors()
        .nth(3)
        .ok_or("OUT_DIR inattendu")?
        .to_path_buf();
    let res_dir = manifest_dir.join("ort-dylibs");
    fs::create_dir_all(&res_dir).map_err(|e| e.to_string())?;

    // Court-circuit : libs attendues déjà en place aux deux endroits,
    // depuis les mêmes dists (stamp) ? Sinon on re-stage (changement de dist).
    let mut stamp = String::new();
    for (url, hash, _, _) in &dists {
        stamp.push_str(url);
        stamp.push('\n');
        stamp.push_str(hash);
        stamp.push('\n');
    }
    // La recette fait partie du stamp : mêmes dists + transformation
    // différente (ex. relink WebGPU) = re-stage obligatoire.
    stamp.push_str(staging_recipe());
    stamp.push('\n');
    let wanted: Vec<PathBuf> = ort_lib_names().iter().map(PathBuf::from).collect();
    let same_stamp = |dir: &Path| {
        fs::read_to_string(dir.join(".dist-info"))
            .map(|s| s == stamp)
            .unwrap_or(false)
    };
    // Note : le stamp ne vit que côté profil (target/) car ort-dylibs/
    // est embarqué tel quel dans les paquets.
    let profile_ok =
        wanted.iter().all(|n| profile_dir.join(n).exists()) && same_stamp(&profile_dir);
    // `ort-dylibs/` est partagé entre les targets macOS : vérifier aussi que
    // son contenu correspond au profil courant, sinon un build arm64 puis
    // x86_64 (ou l'inverse) empaqueterait la dylib de l'autre architecture.
    let res_ok = profile_ok
        && wanted.iter().all(|n| {
            fs::read(res_dir.join(n))
                .map(|b| Some(b) == fs::read(profile_dir.join(n)).ok())
                .unwrap_or(false)
        });
    if profile_ok && res_ok {
        return Ok(());
    }

    // Cache persistant (survit à `cargo clean`), vérifié par hash.
    let cache_dir = manifest_dir.join(".ort-dylib-cache");
    fs::create_dir_all(&cache_dir).map_err(|e| e.to_string())?;
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for (url, hash, format, path_filter) in &dists {
        let url: &str = url;
        let hash: &str = hash;
        let format: &str = format;
        let archive_name = url.rsplit('/').next().unwrap_or("ort-archive").to_string();
        let archive_path = cache_dir.join(&archive_name);
        let need_download = match fs::read(&archive_path) {
            Ok(bytes) => sha256_hex(&bytes) != hash,
            Err(_) => true,
        };
        if need_download {
            let mut resp = ureq::get(url)
                .call()
                .map_err(|e| format!("download {url}: {e}"))?;
            let mut bytes = Vec::new();
            resp.body_mut()
                .as_reader()
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            if sha256_hex(&bytes) != hash {
                return Err(format!("hash mismatch for {url}"));
            }
            fs::write(&archive_path, &bytes).map_err(|e| e.to_string())?;
        }
        let archive_bytes = fs::read(&archive_path).map_err(|e| e.to_string())?;
        if sha256_hex(&archive_bytes) != hash {
            return Err(format!(
                "cached archive failed hash check: {}",
                archive_path.display()
            ));
        }
        files.extend(extract_libs(&archive_bytes, format, url, *path_filter)?);
    }

    // Les tgz MS stockent les symlinks versionnés en copies (3× le .so) :
    // ort charge par chemin explicite (`libonnxruntime.so`), on ne garde que lui.
    files.retain(|(n, _)| !n.starts_with("libonnxruntime.so."));

    // Linux + WebGPU : remplace le .so MS par le .so relinké (EP réel).
    // Échec = warning + repli CPU (sonde runtime à false), jamais fatal.
    match relink_webgpu_if_available(&mut files, &out_dir) {
        Ok(true) => println!("cargo:warning=ORT WebGPU : lib relinkée depuis l'overlay pyke"),
        Ok(false) => {}
        Err(e) => println!(
            "cargo:warning=ORT WebGPU : relink impossible ({e}), repli sur le .so MS (CPU uniquement)"
        ),
    }

    // Pile non exécutable garantie sur tout .so stagé (complément défensif du
    // `-Wl,-z,noexecstack` du relink : couvre aussi le repli .so MS et les
    // libs providers, quels que soient les binutils du runner).
    for (name, bytes) in files.iter_mut() {
        if name.contains(".so") {
            clear_exec_stack(bytes);
        }
    }

    let place = |dir: &Path| -> Result<(), String> {
        for (name, bytes) in &files {
            let dest = dir.join(name);
            let same = fs::read(&dest).map(|b| b == *bytes).unwrap_or(false);
            if !same {
                fs::write(&dest, bytes).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    };
    place(&profile_dir)?;
    place(&res_dir)?;
    // Purge les libs ORT obsolètes (ex. libonnxruntime.so.1* après relink) :
    // `place` ne fait qu'écrire, et res_dir est embarqué tel quel dans les paquets —
    // sans purge, on livrerait des dizaines de Mo morts.
    for dir in [&profile_dir, &res_dir] {
        let Ok(rd) = fs::read_dir(dir) else { continue };
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_ort = name.starts_with("libonnxruntime")
                || name.starts_with("libwebgpu")
                || name.starts_with("onnxruntime")
                || name.starts_with("DirectML");
            if is_ort && !files.iter().any(|(n, _)| n == &name) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    // Mémorise la dist staged (côté profil uniquement : res_dir est embarqué
    // dans les paquets, on n'y met que la lib). Invalide si la dist change.
    fs::write(profile_dir.join(".dist-info"), &stamp).map_err(|e| e.to_string())?;
    Ok(())
}

/// Extrait les fichiers lib (.dll / .so* / .dylib) d'une archive .zip, .tgz
/// ou .tar.lzma2 (dists pyke), en suivant les symlinks par contenu
/// (copie simple, robuste partout).
fn extract_libs(
    archive_bytes: &[u8],
    format: &str,
    url: &str,
    path_filter: Option<&str>,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    if format == "zip" {
        extract_zip(archive_bytes, path_filter)
    } else if format == "tgz" {
        let decoder = flate2::read::GzDecoder::new(archive_bytes);
        extract_tar(tar::Archive::new(decoder), path_filter)
    } else if format == "tar.lzma2" {
        let decoder = lzma_rust2::Lzma2Reader::new(archive_bytes, 1 << 26, None);
        extract_tar(tar::Archive::new(decoder), path_filter)
    } else {
        Err(format!("unsupported archive format for {url}"))
    }
}

fn entry_accepted(path: &Path, path_filter: Option<&str>) -> bool {
    let Some(f) = path_filter else {
        return true;
    };
    path.to_string_lossy().replace('\\', "/").contains(f)
}

fn extract_zip(
    archive_bytes: &[u8],
    path_filter: Option<&str>,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let reader = std::io::Cursor::new(archive_bytes);
    let mut zip = zip::ZipArchive::new(reader).map_err(|e| e.to_string())?;
    let mut files = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let full = entry.enclosed_name();
        if !full
            .as_ref()
            .is_some_and(|p| entry_accepted(p, path_filter))
        {
            continue;
        }
        let name = full.and_then(|p| p.file_name().and_then(|n| n.to_str()).map(str::to_string));
        let Some(name) = name else { continue };
        if !is_lib_name(&name) {
            continue;
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        files.push((name, bytes));
    }
    if files.is_empty() {
        return Err("no shared library found in archive".to_string());
    }
    Ok(files)
}

fn extract_tar<R: Read>(
    mut archive: tar::Archive<R>,
    path_filter: Option<&str>,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut links: Vec<(String, String)> = Vec::new();
    let entries = archive.entries().map_err(|e| e.to_string())?;
    for entry in entries {
        let mut entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path().map_err(|e| e.to_string())?.to_path_buf();
        if !entry_accepted(&path, path_filter) {
            continue;
        }
        let name = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) => n.to_string(),
            None => continue,
        };
        if !is_lib_name(&name) {
            continue;
        }
        if entry.header().entry_type().is_symlink() {
            if let Ok(Some(target)) = entry.link_name()
                && let Some(t) = target.to_str()
            {
                links.push((name, t.to_string()));
            }
            continue;
        }
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        files.push((name, bytes));
    }
    // Résout les symlinks par contenu (copie simple, robuste partout).
    for (link_name, target) in &links {
        let target_file = target.rsplit('/').next().unwrap_or(target);
        if let Some((_, bytes)) = files.iter().find(|(n, _)| n == target_file) {
            let bytes = bytes.clone();
            if !files.iter().any(|(n, _)| n == link_name) {
                files.push((link_name.clone(), bytes));
            }
        }
    }
    if files.is_empty() {
        return Err("no shared library found in archive".to_string());
    }
    Ok(files)
}
