// Fond animé : ondes sonores qui ondulent seules et s'amplifient près de la souris.
document.addEventListener('DOMContentLoaded', function () {
    var canvas = document.createElement('canvas');
    canvas.className = 'fond';
    canvas.setAttribute('aria-hidden', 'true');
    document.body.prepend(canvas);
    var ctx = canvas.getContext('2d');
    var reduit = matchMedia('(prefers-reduced-motion: reduce)');
    var w, h, x = -9999, y = -9999, force = 0, cible = 0, image;
    var energie = [0, 0, 0, 0, 0, 0], chocs = [], maintenant = 0;

    function hauteur(i, px, t) {
        var proche = Math.exp(-Math.pow((px - x) / 140, 2) - Math.pow((h * (0.2 + i * 0.13) - y) / 180, 2)) * force;
        var py = h * (0.2 + i * 0.13)
            + Math.sin(px * 0.008 + t * 0.0007 + i) * (14 + i * 3)
            + Math.sin(px * 0.019 - t * 0.0011 + i * 2) * 7
            + Math.sin(px * 0.07 - t * 0.008) * 38 * proche
            // l'énergie accumulée par les clics agite toute l'onde
            + Math.sin(px * 0.045 + t * 0.012 + i) * Math.sin(px * 0.013 - t * 0.005) * energie[i] * 7;
        chocs.forEach(function (c) {
            if (c.onde !== i) return;
            var age = (t - c.debut) / 1000;
            var d = Math.abs(px - c.x) - age * 420; // la secousse se propage des deux côtés
            py += Math.sin(d * 0.06) * Math.exp(-Math.pow(d / 90, 2) - age * 1.6) * c.amplitude;
        });
        return py;
    }

    function taille() {
        var r = window.devicePixelRatio || 1;
        w = innerWidth; h = innerHeight;
        canvas.width = w * r; canvas.height = h * r;
        ctx.setTransform(r, 0, 0, r, 0, 0);
    }

    function dessiner(t) {
        ctx.clearRect(0, 0, w, h);
        force += (cible - force) * 0.05;
        var couleur = getComputedStyle(document.documentElement).getPropertyValue('--accent').trim();

        if (force > 0.01) {
            var halo = ctx.createRadialGradient(x, y, 0, x, y, 260);
            halo.addColorStop(0, couleur);
            halo.addColorStop(1, 'transparent');
            ctx.globalAlpha = 0.12 * force;
            ctx.fillStyle = halo;
            ctx.fillRect(0, 0, w, h);
        }

        ctx.strokeStyle = couleur;
        ctx.lineWidth = 1.5;
        maintenant = t;
        chocs = chocs.filter(function (c) { return t - c.debut < 2500; });
        for (var i = 0; i < 6; i++) {
            energie[i] *= 0.992;
            var agitation = Math.min(energie[i] / 8, 1);
            ctx.globalAlpha = Math.min(0.1 + i * 0.025 + agitation * 0.5, 1);
            ctx.lineWidth = 1.5 + agitation * 1.5;
            ctx.beginPath();
            for (var px = 0; px <= w + 6; px += 6) {
                if (px) ctx.lineTo(px, hauteur(i, px, t)); else ctx.moveTo(px, hauteur(i, px, t));
            }
            ctx.stroke();
        }
        ctx.globalAlpha = 1;
    }

    function boucle(t) {
        dessiner(t);
        image = requestAnimationFrame(boucle);
    }

    // Image fixe si l'utilisateur a demandé moins d'animations.
    function lancer() {
        cancelAnimationFrame(image);
        if (reduit.matches) { cible = force = 0; dessiner(0); }
        else image = requestAnimationFrame(boucle);
    }

    addEventListener('pointermove', function (e) { x = e.clientX; y = e.clientY; cible = 1; });
    document.documentElement.addEventListener('pointerleave', function () { cible = 0; });
    addEventListener('pointerup', function (e) { if (e.pointerType === 'touch') cible = 0; });
    addEventListener('pointercancel', function () { cible = 0; });
    // Clic sur une onde : chaque clic ajoute de l'énergie, qui retombe ensuite doucement.
    addEventListener('pointerdown', function (e) {
        if (reduit.matches || e.target.closest('a, button, nav, .release-card, .tag-item, .app-footer')) return;
        var onde = -1, ecart = 45;
        for (var i = 0; i < 6; i++) {
            var d = Math.abs(hauteur(i, e.clientX, maintenant) - e.clientY);
            if (d < ecart) { ecart = d; onde = i; }
        }
        if (onde < 0) return;
        energie[onde] = Math.min(energie[onde] + 1.2, 8);
        chocs.push({ onde: onde, x: e.clientX, debut: maintenant, amplitude: 18 + energie[onde] * 6 });
    });
    addEventListener('resize', function () { taille(); lancer(); });
    reduit.addEventListener('change', lancer);
    new MutationObserver(function () { if (reduit.matches) dessiner(0); })
        .observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
    taille();
    lancer();
});