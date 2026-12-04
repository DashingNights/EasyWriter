// Where each floating-island ribbon layout puts the band's parts (ported from Superamazing ui-word/src/ribbon/place.rs).
// Top layouts keep the band in flow above the editor; Bottom floats the row stack and tool island over the editor's box.
import { cn } from 'cn';

export const EDITOR_ANCHOR = '--editor';
export const ISLANDS_ANCHOR = '--islands';
export const ROW_ANCHOR = '--ribbon-row';

export const ISLAND = 'rounded-island border bg-island shadow-xl';
export const SMALL_ISLAND = 'flex shrink-0 items-center gap-0.5 p-1';

const ISLAND_BOX = 'flex h-[97.5px] w-fit p-1';
const IN_BAND = 'max-w-[calc(100%-24px)]';
export const HIT = 'pointer-events-auto';

const FILE_ROW = 'h-[42.25px]';
const SIDE_PX = 9.75;
const GAP_PX = 3.25;
const TOOL_PX = 97.5;
const ROW_PX = 34.5;

export class Place {
  constructor(layout = 'topCentre') {
    this.layout = layout === 'topLeft' || layout === 'bottom' ? layout : 'topCentre';
  }

  startsLeft() {
    return this.layout === 'topLeft';
  }

  bottom() {
    return this.layout === 'bottom';
  }

  popupSide() {
    return this.bottom() ? 'top' : 'bottom';
  }

  /** div[data-ribbon]. Top: in flow band; Bottom: top File strip + anchor home for floating parts. */
  band() {
    if (!this.bottom()) {
      return 'relative z-islands shrink-0 bg-page-area pt-[4.5px] pb-1 text-foreground outline-none select-none';
    }
    return cn('shrink-0 bg-page-area text-foreground outline-none select-none', FILE_ROW);
  }

  list() {
    return this.bottom() ? 'flex items-start w-full' : 'relative flex items-center w-full';
  }

  file() {
    if (this.layout === 'topLeft') return 'ml-3 mr-0.5';
    if (this.layout === 'topCentre') return 'absolute top-0 left-3';
    return 'mt-[4.5px] ml-3 z-islands';
  }

  leftPart() {
    return this.startsLeft()
      ? 'flex min-w-0 gap-1 pr-0.5'
      : 'flex min-w-0 flex-1 justify-end gap-1 pr-0.5';
  }

  rightPart() {
    return this.startsLeft()
      ? 'flex min-w-0 gap-1 pl-0.5'
      : 'flex min-w-0 flex-1 justify-start gap-1 pl-0.5';
  }

  anchored(lift) {
    const a = EDITOR_ANCHOR;
    return {
      left: `calc(anchor(${a} left, 0px) + ${SIDE_PX}px)`,
      right: `calc(anchor(${a} right, 0px) + ${SIDE_PX}px)`,
      bottom: `calc(anchor(${a} bottom, 0px) + ${lift}px)`,
    };
  }

  /** Floating tab-row stack for the Bottom layout, else null. */
  stack(pinned) {
    if (!this.bottom()) return null;
    const up = pinned ? TOOL_PX + GAP_PX : 0;
    return {
      className: 'pointer-events-none absolute z-islands flex items-end justify-center',
      style: {
        ...this.anchored(SIDE_PX + up),
        anchorName: `${ISLANDS_ANCHOR}, ${ROW_ANCHOR}`,
      },
    };
  }

  /** Tool island class and inline style for Bottom vs Top layouts. */
  body(peeked) {
    if (this.bottom()) {
      const up = peeked ? ROW_PX + GAP_PX : 0;
      return {
        className: cn(ISLAND, ISLAND_BOX, 'absolute z-islands mx-auto'),
        style: {
          ...this.anchored(SIDE_PX + up),
          maxWidth: `calc(anchor-size(${EDITOR_ANCHOR} width, 100%) - ${2 * SIDE_PX}px)`,
          ...(peeked ? { anchorName: ISLANDS_ANCHOR } : {}),
        },
      };
    }
    const className = peeked
      ? cn(ISLAND, ISLAND_BOX, IN_BAND, this.startsLeft() ? '' : 'mx-auto', 'absolute inset-x-3 top-full z-40 shadow-xl')
      : cn(ISLAND, ISLAND_BOX, IN_BAND, this.startsLeft() ? 'ml-3' : 'mx-auto', 'relative mt-1');
    return { className, style: undefined };
  }

  /** Corner for DisplayOptions chevron or Pin button. */
  corner() {
    return this.bottom() ? 'absolute right-0.5 top-0.5 flex' : 'absolute right-0.5 bottom-0.5 flex';
  }

  /** Bottom cover probe style spanning from --ribbon-row top down to --editor bottom. */
  static probeStyle() {
    return {
      position: 'absolute',
      left: `calc(anchor(${EDITOR_ANCHOR} left, 0px) + 1px)`,
      width: '1px',
      pointerEvents: 'none',
      visibility: 'hidden',
      top: `anchor(${ROW_ANCHOR} top, 100%)`,
      bottom: `anchor(${EDITOR_ANCHOR} bottom, 0px)`,
    };
  }

  /** Available width for tool groups inside the floating tool island given the ribbon band width. */
  static islandRoom(bandWidth, { side = 24, chrome = 10, padRight = 16 } = {}) {
    return Math.max(0, Math.floor((bandWidth || 0) - side - chrome - padRight));
  }
}
