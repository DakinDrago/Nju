//! Export du dataset ASR et normalisation Unicode, partagés par l'historique
//! et par le mode Labo.
//!
//! Un export est un dossier daté (`<prefixe>_<date>/`) contenant :
//! - `dataset.tsv` — 5 colonnes : path, text, language, speaker_id, duration ;
//! - `README.md` — récapitulatif lisible ;
//! - `audio/` — copie plate des audios (si `copy_audio`), nommée
//!   `000001_<nom d'origine>.<ext>` : le préfixe numérique évite les
//!   collisions entre sous-dossiers et raccourcit les chemins (limite
//!   MAX_PATH sous Windows).
//!
//! Les textes sont toujours normalisés en NFC et nettoyés pour le TSV.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

/// Normalise une chaîne en NFC : les modèles peuvent produire du NFD
/// (lettres décomposées), on veut un seul point de code par caractère.
pub fn nfc(value: &str) -> String {
    value.nfc().collect()
}

/// Neutralise les caractères qui casseraient un champ TSV, puis normalise en NFC.
///
/// Une tabulation ou un saut de ligne devient une espace (les supprimer
/// collait deux mots : « fin\ndébut » donnait « findébut ») et les suites
/// d'espaces sont réduites à une seule.
pub fn tsv_field(value: &str) -> String {
    nfc(value)
        .chars()
        .map(|c| match c {
            '\t' | '\n' | '\r' => ' ',
            c => c,
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Une ligne du dataset : un audio, son texte et sa durée.
#[derive(Debug, Clone)]
pub struct ExportEntry {
    pub audio_path: PathBuf,
    pub text: String,
    pub duration_sec: f32,
}

/// Réglages d'un export (validés et échappés par `export_dataset`).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportOptions {
    /// Code ISO 639-3 écrit dans la colonne `language`.
    pub language: String,
    /// Identifiant écrit dans la colonne `speaker_id`.
    pub speaker: String,
    /// Copier les audios dans `audio/` (sinon le TSV pointe la source).
    pub copy_audio: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            language: "fmp".to_string(),
            speaker: "speaker_001".to_string(),
            copy_audio: true,
        }
    }
}

/// Résultat d'un export, renvoyé à l'interface.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSummary {
    /// Dossier créé (chemin absolu).
    pub path: String,
    /// Lignes réellement écrites dans le TSV.
    pub exported: usize,
    /// Entrées ignorées : fichier audio absent.
    pub skipped_missing: usize,
    /// Entrées ignorées : texte vide après nettoyage.
    pub skipped_empty: usize,
}

/// Longueur maximale du nom de fichier conservé (chemin d'export court sous Windows).
const MAX_AUDIO_NAME: usize = 80;

/// Nettoie un nom de fichier pour un usage multi-plateforme.
fn safe_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if (c as u32) < 0x20 => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.chars().count() <= MAX_AUDIO_NAME {
        return cleaned.to_string();
    }
    // Tronque en gardant l'extension (les noms très longs cassent MAX_PATH).
    let path = Path::new(cleaned);
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_string())
        .unwrap_or_default();
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| cleaned.to_string());
    let keep = MAX_AUDIO_NAME.saturating_sub(ext.chars().count() + 1);
    let short: String = stem.chars().take(keep).collect();
    if ext.is_empty() {
        short
    } else {
        format!("{short}.{ext}")
    }
}

/// Crée un dossier d'export libre (`<prefixe>_<date>`, suffixe `-2`, `-3`... si
/// deux exports tombent dans la même seconde).
fn unique_export_dir(out_base: &Path, prefix: &str) -> Result<PathBuf, String> {
    let prefix: String = prefix
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let prefix = if prefix.is_empty() {
        "export".to_string()
    } else {
        prefix
    };
    let stamp = chrono::Utc::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    fs::create_dir_all(out_base).map_err(|e| format!("Dossier de sortie : {e}"))?;
    for attempt in 0..100 {
        let name = if attempt == 0 {
            format!("{prefix}_{stamp}")
        } else {
            format!("{prefix}_{stamp}-{}", attempt + 1)
        };
        let candidate = out_base.join(name);
        // `create_dir` (et non `create_dir_all`) : deux exports lancés en même
        // temps ne peuvent pas se voir attribuer le même dossier — le perdant
        // retente avec un suffixe au lieu d'écrire dans l'export du gagnant.
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Dossier de sortie : {e}")),
        }
    }
    Err("Impossible de créer un dossier d'export unique".into())
}

/// Écrit un dataset (TSV + README + copie optionnelle des audios).
///
/// Les entrées sans texte ou sans fichier audio sont ignorées et comptées ;
/// l'export échoue si aucune entrée n'est exportable.
pub fn export_dataset(
    out_base: &Path,
    prefix: &str,
    entries: &[ExportEntry],
    opts: &ExportOptions,
) -> Result<ExportSummary, String> {
    export_dataset_with_progress(out_base, prefix, entries, opts, &mut |_, _| {})
}

/// Comme `export_dataset`, en signalant l'avancement (entrées examinées / total).
/// Le rappel est appelé pour chaque entrée, y compris celles ignorées : c'est le
/// travail réel de l'export (copies audio comprises).
pub fn export_dataset_with_progress(
    out_base: &Path,
    prefix: &str,
    entries: &[ExportEntry],
    opts: &ExportOptions,
    on_progress: &mut dyn FnMut(usize, usize),
) -> Result<ExportSummary, String> {
    let language = tsv_field(&opts.language);
    let language = if language.is_empty() {
        "fmp".to_string()
    } else {
        language
    };
    let speaker = tsv_field(&opts.speaker);
    let speaker = if speaker.is_empty() {
        "speaker_001".to_string()
    } else {
        speaker
    };

    let export_dir = unique_export_dir(out_base, prefix)?;
    let audio_out_dir = export_dir.join("audio");
    let run = (|| -> Result<ExportSummary, String> {
        fs::create_dir_all(&export_dir)
            .map_err(|e| format!("Création de {} : {e}", export_dir.display()))?;
        if opts.copy_audio {
            fs::create_dir_all(&audio_out_dir)
                .map_err(|e| format!("Création de {} : {e}", audio_out_dir.display()))?;
        }

        let mut rows: Vec<String> = Vec::new();
        let mut exported = 0usize;
        let mut skipped_missing = 0usize;
        let mut skipped_empty = 0usize;
        let mut total_duration = 0f32;

        for (index, entry) in entries.iter().enumerate() {
            on_progress(index + 1, entries.len());
            let text = tsv_field(&entry.text);
            if text.is_empty() {
                skipped_empty += 1;
                continue;
            }
            if !entry.audio_path.is_file() {
                skipped_missing += 1;
                continue;
            }

            let relative = if opts.copy_audio {
                let name = entry
                    .audio_path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "audio".to_string());
                let name = safe_file_name(&name);
                exported += 1;
                let target = format!("{exported:06}_{name}");
                fs::copy(&entry.audio_path, audio_out_dir.join(&target))
                    .map_err(|e| format!("Copie audio {} : {e}", entry.audio_path.display()))?;
                format!("audio/{target}")
            } else {
                exported += 1;
                entry.audio_path.to_string_lossy().replace('\\', "/")
            };

            total_duration += entry.duration_sec.max(0.0);
            rows.push(format!(
                "{relative}\t{text}\t{language}\t{speaker}\t{:.3}",
                entry.duration_sec.max(0.0)
            ));
        }

        if rows.is_empty() {
            return Err(format!(
                "Aucune entrée exportable ({skipped_missing} audio(s) manquant(s), {skipped_empty} texte(s) vide(s))"
            ));
        }

        let mut tsv = String::from("path\ttext\tlanguage\tspeaker_id\tduration\n");
        for row in &rows {
            tsv.push_str(row);
            tsv.push('\n');
        }
        fs::write(export_dir.join("dataset.tsv"), tsv)
            .map_err(|e| format!("Écriture du TSV : {e}"))?;

        let export_name = export_dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "export".to_string());
        let readme = format!(
            r#"# Dataset ASR - {export_name}

- Échantillons : {exported}
- Durée totale : {:.1}s ({:.1} min)
- Langue : {language}
- Locuteur : {speaker}
- Audios : {}
- Ignorés : {skipped_missing} audio(s) manquant(s), {skipped_empty} texte(s) vide(s)

`dataset.tsv` : `path`, `text`, `language`, `speaker_id`, `duration` (secondes).

Généré le {} par Njū'
"#,
            total_duration,
            total_duration / 60.0,
            if opts.copy_audio {
                "copiés dans audio/"
            } else {
                "non copiés (chemins absolus dans le TSV)"
            },
            chrono::Utc::now().format("%Y-%m-%d %H:%M:%S UTC")
        );
        fs::write(export_dir.join("README.md"), readme)
            .map_err(|e| format!("Écriture du README : {e}"))?;

        Ok(ExportSummary {
            path: export_dir.display().to_string(),
            exported,
            skipped_missing,
            skipped_empty,
        })
    })();

    if run.is_err() {
        // Pas de dossier à moitié écrit : l'export est tout ou rien.
        let _ = fs::remove_dir_all(&export_dir);
    }
    run
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmpdir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nju-dataset-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn entry(path: PathBuf, text: &str) -> ExportEntry {
        ExportEntry {
            audio_path: path,
            text: text.to_string(),
            duration_sec: 1.5,
        }
    }

    #[test]
    fn nfc_recompose_les_lettres_decomposees() {
        assert_eq!(nfc("e\u{0301}"), "\u{e9}");
        assert_eq!(nfc("cre\u{0301}e\u{0301}"), "cr\u{e9}\u{e9}");
        // Déjà en NFC : inchangé.
        assert_eq!(nfc("déjà"), "déjà");
    }

    #[test]
    fn tsv_field_nettoie_et_normalise() {
        assert_eq!(tsv_field("  a\tb\nc\r  "), "a b c");
        assert_eq!(tsv_field("e\u{0301}"), "\u{e9}");
        assert_eq!(tsv_field("   "), "");
    }

    #[test]
    fn export_nomme_les_audios_et_ecrit_un_tsv_valide() {
        let base = tmpdir("export");
        let src_a = base.join("a");
        let src_b = base.join("b");
        fs::create_dir_all(&src_a).unwrap();
        fs::create_dir_all(&src_b).unwrap();
        // Même nom de fichier dans deux sous-dossiers : collision à éviter.
        let audio_a = src_a.join("prise.wav");
        let audio_b = src_b.join("prise.wav");
        fs::write(&audio_a, b"A").unwrap();
        fs::write(&audio_b, b"B").unwrap();

        let entries = vec![
            entry(audio_a, "e\u{0301}t\u{e9}"),
            entry(audio_b, "deux\tavec\ttabulations"),
            entry(base.join("absent.wav"), "fantôme"),
            entry(src_a.join("vide.wav"), "   "),
        ];
        fs::write(src_a.join("vide.wav"), b"C").unwrap();

        let summary = export_dataset(&base, "export", &entries, &ExportOptions::default()).unwrap();

        assert_eq!(summary.exported, 2);
        assert_eq!(summary.skipped_missing, 1);
        assert_eq!(summary.skipped_empty, 1);
        let dir = PathBuf::from(&summary.path);
        let name = dir.file_name().unwrap().to_string_lossy();
        assert!(name.starts_with("export_"), "nom: {name}");
        assert!(dir.join("audio/000001_prise.wav").is_file());
        assert!(dir.join("audio/000002_prise.wav").is_file());

        let tsv = fs::read_to_string(dir.join("dataset.tsv")).unwrap();
        let mut lines = tsv.lines();
        assert_eq!(
            lines.next().unwrap(),
            "path\ttext\tlanguage\tspeaker_id\tduration"
        );
        let first = lines.next().unwrap();
        assert_eq!(
            first,
            "audio/000001_prise.wav\tété\tfmp\tspeaker_001\t1.500"
        );
        let second = lines.next().unwrap();
        assert_eq!(
            second,
            "audio/000002_prise.wav\tdeux avec tabulations\tfmp\tspeaker_001\t1.500"
        );
        assert!(lines.next().is_none(), "une ligne par entrée exportée");

        let readme = fs::read_to_string(dir.join("README.md")).unwrap();
        assert!(readme.contains("Échantillons : 2"));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn export_sans_copie_reference_la_source() {
        let base = tmpdir("nocopy");
        let audio = base.join("son.wav");
        fs::write(&audio, b"A").unwrap();
        let opts = ExportOptions {
            copy_audio: false,
            ..ExportOptions::default()
        };
        let summary = export_dataset(&base, "export", &[entry(audio, "ok")], &opts).unwrap();
        let dir = PathBuf::from(&summary.path);
        assert!(!dir.join("audio").exists());
        let tsv = fs::read_to_string(dir.join("dataset.tsv")).unwrap();
        assert!(tsv.lines().nth(1).unwrap().contains("son.wav"));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn export_echoue_si_rien_n_est_exportable() {
        let base = tmpdir("empty");
        let err = export_dataset(
            &base,
            "export",
            &[entry(base.join("absent.wav"), "texte")],
            &ExportOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("Aucune entrée exportable"), "{err}");
        // Aucun dossier à moitié écrit ne reste derrière.
        let leftovers = fs::read_dir(&base).unwrap().count();
        assert_eq!(leftovers, 0);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn deux_exports_dans_la_meme_seconde_ne_se_melangent_pas() {
        let base = tmpdir("unique");
        let audio = base.join("son.wav");
        fs::write(&audio, b"A").unwrap();
        let entries = [entry(audio, "ok")];
        let first = export_dataset(&base, "export", &entries, &ExportOptions::default()).unwrap();
        let second = export_dataset(&base, "export", &entries, &ExportOptions::default()).unwrap();
        assert_ne!(first.path, second.path);
        let _ = fs::remove_dir_all(&base);
    }
}
