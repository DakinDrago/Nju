<script lang="ts">
  import { batch } from "$lib/batch.svelte";
  import { Button } from "$lib/components/ui/button";
  import {
    AlertDialog,
    AlertDialogAction,
    AlertDialogCancel,
    AlertDialogContent,
    AlertDialogDescription,
    AlertDialogFooter,
    AlertDialogHeader,
    AlertDialogTitle,
    AlertDialogTrigger,
  } from "$lib/components/ui/alert-dialog";
  import { toast } from "svelte-sonner";
  import { CheckCheck, Eraser, RotateCcw, Trash2 } from "@lucide/svelte";

  let busy = $state(false);

  async function run(action: "retry" | "accept" | "clear" | "delete") {
    busy = true;
    try {
      if (action === "retry" || action === "accept") {
        const count = await batch.bulkUpdate(action);
        toast.success(`${count} élément(s) mis à jour`);
      } else if (action === "clear") {
        const count = await batch.clearResults();
        toast.success(`Résultats effacés pour ${count} élément(s)`);
      } else {
        const count = await batch.bulkDelete();
        toast.success(`${count} élément(s) retiré(s) du lot`);
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      busy = false;
    }
  }
</script>

<div class="flex flex-wrap items-center gap-1.5 rounded-xl border border-border bg-card px-3 py-2 text-xs">
  <span class="mr-1 text-muted-foreground">Sur le filtre courant :</span>
  <Button size="sm" variant="outline" onclick={() => run("accept")} disabled={busy || batch.total === 0}>
    <CheckCheck class="size-3.5" aria-hidden="true" /> Valider l'original
  </Button>
  <Button size="sm" variant="outline" onclick={() => run("retry")} disabled={busy || batch.total === 0}>
    <RotateCcw class="size-3.5" aria-hidden="true" /> Réessayer les échecs
  </Button>

  <AlertDialog>
    <AlertDialogTrigger>
      <Button size="sm" variant="outline" disabled={busy || batch.total === 0}>
        <Eraser class="size-3.5" aria-hidden="true" /> Effacer les résultats
      </Button>
    </AlertDialogTrigger>
    <AlertDialogContent>
      <AlertDialogHeader>
        <AlertDialogTitle>Effacer les résultats du filtre ?</AlertDialogTitle>
        <AlertDialogDescription>
          Les transcriptions et corrections de ces {batch.total} élément(s) sont supprimées ; les
          fichiers repassent en attente. Les audios ne sont pas touchés.
        </AlertDialogDescription>
      </AlertDialogHeader>
      <AlertDialogFooter>
        <AlertDialogCancel>Annuler</AlertDialogCancel>
        <AlertDialogAction onclick={() => run("clear")}>Effacer</AlertDialogAction>
      </AlertDialogFooter>
    </AlertDialogContent>
  </AlertDialog>

  <AlertDialog>
    <AlertDialogTrigger>
      <Button size="sm" variant="ghost" class="ml-auto text-muted-foreground hover:text-danger" disabled={busy || batch.total === 0}>
        <Trash2 class="size-3.5" aria-hidden="true" /> Retirer du lot
      </Button>
    </AlertDialogTrigger>
    <AlertDialogContent>
      <AlertDialogHeader>
        <AlertDialogTitle>Retirer ces fichiers du lot ?</AlertDialogTitle>
        <AlertDialogDescription>
          {batch.total} entrée(s) du filtre courant seront retirées du Labo. Les fichiers audio
          d'origine restent sur le disque.
        </AlertDialogDescription>
      </AlertDialogHeader>
      <AlertDialogFooter>
        <AlertDialogCancel>Annuler</AlertDialogCancel>
        <AlertDialogAction variant="destructive" size="sm" onclick={() => run("delete")}>Retirer</AlertDialogAction>
      </AlertDialogFooter>
    </AlertDialogContent>
  </AlertDialog>
</div>
