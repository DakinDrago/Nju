// Langue : choix enregistré, sinon langue du navigateur (français ou, à défaut, anglais).
(function () {
    var lang;
    try { lang = localStorage.getItem('nju-lang'); } catch (e) {}
    if (lang !== 'fr' && lang !== 'en') {
        var preferee = (navigator.languages && navigator.languages[0]) || navigator.language || 'fr';
        lang = /^fr/i.test(preferee) ? 'fr' : 'en';
    }
    document.documentElement.lang = lang;

    document.addEventListener('DOMContentLoaded', function () {
        var titre = document.querySelector('title');
        var description = document.querySelector('meta[name="description"]');
        var bouton = document.getElementById('lang-toggle');
        var titreFr = titre.textContent, descriptionFr = description.content;

        function appliquer() {
            var en = lang === 'en';
            document.documentElement.lang = lang;
            document.title = en ? titre.dataset.en : titreFr;
            description.content = en ? description.dataset.en : descriptionFr;
            bouton.textContent = en ? 'FR' : 'EN';
            bouton.setAttribute('aria-label', en ? 'Passer en français' : 'Switch to English');
            document.getElementById('theme-toggle').setAttribute('aria-label', en ? 'Toggle theme' : 'Changer de thème');
        }

        bouton.addEventListener('click', function () {
            lang = lang === 'fr' ? 'en' : 'fr';
            try { localStorage.setItem('nju-lang', lang); } catch (e) {}
            appliquer();
        });
        appliquer();
    });
})();