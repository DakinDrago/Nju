/**
 * Normalisation Unicode des transcriptions.
 *
 * Les modèles (wav2vec2/CTC, serveurs OpenAI, etc.) peuvent produire du NFD
 * (lettres décomposées). On force le NFC partout : affichage, copie,
 * historique et export, pour que « é » reste un seul point de code.
 */
export function nfc(value: string): string {
  return typeof value === "string" ? value.normalize("NFC") : value;
}
