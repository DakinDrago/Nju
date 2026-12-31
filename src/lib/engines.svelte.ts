import { invoke } from "@tauri-apps/api/core";
import { settings } from "./settings.svelte";

export type ServerEngine = {
  id: string;
  name: string;
  url: string;
  apiKey: string;
  model: string;
  language: string;
  insecure: boolean;
};

/** Modèle ONNX installé dans le dossier « models » de l'appli (id = nom du sous-dossier). */
export type LocalModel = {
  id: string;
  name: string;
  sizeMb: number;
  /** Architecture détectée : "wav2vec2", "zipformer" ou "whisper". */
  architecture: string;
  /** Libellé lisible de l'architecture (« Wav2Vec2 CTC », etc.). */
  architectureLabel: string;
  /** Fichier KenLM détecté dans le dossier du modèle, ou null. */
  lm: string | null;
};

export type ActiveEngine =
  | ({ kind: "server" } & ServerEngine)
  | { kind: "local"; id: string; name: string };

export type Device = "auto" | "gpu" | "cpu";

/** Ce que le binaire sait faire (voir `get_capabilities` côté Rust). */
export type Capabilities = {
  gpu: boolean;
  /** Raison lisible quand `gpu` est false (sonde runtime). */
  gpuReason: string | null;
  platform: string;
};

export type EngineState = "unknown" | "checking" | "online" | "offline";
export type Status = { state: EngineState; message: string };

export const dotClass: Record<EngineState, string> = {
  online: "bg-emerald-500",
  offline: "bg-danger",
  checking: "bg-amber-400 animate-pulse",
  unknown: "bg-muted/50",
};

import { persistStorageSnapshot } from "./storage-snapshot";

const KEY = "nju-engines";
const LOCAL = "local:";

export const localKey = (folder: string) => LOCAL + folder;
export const isLocalKey = (id: string | null): id is string => !!id && id.startsWith(LOCAL);
export const folderOf = (id: string) => id.slice(LOCAL.length);

const newId = () => crypto.randomUUID?.() ?? Math.random().toString(36).slice(2);

// Format attendu par la commande Rust (champs en camelCase)
export function toConfig(s: ServerEngine) {
  return {
    url: s.url,
    apiKey: s.apiKey || null,
    model: s.model || null,
    language: s.language || null,
    insecure: s.insecure,
  };
}

class EngineStore {
  servers = $state<ServerEngine[]>([]);
  locals = $state<LocalModel[]>([]);
  modelsDir = $state("");
  activeId = $state<string | null>(null);
  device = $state<Device>("auto");
  /** Threads CPU imposés (0 = auto). Appliqués au prochain chargement du modèle. */
  cpuThreads = $state(0);
  status = $state<Record<string, Status>>({});
  /** Dernier message d'échec par modèle local (persiste au redémarrage). */
  lastError = $state<Record<string, string>>({});
  /** Explication affichée quand le GPU n'est pas utilisable (sonde ou échec au chargement). */
  deviceNotice = $state<string | null>(null);
  /** Avertissement affiché si le trousseau de l'OS est indisponible (clés non persistées). */
  secretsNotice = $state<string | null>(null);
  caps = $state<Capabilities>({ gpu: false, gpuReason: null, platform: "" });

  get active(): ActiveEngine | null {
    if (isLocalKey(this.activeId)) {
      const m = this.locals.find((l) => l.id === folderOf(this.activeId!));
      return m ? { kind: "local", id: this.activeId, name: m.name } : null;
    }
    const s = this.servers.find((x) => x.id === this.activeId);
    return s ? { kind: "server", ...s } : null;
  }

  async init() {
    // Distingue une installation neuve (aucune donnée `nju-engines`) d'un
    // utilisateur qui a volontairement supprimé tous ses serveurs : dans ce
    // second cas, on ne recrée pas de serveur par défaut.
    let hasSaved = false;
    // Anciennes clés en clair (versions ≤ 0.3.1) : migrées vers le trousseau
    // de l'OS dès que possible, puis effacées du localStorage.
    const legacy: Array<{ id: string; apiKey: string }> = [];
    try {
      const raw = localStorage.getItem(KEY);
      const saved = raw ? JSON.parse(raw) : null;
      if (saved && typeof saved === "object") {
        hasSaved = true;
        if (saved.servers?.length) {
          this.servers = saved.servers.map((s: ServerEngine) => {
            const apiKey = typeof s.apiKey === "string" ? s.apiKey : "";
            if (apiKey) legacy.push({ id: s.id, apiKey });
            // Ni la clé ni l'acceptation de certificats non vérifiés ne
            // doivent survivre au redémarrage dans le stockage de la WebView.
            return { ...s, apiKey: "", insecure: false };
          });
          this.activeId = saved.activeId ?? saved.servers[0].id;
        }
        if (saved.device && ["auto", "gpu", "cpu"].includes(saved.device)) {
          this.device = saved.device;
        } else if (saved.device) {
          // Valeur inconnue : repli sur Auto.
          this.device = "auto";
        }
        if (typeof saved.cpuThreads === "number" && Number.isFinite(saved.cpuThreads)) {
          this.cpuThreads = Math.min(64, Math.max(0, Math.round(saved.cpuThreads)));
        }
        if (saved.lastError && typeof saved.lastError === "object") {
          this.lastError = saved.lastError;
        }
      }
    } catch {}

    if (!hasSaved) {
      const id = newId();
      this.servers = [
        { id, name: "Serveur local", url: "http://127.0.0.1:8000", apiKey: "", model: "", language: "", insecure: false },
      ];
      this.activeId = id;
      this.save();
    }

    // Migre les anciennes clés AVANT de réécrire la configuration assainie :
    // une clé non migrée reste dans localStorage et sera retentée au prochain
    // démarrage plutôt que d'être silencieusement perdue.
    const unmigrated = await this.loadSecrets(legacy);
    if (hasSaved) this.save(unmigrated);

    try {
      this.caps = await invoke<Capabilities>("get_capabilities");
    } catch (e) {
      console.error(e);
    }
    // Si le mode sauvegardé n'est plus possible dans ce build, retour à Auto.
    if (this.device === "gpu" && !this.caps.gpu) {
      this.device = "auto";
      this.deviceNotice = this.caps.gpuReason?.split(" Détail :")[0] ?? "GPU indisponible sur cet ordinateur.";
      this.save();
    }

    try {
      await invoke("set_local_device", { device: this.device });
    } catch (e) {
      console.error(e);
    }
    try {
      await invoke("set_cpu_threads", { threads: this.cpuThreads });
    } catch (e) {
      console.error(e);
    }
    await this.refreshLocals();

    // Le modèle local actif a disparu (dossier supprimé) : retour au premier serveur
    if (isLocalKey(this.activeId) && !this.active) {
      this.activeId = this.servers[0]?.id ?? null;
      this.save();
    }
    if (this.activeId) this.check(this.activeId);
  }

  async refreshLocals() {
    try {
      this.modelsDir = await invoke<string>("models_dir");
      this.locals = await invoke<LocalModel[]>("list_local_models");
    } catch (e) {
      console.error(e);
    }
  }

  private save(keepLegacyIds: string[] = []) {
    try {
      // La clé API vit dans le trousseau de l'OS (voir `secrets.rs`), et
      // « insecure » n'est qu'une dérogation de session : on ne les écrit
      // jamais sur disque, sauf pour les clés non migrées (on les conserve
      // alors en clair pour pouvoir réessayer au prochain démarrage).
      const keep = new Set(keepLegacyIds);
      const servers = this.servers.map((s) => ({
        ...s,
        apiKey: keep.has(s.id) ? s.apiKey : "",
        insecure: false,
      }));
      localStorage.setItem(KEY, JSON.stringify({ servers, activeId: this.activeId, device: this.device, cpuThreads: this.cpuThreads, lastError: this.lastError }));
      persistStorageSnapshot();
    } catch {}
  }

  /** Relit les clés API du trousseau de l'OS et migre les anciennes clés.
   *  Renvoie les identifiants dont la migration a échoué (à conserver en clair). */
  private async loadSecrets(legacy: Array<{ id: string; apiKey: string }>): Promise<string[]> {
    const unmigrated: string[] = [];
    try {
      const stored = await invoke<Record<string, string>>("load_api_keys", {
        serverIds: this.servers.map((s) => s.id),
      });
      for (const s of this.servers) s.apiKey = stored[s.id] ?? "";
    } catch (e) {
      console.error("Clés API du trousseau illisibles :", e);
      this.secretsNotice = `Trousseau de l'OS indisponible : les clés API ne seront gardées qu'en mémoire. ${String(e)}`;
    }

    for (const { id, apiKey } of legacy) {
      const s = this.servers.find((x) => x.id === id);
      if (s) s.apiKey = s.apiKey || apiKey;
      try {
        await invoke("save_api_key", { serverId: id, apiKey });
      } catch (e) {
        console.error("Migration de la clé API impossible :", e);
        this.secretsNotice = `Clé API non migrée vers le trousseau de l'OS : elle sera perdue au redémarrage. ${String(e)}`;
        unmigrated.push(id);
      }
    }
    return unmigrated;
  }

  /** Enregistre la clé dans le trousseau ; en cas d'échec, la garde en mémoire. */
  private async persistKey(id: string, apiKey: string) {
    try {
      await invoke("save_api_key", { serverId: id, apiKey });
    } catch (e) {
      console.error("Clé API non enregistrée dans le trousseau :", e);
      this.secretsNotice = `Clé API non enregistrée dans le trousseau de l'OS : elle sera perdue au redémarrage. ${String(e)}`;
    }
  }

  /** Supprime la clé du trousseau quand le serveur est retiré. */
  private async deleteKey(id: string) {
    try {
      await invoke("delete_api_key", { serverId: id });
    } catch (e) {
      console.error("Clé API non supprimée du trousseau :", e);
    }
  }

  async add(data: Omit<ServerEngine, "id">) {
    const id = newId();
    this.servers.push({ id, ...data });
    if (!this.activeId) this.activeId = id;
    this.save();
    await this.persistKey(id, data.apiKey);
    this.test(id);
  }

  async update(id: string, data: Omit<ServerEngine, "id">) {
    const i = this.servers.findIndex((s) => s.id === id);
    if (i === -1) return;
    this.servers[i] = { id, ...data };
    this.save();
    await this.persistKey(id, data.apiKey);
    this.test(id);
  }

  async remove(id: string) {
    this.servers = this.servers.filter((s) => s.id !== id);
    delete this.status[id];
    if (this.activeId === id) {
      this.activeId = this.servers[0]?.id ?? (this.locals[0] ? localKey(this.locals[0].id) : null);
      this.save();
      await this.deleteKey(id);
      // Le moteur actif vient de changer : on teste/charge le nouveau.
      if (this.activeId) this.check(this.activeId);
    } else {
      this.save();
      await this.deleteKey(id);
    }
  }

  async setActive(id: string) {
    const prev = this.activeId;
    this.activeId = id;
    this.save();
    // Quitter un modèle local libère sa mémoire (le slot ne garde qu'un modèle).
    if (isLocalKey(prev) && prev !== id) {
      try {
        await invoke("unload_local_model", { model: null });
      } catch (e) {
        console.error(e);
      }
      if (this.status[prev]?.state === "online") {
        this.status[prev] = { state: "unknown", message: "Non chargé" };
      }
    }
    await this.check(id);
  }

  /** Décharge un modèle local précis (libère la RAM). Sans effet s'il n'est pas chargé. */
  async unmount(id: string) {
    try {
      const wasLoaded = await invoke<boolean>("unload_local_model", { model: folderOf(id) });
      if (wasLoaded) this.status[id] = { state: "unknown", message: "Non chargé" };
    } catch (e) {
      console.error(e);
    }
  }

  /** « auto » : GPU si disponible, sinon CPU ; « gpu » : GPU requis ; « cpu » : CPU imposé. Recharge le modèle local actif. */
  async setDevice(device: Device) {
    if (device === "gpu" && !this.caps.gpu) {
      this.deviceNotice = this.caps.gpuReason?.split(" Détail :")[0] ?? "GPU indisponible sur cet ordinateur.";
      return;
    }
    const prev = this.device;
    this.device = device;
    this.deviceNotice = null;
    this.save();
    try {
      await invoke("set_local_device", { device });
    } catch (e) {
      console.error(e);
    }
    // Échec GPU : load() revient au mode précédent (Auto/CPU) et l'explique.
    if (isLocalKey(this.activeId)) {
      await this.load(this.activeId, prev === "gpu" ? "auto" : prev);
    }
  }

  /** Threads CPU (0 = auto, sinon 1–64). Recharge le modèle local actif. */
  async setCpuThreads(threads: number) {
    this.cpuThreads = Math.min(64, Math.max(0, Math.round(threads)));
    this.save();
    try {
      await invoke("set_cpu_threads", { threads: this.cpuThreads });
    } catch (e) {
      console.error(e);
    }
    if (isLocalKey(this.activeId)) this.load(this.activeId);
  }

  /** Importe un dossier de modèle exporté, puis le sélectionne. */
  async importModel(source: string, mode: "copy" | "link") {
    const name = await invoke<string>("import_local_model", { source, mode });
    await this.refreshLocals();
    this.setActive(localKey(name));
    return name;
  }

  async removeLocal(folder: string) {
    const id = localKey(folder);
    await invoke("remove_local_model", { model: folder });
    delete this.status[id];
    delete this.lastError[id];
    this.save();
    await this.refreshLocals();
    if (this.activeId === id) {
      this.activeId = this.servers[0]?.id ?? (this.locals[0] ? localKey(this.locals[0].id) : null);
      this.save();
      if (this.activeId) this.check(this.activeId);
    }
  }

  /** Serveur : teste la connexion. Modèle local : charge le modèle en mémoire. */
  check(id: string) {
    return isLocalKey(id) ? this.load(id) : this.test(id);
  }

  async test(id: string) {
    const s = this.servers.find((x) => x.id === id);
    if (!s) return;
    this.status[id] = { state: "checking", message: "Test en cours..." };
    try {
      const message = await invoke<string>("test_server", {
        config: toConfig(s),
        timeoutSecs: settings.data.serverTestTimeout,
      });
      this.status[id] = { state: "online", message };
    } catch (e) {
      this.status[id] = { state: "offline", message: String(e) };
    }
  }

  /** Charge un modèle local. Renvoie false en cas d'échec (après repli éventuel). */
  async load(id: string, gpuFallback: Device = "auto"): Promise<boolean> {
    const folder = folderOf(id);
    const m = this.locals.find((l) => l.id === folder);
    const big = m && m.sizeMb >= 1500 ? `Gros modèle (~${(m.sizeMb / 1000).toFixed(1)} Go) — ` : "";
    this.status[id] = { state: "checking", message: `${big}Chargement du modèle...` };
    try {
      const message = await invoke<string>("load_local_model", { model: folder });
      this.status[id] = { state: "online", message };
      if (this.lastError[id]) {
        delete this.lastError[id];
        this.save();
      }
      return true;
    } catch (e) {
      const message = String(e);
      this.status[id] = { state: "offline", message };
      this.lastError[id] = message;
      this.save();
      // GPU demandé mais chargement impossible (DLL/pilote/VRAM) : on revient
      // automatiquement au mode précédent. En Auto, ORT retombe seul sur le CPU.
      if (this.device === "gpu") {
        const back: Device = gpuFallback === "gpu" ? "auto" : gpuFallback;
        const short = message.length > 160 ? `${message.slice(0, 160)}…` : message;
        this.device = back;
        this.deviceNotice = `GPU inutilisable — repli sur ${back === "cpu" ? "le CPU" : "Auto"}. ${short}`;
        this.save();
        try {
          await invoke("set_local_device", { device: back });
        } catch (err) {
          console.error(err);
        }
        return this.load(id);
      }
      return false;
    }
  }
}

export const engines = new EngineStore();
