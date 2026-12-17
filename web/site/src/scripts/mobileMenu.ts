// Mobile menu controller for SiteHeader. Keep this module import-free so behavior
// can be exercised directly with node:test (see web/site/mobile-menu.test.mjs).

// Matches Tailwind's `xl` breakpoint (80rem = 1280px), where SiteHeader hides the
// mobile toggle/nav (`xl:hidden`) and shows the desktop nav (`xl:flex`).
export const MOBILE_MENU_DESKTOP_QUERY = "(min-width: 1280px)";
export const MOBILE_MENU_DESKTOP_MIN_WIDTH = 1280;

export function isMobileMenuDesktopWidth(width: number): boolean {
  return width >= MOBILE_MENU_DESKTOP_MIN_WIDTH;
}

export interface MobileMenuElements {
  toggle: HTMLButtonElement | null;
  nav: HTMLElement | null;
  iconOpen: HTMLElement | null;
  iconClose: HTMLElement | null;
  links: Iterable<HTMLElement>;
}

export interface MobileMenuLabels {
  open: () => string;
  close: () => string;
}

export interface MobileMenuController {
  isOpen: () => boolean;
  setOpen: (open: boolean) => void;
  closeAndFocusToggle: () => void;
}

export function createMobileMenu(
  doc: Document,
  win: Window,
  elements: MobileMenuElements,
  labels: MobileMenuLabels,
  canToggle: () => boolean = () => true,
): MobileMenuController {
  let open = false;
  const { toggle, nav, iconOpen, iconClose } = elements;

  function setOpen(next: boolean) {
    open = next;
    nav?.classList.toggle("hidden", !open);
    iconOpen?.classList.toggle("hidden", open);
    iconClose?.classList.toggle("hidden", !open);
    toggle?.setAttribute("aria-expanded", String(open));
    toggle?.setAttribute("aria-label", open ? labels.close() : labels.open());
  }

  function closeAndFocusToggle() {
    setOpen(false);
    toggle?.focus();
  }

  toggle?.addEventListener("click", () => {
    if (!canToggle()) return;
    setOpen(!open);
  });

  // Clicking outside the nav (and outside the toggle, which owns its own click)
  // closes the menu without stealing focus from whatever the user clicked.
  doc.addEventListener("click", (event) => {
    if (!open) return;
    const target = event.target as Node | null;
    if (!target) return;
    if (nav?.contains(target) || toggle?.contains(target)) return;
    setOpen(false);
  });

  for (const link of elements.links) {
    link.addEventListener("click", () => {
      closeAndFocusToggle();
      // Same-page hash links move focus to the fragment target as part of the
      // anchor's default action; re-assert toggle focus once that completes.
      setTimeout(() => toggle?.focus(), 0);
    });
  }

  // Close when crossing into the desktop header layout (`xl` = 1280px) so
  // aria-expanded cannot stay true while the mobile nav is display:none.
  const desktopQuery = typeof win.matchMedia === "function" ? win.matchMedia(MOBILE_MENU_DESKTOP_QUERY) : null;
  const onDesktopChange = (matches: boolean) => {
    if (matches) setOpen(false);
  };
  if (desktopQuery) {
    const listener = (event: MediaQueryListEvent) => onDesktopChange(event.matches);
    if (typeof desktopQuery.addEventListener === "function") {
      desktopQuery.addEventListener("change", listener);
    } else if (typeof desktopQuery.addListener === "function") {
      desktopQuery.addListener(listener);
    }
  } else {
    win.addEventListener("resize", () => {
      if (isMobileMenuDesktopWidth(win.innerWidth)) onDesktopChange(true);
    });
  }

  return {
    isOpen: () => open,
    setOpen,
    closeAndFocusToggle,
  };
}
