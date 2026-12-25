// Chargé dans <head> pour éviter un flash du mauvais thème.
(function () {
    var theme;
    try { theme = localStorage.getItem('nju-theme'); } catch (e) {}
    if (theme !== 'light' && theme !== 'dark') {
        theme = matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
    }
    document.documentElement.dataset.theme = theme;

    document.addEventListener('DOMContentLoaded', function () {
        document.getElementById('theme-toggle').addEventListener('click', function () {
            var next = document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark';
            document.documentElement.dataset.theme = next;
            try { localStorage.setItem('nju-theme', next); } catch (e) {}
        });
    });
})();