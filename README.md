# Njū'

[![Dernière version](https://img.shields.io/github/v/release/DakinDrago/Nju?label=version&sort=semver)](https://github.com/DakinDrago/Nju/releases/latest)
[![Licence : GPL-3.0](https://img.shields.io/badge/licence-GPL--3.0-blue.svg)](LICENSE)
[![Plateformes](https://img.shields.io/badge/plateformes-Windows%20%7C%20Linux%20%7C%20macOS-lightgrey.svg)](#plateformes)
[![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)](https://tauri.app)

**Transcription audio locale ou par serveur, pensée pour le fe'efe'e (`fmp`).**

Njū' (`to-nju`) enregistre ou importe de l'audio, le transcrit, permet de corriger
le texte et exporte un corpus prêt pour l'entraînement d'un modèle ASR. Tout peut
fonctionner hors ligne avec un modèle ONNX local ; un serveur compatible OpenAI
peut aussi être utilisé.

## Fonctionnalités

- **Enregistrement micro** avec raccourci global configurable
  (`Ctrl+Shift+Space` par défaut), utilisable depuis n'importe quelle application.
- **Import audio** par glisser-déposer ou sélection de fichier.
- **Deux moteurs** : modèle local ONNX (Wav2Vec2 CTC, Zipformer CTC ou Whisper)
  ou serveur compatible OpenAI (`POST /v1/audio/transcriptions`).
- **Accélération matérielle** : DirectML sous Windows, WebGPU sous Linux,
  CoreML sous macOS, avec repli automatique sur le CPU.
- **Historique** : audio, texte original, texte corrigé, statut et recherche.
- **Export du dataset** au format TSV, avec copie des audios et fichier
  récapitulatif.
- **Mode Labo** (développeur, masqué par défaut) : transcription de dossiers
  entiers par lots, correction en série et export du lot.
- **Interface** claire/sombre/système, icône de notification, fermeture en
  arrière-plan et instance unique.
- **Mises à jour signées** et fenêtre « Nouveautés » affichée une fois par
  version.

## Plateformes

| Plateforme | Paquets | Accélération |
| --- | --- | --- |
| Windows 10/11 x64 | NSIS `.exe` | DirectML, CPU |
| Linux x64 | AppImage, `.deb`, `.rpm` | WebGPU, CPU |
| macOS Apple Silicon | `.pkg`, `.dmg` | CoreML, CPU |
| macOS Intel | `.pkg`, `.dmg` | CoreML, CPU |

> Les binaires ne sont pas encore signés. Windows SmartScreen et macOS
> Gatekeeper peuvent donc afficher un avertissement au premier lancement.

## Installation

Télécharge le paquet correspondant à ton système depuis la
[dernière release](https://github.com/DakinDrago/Nju/releases/latest).

### Windows

Lance `to-nju_<version>_x64-setup.exe` et suis l'assistant. Si SmartScreen
bloque l'exécution, clique sur **Informations complémentaires**, puis
**Exécuter quand même**.

### Linux

- **AppImage** : rends le fichier exécutable (`chmod +x`) puis lance-le.
- **Debian/Ubuntu** : `sudo apt install ./to-nju_<version>_amd64.deb`
- **Fedora/RHEL** : `sudo rpm -i to-nju-<version>-1.x86_64.rpm`

### macOS

Deux paquets sont publiés : **Apple Silicon** (puce Apple M1, M2, M3, M4…) et
**Intel** (processeur Intel x86_64). Pour savoir lequel choisir, ouvre le menu
Pomme → **À propos de ce Mac**. macOS 13.3 ou plus récent est requis.

- **`.pkg`** : installe l'application dans `/Applications`.
- **`.dmg`** : ouvre l'image et glisse `to-nju.app` dans le dossier
  **Applications**.

Le paquet `.pkg` n'est pas signé. Si Gatekeeper le refuse, autorise l'ouverture
dans **Réglages Système → Confidentialité et sécurité**, ou installe via le
`.dmg` et fais un clic droit sur l'application → **Ouvrir**.

### Premier lancement

Aucun modèle n'est fourni avec l'application. Il faut importer un modèle local
ou configurer un serveur avant de pouvoir transcrire (voir ci-dessous).

## Démarrage rapide

1. Ouvre **Modèles**.
2. Importe un dossier de modèle local reconnu (Wav2Vec2 CTC, Zipformer CTC ou
   Whisper) ou ajoute un serveur compatible OpenAI.
3. Clique sur **Charger**.
4. Dans **Nouveau**, enregistre avec le bouton ou le raccourci global, ou
   dépose un fichier audio.
5. Corrige la transcription dans **Historique**.
6. Exporte le dataset depuis **Historique**.

## Les moteurs

### Modèle local ONNX

Le moteur local exécute un modèle ASR exporté en ONNX avec `ort`, sans Python
ni serveur. Trois architectures sont reconnues automatiquement à partir du
contenu du dossier :

- **Wav2Vec2 CTC** — fichiers produits par `export_onnx.py` :

  ```text
  mon-modele/
  ├── model.onnx
  ├── model.onnx.data   # optionnel, pour les modèles à poids externes
  ├── vocab.json
  └── meta.json
  ```

- **Zipformer CTC (hors ligne)** — export sherpa-onnx de type
  `sherpa-onnx-zipformer-ctc-*` (sans dépendance à sherpa-onnx) :

  ```text
  mon-modele/
  ├── model.onnx        # ou variante quantifiée (model.int8.onnx…)
  └── tokens.txt
  ```

- **Whisper (export Optimum ONNX)** — avec `onnx/` ou fichiers à la racine :

  ```text
  mon-modele/
  ├── config.json
  ├── tokenizer.json
  ├── generation_config.json   # optionnel
  └── onnx/
      ├── encoder_model.onnx
      └── decoder_model_merged.onnx   # ou decoder_model + decoder_with_past_model
  ```

  Les variantes quantifiées (`*_quantized.onnx`, `*_int8.onnx`…) sont
  reconnues. Le modèle multilingue détecte la langue automatiquement si aucune
  langue n'est imposée par la configuration ; les horodatages ne sont pas
  générés.

**Modèle de langue KenLM (n-gram)** — pour Wav2Vec2 CTC et Zipformer CTC
uniquement (Whisper conserve son modèle de langue interne). Place un fichier
KenLM dans le dossier du modèle :

```text
mon-modele/
├── model.onnx
├── tokens.txt          # ou vocab.json + meta.json pour Wav2Vec2
└── lm.bin              # ou lm.arpa, kenlm.bin/.arpa, language_model.bin/.arpa
```

Un unique fichier `.bin` ou `.arpa` du dossier est aussi reconnu
automatiquement. Le décodage utilise alors une recherche en faisceau CTC avec
fusion superficielle du modèle de langue ; sans LM, le décodage glouton reste
inchangé. Les réglages **Poids LM**, **Bonus mot** et **Beam CTC** sont dans
**Paramètres → Transcription**, et le nom du LM détecté est affiché sur la
carte du modèle dans **Modèles**.

Les longs audios sont découpés automatiquement (30 s maximum pour Whisper).

À l'import, deux modes sont proposés :

- **Copier** : le dossier est copié dans les données de l'application.
- **Lier** : aucun fichier n'est copié, mais le dossier d'origine doit rester
  en place. Ce mode n'est pas disponible sous Windows.

Les longs audios sont découpés automatiquement. La progression est affichée et
la transcription peut être annulée.

### Serveur compatible OpenAI

Le moteur serveur envoie l'audio à un endpoint `POST /v1/audio/transcriptions`
compatible OpenAI. Champs configurables :

- URL du serveur ;
- clé API ;
- nom du modèle ;
- langue ;
- acceptation des certificats auto-signés (déconseillé hors réseau de
  confiance) ;
- timeouts de test et de transcription.

L'audio est converti en WAV 16 kHz mono avant l'envoi. Pour le moteur local,
cette conversion se fait en Rust quand le format s'y prête (WAV, MP3, FLAC, OGG,
M4A, AIFF) : le fichier part tel quel et n'est jamais rééchantillonné dans la
WebView. Les autres formats (WebM/Opus du micro) passent par le décodage Web
Audio, avec repli automatique si le décodage natif échoue. Un bouton de test
permet de vérifier la connexion.

### Accélération matérielle

Dans **Modèles**, le mode de calcul se règle sur **Auto**, **GPU** ou **CPU** :

- **Auto** utilise le GPU quand il est disponible, sinon le CPU ;
- **GPU** force l'exécution GPU (DirectML, WebGPU ou CoreML selon le système) ;
- **CPU** fonctionne sur tous les ordinateurs et permet de régler le nombre de
  threads.

Sous Windows, l'application essaie chaque carte graphique du poste : sur un
portable hybride (iGPU + carte dédiée), une carte trop ancienne pour DirectML
(absence de Shader Model 6.0) est ignorée au profit de celle qui fonctionne,
et c'est elle qui sert ensuite à l'inférence. Si aucune ne convient,
l'application indique la raison (derrière « Détails techniques ») et continue
en CPU.

## Les écrans

### Nouveau

Statut du moteur actif, sélection du moteur, enregistrement micro, import par
glisser-déposer, résultat de la transcription et copie dans le presse-papiers.
La copie automatique peut être désactivée dans les paramètres.

### Historique

Liste des transcriptions avec lecture de l'audio, texte original et texte
corrigé. Chaque entrée a un statut : **Original**, **À corriger** ou
**Corrigé**. Seules les entrées corrigées sont exportées par défaut.

### Modèles

Import, chargement et déchargement des modèles locaux, ajout et test des
serveurs, choix du mode GPU/CPU et réglage des threads.

### Paramètres

- raccourci global ;
- durée minimale d'enregistrement et taille maximale des fichiers ;
- découpage des longs audios et timeouts serveur ;
- langue ISO 639-3 et locuteur pour l'export du dataset ;
- limite d'entrées chargées dans l'historique ;
- thème, comportement en arrière-plan, micro et mises à jour ;
- réouverture de la fenêtre « Nouveautés » ;
- rappel : la taille et la position de la fenêtre sont mémorisées d'un
  lancement à l'autre (taille minimale 860 × 560, adaptée au Labo) ;
- section **Avancé** : interrupteur du mode développeur (Labo).

### Labo

Affiché uniquement quand **Paramètres → Avancé → Mode développeur (Labo)** est
activé. Chaque lot est un dossier de fichiers audio transcrits un par un, avec
correction en série, actions groupées et export. Les résultats du Labo
n'alimentent pas l'historique.

Les lots sont listés dans la colonne de gauche, sous les routes : un clic ouvre
le lot dans le Labo, le bouton **+** en crée un. Chaque ligne résume l'état du
lot (« en cours… », « N en attente », « N échec(s) », « x/y corrigés »).

Dans l'éditeur, **Ctrl+Entrée** enregistre et passe au fichier suivant,
**Alt+↑/↓** change de fichier, **Espace** lance ou arrête la lecture, et
« Sauter les corrigés » évite de repasser sur ce qui est déjà fait. Une
correction non enregistrée est écrite automatiquement quand on change de
fichier.

Les formats WAV, MP3, FLAC, OGG/Vorbis, M4A/AAC et AIFF sont décodés
nativement (Rust), y compris à l'import d'un fichier : l'audio est transmis
brut puis rééchantillonné côté Rust, sans les tampons float32 du navigateur, ce
qui garde l'interface fluide même sur des audios de plusieurs heures. Le morceau en
cours s'affiche pendant la transcription, et l'export montre sa progression
fichier par fichier, avec un bouton **Ouvrir le dossier** à la fin.

Désactiver le mode masque la page sans supprimer les lots ; un bouton dédié
permet d'effacer les données du Labo.

Le mode développeur applique aussi l'ambiance **Night Lab** à toute
l'application : palette nocturne, rideau de transition, titre de fenêtre
« Njū' — Labo ». L'interrupteur **Paramètres → Avancé → Ambiance Night Lab**
permet de la couper : l'application reprend alors son thème normal (clair ou
sombre, au choix) et le Labo reste pleinement utilisable.

## Export du dataset

L'export crée un dossier daté dans le dossier choisi :

```text
export_2026-11-12_16-30-00/
├── dataset.tsv
├── README.md
└── audio/
    ├── 000001_<nom d'origine>.wav
    └── ...
```

Les audios sont copiés à plat, préfixés par un numéro : deux fichiers de même
nom ne s'écrasent plus et les chemins restent courts (limite MAX_PATH sous
Windows).

`dataset.tsv` contient les colonnes suivantes :

| Colonne | Contenu |
| --- | --- |
| `path` | chemin relatif du fichier audio |
| `text` | texte corrigé |
| `language` | code ISO 639-3 (`fmp` par défaut) |
| `speaker_id` | identifiant du locuteur (`speaker_001` par défaut) |
| `duration` | durée en secondes |

Le fichier `README.md` récapitule le nombre d'entrées, la durée totale, la
langue et le locuteur. L'option **Exporter uniquement les corrigées** est
activée par défaut ; la désactiver inclut aussi les transcriptions non
corrigées.

## Données et confidentialité

Les données de l'application sont stockées dans le dossier de données associé à
l'identifiant `com.dakindrago.to-nju` :

| Système | Chemin |
| --- | --- |
| Windows | `%APPDATA%\com.dakindrago.to-nju\` |
| Linux | `~/.local/share/com.dakindrago.to-nju/` |
| macOS | `~/Library/Application Support/com.dakindrago.to-nju/` |

On y trouve :

- `models/` : modèles ONNX importés ;
- `history/index.json` : métadonnées de l'historique ;
- `history/audio/` : fichiers audio des transcriptions ;
- `batch/batch.db` : lots du mode Labo (SQLite), ouverts uniquement à la
  première utilisation du Labo.
- `storage-snapshot.json` : copie des réglages du `localStorage` (préparation
  à un changement d'`identifier` Tauri).

Les réglages sont conservés dans le stockage local de la WebView, à l'exception
des clés API des serveurs : elles sont confiées au trousseau de l'OS (Windows
Credential Manager, Keychain macOS, Secret Service Linux) et relues au
démarrage. L'acceptation des certificats auto-signés (« insecure ») n'est
valable que pour la session en cours. L'application ne contient aucune
télémétrie. En mode local, aucun audio ne quitte la machine.
En mode serveur, l'audio est envoyé au serveur configuré, et à lui seul.

## Développement

### Prérequis

- [Bun](https://bun.sh/) ;
- Rust stable ;
- les [dépendances Tauri](https://v2.tauri.app/start/prerequisites/) pour ton
  système ;
- sous Linux : `libwebkit2gtk-4.1-dev`, `libappindicator3-dev`, `librsvg2-dev`
  et `patchelf` ;
- sous Windows : WebView2 et les outils de build MSVC ;
- sous macOS : les outils en ligne de commande Xcode.

### Commandes

```bash
bun install            # dépendances frontend
bun run tauri dev      # application en mode développement
bun run check          # vérification TypeScript/Svelte
bun run build          # build du frontend seul
bun run tauri build    # installateur de la plateforme courante
bun run build:mac           # macOS : .app + .dmg + .pkg pour l'architecture hôte
bun run build:mac:arm64     # macOS : paquets Apple Silicon (macOS uniquement)
bun run build:mac:intel     # macOS : paquets Intel x86_64 (macOS uniquement)
```

### Notes de build

- `src-tauri/build.rs` télécharge et met en cache ONNX Runtime ainsi que les
  execution providers natifs (DirectML sous Windows, WebGPU sous Linux, CoreML
  sous macOS). Le premier build nécessite donc un accès réseau.
- Sans `TAURI_SIGNING_PRIVATE_KEY` (et éventuellement
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`), `tauri build` produit quand même les
  paquets, mais se termine en erreur faute de pouvoir signer l'updater.
- Le paquet macOS `.pkg` est fabriqué par `scripts/make-macos-pkg.sh` à partir
  du `.app` produit par Tauri (`.pkg` Apple Silicon et Intel séparés). Il n'est
  pas signé.
- Les releases sont déclenchées par un tag `v*`. Le workflow GitHub Actions
  construit Windows, Linux, macOS Apple Silicon et macOS Intel, crée la release,
  publie les paquets et génère `latest.json` pour les mises à jour. Les jobs de
  release sont sérialisés (`max-parallel: 1`) pour que `latest.json` contienne
  bien toutes les plateformes, dont `darwin-x86_64`.

### Structure du dépôt

```text
src/                    interface SvelteKit
├── routes/             Nouveau, Historique, Modèles, Paramètres, Labo
└── lib/                moteurs, réglages, thème, lots, changelog
src-tauri/
├── src/                local, server, history, batch, dataset, ctc, options, fsops
├── build.rs            staging ONNX Runtime + execution providers
└── tauri.conf.json     configuration Tauri
scripts/
└── make-macos-pkg.sh   fabrication du .pkg macOS
.github/workflows/      CI et release
```

Le thème est volontairement appliqué en deux temps, sans état partagé :

1. le script de `src/app.html` pose `class="dark"`, `data-palette` et
   `data-mode="labo"` avant la première peinture (aucun flash clair, aucune
   frame dans le mauvais habillage) ;
2. `src/lib/theme.svelte.ts` (clair/sombre, clé `nju-theme` ; palette,
   clé `nju-palette`) et `src/lib/labo.svelte.ts` (ambiance, lue dans
   `nju-settings`) reprennent la main après le montage et resynchronisent le
   DOM.

Les sept palettes (`src/lib/themes.ts`) ne changent que la couleur d'accent :
les fonds et les contrastes restent ceux du thème clair ou sombre. Le
sélecteur est dans le bas du menu de gauche, donc visible sur toutes les
pages, et repris dans Paramètres → Interface.

La duplication est assumée : la couche 1 ne peut pas importer de module Svelte
(elle s'exécute avant le bundle). Toute modification du calcul d'ambiance doit
donc être répercutée dans les deux fichiers.

## Dépannage

**Le micro n'apparaît pas.** Vérifie les permissions micro du système,
débranche/rebranche le périphérique et utilise le bouton d'actualisation de la
liste des micros.

**Le GPU est indisponible.** Passe en mode **Auto** ou **CPU**. Sous Windows,
vérifie le pilote DirectX 12 et la présence de DirectML ; sous Linux, le support
WebGPU ; sous macOS, une version récente de macOS (13.3+) sur Apple Silicon ou
Intel.

**Le modèle est refusé.** Vérifie que le dossier correspond à l'une des
dispositions ci-dessus : Wav2Vec2 (`model.onnx`, `vocab.json`, `meta.json`),
Zipformer (`model.onnx`, `tokens.txt`) ou Whisper (`config.json`,
`tokenizer.json` et encodeur/décodeur ONNX). Pour Wav2Vec2, le modèle doit avoir
été exporté avec une version compatible d'`export_onnx.py`.

**Un long audio échoue ou sature la mémoire.** Réduis la durée maximale par
morceau dans les paramètres et relance la transcription.

**Le modèle de langue KenLM ne se charge pas.** Vérifie que `lm.bin` est un
modèle binaire KenLM valide (ou `lm.arpa` un fichier ARPA), et non un fichier
ONNX ou un autre format. Retire le fichier pour revenir au décodage sans LM.

**La fenêtre se ferme au démarrage sous Linux.** Le renderer DMABUF de
WebKitGTK est désactivé automatiquement. Tu peux aussi définir
`WEBKIT_DISABLE_DMABUF_RENDERER=1` avant de lancer l'application.

**F5 et Ctrl+R ne rechargent pas la fenêtre.** C'est volontaire en version
installée : le rechargement de la WebView est bloqué.

**La mise à jour échoue.** Vérifie la connexion réseau et l'accès à
`https://github.com/DakinDrago/Nju/releases/latest/download/latest.json`, puis
relance l'application. Les mises à jour publiées sont signées.

## Contribuer

Les retours et les contributions sont bienvenus. Avant d'ouvrir une pull
request, lance `bun run check` et `bun run build`, et décris clairement le
changement. Pour un bug, précise la plateforme, la version et les étapes de
reproduction.

## Licence

Njū' est distribué sous licence **GNU General Public License v3.0**
(`GPL-3.0-only`). Voir [LICENSE](LICENSE).
