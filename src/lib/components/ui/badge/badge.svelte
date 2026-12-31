<script lang="ts" module>
	import { type VariantProps, tv } from "tailwind-variants";

	export const badgeVariants = tv({
		base: "h-5 w-fit shrink-0 items-center justify-center gap-1 overflow-hidden rounded-sm border px-1.5 text-[11px] leading-none font-medium whitespace-nowrap transition-colors [&>svg]:pointer-events-none [&>svg]:size-3! group/badge inline-flex focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background",
		variants: {
			variant: {
				default: "border-transparent bg-primary text-primary-foreground [a]:hover:bg-primary/90",
				secondary: "border-border bg-secondary text-secondary-foreground [a]:hover:bg-surface-3",
				destructive: "border-destructive/25 bg-destructive/10 text-destructive [a]:hover:bg-destructive/15",
				outline: "border-border bg-transparent text-foreground [a]:hover:bg-surface-2",
				ghost: "border-transparent hover:bg-surface-2 hover:text-muted-foreground",
				link: "border-transparent text-primary underline-offset-4 hover:underline",
				/* Tons sémantiques : le libellé reste lisible dans les deux thèmes. */
				ok: "border-ok/25 bg-ok/10 text-ok",
				warn: "border-warn/25 bg-warn/10 text-warn",
				danger: "border-danger/25 bg-danger/10 text-danger",
				info: "border-info/25 bg-info/10 text-info",
				active: "border-primary/30 bg-primary/10 text-primary",
			},
		},
		defaultVariants: {
			variant: "default",
		},
	});

	export type BadgeVariant = VariantProps<typeof badgeVariants>["variant"];
</script>

<script lang="ts">
	import { cn, type WithElementRef } from "$lib/utils.js";
	import type { HTMLAnchorAttributes } from "svelte/elements";

	let {
		ref = $bindable(null),
		href,
		class: className,
		variant = "default",
		children,
		...restProps
	}: WithElementRef<HTMLAnchorAttributes> & {
		variant?: BadgeVariant;
	} = $props();
</script>

<svelte:element
	this={href ? "a" : "span"}
	bind:this={ref}
	data-slot="badge"
	{href}
	class={cn(badgeVariants({ variant }), className)}
	{...restProps}
>
	{@render children?.()}
</svelte:element>
