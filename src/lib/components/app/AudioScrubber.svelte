<script lang="ts">
  /**
   * Lecteur-compagnon : bouton lecture, forme d'onde calculée à partir de
   * l'audio décodé, curseur de position accessible (vrai <input type="range">
   * superposé), temps écoulé et vitesse. La source n'est chargée qu'au premier
   * clic sur Lecture. Si le décodage échoue, on retombe sur le lecteur natif.
   */
  import { Button } from "$lib/components/ui/button";
  import { Play, Pause, Loader2, Volume2 } from "@lucide/svelte";
  import { cn } from "$lib/utils";

  let {
    load,
    label = "Audio",
    class: className = "",
  }: {
    /** Charge et retourne une URL audio (data: ou blob:). Appelée au premier play. */
    load: () => Promise<string>;
    label?: string;
    class?: string;
  } = $props();

  let audio: HTMLAudioElement | null = null;
  let canvas = $state<HTMLCanvasElement | null>(null);
  let host: HTMLDivElement | null = null;

  let src = $state<string | null>(null);
  let loading = $state(false);
  let playing = $state(false);
  let duration = $state(0);
  let currentTime = $state(0);
  let rate = $state(1);
  let peaks = $state<number[] | null>(null);
  let decodeFailed = $state(false);
  let error = $state<string | null>(null);
  let drag = $state(false);

  const RATES = [1, 1.25, 1.5, 0.75];
  const ratio = $derived(duration > 0 ? Math.min(1, currentTime / duration) : 0);

  function fmt(sec: number): string {
    if (!Number.isFinite(sec) || sec < 0) sec = 0;
    const m = Math.floor(sec / 60);
    const s = Math.floor(sec % 60);
    return `${m}:${s.toString().padStart(2, "0")}`;
  }

  async function ensureSource(): Promise<boolean> {
    if (src) return true;
    loading = true;
    error = null;
    try {
      const url = await load();
      src = url;
      return true;
    } catch (e) {
      error = String(e);
      return false;
    } finally {
      loading = false;
    }
  }

  async function toggle() {
    if (!audio) return;
    if (playing) {
      audio.pause();
      return;
    }
    const ok = await ensureSource();
    if (!ok) return;
    // L'élément <audio> reçoit `src` à la frame suivante.
    await Promise.resolve();
    await new Promise((r) => setTimeout(r, 0));
    if (!audio) return;
    audio.playbackRate = rate;
    try {
      await audio.play();
    } catch (e) {
      error = String(e);
      playing = false;
    }
  }

  async function onMeta() {
    if (!audio) return;
    duration = Number.isFinite(audio.duration) ? audio.duration : 0;
    // Préfère la durée du conteneur décodé quand elle est disponible.
    if (!duration && peaks) duration = 0;
  }

  async function prepareWave(url: string) {
    decodeFailed = false;
    peaks = null;
    try {
      const res = await fetch(url);
      const buf = await res.arrayBuffer();
      const Ctor =
        window.AudioContext ??
        (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
      if (!Ctor) throw new Error("AudioContext indisponible");
      const ctx = new Ctor();
      const decoded = await ctx.decodeAudioData(buf);
      void ctx.close();
      if (!duration && decoded.duration) duration = decoded.duration;
      const ch = decoded.getChannelData(0);
      const N = 180;
      const out = new Array<number>(N);
      const step = Math.max(1, Math.floor(ch.length / N));
      let maxPeak = 0.0001;
      for (let i = 0; i < N; i++) {
        let peak = 0;
        const start = i * step;
        const end = Math.min(ch.length, start + step);
        for (let j = start; j < end; j += Math.max(1, Math.floor(step / 24))) {
          const v = Math.abs(ch[j]!);
          if (v > peak) peak = v;
        }
        out[i] = peak;
        if (peak > maxPeak) maxPeak = peak;
      }
      // Normalise sans écraser les silences, avec un plancher visuel.
      peaks = out.map((p) => Math.max(0.06, Math.min(1, p / maxPeak)));
    } catch {
      decodeFailed = true;
    }
  }

  // Décode la forme d'onde dès que la source arrive.
  $effect(() => {
    if (src) void prepareWave(src);
  });

  // Dessin de la forme d'onde (redessiné quand peaks / ratio / taille changent).
  $effect(() => {
    const cvs = canvas;
    const box = host;
    const p = peaks;
    const r = ratio;
    const live = playing;
    if (!cvs || !box) return;

    const ctx = cvs.getContext("2d");
    if (!ctx) return;

    let w = 0;
    let h = 0;

    function draw() {
      const cs = getComputedStyle(box!);
      const primary = cs.getPropertyValue("--primary").trim() || "#2060b9";
      const rec = cs.getPropertyValue("--rec").trim() || primary;
      const dim = cs.getPropertyValue("--border-strong").trim() || "#999";
      const grid = cs.getPropertyValue("--border").trim() || "#ddd";

      ctx!.clearRect(0, 0, w, h);
      const mid = h / 2;
      const maxH = h * 0.44;

      if (!p) {
        // Repos : ligne de base discrète, en attendant la forme d'onde.
        ctx!.strokeStyle = grid;
        ctx!.lineWidth = 1;
        ctx!.beginPath();
        ctx!.moveTo(0, Math.round(mid) + 0.5);
        ctx!.lineTo(w, Math.round(mid) + 0.5);
        ctx!.stroke();
        return;
      }

      const n = p.length;
      const slot = w / n;
      const barW = Math.max(1.2, slot * 0.62);
      const playedX = r * w;

      for (let i = 0; i < n; i++) {
        const x = i * slot + (slot - barW) / 2;
        const bh = Math.max(2, p[i]! * maxH * 2);
        const done = x + barW / 2 <= playedX;
        ctx!.fillStyle = done ? (live ? rec : primary) : dim;
        ctx!.globalAlpha = done ? 1 : 0.55;
        const y = mid - bh / 2;
        const rad = Math.min(barW / 2, 2);
        if (typeof ctx!.roundRect === "function") {
          ctx!.beginPath();
          ctx!.roundRect(x, y, barW, bh, rad);
          ctx!.fill();
        } else {
          ctx!.fillRect(x, y, barW, bh);
        }
      }
      ctx!.globalAlpha = 1;
    }

    function resize() {
      const rect = box!.getBoundingClientRect();
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      w = Math.max(1, Math.round(rect.width));
      h = Math.max(1, Math.round(rect.height));
      cvs!.width = Math.round(w * dpr);
      cvs!.height = Math.round(h * dpr);
      ctx!.setTransform(dpr, 0, 0, dpr, 0, 0);
      draw();
    }

    resize();
    const ro = new ResizeObserver(resize);
    ro.observe(box);
    return () => ro.disconnect();
  });

  function seekTo(value: number) {
    if (!audio || !Number.isFinite(value)) return;
    audio.currentTime = value;
    currentTime = value;
  }

  function onRangeInput(e: Event) {
    seekTo(Number((e.currentTarget as HTMLInputElement).value));
  }

  function cycleRate() {
    const i = RATES.indexOf(rate);
    rate = RATES[(i + 1) % RATES.length]!;
    if (audio) audio.playbackRate = rate;
  }

  function onKey(e: KeyboardEvent) {
    if (!audio || !duration) return;
    if (e.key === "ArrowLeft") {
      e.preventDefault();
      seekTo(Math.max(0, currentTime - 5));
    } else if (e.key === "ArrowRight") {
      e.preventDefault();
      seekTo(Math.min(duration, currentTime + 5));
    }
  }
</script>

<div
  bind:this={host}
  class={cn("rounded-xl border border-border bg-surface-2 p-3", className)}
  role="group"
  aria-label={label}
>
  <!-- Lecteur réel : sert de source pour la forme d'onde et le lecteur natif de repli. -->
  <audio
    bind:this={audio}
    {src}
    preload="metadata"
    onloadedmetadata={onMeta}
    ondurationchange={onMeta}
    ontimeupdate={() => {
      if (audio && !drag) currentTime = audio.currentTime;
    }}
    onplay={() => (playing = true)}
    onpause={() => (playing = false)}
    onended={() => {
      playing = false;
      currentTime = 0;
    }}
    onerror={() => {
      if (src) {
        decodeFailed = true;
        error = "Lecture audio impossible";
      }
    }}
  ></audio>

  {#if decodeFailed && src}
    <div class="space-y-2">
      <audio controls {src} class="h-8 w-full" aria-label={label}></audio>
      {#if error}<p class="text-xs text-danger">{error}</p>{/if}
    </div>
  {:else}
    <div class="flex items-center gap-3">
      <Button
        variant="default"
        size="icon"
        class="size-9 shrink-0 rounded-full"
        onclick={toggle}
        aria-label={playing ? "Mettre en pause" : "Écouter"}
        title={playing ? "Pause" : "Écouter"}
        disabled={loading}
      >
        {#if loading}
          <Loader2 class="size-4 animate-spin" />
        {:else if playing}
          <Pause class="size-4" />
        {:else}
          <Play class="size-4 translate-x-px" />
        {/if}
      </Button>

      <div class="relative min-w-0 flex-1">
        <div class="relative h-10 w-full overflow-hidden rounded-md">
          <canvas bind:this={canvas} class="block h-full w-full" aria-hidden="true"></canvas>
        </div>
        {#if duration > 0}
          <input
            type="range"
            min="0"
            max={duration}
            step="0.01"
            value={currentTime}
            oninput={onRangeInput}
            onpointerdown={() => (drag = true)}
            onpointerup={() => (drag = false)}
            onpointercancel={() => (drag = false)}
            onkeydown={onKey}
            class="absolute inset-0 h-full w-full cursor-pointer opacity-0"
            aria-label="Position de lecture"
            aria-valuetext="{fmt(currentTime)} sur {fmt(duration)}"
          />
        {:else}
          <div
            class="pointer-events-none absolute inset-0 flex items-center justify-center text-[11px] text-muted-foreground"
          >
            {#if loading}
              Chargement de l'audio…
            {:else if error}
              <span class="text-danger">{error}</span>
            {:else if src}
              Analyse de la forme d'onde…
            {:else}
              <span class="inline-flex items-center gap-1.5"><Volume2 class="size-3.5" /> Cliquer sur Lecture pour charger l'audio</span>
            {/if}
          </div>
        {/if}
      </div>

      <div class="flex shrink-0 flex-col items-end gap-1">
        <span class="font-mono text-[11px] tabular-nums text-muted-foreground">
          {fmt(currentTime)}<span class="text-muted-foreground/60"> / </span>{fmt(duration)}
        </span>
        <button
          type="button"
          class="rounded px-1.5 py-0.5 font-mono text-[11px] text-muted-foreground transition-colors outline-none hover:bg-surface-3 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
          onclick={cycleRate}
          title="Vitesse de lecture"
          aria-label={`Vitesse de lecture : ${rate}×`}
        >
          {rate}×
        </button>
      </div>
    </div>
  {/if}
</div>
