import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { engines, folderOf, toConfig, type ActiveEngine } from "./engines.svelte";
import { nfc } from "./text";

function blobToBase64(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve((reader.result as string).split(",")[1]);
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(blob);
  });
}

/** Convertit un blob audio (WebM/OPUS) en WAV 16-bit mono 16kHz pour l'API de transcription.
    Retourne aussi la durée réelle mesurée sur l'audio décodé (fiable, indépendante du conteneur). */
async function convertToWav16kHz(blob: Blob): Promise<{ wav: Blob; durationSec: number }> {
  const arrayBuffer = await blob.arrayBuffer();
  
  // 1. Décode le fichier source (WebM/OPUS) à sa fréquence native
  const audioCtx = new AudioContext();
  let audioBuffer;
  try {
    audioBuffer = await audioCtx.decodeAudioData(arrayBuffer);
  } catch (e) {
    await audioCtx.close();
    throw new Error("Impossible de décoder l'audio: " + String(e));
  }
  await audioCtx.close();
  
  if (!audioBuffer || audioBuffer.duration <= 0 || audioBuffer.length <= 0) {
    throw new Error("Audio buffer invalide (durée: " + audioBuffer?.duration + ", longueur: " + audioBuffer?.length + ")");
  }

  // 2. Rééchantillonne à 16kHz mono via OfflineAudioContext
  let resampledBuffer;
  try {
    const offlineCtx = new OfflineAudioContext(1, Math.ceil(audioBuffer.duration * 16000), 16000);
    const bufferSource = offlineCtx.createBufferSource();
    bufferSource.buffer = audioBuffer;
    bufferSource.connect(offlineCtx.destination);
    bufferSource.start(0);
    
    resampledBuffer = await offlineCtx.startRendering();
  } catch (e) {
    throw new Error("Échec OfflineAudioContext: " + String(e));
  }
  
  if (!resampledBuffer || resampledBuffer.length <= 0) {
    throw new Error("OfflineAudioContext a retourné un buffer vide (longueur: " + resampledBuffer?.length + ")");
  }
  
  // 3. Encode WAV 16-bit mono 16kHz
  const length = resampledBuffer.length;
  const wavLength = 44 + length * 2;
  const view = new DataView(new ArrayBuffer(wavLength));
  const writeString = (offset: number, s: string) => {
    for (let i = 0; i < s.length; i++) view.setUint8(offset + i, s.charCodeAt(i));
  };
  
  const monoData = resampledBuffer.getChannelData(0);
  
  writeString(0, "RIFF");
  view.setUint32(4, 36 + length * 2, true);
  writeString(8, "WAVE");
  writeString(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true); // PCM
  view.setUint16(22, 1, true); // mono
  view.setUint32(24, 16000, true);
  view.setUint32(28, 32000, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  writeString(36, "data");
  view.setUint32(40, length * 2, true);
  
  let offset = 44;
  for (let i = 0; i < length; i++, offset += 2) {
    const s = Math.max(-1, Math.min(1, monoData[i]));
    view.setInt16(offset, s < 0 ? s * 0x8000 : s * 0x7fff, true);
  }
  
  // Validation du header AVANT création du blob (utilise l'ArrayBuffer original)
  const wavArrayBuffer = view.buffer;
  const valView = new DataView(wavArrayBuffer);
  const riff = String.fromCharCode(valView.getUint8(0), valView.getUint8(1), valView.getUint8(2), valView.getUint8(3));
  const wave = String.fromCharCode(valView.getUint8(8), valView.getUint8(9), valView.getUint8(10), valView.getUint8(11));
  const fmt = String.fromCharCode(valView.getUint8(12), valView.getUint8(13), valView.getUint8(14), valView.getUint8(15));

  if (riff !== "RIFF" || wave !== "WAVE" || fmt !== "fmt ") {
    throw new Error("WAV header invalide après génération");
  }

  const wavBlob = new Blob([view], { type: "audio/wav" });
  return { wav: wavBlob, durationSec: audioBuffer.duration };
}

/** Déduit une extension de fichier sûre depuis le type MIME (pour l'historique). */
function extensionForMime(mime: string): string {
  const type = mime.split(";")[0].trim().toLowerCase();
  switch (type) {
    case "audio/webm": return "webm";
    case "audio/ogg": return "ogg";
    case "audio/opus": return "opus";
    case "audio/wav":
    case "audio/x-wav":
    case "audio/wave": return "wav";
    case "audio/mpeg":
    case "audio/mp3": return "mp3";
    case "audio/mp4":
    case "audio/x-m4a": return "m4a";
    case "audio/flac": return "flac";
    case "audio/aiff":
    case "audio/x-aiff": return "aiff";
    default: return "opus";
  }
}

/** Fréquence d'échantillonnage du pipeline (voir convertToWav16kHz). */
export const SAMPLE_RATE = 16000;

/** Résultat d'une transcription, sans effet de bord (rien n'est sauvegardé). */
export type TranscriptionResult = {
  /** Texte normalisé en NFC. */
  text: string;
  /** Durée mesurée sur l'audio décodé (s). */
  durationSec: number;
  /** Étiquette du moteur, telle qu'enregistrée dans l'historique. */
  engineLabel: string;
};

/** Formats que le décodeur natif (Rust) sait lire : plus besoin de rééchantillonner ici. */
const NATIVE_AUDIO_EXT = new Set(["wav", "mp3", "flac", "ogg", "oga", "m4a", "mp4", "aiff", "aif"]);

/** Appel du moteur local. `extension` renseignée = laisser Rust décoder l'audio d'origine. */
function transcribeLocal(
  model: string,
  audioB64: string,
  extension: string | null,
  chunkSecs: number,
): Promise<{ text: string; durationSec: number }> {
  return invoke("transcribe_local", { model, audioB64, extension, chunkSecs });
}

/**
 * Transcrit un audio et renvoie le texte normalisé, sans toucher à l'historique.
 * C'est le point d'entrée du mode Labo (un lot ne doit pas alimenter l'historique).
 *
 * `engine` : moteur explicite (défaut : moteur actif). `chunkSecs` (local) et
 * `timeoutSecs` (serveur) viennent des Paramètres. `onProgress` n'est appelé
 * que pour le moteur local (morceaux traités / total).
 *
 * Pour un fichier importé dans un format que Rust décode (WAV, MP3, FLAC, OGG,
 * M4A, AIFF), l'audio part tel quel : le décodage et le rééchantillonnage sont
 * faits nativement, sans les tampons float32 de la WebView. Le micro (WebM/Opus)
 * et les serveurs passent toujours par `convertToWav16kHz`.
 */
export async function runTranscription(
  audioBlob: Blob,
  opts?: {
    engine?: ActiveEngine;
    extension?: string;
    chunkSecs?: number;
    timeoutSecs?: number;
    onProgress?: (done: number, total: number) => void;
  },
): Promise<TranscriptionResult> {
  const engine = opts?.engine ?? engines.active;
  if (!engine) throw new Error("Aucun moteur sélectionné (écran Modèles)");
  const mime = audioBlob.type.toLowerCase();
  const ext = (opts?.extension ?? extensionForMime(mime)).toLowerCase();
  // Un conteneur OGG/WebM contenant de l'Opus n'est pas décodable en Rust
  // (symphonia n'a pas de décodeur Opus) : on ne tente pas le chemin natif.
  const nativeExt = NATIVE_AUDIO_EXT.has(ext) && !mime.includes("opus");
  const chunkSecs = opts?.chunkSecs ?? 25;

  let text = "";
  let duration = 0;

  let unlisten: (() => void) | null = null;
  if (engine.kind === "local" && opts?.onProgress) {
    const cb = opts.onProgress;
    unlisten = await listen<{ done: number; total: number }>("transcribe-progress", (e) =>
      cb(e.payload.done, e.payload.total),
    );
  }
  try {
    if (engine.kind === "local") {
      const model = folderOf(engine.id);
      if (nativeExt) {
        try {
          const native = await transcribeLocal(model, await blobToBase64(audioBlob), ext, chunkSecs);
          text = native.text;
          duration = native.durationSec;
        } catch (e) {
          // Format non décodable ici (Opus, WebM renommé…) : repli Web Audio.
          if (!String(e).includes("AUDIO_DECODE:")) throw e;
          console.warn("Décodage natif impossible, repli Web Audio :", e);
          const converted = await convertToWav16kHz(audioBlob);
          const fallback = await transcribeLocal(
            model,
            await blobToBase64(converted.wav),
            null,
            chunkSecs,
          );
          text = fallback.text;
          duration = converted.durationSec;
        }
      } else {
        const converted = await convertToWav16kHz(audioBlob);
        const out = await transcribeLocal(model, await blobToBase64(converted.wav), null, chunkSecs);
        text = out.text;
        duration = converted.durationSec;
      }
    } else {
      const converted = await convertToWav16kHz(audioBlob);
      text = await invoke<string>("transcribe_server", {
        config: toConfig(engine),
        audioB64: await blobToBase64(converted.wav),
        timeoutSecs: opts?.timeoutSecs ?? 120,
      });
      duration = converted.durationSec;
    }
  } finally {
    unlisten?.();
  }

  // Un modèle peut produire du NFD : tout ce qui sort d'ici est en NFC.
  const engineLabel =
    engine.kind === "local" ? "local:" + folderOf(engine.id) : "server:" + engine.id;

  return { text: nfc(text), durationSec: duration, engineLabel };
}

/** Point d'entrée de l'interface : transcrit puis sauvegarde dans l'historique.
    `chunkSecs` (local) et `timeoutSecs` (serveur) viennent des Paramètres.
    `onProgress` n'est appelé que pour le moteur local (morceaux traités / total). */
export async function transcribe(
  audioBlob: Blob,
  opts?: {
    engine?: ActiveEngine;
    extension?: string;
    chunkSecs?: number;
    timeoutSecs?: number;
    onProgress?: (done: number, total: number) => void;
  },
): Promise<string> {
  const result = await runTranscription(audioBlob, opts);

  // Sauvegarde dans l'historique (garde le format original de l'audio)
  try {
    await invoke<string>("save_transcription", {
      audioB64: await blobToBase64(audioBlob),
      originalText: result.text,
      engine: result.engineLabel,
      durationSec: result.durationSec,
      sampleRate: SAMPLE_RATE,
      extension: opts?.extension ?? extensionForMime(audioBlob.type),
    });
  } catch (e) {
    console.warn("Échec sauvegarde historique:", e);
  }

  return result.text;
}

/** Interrompt la transcription locale en cours (après le morceau courant). */
export async function cancelTranscription() {
  try {
    await invoke("cancel_transcription");
  } catch (e) {
    console.warn("Annulation impossible:", e);
  }
}
