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

<div class="flex flex-wrap items-center gap-2 rounded-lg border p-2 text-xs">
  <span class="text-muted-foreground">Sur le filtre courant :</span>
  <Button size="sm" variant="outline" class="h-7" onclick={() => run("accept")} disabled={busy || batch.total === 0}>
    <CheckCheck class="mr-1 h-3 w-3" /> Valider l'original
  </Button>
  <Button size="sm" variant="outline" class="h-7" onclick={() => run("retry")} disabled={busy || batch.total === 0}>
    <RotateCcw class="mr-1 h-3 w-3" /> Réessayer les échecs
  </Button>

  <AlertDialog>
    <AlertDialogTrigger>
      <Button size="sm" variant="outline" class="h-7" disabled={busy || batch.total === 0}>
        <Eraser class="mr-1 h-3 w-3" /> Effacer les résultats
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
      <Button size="sm" variant="ghost" class="h-7 text-danger" disabled={busy || batch.total === 0}>
        <Trash2 class="mr-1 h-3 w-3" /> Retirer du lot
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
        <AlertDialogAction onclick={() => run("delete")}>Retirer</AlertDialogAction>
      </AlertDialogFooter>
    </AlertDialogContent>
  </AlertDialog>
</div>
