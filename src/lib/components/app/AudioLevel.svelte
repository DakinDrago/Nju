<script lang="ts">
  /**
   * VU-mètre « banc » : trace l'onde captée par le micro tant que
   * l'enregistrement est actif, puis fige la dernière trace. Au repos, une
   * ligne de base discrète. Avec `prefers-reduced-motion`, seule la largeur
   * d'une barre de niveau est mise à jour (pas de défilement).
   */
  let {
    stream = null,
    active = false,
    class: className = "",
  }: {
    stream?: MediaStream | null;
    active?: boolean;
    class?: string;
  } = $props();

  let canvas: HTMLCanvasElement | null = null;
  let wrap: HTMLDivElement | null = null;
  let frozen: Float32Array | null = null;

  $effect(() => {
    if (!canvas || !wrap) return;
    const cvs: HTMLCanvasElement = canvas;
    const box: HTMLDivElement = wrap;

    const ctx = cvs.getContext("2d");
    if (!ctx) return;

    const reduce =
      typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;

    let audioCtx: AudioContext | null = null;
    let analyser: AnalyserNode | null = null;
    let source: MediaStreamAudioSourceNode | null = null;
    let data: Uint8Array<ArrayBuffer> | null = null;
    let raf = 0;
    let timer: ReturnType<typeof setInterval> | null = null;
    let w = 0;
    let h = 0;

    const currentStream = stream;
    const isActive = active;

    function resize() {
      const rect = box.getBoundingClientRect();
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      w = Math.max(1, Math.round(rect.width));
      h = Math.max(1, Math.round(rect.height));
      cvs.width = Math.round(w * dpr);
      cvs.height = Math.round(h * dpr);
      cvs.style.width = `${w}px`;
      cvs.style.height = `${h}px`;
      ctx!.setTransform(dpr, 0, 0, dpr, 0, 0);
    }

    function colors() {
      const cs = getComputedStyle(cvs!);
      return {
        rec: cs.getPropertyValue("--rec").trim() || "#c24141",
        grid: cs.getPropertyValue("--border").trim() || "#ddd",
        muted: cs.getPropertyValue("--border-strong").trim() || "#999",
      };
    }

    function drawBaseline(col: ReturnType<typeof colors>) {
      ctx!.clearRect(0, 0, w, h);
      ctx!.strokeStyle = col.grid;
      ctx!.lineWidth = 1;
      const mid = Math.round(h / 2) + 0.5;
      ctx!.beginPath();
      ctx!.moveTo(0, mid);
      ctx!.lineTo(w, mid);
      ctx!.stroke();

      // Graduations discrètes : repères de temps, sans chiffres.
      ctx!.strokeStyle = col.grid;
      const step = 28;
      for (let x = step; x < w; x += step) {
        const tall = (x / step) % 4 === 0;
        ctx!.beginPath();
        ctx!.moveTo(x + 0.5, mid - (tall ? 5 : 3));
        ctx!.lineTo(x + 0.5, mid + (tall ? 5 : 3));
        ctx!.stroke();
      }
    }

    function drawTrace(points: Float32Array | null, col: ReturnType<typeof colors>, live: boolean) {
      ctx!.clearRect(0, 0, w, h);
      // Ligne de base
      ctx!.strokeStyle = col.grid;
      ctx!.lineWidth = 1;
      ctx!.beginPath();
      ctx!.moveTo(0, Math.round(h / 2) + 0.5);
      ctx!.lineTo(w, Math.round(h / 2) + 0.5);
      ctx!.stroke();

      if (!points || points.length === 0) return;

      ctx!.save();
      ctx!.globalAlpha = live ? 1 : 0.28;
      ctx!.strokeStyle = live ? col.rec : col.muted;
      ctx!.lineWidth = 1.6;
      ctx!.lineJoin = "round";
      ctx!.beginPath();
      const mid = h / 2;
      const amp = h * 0.42;
      const n = points.length;
      const dx = w / (n - 1);
      for (let i = 0; i < n; i++) {
        const x = i * dx;
        const y = mid - Math.max(-1, Math.min(1, points[i]!)) * amp;
        if (i === 0) ctx!.moveTo(x, y);
        else ctx!.lineTo(x, y);
      }
      ctx!.stroke();
      ctx!.restore();
    }

    function drawLevel(level: number, col: ReturnType<typeof colors>) {
      ctx!.clearRect(0, 0, w, h);
      const mid = Math.round(h / 2) + 0.5;
      ctx!.strokeStyle = col.grid;
      ctx!.lineWidth = 1;
      ctx!.beginPath();
      ctx!.moveTo(0, mid);
      ctx!.lineTo(w, mid);
      ctx!.stroke();

      const barH = Math.max(4, Math.min(10, h / 5));
      const y = (h - barH) / 2;
      ctx!.fillStyle = col.grid;
      ctx!.fillRect(0, y, w, barH);
      const filled = Math.max(2, Math.min(w, w * Math.min(1, level * 1.6)));
      ctx!.fillStyle = col.rec;
      ctx!.fillRect(0, y, filled, barH);
    }

    function sample(): Float32Array | null {
      if (!analyser || !data) return null;
      analyser.getByteTimeDomainData(data);
      const out = new Float32Array(data.length);
      for (let i = 0; i < data.length; i++) out[i] = (data[i]! - 128) / 128;
      return out;
    }

    function rms(points: Float32Array): number {
      let sum = 0;
      for (let i = 0; i < points.length; i++) sum += points[i]! * points[i]!;
      return Math.sqrt(sum / points.length);
    }

    function tick() {
      const col = colors();
      const pts = sample();
      if (pts) {
        frozen = pts;
        if (reduce) drawLevel(rms(pts), col);
        else drawTrace(pts, col, true);
      } else if (isActive) {
        if (reduce) drawLevel(0, col);
        else drawTrace(null, col, true);
      }
      if (isActive && !reduce) raf = requestAnimationFrame(tick);
    }

    resize();
    const col0 = colors();

    if (isActive && currentStream && currentStream.getAudioTracks().length > 0) {
      try {
        audioCtx = new AudioContext();
        source = audioCtx.createMediaStreamSource(currentStream);
        analyser = audioCtx.createAnalyser();
        analyser.fftSize = 1024;
        analyser.smoothingTimeConstant = 0.55;
        source.connect(analyser);
        data = new Uint8Array(new ArrayBuffer(analyser.fftSize));
      } catch {
        analyser = null;
      }
    }

    if (isActive && analyser) {
      if (reduce) {
        timer = setInterval(tick, 140);
        tick();
      } else {
        raf = requestAnimationFrame(tick);
      }
    } else if (!isActive && frozen) {
      if (reduce) drawLevel(rms(frozen), col0);
      else drawTrace(frozen, col0, false);
    } else {
      drawBaseline(col0);
    }

    const ro = new ResizeObserver(() => {
      resize();
      if (!isActive || !analyser) {
        if (!isActive && frozen) {
          if (reduce) drawLevel(rms(frozen), colors());
          else drawTrace(frozen, colors(), false);
        } else if (!isActive) {
          drawBaseline(colors());
        }
      }
    });
    ro.observe(box);

    return () => {
      cancelAnimationFrame(raf);
      if (timer) clearInterval(timer);
      ro.disconnect();
      try {
        source?.disconnect();
        void audioCtx?.close();
      } catch {
        /* ignore */
      }
    };
  });
</script>

<div
  bind:this={wrap}
  class="relative h-[72px] w-full overflow-hidden rounded-lg border border-border bg-surface-2 {className}"
  role="img"
  aria-label={active ? "Niveau du microphone en direct" : "Trace audio au repos"}
>
  <canvas bind:this={canvas} class="block h-full w-full" aria-hidden="true"></canvas>
</div>
