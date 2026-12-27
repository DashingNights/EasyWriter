"use client"

import * as React from "react"
import { flushSync } from "react-dom"
import { cn } from "cn"
import { Tooltip as TooltipPrimitive } from "radix-ui"
import { COLLISION } from "./bounds"

function TooltipProvider({
  delayDuration = 0,
  ...props
}) {
  return (<TooltipPrimitive.Provider data-slot="tooltip-provider" delayDuration={delayDuration} {...props} />);
}

// Escape closes an open tooltip and goes on to the dialog or menu under it. Radix gives the key to its top layer alone, which an open
// tooltip is, so on the window the tooltip leaves (its own close event) before Radix reads the key at the document.
globalThis.window?.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && document.querySelector('[data-slot="tooltip-content"]')) flushSync(() => { document.dispatchEvent(new CustomEvent("tooltip.open")) })
}, true)

// Tooltips never keep themselves open or take a click: moving onto one closes it, and a click lands on what is under it.
function Tooltip({
  disableHoverableContent = true,
  ...props
}) {
  return <TooltipPrimitive.Root data-slot="tooltip" disableHoverableContent={disableHoverableContent} {...props} />;
}

function TooltipTrigger({
  ...props
}) {
  return <TooltipPrimitive.Trigger data-slot="tooltip-trigger" {...props} />;
}

function TooltipContent({
  className,
  sideOffset = 0,
  collisionPadding = COLLISION,
  children,
  ...props
}) {
  return (
    <TooltipPrimitive.Portal>
      <TooltipPrimitive.Content
        data-slot="tooltip-content"
        sideOffset={sideOffset}
        collisionPadding={collisionPadding}
        className={cn(
          "pointer-events-none z-50 w-fit origin-(--radix-tooltip-content-transform-origin) animate-in rounded-md bg-foreground/80 backdrop-blur-sm px-3 py-1.5 text-xs text-balance text-background fade-in-0 zoom-in-95 data-[side=bottom]:slide-in-from-top-2 data-[side=left]:slide-in-from-right-2 data-[side=right]:slide-in-from-left-2 data-[side=top]:slide-in-from-bottom-2 duration-(--motion-tooltips)",
          className
        )}
        {...props}>
        {children}
        <TooltipPrimitive.Arrow
          className="z-50 size-2.5 translate-y-[calc(-50%_-_2px)] rotate-45 rounded-[2px] bg-transparent fill-transparent" />
      </TooltipPrimitive.Content>
    </TooltipPrimitive.Portal>
  );
}

export { Tooltip, TooltipTrigger, TooltipContent, TooltipProvider }
