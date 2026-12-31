// Version, date et fichiers lus depuis la dernière release GitHub : rien à modifier à la main.
(function () {
    var REPO = 'DakinDrago/Nju';
    var CLE = 'nju-release';
    var DUREE = 10 * 60 * 1000; // l'API GitHub limite à 60 requêtes par heure sans clé

    var SYSTEMES = {
        windows: { nom: 'Windows', fichiers: /\.exe$/i },
        linux: { nom: 'Linux', fichiers: /\.(AppImage|deb|rpm)$/i },
        mac: { nom: 'macOS', fichiers: /\.(dmg|pkg)$/i },
        'mac-arm': { nom: 'macOS (Apple Silicon)', fichiers: /\.(dmg|pkg)$/i, arch: /(aarch64|arm64)/i },
        'mac-intel': { nom: 'macOS (Intel)', fichiers: /\.(dmg|pkg)$/i, arch: /(x64|x86_64|intel)/i }
    };

    function lireCache() {
        try { return JSON.parse(localStorage.getItem(CLE)); } catch (e) { return null; }
    }

    function charger() {
        var cache = lireCache();
        if (cache && Date.now() - cache.quand < DUREE) return Promise.resolve(cache.release);
        return fetch('https://api.github.com/repos/' + REPO + '/releases/latest')
            .then(function (r) {
                if (!r.ok) throw new Error('GitHub ' + r.status);
                return r.json();
            })
            .then(function (release) {
                try { localStorage.setItem(CLE, JSON.stringify({ quand: Date.now(), release: release })); } catch (e) {}
                return release;
            })
            .catch(function () { return cache && cache.release; });
    }

    function monSysteme() {
        var ua = navigator.userAgent;
        if (/Android|iPhone|iPad/.test(ua)) return null;
        if (/Windows/.test(ua)) return 'windows';
        if (/Mac/.test(ua)) return 'mac';
        if (/Linux/.test(ua)) return 'linux';
        return null;
    }

    function bilingue(element, fr, en) {
        element.textContent = '';
        [['fr', fr], ['en', en]].forEach(function (paire) {
            var span = document.createElement('span');
            span.lang = paire[0];
            span.textContent = paire[1];
            element.appendChild(span);
        });
    }

    function lien(asset, classe) {
        var a = document.createElement('a');
        a.className = classe;
        a.href = asset.browser_download_url;
        return a;
    }

    function afficher(release) {
        var assets = release.assets || [];

        document.querySelectorAll('[data-version]').forEach(function (el) {
            el.textContent = release.tag_name;
            el.hidden = false;
        });
        document.querySelectorAll('[data-meta]').forEach(function (el) {
            el.hidden = false;
        });

        var date = new Date(release.published_at);
        var format = { day: 'numeric', month: 'long', year: 'numeric' };
        document.querySelectorAll('[data-date]').forEach(function (el) {
            bilingue(el, date.toLocaleDateString('fr-CA', format), date.toLocaleDateString('en-US', format));
        });

        // Boutons de téléchargement par système
        document.querySelectorAll('[data-assets]').forEach(function (zone) {
            var systeme = SYSTEMES[zone.dataset.assets];
            var motif = systeme.fichiers;
            var arch = systeme.arch;
            zone.textContent = '';
            assets.filter(function (a) {
                return motif.test(a.name) && (!arch || arch.test(a.name));
            }).forEach(function (asset) {
                var a = lien(asset, 'action-btn btn-secondary');
                var extension = asset.name.slice(asset.name.lastIndexOf('.'));
                var mo = (asset.size / 1048576).toFixed(1);
                bilingue(a, extension + ' · ' + mo.replace('.', ',') + ' Mo', extension + ' · ' + mo + ' MB');
                zone.appendChild(a);
            });
        });

        // Noms de fichiers réels dans les commandes d'installation
        document.querySelectorAll('[data-file]').forEach(function (el) {
            var asset = assets.find(function (a) { return a.name.endsWith('.' + el.dataset.file); });
            if (asset) el.textContent = asset.name;
        });

        // Bouton principal adapté au système du visiteur
        var cle = monSysteme();
        var bouton = document.querySelector('[data-main-download]');
        if (cle && bouton) {
            var systeme = SYSTEMES[cle];
            bilingue(bouton, 'Télécharger pour ' + systeme.nom, 'Download for ' + systeme.nom);
            var choix = assets.filter(function (a) { return systeme.fichiers.test(a.name); });
            // Linux a plusieurs formats et macOS deux architectures : on mène
            // à la liste plutôt que de choisir un fichier au hasard.
            if (cle === 'linux') bouton.href = bouton.dataset.linux;
            else if (cle === 'mac') {
                bouton.href = bouton.dataset.mac || 'pages/telecharger.html#mac';
            } else if (choix.length) {
                var prefere = choix.find(function (a) { return /\.(exe|dmg)$/i.test(a.name); }) || choix[0];
                bouton.href = prefere.browser_download_url;
            }
        }
    }

    document.addEventListener('DOMContentLoaded', function () {
        charger().then(function (release) {
            if (release) afficher(release);
        });
    });
})();
